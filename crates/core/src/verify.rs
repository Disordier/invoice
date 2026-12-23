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

use std::cell::OnceCell;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chrono::{DateTime, NaiveDateTime, Utc};
use der::Tagged;
use der::asn1::ObjectIdentifier;
use p256::ecdsa::signature::hazmat::PrehashVerifier;
use p256::pkcs8::DecodePublicKey;
use roxmltree::Node;
use rsa::traits::PublicKeyParts;
use sha2::{Digest, Sha256, Sha384, Sha512};

use crate::attachments::is_control;
use crate::ber::{self, Element, elements};
use crate::model::Container;
use crate::parse::{self, child, children, text_of};
use crate::unwrap::{Envelope, UnwrapError, walk};

const XMLDSIG_NS: &str = "http://www.w3.org/2000/09/xmldsig#";

/// Below this size RSA keys are no longer considered secure.
const MIN_RSA_BITS: u32 = 2048;

/// First byte of the tags met in CMS structures and certificates.
mod tag {
    pub const INTEGER: u8 = 0x02;
    pub const OCTET_STRING: u8 = 0x04;
    pub const OID: u8 = 0x06;
    pub const T61_STRING: u8 = 0x14;
    pub const UTC_TIME: u8 = 0x17;
    pub const GENERALIZED_TIME: u8 = 0x18;
    pub const BMP_STRING: u8 = 0x1E;
    pub const SEQUENCE: u8 = 0x30;
    pub const SET: u8 = 0x31;
    /// `[0]`, primitive.
    pub const CONTEXT_0_PRIMITIVE: u8 = 0x80;
    /// `[0]` to `[4]`, constructed.
    pub const CONTEXT_0: u8 = 0xA0;
    pub const CONTEXT_1: u8 = 0xA1;
    pub const CONTEXT_2: u8 = 0xA2;
    pub const CONTEXT_3: u8 = 0xA3;
    pub const CONTEXT_4: u8 = 0xA4;
}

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

const UNKNOWN_NAME: &str = "non disponibile";

const XADES: &str = "verifica XAdES non disponibile in questa versione";
const DETACHED: &str = "il documento firmato non è incluso nel file";
const UNREADABLE: &str = "la struttura della firma non è leggibile";
const NO_CERTIFICATE: &str = "il certificato del firmatario non è incluso o non è leggibile";
const AMBIGUOUS_CERTIFICATE: &str = "più certificati diversi corrispondono al firmatario";
const OTHER_CERTIFICATE: &str = "il certificato incluso non è quello indicato nella firma";
const UNREADABLE_KEY: &str = "la chiave pubblica del certificato non è utilizzabile";
const INCONSISTENT: &str = "gli algoritmi dichiarati nella firma non sono coerenti tra loro";
const PSS_PARAMETERS: &str = "parametri RSASSA-PSS non supportati";
const NO_DIGEST: &str = "la firma non riporta in modo univoco l'impronta del documento";
const WRONG_TYPE: &str = "la firma non riporta correttamente il tipo del contenuto";
const UNSORTED: &str = "gli attributi firmati non sono codificati secondo lo standard";
const UNREADABLE_XML: &str = "Il documento XML non è leggibile: impossibile cercarvi le firme.";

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

fn unknown_name() -> String {
    UNKNOWN_NAME.to_owned()
}

fn not_verified(reason: &str) -> Integrity {
    Integrity::NotVerified(reason.to_owned())
}

fn unsupported(algorithm: impl std::fmt::Display) -> Integrity {
    Integrity::NotVerified(format!("algoritmo non supportato: {algorithm}"))
}

fn insecure(algorithm: impl std::fmt::Display) -> Integrity {
    Integrity::NotVerified(format!("algoritmo non più considerato sicuro: {algorithm}"))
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

// --- Algorithms ------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hash {
    Sha256,
    Sha384,
    Sha512,
}

impl Hash {
    /// Reads the `AlgorithmIdentifier` of a digest.
    fn read(algorithm: Element) -> Result<Self, Integrity> {
        let (algorithm, _) = read_algorithm(algorithm)?;
        match algorithm {
            oid::SHA256 => Ok(Self::Sha256),
            oid::SHA384 => Ok(Self::Sha384),
            oid::SHA512 => Ok(Self::Sha512),
            oid::SHA1 => Err(insecure("SHA-1")),
            oid::MD5 => Err(insecure("MD5")),
            other => Err(unsupported(other)),
        }
    }

