//! Who signed an invoice file, when, and whether the signature is intact.
//!
//! # What "valida" means
//!
//! [`Integrity::Valid`] states one thing: the document inside the envelope is,
//! byte by byte, the one that was signed with the private key matching the
//! certificate included in the file.
//!
//! It does **not** say that the certificate can be trusted. In particular these
//! are never checked:
//!
//! - the chain of trust: anybody can make a certificate bearing any name, so
//!   the signer's name is only what the certificate claims. A certificate
//!   altered after signing is noticed only if its key changed or if the
//!   signature has the `signingCertificateV2` attribute that CAdES prescribes;
//! - the revocation or suspension of the certificate;
//! - its validity period, compared with the signing time or with today;
//! - the signing time, which is what the signer's computer declared;
//! - the timestamps, whose data is reported but whose own signature is not
//!   verified, nor is their link with the document;
//! - whether the signature is "qualified" under the eIDAS regulation.
//!
//! [`Integrity::Invalid`] means that the document, or the signed data that goes
//! with it, does not match the signature. Whenever neither can be stated for
//! certain the result is [`Integrity::NotVerified`], with the reason.
//!
//! Two departures from the standards by the signing software are not told apart
//! from tampering, and give `Invalid`: a PKCS#1 v1.5 `DigestInfo` without the
//! `NULL` parameters, and signed attributes hashed in a form that is not DER for
//! any reason but their order.
//!
//! XAdES signatures are listed but never verified. Countersignatures of CAdES
//! signatures and timestamps inside XAdES ones are not listed. When a XAdES
//! signature includes several certificates the names come from the first, which
//! may be that of a certification authority instead of the signer's.

mod algorithms;
mod certificate;
mod timestamp;
mod xades;

use chrono::{DateTime, Utc};
use der::Tagged;
use der::asn1::ObjectIdentifier;

use crate::ber::{self, Element, children_of, elements, expect, read_oid, read_time, single, tag};
use crate::model::Container;
use crate::unwrap::{Envelope, UnwrapError, walk};
use algorithms::{Hash, PublicKey, Scheme};
use certificate::{Certificate, readable_name, unknown_name};
use timestamp::{read_evidence, read_token};
use xades::xades_signatures;

mod oid {
    use der::asn1::ObjectIdentifier;

    const fn new(oid: &str) -> ObjectIdentifier {
        ObjectIdentifier::new_unwrap(oid)
    }

    pub const DATA: ObjectIdentifier = new("1.2.840.113549.1.7.1");
    pub const TST_INFO: ObjectIdentifier = new("1.2.840.113549.1.9.16.1.4");

    pub const CONTENT_TYPE: ObjectIdentifier = new("1.2.840.113549.1.9.3");
    pub const MESSAGE_DIGEST: ObjectIdentifier = new("1.2.840.113549.1.9.4");
    pub const SIGNING_TIME: ObjectIdentifier = new("1.2.840.113549.1.9.5");
    pub const TIMESTAMP_TOKEN: ObjectIdentifier = new("1.2.840.113549.1.9.16.2.14");
    pub const SIGNING_CERTIFICATE_V2: ObjectIdentifier = new("1.2.840.113549.1.9.16.2.47");

    pub const MD5: ObjectIdentifier = new("1.2.840.113549.2.5");
    pub const SHA1: ObjectIdentifier = new("1.3.14.3.2.26");
    pub const SHA256: ObjectIdentifier = new("2.16.840.1.101.3.4.2.1");
    pub const SHA384: ObjectIdentifier = new("2.16.840.1.101.3.4.2.2");
    pub const SHA512: ObjectIdentifier = new("2.16.840.1.101.3.4.2.3");

    pub const RSA: ObjectIdentifier = new("1.2.840.113549.1.1.1");
    pub const MD5_RSA: ObjectIdentifier = new("1.2.840.113549.1.1.4");
    pub const SHA1_RSA: ObjectIdentifier = new("1.2.840.113549.1.1.5");
    pub const MGF1: ObjectIdentifier = new("1.2.840.113549.1.1.8");
    pub const RSA_PSS: ObjectIdentifier = new("1.2.840.113549.1.1.10");
    pub const SHA256_RSA: ObjectIdentifier = new("1.2.840.113549.1.1.11");
    pub const SHA384_RSA: ObjectIdentifier = new("1.2.840.113549.1.1.12");
    pub const SHA512_RSA: ObjectIdentifier = new("1.2.840.113549.1.1.13");

