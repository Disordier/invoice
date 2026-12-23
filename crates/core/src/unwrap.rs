//! `.p7m` (CAdES) and `.tsd` (RFC 5544) envelopes → invoice XML.
//!
//! Signatures and timestamps are only opened here, never verified: that is the
//! job of `verify`, which walks the same envelopes through [`walk`].

use std::borrow::Cow;

use cms::content_info::ContentInfo;
use cms::signed_data::EncapsulatedContentInfo;
use der::asn1::{ObjectIdentifier, OctetString};
use der::{Any, Decode, Tag, Tagged};

use crate::b64;
use crate::ber;
use crate::model::Container;
use crate::text::{is_xml, without_padding};

const ID_SIGNED_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.2");
const ID_TIMESTAMPED_DATA: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.16.1.31");

/// Maximum number of envelopes nested one inside the other.
const MAX_LAYERS: usize = 5;

/// First byte of a `SEQUENCE`, hence of any CMS `ContentInfo`.
const DER_SEQUENCE: u8 = 0x30;

/// First bytes of the documents that are commonly signed besides invoices.
const OTHER_FORMATS: [&[u8]; 8] = [
    b"%PDF",
    // ZIP, hence also .docx, .xlsx and .odt.
    b"PK\x03\x04",
    // .doc, .xls and .msg.
    b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1",
    b"{\\rtf",
    // JPEG, PNG and the two byte orders of TIFF.
    b"\xFF\xD8\xFF",
    b"\x89PNG\r\n\x1A\n",
    b"II*\0",
    b"MM\0*",
];

const NOT_XML: &str = "Il file non contiene una fattura in formato XML.";
const DAMAGED: &str = "Il file firmato o marcato temporalmente è danneggiato o non leggibile.";
const UNKNOWN_ENVELOPE: &str = "Il tipo di busta crittografica non è supportato.";
const DETACHED: &str = "La firma non include il documento: è un file di firma separata.";
const TOO_DEEP: &str = "Il file contiene troppe buste annidate.";

/// The XML of an invoice file, with what had to be opened to reach it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unwrapped {
    pub xml: Vec<u8>,
    /// Outermost envelope of the file.
    pub container: Container,
    /// Whether a CMS signature was found at any level.
    pub signed: bool,
    /// Whether a timestamped envelope was found at any level.
    pub timestamped: bool,
}

/// The messages are user-facing and never carry file content.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UnwrapError {
    /// The envelopes are readable and hold a document of another known format.
    /// Content that is just not recognised is [`UnwrapError::Malformed`].
    #[error("{}", NOT_XML)]
    NotAnInvoice,
    #[error("{0}")]
    Unsupported(String),
    #[error("{0}")]
    Malformed(String),
}

fn unsupported(message: &str) -> UnwrapError {
    UnwrapError::Unsupported(message.to_owned())
}

fn malformed() -> UnwrapError {
    UnwrapError::Malformed(DAMAGED.to_owned())
}

/// Extracts the XML from a plain, signed or timestamped file.
///
/// The content decides the type; `file_name` only tells apart a damaged
/// envelope from a file that never was one, and a damaged invoice from another
/// document. Content that is not recognised is always an error other than
/// [`UnwrapError::NotAnInvoice`]: it may be an invoice ruined on the disk.
pub fn unwrap_file(file_name: &str, bytes: &[u8]) -> Result<Unwrapped, UnwrapError> {
    walk(file_name, bytes, |_, _| ())
}

/// A CMS envelope, normalised to DER.
pub(crate) struct Envelope {
    pub(crate) kind: Container,
    /// Elements of the `SignedData` or `TimeStampedData`.
    pub(crate) fields: Vec<Any>,
}