    fn digest(self, data: &[u8]) -> Vec<u8> {
        match self {
            Self::Sha256 => Sha256::digest(data).to_vec(),
            Self::Sha384 => Sha384::digest(data).to_vec(),
            Self::Sha512 => Sha512::digest(data).to_vec(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scheme {
    RsaPkcs1,
    RsaPss { salt_length: usize },
    Ecdsa,
}

impl Scheme {
    /// Reads the signature `AlgorithmIdentifier`, which must agree with the
    /// digest algorithm declared by the signer.
    fn read(algorithm: Element, digest: Hash) -> Result<Self, Integrity> {
        let (algorithm, parameters) = read_algorithm(algorithm)?;
        let (scheme, hash) = match algorithm {
            oid::RSA => (Self::RsaPkcs1, digest),
            oid::SHA256_RSA => (Self::RsaPkcs1, Hash::Sha256),
            oid::SHA384_RSA => (Self::RsaPkcs1, Hash::Sha384),
            oid::SHA512_RSA => (Self::RsaPkcs1, Hash::Sha512),
            oid::RSA_PSS => read_pss_parameters(parameters)?,
            oid::SHA256_ECDSA => (Self::Ecdsa, Hash::Sha256),
            oid::SHA384_ECDSA => (Self::Ecdsa, Hash::Sha384),
            oid::SHA512_ECDSA => (Self::Ecdsa, Hash::Sha512),
            oid::SHA1_RSA | oid::SHA1_ECDSA => return Err(insecure("SHA-1")),
            oid::MD5_RSA => return Err(insecure("MD5")),
            other => return Err(unsupported(other)),
        };
        if hash != digest {
            return Err(not_verified(INCONSISTENT));
        }
        Ok(scheme)
    }
}

/// `RSASSA-PSS-params ::= SEQUENCE { hashAlgorithm [0] DEFAULT sha1,
/// maskGenAlgorithm [1] DEFAULT mgf1SHA1, saltLength [2] DEFAULT 20,
/// trailerField [3] DEFAULT 1 }`
fn read_pss_parameters(parameters: Option<Element>) -> Result<(Scheme, Hash), Integrity> {
    let refused = || not_verified(PSS_PARAMETERS);
    let fields = match parameters {
        Some(parameters) => children_of(parameters, tag::SEQUENCE).ok_or_else(refused)?,
        None => Vec::new(),
    };
    let known = [
        tag::CONTEXT_0,
        tag::CONTEXT_1,
        tag::CONTEXT_2,
        tag::CONTEXT_3,
    ];
    if !fields.is_sorted_by(|a, b| a.tag < b.tag) || fields.iter().any(|f| !known.contains(&f.tag))
    {
        return Err(refused());
    }
    let field = |tag| match fields.iter().find(|field| field.tag == tag) {
        Some(field) => only_child(*field).map(Some).ok_or_else(refused),
        None => Ok(None),
    };

    // The defaults rely on SHA-1.
    let hash = Hash::read(field(tag::CONTEXT_0)?.ok_or_else(|| insecure("SHA-1"))?)?;
    let mask = field(tag::CONTEXT_1)?.ok_or_else(|| insecure("SHA-1"))?;
    let (mask, mask_parameters) = read_algorithm(mask)?;
    if mask != oid::MGF1 {
        return Err(unsupported(mask));
    }
    if Hash::read(mask_parameters.ok_or_else(refused)?)? != hash {
        return Err(refused());
    }
    let salt_length = match field(tag::CONTEXT_2)? {
        Some(length) => read_small_integer(length).ok_or_else(refused)?,
        None => 20,
    };
    if let Some(trailer) = field(tag::CONTEXT_3)?
        && read_small_integer(trailer) != Some(1)
    {
        return Err(refused());
    }
    Ok((Scheme::RsaPss { salt_length }, hash))
}

enum PublicKey {
    Rsa(rsa::PublicKey),
    P256(p256::ecdsa::VerifyingKey),
    P384(p384::ecdsa::VerifyingKey),
}

impl PublicKey {
    /// Reads a `SubjectPublicKeyInfo`.
    fn read(info: Element) -> Result<Self, Integrity> {
        let unreadable = || not_verified(UNREADABLE_KEY);
        let fields = children_of(info, tag::SEQUENCE).ok_or_else(unreadable)?;
        let (algorithm, parameters) = read_algorithm(*fields.first().ok_or_else(unreadable)?)?;
        match algorithm {
            oid::RSA => {
                let key = rsa::PublicKey::from_public_key_der(info.raw);
                let key = key.map_err(|_| unreadable())?;
                let bits = key.n().bit_width();
                if bits < MIN_RSA_BITS {
                    return Err(insecure(format_args!("RSA a {bits} bit")));
                }
                Ok(Self::Rsa(key))
            }
            oid::EC_KEY => {
                let curve = parameters.as_ref().and_then(read_oid);
                match curve.ok_or_else(unreadable)? {
                    oid::P256 => p256::ecdsa::VerifyingKey::from_public_key_der(info.raw)
                        .map(Self::P256)
                        .map_err(|_| unreadable()),
                    oid::P384 => p384::ecdsa::VerifyingKey::from_public_key_der(info.raw)
                        .map(Self::P384)
                        .map_err(|_| unreadable()),
                    other => Err(unsupported(other)),
                }
            }
            other => Err(unsupported(other)),
        }
    }

    /// Verifies a signature over data whose digest, computed with `hash`, is
    /// `digest`.
    fn verify(
        &self,
        scheme: Scheme,
        hash: Hash,
        digest: &[u8],
        signature: &[u8],
    ) -> Result<(), Integrity> {
        let intact = match (self, scheme) {
            (Self::Rsa(key), Scheme::RsaPkcs1) => match hash {
                Hash::Sha256 => key.pkcs1v15_verify_prehash::<Sha256>(digest, signature),
                Hash::Sha384 => key.pkcs1v15_verify_prehash::<Sha384>(digest, signature),
                Hash::Sha512 => key.pkcs1v15_verify_prehash::<Sha512>(digest, signature),
            }
            .is_ok(),
            (Self::Rsa(key), Scheme::RsaPss { salt_length }) => match hash {
                Hash::Sha256 => key.verify(pss::<Sha256>(salt_length), digest, signature),
                Hash::Sha384 => key.verify(pss::<Sha384>(salt_length), digest, signature),
                Hash::Sha512 => key.verify(pss::<Sha512>(salt_length), digest, signature),
            }
            .is_ok(),
            (Self::P256(key), Scheme::Ecdsa) => p256::ecdsa::Signature::from_der(signature)
                .is_ok_and(|signature| key.verify_prehash(digest, &signature).is_ok()),
            (Self::P384(key), Scheme::Ecdsa) => p384::ecdsa::Signature::from_der(signature)
                .is_ok_and(|signature| key.verify_prehash(digest, &signature).is_ok()),
            _ => return Err(not_verified(INCONSISTENT)),
        };
        if intact {
            Ok(())
        } else {
            Err(Integrity::Invalid)
        }
    }
}

fn pss<D: Digest>(salt_length: usize) -> rsa::Pss<D> {
    rsa::Pss::new_with_salt(salt_length)
}

// --- Certificates ----------------------------------------------------------

/// The parts of an X.509 certificate needed here. It is read leniently: its own
/// signature is not verified, so its form does not matter.
struct Certificate<'a> {
    raw: &'a [u8],
    serial: &'a [u8],
    issuer: Element<'a>,
    subject: Element<'a>,
    /// The whole `SubjectPublicKeyInfo`.
    public_key: Element<'a>,
    subject_key_id: Option<&'a [u8]>,
    /// One for each [`Hash`], computed when first needed: a hostile file may
    /// have many signers, each asking for the digest of many certificates.
    digests: [OnceCell<Vec<u8>>; 3],
}

impl<'a> Certificate<'a> {
    /// `TBSCertificate ::= SEQUENCE { version [0] DEFAULT v1, serialNumber,
    /// signature, issuer, validity, subject, subjectPublicKeyInfo, …,
    /// extensions [3] OPTIONAL }`
    fn parse(certificate: Element<'a>) -> Option<Self> {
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

    fn digest(&self, hash: Hash) -> &[u8] {
        self.digests[hash as usize].get_or_init(|| hash.digest(self.raw))
    }

    /// Whether this is the certificate meant by a `SignerIdentifier ::= CHOICE
    /// { IssuerAndSerialNumber, subjectKeyIdentifier [0] }`.
    fn is_named_by(&self, id: Element) -> bool {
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
fn readable_name(name: Element) -> String {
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
    let text: String = text.chars().filter(|&c| !is_control(c)).collect();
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

// --- Timestamps ------------------------------------------------------------

/// Timestamps in the `temporalEvidence` of a `TimeStampedData`: `[0] SEQUENCE
/// OF SEQUENCE { timeStamp, crl OPTIONAL }` (RFC 5544).
fn read_evidence(envelope: &Envelope, report: &mut SignatureReport) {
    let evidence = envelope.fields.last();
    let evidence = evidence.filter(|field| field.tag().octet() == tag::CONTEXT_0);
    let evidence = evidence.and_then(|field| elements(field.value()));
    let tokens = evidence
        .unwrap_or_default()
        .into_iter()
        .filter_map(|item| children_of(item, tag::SEQUENCE)?.first().copied());
    report.timestamps.extend(tokens.filter_map(read_token));
}

/// Reads an RFC 3161 `TimeStampToken`: a `ContentInfo` with a `SignedData`
/// whose content is a `TSTInfo`.
fn read_token(token: Element) -> Option<TimestampInfo> {
    let info = children_of(token, tag::SEQUENCE)?;
    let signed_data = only_child(expect(info.get(1).copied(), tag::CONTEXT_0)?)?;
    let encapsulated = *children_of(signed_data, tag::SEQUENCE)?.get(2)?;
    let encapsulated = children_of(encapsulated, tag::SEQUENCE)?;
    if read_oid(encapsulated.first()?)? != oid::TST_INFO {
        return None;
    }
    let content = only_child(expect(encapsulated.get(1).copied(), tag::CONTEXT_0)?)?;
    let content = ber::to_der(expect(Some(content), tag::OCTET_STRING)?.content)?;
    read_tst_info(*elements(&content)?.first()?)
}

/// `TSTInfo ::= SEQUENCE { version, policy, messageImprint, serialNumber,
/// genTime, accuracy OPTIONAL, ordering DEFAULT FALSE, nonce OPTIONAL,
/// tsa [0] OPTIONAL, extensions [1] OPTIONAL }`
fn read_tst_info(info: Element) -> Option<TimestampInfo> {
    let fields = children_of(info, tag::SEQUENCE)?;
    let tsa = fields.iter().skip(5).find(|f| f.tag == tag::CONTEXT_0);
    Some(TimestampInfo {
        time: read_time(*fields.get(4)?)?,
        policy_oid: read_oid(fields.get(1)?)?.to_string(),
        tsa: tsa.and_then(|tsa| read_directory_name(*tsa)),
    })
}

/// A `GeneralName`, when it is a `directoryName [4]` as authorities use.
fn read_directory_name(general_name: Element) -> Option<String> {
    let name = expect(only_child(general_name), tag::CONTEXT_4)?;
    let name = readable_name(only_child(name)?);
    (name != UNKNOWN_NAME).then_some(name)
}

// --- XAdES -----------------------------------------------------------------

/// The signatures embedded in the XML; `None` if it cannot be parsed.
fn xades_signatures(xml: &[u8]) -> Option<Vec<SignatureInfo>> {
    let text = parse::decode(xml).ok()?;
    let document = parse::parse_document(&text).ok()?;
    let signatures = document
        .descendants()
        .filter(|node| node.has_tag_name((XMLDSIG_NS, "Signature")))
        .map(xades_signature)
        .collect();
    Some(signatures)
}

fn xades_signature(signature: Node) -> SignatureInfo {
    let names = descend(signature, &["KeyInfo", "X509Data", "X509Certificate"])
        .and_then(|node| certificate_names(&text_of(Some(node))?));
    let (subject, issuer) = names.unwrap_or_else(|| (unknown_name(), unknown_name()));

    let signing_time = children(signature, "Object").find_map(|object| {
        let path = [
            "QualifyingProperties",
            "SignedProperties",
            "SignedSignatureProperties",
            "SigningTime",
        ];
        let time = text_of(descend(object, &path))?;
        Some(DateTime::parse_from_rfc3339(&time).ok()?.to_utc())
    });
    SignatureInfo {
        kind: SignatureKind::Xades,
        subject,
        issuer,
        signing_time,
        integrity: not_verified(XADES),
    }
}

/// Follows the first child with each name.
fn descend<'a, 'input: 'a>(
    node: Node<'a, 'input>,
    path: &[&'static str],
) -> Option<Node<'a, 'input>> {
    path.iter().try_fold(node, |node, name| child(node, name))
}

/// Subject and issuer of a certificate in base64.
fn certificate_names(base64: &str) -> Option<(String, String)> {
    let base64: String = base64.split_ascii_whitespace().collect();
    let der = ber::to_der(&STANDARD.decode(base64).ok()?)?;
    let certificate = Certificate::parse(*elements(&der)?.first()?)?;
    Some((
        readable_name(certificate.subject),
        readable_name(certificate.issuer),
    ))
}

// --- ASN.1 -----------------------------------------------------------------

fn expect(element: Option<Element>, tag: u8) -> Option<Element> {
    element.filter(|element| element.tag == tag)
}

fn children_of(element: Element<'_>, tag: u8) -> Option<Vec<Element<'_>>> {
    elements(expect(Some(element), tag)?.content)
}

fn only_child(element: Element<'_>) -> Option<Element<'_>> {
    single(&elements(element.content)?)
}

fn single<'a>(elements: &[Element<'a>]) -> Option<Element<'a>> {
    match elements {
        [element] => Some(*element),
        _ => None,
    }
}

fn read_oid(element: &Element) -> Option<ObjectIdentifier> {
    let element = expect(Some(*element), tag::OID)?;
    ObjectIdentifier::from_bytes(element.content).ok()
}

/// `AlgorithmIdentifier ::= SEQUENCE { algorithm, parameters OPTIONAL }`
fn read_algorithm(
    element: Element<'_>,
) -> Result<(ObjectIdentifier, Option<Element<'_>>), Integrity> {
    let read = || {
        let fields = children_of(element, tag::SEQUENCE)?;
        Some((read_oid(fields.first()?)?, fields.get(1).copied()))
    };
    read().ok_or_else(|| not_verified(UNREADABLE))
}

/// An `INTEGER` between 0 and 32767, enough for lengths and versions.
fn read_small_integer(element: Element) -> Option<usize> {
    match *expect(Some(element), tag::INTEGER)?.content {
        [low @ 0..0x80] => Some(usize::from(low)),
        [high @ 0..0x80, low] => Some(usize::from(high) << 8 | usize::from(low)),
        _ => None,
    }
}

/// `UTCTime` or `GeneralizedTime`, in UTC and with the seconds as the standards
/// for CMS and timestamps require; the latter may carry a fraction.
fn read_time(element: Element) -> Option<DateTime<Utc>> {
    let text = std::str::from_utf8(element.content).ok()?;
    let text = text.strip_suffix('Z')?;
    let text = match element.tag {
        tag::GENERALIZED_TIME => text.to_owned(),
        // RFC 5652 §11.3: two-digit years from 50 on belong to the 1900s.
        tag::UTC_TIME if text >= "50" => format!("19{text}"),
        tag::UTC_TIME => format!("20{text}"),
        _ => return None,
    };
    let seconds = text.split('.').next()?;
    if seconds.len() != 14 || !seconds.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let time = NaiveDateTime::parse_from_str(&text, "%Y%m%d%H%M%S%.f").ok()?;
    Some(time.and_utc())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn time(tag: u8, text: &str) -> Option<String> {
        let content = text.as_bytes();
        let time = read_time(Element {
            tag,
            content,
            raw: content,
        })?;
        Some(time.to_rfc3339())
    }

    #[test]
    fn times() {
        let cases = [
            (tag::UTC_TIME, "260316100000Z", "2026-03-16T10:00:00+00:00"),
            (tag::UTC_TIME, "491231235959Z", "2049-12-31T23:59:59+00:00"),
            (tag::UTC_TIME, "500101000000Z", "1950-01-01T00:00:00+00:00"),
            (
                tag::GENERALIZED_TIME,
                "20260316100000Z",
                "2026-03-16T10:00:00+00:00",
            ),
            (
                tag::GENERALIZED_TIME,
                "20260316100000.25Z",
                "2026-03-16T10:00:00.250+00:00",
            ),
        ];
        for (tag, text, expected) in cases {
            assert_eq!(time(tag, text).as_deref(), Some(expected), "{text}");
        }
    }

    #[test]
    fn unreadable_times() {
        let cases = [
            (tag::UTC_TIME, ""),
            (tag::UTC_TIME, "Z"),
            // No seconds, no time zone, a month that does not exist.
            (tag::UTC_TIME, "2603161000Z"),
            (tag::UTC_TIME, "260316100000"),
            (tag::UTC_TIME, "261316100000Z"),
            (tag::UTC_TIME, "26031610000\u{e0}Z"),
            (tag::GENERALIZED_TIME, "+0260316100000Z"),
            (tag::GENERALIZED_TIME, "20260316100000.Z"),
            (tag::OCTET_STRING, "260316100000Z"),
        ];
        for (tag, text) in cases {
            assert_eq!(time(tag, text), None, "{text}");
        }
    }
}