    pub const EC_KEY: ObjectIdentifier = new("1.2.840.10045.2.1");
    pub const P256: ObjectIdentifier = new("1.2.840.10045.3.1.7");
    pub const P384: ObjectIdentifier = new("1.3.132.0.34");
    pub const SHA1_ECDSA: ObjectIdentifier = new("1.2.840.10045.4.1");
    pub const SHA256_ECDSA: ObjectIdentifier = new("1.2.840.10045.4.3.2");
    pub const SHA384_ECDSA: ObjectIdentifier = new("1.2.840.10045.4.3.3");
    pub const SHA512_ECDSA: ObjectIdentifier = new("1.2.840.10045.4.3.4");

    pub const COMMON_NAME: ObjectIdentifier = new("2.5.4.3");
    pub const COUNTRY: ObjectIdentifier = new("2.5.4.6");
    pub const ORGANIZATION: ObjectIdentifier = new("2.5.4.10");
    pub const SUBJECT_KEY_ID: ObjectIdentifier = new("2.5.29.14");
}

const DETACHED: &str = "il documento firmato non è incluso nel file";
const UNREADABLE: &str = "la struttura della firma non è leggibile";
const NO_CERTIFICATE: &str = "il certificato del firmatario non è incluso o non è leggibile";
const AMBIGUOUS_CERTIFICATE: &str = "più certificati diversi corrispondono al firmatario";
const OTHER_CERTIFICATE: &str = "il certificato incluso non è quello indicato nella firma";
const NO_DIGEST: &str = "la firma non riporta in modo univoco l'impronta del documento";
const WRONG_TYPE: &str = "la firma non riporta correttamente il tipo del contenuto";
const UNSORTED: &str = "gli attributi firmati non sono codificati secondo lo standard";
const UNREADABLE_XML: &str = "Il documento XML non è leggibile: impossibile cercarvi le firme.";

