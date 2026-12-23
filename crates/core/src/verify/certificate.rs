use std::cell::OnceCell;

use der::asn1::ObjectIdentifier;

use super::algorithms::Hash;
use super::oid;
use crate::attachments::is_control_or_bidi;
use crate::ber::{Element, children_of, elements, expect, only_child, read_oid, tag};

pub(super) const UNKNOWN_NAME: &str = "non disponibile";

pub(super) fn unknown_name() -> String {
    UNKNOWN_NAME.to_owned()
}

/// The parts of an X.509 certificate needed here. It is read leniently: its own
/// signature is not verified, so its form does not matter.
pub(super) struct Certificate<'a> {
    pub(super) raw: &'a [u8],
    serial: &'a [u8],
    pub(super) issuer: Element<'a>,
    pub(super) subject: Element<'a>,
    /// The whole `SubjectPublicKeyInfo`.
    pub(super) public_key: Element<'a>,
    subject_key_id: Option<&'a [u8]>,
    /// One for each [`Hash`], computed when first needed: a hostile file may
    /// have many signers, each asking for the digest of many certificates.
    digests: [OnceCell<Vec<u8>>; 3],
}

impl<'a> Certificate<'a> {
    /// `TBSCertificate ::= SEQUENCE { version [0] DEFAULT v1, serialNumber,
    /// signature, issuer, validity, subject, subjectPublicKeyInfo, …,
    /// extensions [3] OPTIONAL }`
    pub(super) fn parse(certificate: Element<'a>) -> Option<Self> {
        let body = *children_of(certificate, tag::SEQUENCE)?.first()?;
        let mut fields = children_of(body, tag::SEQUENCE)?.into_iter().peekable();
        fields.next_if(|field| field.tag == tag::CONTEXT_0);
        let serial = expect(fields.next(), tag::INTEGER)?.content;
        let _signature = expect(fields.next(), tag::SEQUENCE)?;
        let issuer = expect(fields.next(), tag::SEQUENCE)?;
        let _validity = expect(fields.next(), tag::SEQUENCE)?;
        let subject = expect(fields.next(), tag::SEQUENCE)?;
        let public_key = expect(fields.next(), tag::SEQUENCE)?;
        let extensions = fields.find(|field| field.tag == tag::CONTEXT_3);
        Some(Self {
            raw: certificate.raw,
            serial,
            issuer,
            subject,
            public_key,
            subject_key_id: extensions.and_then(subject_key_id),
            digests: Default::default(),
        })
    }

    pub(super) fn digest(&self, hash: Hash) -> &[u8] {
        self.digests[hash as usize].get_or_init(|| hash.digest(self.raw))
    }

    /// Whether this is the certificate meant by a `SignerIdentifier ::= CHOICE
    /// { IssuerAndSerialNumber, subjectKeyIdentifier [0] }`.
    pub(super) fn is_named_by(&self, id: Element) -> bool {
        if id.tag == tag::CONTEXT_0_PRIMITIVE {
            return self.subject_key_id == Some(id.content);
        }
        children_of(id, tag::SEQUENCE).is_some_and(|fields| {
            matches!(fields[..], [issuer, serial]
                if issuer.raw == self.issuer.raw
                    && serial.tag == tag::INTEGER
                    && serial.content == self.serial)
        })
    }
}

/// Looks into `[3] SEQUENCE OF SEQUENCE { extnID, critical, extnValue }`.
fn subject_key_id(extensions: Element<'_>) -> Option<&[u8]> {
    let extensions = children_of(only_child(extensions)?, tag::SEQUENCE)?;
    let value = extensions.into_iter().find_map(|extension| {
        let fields = children_of(extension, tag::SEQUENCE)?;
        (read_oid(fields.first()?)? == oid::SUBJECT_KEY_ID).then(|| fields.last().copied())?
    })?;
    let id = expect(elements(value.content)?.first().copied(), tag::OCTET_STRING)?;
    Some(id.content)
}

/// `CN=…, O=…, C=…` from a `Name ::= SEQUENCE OF SET OF SEQUENCE { type, value }`.
pub(super) fn readable_name(name: Element) -> String {
    let attributes: Vec<(ObjectIdentifier, Element)> = elements(name.content)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|set| elements(set.content))
        .flatten()
        .filter_map(|attribute| {
            let fields = elements(attribute.content)?;
            Some((read_oid(fields.first()?)?, *fields.get(1)?))
        })
        .collect();

    let labels = [
        (oid::COMMON_NAME, "CN"),
        (oid::ORGANIZATION, "O"),
        (oid::COUNTRY, "C"),
    ];
    let parts: Vec<String> = labels
        .iter()
        .flat_map(|(kind, label)| {
            let values = attributes.iter().filter(move |(k, _)| k == kind);
            values.filter_map(move |(_, value)| {
                let text = printable(&read_text(*value));
                (!text.is_empty()).then(|| format!("{label}={text}"))
            })
        })
        .collect();
    if parts.is_empty() {
        return unknown_name();
    }
    parts.join(", ")
}

/// The sender chooses these texts, which may end up on a terminal.
fn printable(text: &str) -> String {
    let text: String = text.chars().filter(|&c| !is_control_or_bidi(c)).collect();
    text.trim().to_owned()
}

/// Text of any of the ASN.1 string types used in certificates.
fn read_text(value: Element) -> String {
    match value.tag {
        tag::BMP_STRING => {
            let units = value.content.chunks(2);
            let units = units.map(|unit| unit.iter().fold(0, |n, &byte| n << 8 | u16::from(byte)));
            char::decode_utf16(units)
                .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                .collect()
        }
        // In practice, Latin-1.
        tag::T61_STRING => value.content.iter().copied().map(char::from).collect(),
        _ => String::from_utf8_lossy(value.content).into_owned(),
    }
}