/// Does the work of [`unwrap_file`], showing every envelope to `visit` from the
/// outermost in, with the content it holds (`None` if it is not included).
pub(crate) fn walk(
    file_name: &str,
    bytes: &[u8],
    mut visit: impl FnMut(&Envelope, Option<&[u8]>),
) -> Result<Unwrapped, UnwrapError> {
    let mut data = Cow::Borrowed(bytes);
    let mut container = Container::Xml;
    let (mut signed, mut timestamped) = (false, false);

    for layers in 0..=MAX_LAYERS {
        if is_xml(&data) {
            return Ok(Unwrapped {
                xml: data.into_owned(),
                container,
                signed,
                timestamped,
            });
        }
        let Some(der) = as_der(&data) else {
            return Err(match layers {
                0 if without_envelope_extension(file_name).is_none() => unsupported(NOT_XML),
                1.. if is_another_document(file_name, &data) => UnwrapError::NotAnInvoice,
                _ => malformed(),
            });
        };
        if layers == MAX_LAYERS {
            break;
        }

        let envelope = open(&der)?;
        let content = envelope.content()?;
        visit(&envelope, content.as_deref());
        let content = content.ok_or_else(|| unsupported(DETACHED))?;

        match envelope.kind {
            Container::Tsd => timestamped = true,
            _ => signed = true,
        }
        if layers == 0 {
            container = envelope.kind;
        }
        data = Cow::Owned(content);
    }
    Err(unsupported(TOO_DEEP))
}

/// Whether what the envelopes hold is certainly not an invoice, rather than one
/// that was damaged: it must be in a known format, under a name that does not
/// claim to be XML.
fn is_another_document(file_name: &str, content: &[u8]) -> bool {
    let mut name = file_name;
    while let Some(rest) = without_envelope_extension(name) {
        name = rest;
    }
    let named_xml = name
        .rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("xml"));
    !named_xml && OTHER_FORMATS.iter().any(|start| content.starts_with(start))
}

/// The rest of the name, if it ends as that of an envelope.
fn without_envelope_extension(name: &str) -> Option<&str> {
    let (stem, extension) = name.rsplit_once('.')?;
    let known = ["p7m", "tsd"]
        .iter()
        .any(|e| extension.eq_ignore_ascii_case(e));
    known.then_some(stem)
}

/// The data as a BER or DER structure, decoding it from base64 (bare or with
/// `-----BEGIN` lines) if needed.
fn as_der(data: &[u8]) -> Option<Cow<'_, [u8]>> {
    if data.first() == Some(&DER_SEQUENCE) {
        return Some(Cow::Borrowed(data));
    }
    let base64: Vec<u8> = without_padding(data)
        .split(|&b| b == b'\n')
        .filter(|line| !line.starts_with(b"-----"))
        .flatten()
        .copied()
        .collect();
    let decoded = b64::decode(&base64)?;
    (decoded.first() == Some(&DER_SEQUENCE)).then_some(Cow::Owned(decoded))
}

/// Opens one envelope. Padding after it is ignored, any other data is an error.
fn open(envelope: &[u8]) -> Result<Envelope, UnwrapError> {
    let (der, rest) = ber::first_to_der(envelope).ok_or_else(malformed)?;
    if !without_padding(rest).is_empty() {
        return Err(malformed());
    }
    let info = ContentInfo::from_der(&der).map_err(|_| malformed())?;
    let kind = match info.content_type {
        ID_SIGNED_DATA => Container::P7m,
        ID_TIMESTAMPED_DATA => Container::Tsd,
        _ => return Err(unsupported(UNKNOWN_ENVELOPE)),
    };
    // Both structures are read as plain lists of elements, so what certificates
    // and evidence say does not matter here. They must still be well-formed BER,
    // like all the rest of the envelope, or nothing is extracted.
    let fields = info.content.decode_as().map_err(|_| malformed())?;
    Ok(Envelope { kind, fields })
}

impl Envelope {
    fn content(&self) -> Result<Option<Vec<u8>>, UnwrapError> {
        match self.kind {
            Container::Tsd => Ok(self.timestamped_content()),
            _ => self.signed_content(),
        }
    }

    /// `SignedData ::= SEQUENCE { version, digestAlgorithms, encapContentInfo, … }`
    fn signed_content(&self) -> Result<Option<Vec<u8>>, UnwrapError> {
        let encapsulated: EncapsulatedContentInfo = self
            .fields
            .get(2)
            .ok_or_else(malformed)?
            .decode_as()
            .map_err(|_| malformed())?;
        let Some(content) = encapsulated.econtent else {
            return Ok(None);
        };
        let content: OctetString = content.decode_as().map_err(|_| malformed())?;
        Ok(Some(content.into_bytes()))
    }

    /// `TimeStampedData` has a single `OCTET STRING` among its elements: the
    /// optional `content`.
    fn timestamped_content(&self) -> Option<Vec<u8>> {
        let mut fields = self.fields.iter();
        let content = fields.find(|field| field.tag() == Tag::OctetString)?;
        Some(content.value().to_vec())
    }
}