/// What the user must be told wherever the outcome of [`verify`] is shown.
pub const SIGNATURE_NOTES: [&str; 2] = [
    "Nota: \"valida\" indica solo che il documento non è stato modificato dopo la firma. \
     La catena di certificati, la revoca e la scadenza non vengono verificate.",
    "Nota: il nome del firmatario è quello dichiarato nel certificato e non è stato verificato.",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureKind {
    /// Signature in a CMS envelope (`.p7m`).
    Cades,
    /// Signature embedded in the XML.
    Xades,
}

/// Outcome of the cryptographic check alone: see the limits listed on
/// [`verify`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Integrity {
    /// The document is the one signed with the key of the included certificate.
    Valid,
    /// The document or the signed data does not match the signature.
    Invalid,
    /// Neither could be established; the reason is user-facing.
    NotVerified(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignatureInfo {
    pub kind: SignatureKind,
    /// Signer named by the certificate, as `CN=…, O=…, C=…`.
    pub subject: String,
    /// Issuer named by the certificate, in the same form.
    pub issuer: String,
    /// Time declared by the signer, not proven by anything.
    pub signing_time: Option<DateTime<Utc>>,
    pub integrity: Integrity,
}

/// What a timestamp token states. Its own signature is **not** checked, nor
/// that it refers to this document: the data must not be presented as verified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimestampInfo {
    pub time: DateTime<Utc>,
    pub policy_oid: String,
    /// Name of the authority, if the token states it.
    pub tsa: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SignatureReport {
    /// From the outermost envelope in; those embedded in the XML come last.
    pub signatures: Vec<SignatureInfo>,
    /// In the order they are found. A token that cannot be read is left out, so
    /// an empty list does not prove that the file has no timestamps.
    pub timestamps: Vec<TimestampInfo>,
}

/// Lists the signatures and timestamps of a file, checking the integrity of the
/// CAdES ones. A file with neither gives an empty report.
///
/// [`Integrity::Valid`] means that the document is, byte by byte, what was
/// signed with the key of the certificate included in the file. It says nothing
/// about the chain of trust, the revocation and the validity period of the
/// certificate, the timestamps, or the signature being a qualified one.
///
/// Fails as [`unwrap_file`](crate::unwrap_file) does, except when a signature
/// already accounts for the failure: it is invalid or does not include the
/// document. If the XML inside an envelope with signatures or timestamps cannot
/// be parsed, these are reported and the search for XAdES signatures is skipped.
pub fn verify(file_name: &str, bytes: &[u8]) -> Result<SignatureReport, UnwrapError> {
    let mut report = SignatureReport::default();
    let mut detached = false;
    let walked = walk(file_name, bytes, |envelope, content| {
        detached = content.is_none();
        match envelope.kind {
            Container::Tsd => read_evidence(envelope, &mut report),
            _ => read_signed_data(envelope, content, &mut report),
        }
    });

    let xml = match walked {
        Ok(unwrapped) => unwrapped.xml,
        Err(error) => {
            let mut signatures = report.signatures.iter();
            let explained = detached || signatures.any(|s| s.integrity == Integrity::Invalid);
            return if explained { Ok(report) } else { Err(error) };
        }
    };
    match xades_signatures(&xml) {
        Some(signatures) => report.signatures.extend(signatures),
        // The envelopes found are worth reporting whatever the XML is like.
        None if report == SignatureReport::default() => {
            return Err(UnwrapError::Malformed(UNREADABLE_XML.to_owned()));
        }
        None => {}
    }
    Ok(report)
}

// --- CAdES -----------------------------------------------------------------

/// `SignedData ::= SEQUENCE { version, digestAlgorithms, encapContentInfo,
/// certificates [0] OPTIONAL, crls [1] OPTIONAL, signerInfos }`
fn read_signed_data(envelope: &Envelope, content: Option<&[u8]>, report: &mut SignatureReport) {
    let fields: Vec<(u8, &[u8])> = envelope
        .fields
        .iter()
        .skip(3)
        .map(|field| (field.tag().octet(), field.value()))
        .collect();
    let field = |tag| fields.iter().find(|field| field.0 == tag).map(|f| f.1);

    let certificates: Vec<Certificate> = field(tag::CONTEXT_0)
        .and_then(elements)
        .unwrap_or_default()
        .into_iter()
        .filter_map(Certificate::parse)
        .collect();
    let content_type = envelope
        .fields
        .get(2)
        .and_then(|encapsulated| elements(encapsulated.value()))
        .and_then(|fields| read_oid(fields.first()?));
    let mut document = Document {
        content,
        content_type,
        digests: Vec::new(),
    };

    let Some(signers) = field(tag::SET).and_then(elements) else {
        report.signatures.push(unreadable_signature());
        return;
    };
    for signer in signers {
        let Some(signer) = Signer::parse(signer) else {
            report.signatures.push(unreadable_signature());
            continue;
        };
        let certificate = signer_certificate(&signer, &certificates);
        let outcome = check(&signer, certificate.as_ref().copied(), &mut document);
        let certificate = certificate.ok();
        report.signatures.push(SignatureInfo {
            kind: SignatureKind::Cades,
            subject: certificate.map_or_else(unknown_name, |c| readable_name(c.subject)),
            issuer: certificate.map_or_else(unknown_name, |c| readable_name(c.issuer)),
            signing_time: single(&signer.signed_values(oid::SIGNING_TIME)).and_then(read_time),
            integrity: outcome.err().unwrap_or(Integrity::Valid),
        });
        let tokens = attribute_values(signer.unsigned_attributes, oid::TIMESTAMP_TOKEN);
        let timestamps = tokens.into_iter().filter_map(read_token);
        report.timestamps.extend(timestamps);
    }
}

fn unreadable_signature() -> SignatureInfo {
    SignatureInfo {
        kind: SignatureKind::Cades,
        subject: unknown_name(),
        issuer: unknown_name(),
        signing_time: None,
        integrity: not_verified(UNREADABLE),
    }
}

fn not_verified(reason: &str) -> Integrity {
    Integrity::NotVerified(reason.to_owned())
}

/// The encapsulated content, whose digests are shared by all the signers.
struct Document<'a> {
    content: Option<&'a [u8]>,
    content_type: Option<ObjectIdentifier>,
    digests: Vec<(Hash, Vec<u8>)>,
}

impl Document<'_> {
    fn digest(&mut self, hash: Hash) -> Result<Vec<u8>, Integrity> {
        let content = self.content.ok_or_else(|| not_verified(DETACHED))?;
        if let Some((_, digest)) = self.digests.iter().find(|(h, _)| *h == hash) {
            return Ok(digest.clone());
        }
        let digest = hash.digest(content);
        self.digests.push((hash, digest.clone()));
        Ok(digest)
    }
}

/// `SignerInfo ::= SEQUENCE { version, sid, digestAlgorithm, signedAttrs [0]
/// OPTIONAL, signatureAlgorithm, signature, unsignedAttrs [1] OPTIONAL }`
struct Signer<'a> {
    id: Element<'a>,
    digest_algorithm: Element<'a>,
    signed_attributes: Option<&'a [u8]>,
    signature_algorithm: Element<'a>,
    signature: &'a [u8],
    unsigned_attributes: &'a [u8],
}

impl<'a> Signer<'a> {
    fn parse(info: Element<'a>) -> Option<Self> {
        let mut fields = children_of(info, tag::SEQUENCE)?.into_iter().peekable();
        expect(fields.next(), tag::INTEGER)?;
        let signer = Self {
            id: fields.next()?,
            digest_algorithm: expect(fields.next(), tag::SEQUENCE)?,
            signed_attributes: fields
                .next_if(|field| field.tag == tag::CONTEXT_0)
                .map(|field| field.content),
            signature_algorithm: expect(fields.next(), tag::SEQUENCE)?,
            signature: expect(fields.next(), tag::OCTET_STRING)?.content,
            unsigned_attributes: fields
                .next_if(|field| field.tag == tag::CONTEXT_1)
                .map_or(&[], |field| field.content),
        };
        fields.next().is_none().then_some(signer)
    }

    fn signed_values(&self, kind: ObjectIdentifier) -> Vec<Element<'a>> {
        attribute_values(self.signed_attributes.unwrap_or_default(), kind)
    }
}

/// Every value of the attributes of a type, in a list of
/// `Attribute ::= SEQUENCE { type, values SET }`.
fn attribute_values(attributes: &[u8], kind: ObjectIdentifier) -> Vec<Element<'_>> {
    let values = |attribute| {
        let fields = children_of(attribute, tag::SEQUENCE)?;
        let &[name, values] = &fields[..] else {
            return None;
        };
        (read_oid(&name)? == kind).then(|| children_of(values, tag::SET))?
    };
    let attributes = elements(attributes).unwrap_or_default().into_iter();
    attributes.filter_map(values).flatten().collect()
}

/// The certificate named by the signer. Several different ones may answer to that
/// name, and picking any would let the others lend it theirs: unless the
/// `signingCertificateV2` attribute settles it, none is the signer's.
fn signer_certificate<'a, 'b>(
    signer: &Signer,
    certificates: &'b [Certificate<'a>],
) -> Result<&'b Certificate<'a>, Integrity> {
    let named = || certificates.iter().filter(|c| c.is_named_by(signer.id));
    let first = named().next().ok_or_else(|| not_verified(NO_CERTIFICATE))?;
    // Copies of the same certificate are harmless.
    if named().all(|other| other.raw == first.raw) {
        return Ok(first);
    }

    let ambiguous = || not_verified(AMBIGUOUS_CERTIFICATE);
    let stated = single(&signer.signed_values(oid::SIGNING_CERTIFICATE_V2));
    let stated = stated.ok_or_else(ambiguous)?;
    let mut matching = named().filter(|c| check_signing_certificate(stated, c).is_ok());
    let found = matching.next().ok_or_else(ambiguous)?;
    if matching.all(|other| other.raw == found.raw) {
        Ok(found)
    } else {
        Err(ambiguous())
    }
}

/// `Ok` only if the signature is intact: every other outcome is an error, so
/// that nothing can pass for valid by omission.
fn check(
    signer: &Signer,
    certificate: Result<&Certificate, &Integrity>,
    document: &mut Document,
) -> Result<(), Integrity> {
    if document.content.is_none() {
        return Err(not_verified(DETACHED));
    }
    let certificate = certificate.map_err(Integrity::clone)?;
    let hash = Hash::read(signer.digest_algorithm)?;
    let scheme = Scheme::read(signer.signature_algorithm, hash)?;
    let key = PublicKey::read(certificate.public_key)?;
    let content_digest = document.digest(hash)?;

    let Some(attributes) = signer.signed_attributes else {
        // RFC 5652 §5.3: only plain data may be signed without attributes.
        if document.content_type != Some(oid::DATA) {
            return Err(not_verified(WRONG_TYPE));
        }
        return key.verify(scheme, hash, &content_digest, signer.signature);
    };

    // RFC 5652 §5.4: what is signed is the DER encoding of the attributes as a
    // SET OF, whose elements are sorted, not the [0] found in the message.
    let received = elements(attributes).ok_or_else(|| not_verified(UNREADABLE))?;
    let received: Vec<&[u8]> = received.iter().map(|attribute| attribute.raw).collect();
    let mut sorted = received.clone();
    sorted.sort_unstable();
    let verify_set = |attributes: &[&[u8]]| {
        let mut set = Vec::new();
        ber::push_element(&[tag::SET], &attributes.concat(), &mut set);
        key.verify(scheme, hash, &hash.digest(&set), signer.signature)
    };
    if let Err(outcome) = verify_set(&sorted) {
        // Some software signs the attributes as it wrote them, unsorted: not
        // conformant, but not a sign of tampering either.
        let nonconformant = received != sorted && verify_set(&received).is_ok();
        return Err(if nonconformant {
            not_verified(UNSORTED)
        } else {
            outcome
        });
    }

    // The attributes are authentic: now they must be about this document…
    let digests = signer.signed_values(oid::MESSAGE_DIGEST);
    let signed_digest = single(&digests)
        .filter(|value| value.tag == tag::OCTET_STRING)
        .ok_or_else(|| not_verified(NO_DIGEST))?;
    if signed_digest.content != content_digest {
        return Err(Integrity::Invalid);
    }
    let types = signer.signed_values(oid::CONTENT_TYPE);
    let signed_type = single(&types).and_then(|value| read_oid(&value));
    if signed_type.is_none() || signed_type != document.content_type {
        return Err(not_verified(WRONG_TYPE));
    }
    // …and, when they say so, about this certificate.
    let signing_certificates = signer.signed_values(oid::SIGNING_CERTIFICATE_V2);
    if !signing_certificates.is_empty() {
        let value = single(&signing_certificates).ok_or_else(|| not_verified(UNREADABLE))?;
        check_signing_certificate(value, certificate)?;
    }
    Ok(())
}

/// RFC 5035: `SigningCertificateV2 ::= SEQUENCE { certs SEQUENCE OF
/// SEQUENCE { hashAlgorithm DEFAULT sha256, certHash, … }, … }`, the first of
/// which is the signer's.
fn check_signing_certificate(value: Element, certificate: &Certificate) -> Result<(), Integrity> {
    let fields = || {
        let certificates = *children_of(value, tag::SEQUENCE)?.first()?;
        let first = *children_of(certificates, tag::SEQUENCE)?.first()?;
        children_of(first, tag::SEQUENCE)
    };
    let fields = fields().ok_or_else(|| not_verified(UNREADABLE))?;
    let (hash, digest) = match &fields[..] {
        [algorithm, digest, ..] if algorithm.tag == tag::SEQUENCE => {
            (Hash::read(*algorithm)?, digest)
        }
        [digest, ..] => (Hash::Sha256, digest),
        [] => return Err(not_verified(UNREADABLE)),
    };
    if digest.tag != tag::OCTET_STRING || digest.content != certificate.digest(hash) {
        return Err(not_verified(OTHER_CERTIFICATE));
    }
    Ok(())
}
