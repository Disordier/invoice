mod common;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chrono::{DateTime, Utc};
use common::tsd::{signed, timestamped};
use invoice_core::{
    Integrity, SignatureInfo, SignatureKind, SignatureReport, TimestampInfo, UnwrapError,
    unwrap_file, verify,
};
use rsa::pkcs8::DecodePrivateKey;
use sha2::{Digest, Sha256, Sha512};

fn fx(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(path).unwrap()
}

fn report(bytes: &[u8]) -> SignatureReport {
    verify("a.xml.p7m", bytes).unwrap()
}

/// The only signature of a file.
fn only(bytes: &[u8]) -> SignatureInfo {
    let mut signatures = report(bytes).signatures;
    assert_eq!(signatures.len(), 1);
    signatures.remove(0)
}

fn reason(bytes: &[u8]) -> String {
    match only(bytes).integrity {
        Integrity::NotVerified(reason) => reason,
        other => panic!("expected NotVerified, got {other:?}"),
    }
}

// --- Editing of DER structures ---------------------------------------------

/// An element of a definite-length encoding, with single-byte tags only.
#[derive(Debug, Clone, PartialEq)]
struct Node {
    tag: u8,
    /// Content of a primitive element.
    value: Vec<u8>,
    /// Content of a constructed one.
    children: Vec<Node>,
}

impl Node {
    fn primitive(tag: u8, value: &[u8]) -> Self {
        Self {
            tag,
            value: value.to_vec(),
            children: Vec::new(),
        }
    }

    fn constructed(tag: u8, children: Vec<Node>) -> Self {
        Self {
            tag,
            value: Vec::new(),
            children,
        }
    }

    fn oid(oid: &str) -> Self {
        let oid = der::asn1::ObjectIdentifier::new_unwrap(oid);
        Self::primitive(0x06, oid.as_bytes())
    }

    fn algorithm(oid: &str) -> Self {
        Self::constructed(0x30, vec![Self::oid(oid)])
    }

    fn read(der: &[u8]) -> Self {
        let mut nodes = Self::read_all(der);
        assert_eq!(nodes.len(), 1);
        nodes.remove(0)
    }

    /// Reads `der` up to where it was cut: the lengths of the elements left
    /// open are repaired, an element cut in its header is dropped.
    fn read_all(mut der: &[u8]) -> Vec<Self> {
        let mut nodes = Vec::new();
        while let &[tag, length, ref rest @ ..] = der {
            let (mut length, mut rest) = (usize::from(length), rest);
            if length > 0x80 {
                let Some((bytes, after)) = rest.split_at_checked(length - 0x80) else {
                    break;
                };
                length = bytes.iter().fold(0, |n, &b| n << 8 | usize::from(b));
                rest = after;
            }
            let (content, rest) = rest.split_at(length.min(rest.len()));
            nodes.push(if tag & 0x20 == 0 {
                Self::primitive(tag, content)
            } else {
                Self::constructed(tag, Self::read_all(content))
            });
            der = rest;
        }
        nodes
    }

    fn write(&self) -> Vec<u8> {
        let content = if self.tag & 0x20 == 0 {
            self.value.clone()
        } else {
            self.children.iter().flat_map(Node::write).collect()
        };
        let mut der = vec![self.tag];
        match content.len() {
            length @ 0..0x80 => der.push(length as u8),
            length => {
                der.push(0x83);
                der.extend(&length.to_be_bytes()[5..]);
            }
        }
        der.extend(content);
        der
    }

    fn at(&mut self, path: &[usize]) -> &mut Node {
        path.iter().fold(self, |node, &i| &mut node.children[i])
    }
}

const CONTENT_TYPE: &str = "1.2.840.113549.1.9.3";
const MESSAGE_DIGEST: &str = "1.2.840.113549.1.9.4";
const SIGNING_TIME: &str = "1.2.840.113549.1.9.5";
const TIMESTAMP_TOKEN: &str = "1.2.840.113549.1.9.16.2.14";
const SHA1: &str = "1.3.14.3.2.26";
const SHA512: &str = "2.16.840.1.101.3.4.2.3";
const RSA_SHA512: &str = "1.2.840.113549.1.1.13";

/// Position of the fields of a `SignerInfo` with signed attributes.
const ID: usize = 1;
const DIGEST_ALGORITHM: usize = 2;
const SIGNED_ATTRIBUTES: usize = 3;
const SIGNATURE_ALGORITHM: usize = 4;
const SIGNATURE: usize = 5;

/// A signed fixture taken apart, to change it one piece at a time.
struct Envelope(Node);

impl Envelope {
    fn open(name: &str) -> Self {
        let bytes = fx(name);
        let envelope = Self(Node::read(&bytes));
        // The editing itself must not break anything.
        assert_eq!(only(&envelope.write()).integrity, Integrity::Valid);
        envelope
    }

    fn write(&self) -> Vec<u8> {
        self.0.write()
    }

    fn content(&mut self) -> &mut Vec<u8> {
        &mut self.0.at(&[1, 0, 2, 1, 0]).value
    }

    fn certificates(&mut self) -> &mut Vec<Node> {
        &mut self.0.at(&[1, 0, 3]).children
    }

    /// Fields of the signer's `TBSCertificate`: 1 is the serial number, 3 the
    /// issuer, 5 the subject, 6 the public key, 7 the extensions.
    fn certificate(&mut self) -> &mut Node {
        self.0.at(&[1, 0, 3, 0, 0])
    }

    fn signer(&mut self) -> &mut Node {
        self.0.at(&[1, 0, 4, 0])
    }

    /// The first value of a signed attribute.
    fn attribute(&mut self, oid: &str) -> &mut Node {
        let oid = Node::oid(oid);
        let attributes = &mut self.signer().at(&[SIGNED_ATTRIBUTES]).children;
        let attribute = attributes.iter_mut().find(|a| a.children[0] == oid);
        attribute.unwrap().at(&[1, 0])
    }

    /// Replaces the signature with one over the present signed attributes, or
    /// over the content when there are none.
    fn sign<D: Digest + rsa::pkcs8::AssociatedOid>(&mut self) {
        let content = self.content().clone();
        let signer = self.signer();
        let signed = if signer.children[SIGNED_ATTRIBUTES].tag == 0xA0 {
            let attributes = &signer.children[SIGNED_ATTRIBUTES].children;
            let mut attributes: Vec<_> = attributes.iter().map(Node::write).collect();
            attributes.sort();
            let nodes = Node::read_all(&attributes.concat());
            canonical(Node::constructed(0x31, nodes).write())
        } else {
            content
        };
        self.set_signature(sign::<D>(&signed));
    }

    fn set_signature(&mut self, signature: Vec<u8>) {
        self.signer().children.last_mut().unwrap().value = signature;
    }
}

/// `Node::write` always uses three bytes for long lengths: the signed attributes
/// need the shortest form.
fn canonical(set: Vec<u8>) -> Vec<u8> {
    let mut der = Vec::new();
    write_canonical(&Node::read(&set), &mut der);
    der
}

fn write_canonical(node: &Node, der: &mut Vec<u8>) {
    let mut content = node.value.clone();
    for child in &node.children {
        write_canonical(child, &mut content);
    }
    der.push(node.tag);
    match content.len() {
        length @ 0..0x80 => der.push(length as u8),
        length @ 0x80..0x100 => der.extend([0x81, length as u8]),
        length => der.extend([0x82, (length >> 8) as u8, length as u8]),
    }
    der.extend(content);
}

fn sign<D: Digest + rsa::pkcs8::AssociatedOid>(data: &[u8]) -> Vec<u8> {
    let pem = String::from_utf8(fx("test_signer.key")).unwrap();
    let base64: String = pem.lines().filter(|l| !l.starts_with('-')).collect();
    let key = rsa::PrivateKey::from_pkcs8_der(&STANDARD.decode(base64).unwrap()).unwrap();
    key.sign(rsa::Pkcs1v15Sign::new::<D>(), &D::digest(data))
        .unwrap()
}

// --- Intact signatures -----------------------------------------------------

fn assert_valid(signature: &SignatureInfo, signer: &str) {
    assert_eq!(signature.kind, SignatureKind::Cades);
    let name = format!("CN={signer}, O=Test, C=IT");
    assert_eq!(signature.subject, name);
    assert_eq!(signature.issuer, name);
    assert_eq!(signature.integrity, Integrity::Valid);
    // The fixtures are signed when tools/gen-fixtures.sh runs.
    let since: DateTime<Utc> = "2026-01-01T00:00:00Z".parse().unwrap();
    assert!(signature.signing_time.unwrap() > since);
}

#[test]
fn cades_valida() {
    let r = verify("a.xml.p7m", &fx("ordinaria.xml.p7m")).unwrap();
    assert_eq!(r.signatures.len(), 1);
    assert_valid(&r.signatures[0], "Test Firmatario");
    assert!(r.timestamps.is_empty());
}

#[test]
fn cades_base64() {
    assert_valid(&only(&fx("ordinaria_b64.xml.p7m")), "Test Firmatario");
}

#[test]
fn cades_ber() {
    assert_valid(&only(&fx("ordinaria_ber.xml.p7m")), "Test Firmatario");
}

#[test]
fn cades_seguita_da_spazi_o_nul() {
    let tails: [&[u8]; 3] = [b"\r\n", &[0; 16], b" \t\r\n\n\0\r\n "];
    for name in [
        "ordinaria.xml.p7m",
        "ordinaria_ber.xml.p7m",
        "ordinaria_b64.xml.p7m",
        "ordinaria_doppia.xml.p7m.p7m",
    ] {
        let expected = report(&fx(name));
        for tail in tails {
            let found = report(&[&fx(name), tail].concat());
            assert_eq!(found, expected, "{name} {tail:?}");
            for signature in &found.signatures {
                assert_valid(signature, "Test Firmatario");
            }
        }
    }
    let other = [&fx("ordinaria.xml.p7m")[..], b"\r\nX"].concat();
    assert!(verify("a.xml.p7m", &other).is_err());
}

/// The digest algorithm inside the RSA signature has no NULL parameters, as
/// some signing services write it: RFC 4055 asks to accept both forms.
#[test]
fn cades_senza_parametri_null() {
    let p7m = fx("ordinaria_senza_null.xml.p7m");
    assert_valid(&only(&p7m), "Test Firmatario");

    // Still a signature: one bit of it changed is enough to refuse it.
    let mut changed = p7m.clone();
    let last = changed.len() - 1;
    changed[last] ^= 1;
    assert_eq!(only(&changed).integrity, Integrity::Invalid);
}

#[test]
fn cades_pss() {
    assert_valid(&only(&fx("ordinaria_pss.xml.p7m")), "Test Firmatario");
}

#[test]
fn cades_ecdsa_p256() {
    assert_valid(&only(&fx("ordinaria_ec.xml.p7m")), "Test Firmatario EC");
}

#[test]
fn cades_ecdsa_p384() {
    let signatures = report(&fx("ordinaria_ec384.xml.p7m.p7m")).signatures;
    assert_eq!(signatures.len(), 2);
    for signature in &signatures {
        assert_valid(signature, "Test Firmatario EC384");
    }
}

#[test]
fn cades_sha512() {
    let mut p7m = Envelope::open("ordinaria.xml.p7m");
    let digest = Sha512::digest(p7m.content()).to_vec();
    p7m.attribute(MESSAGE_DIGEST).value = digest;
    p7m.signer().children[DIGEST_ALGORITHM] = Node::algorithm(SHA512);
    p7m.signer().children[SIGNATURE_ALGORITHM] = Node::algorithm(RSA_SHA512);
    p7m.sign::<Sha512>();
    assert_eq!(only(&p7m.write()).integrity, Integrity::Valid);
}

#[test]
fn doppia() {
    let signatures = report(&fx("ordinaria_doppia.xml.p7m.p7m")).signatures;
    assert_eq!(signatures.len(), 2);
    for signature in &signatures {
        assert_valid(signature, "Test Firmatario");
    }
}

#[test]
fn la_piu_esterna_per_prima() {
    // The RSA envelope of a file whose content is signed with ECDSA.
    let mut p7m = Envelope::open("ordinaria.xml.p7m");
    *p7m.content() = fx("ordinaria_ec.xml.p7m");
    let signatures = report(&p7m.write()).signatures;
    assert_eq!(signatures.len(), 2);
    assert_eq!(signatures[0].integrity, Integrity::Invalid);
    assert_valid(&signatures[1], "Test Firmatario EC");
}

#[test]
fn piu_firmatari_allo_stesso_livello() {
    let mut other = Envelope::open("ordinaria_ec.xml.p7m");
    let mut p7m = Envelope::open("ordinaria.xml.p7m");
    // The certificate of the first signer comes second.
    p7m.certificates()
        .insert(0, other.certificates()[0].clone());
    let signers = p7m.0.at(&[1, 0, 4]);
    signers.children.push(other.signer().clone());
    let signatures = report(&p7m.write()).signatures;
    assert_eq!(signatures.len(), 2);
    assert_valid(&signatures[0], "Test Firmatario");
    assert_valid(&signatures[1], "Test Firmatario EC");
}

#[test]
fn senza_attributi_firmati() {
    let mut p7m = Envelope::open("ordinaria.xml.p7m");
    p7m.signer().children.remove(SIGNED_ATTRIBUTES);
    p7m.sign::<Sha256>();
    let signature = only(&p7m.write());
    assert_eq!(signature.integrity, Integrity::Valid);
    assert_eq!(signature.signing_time, None);

    p7m.content()[2000] ^= 1;
    assert_eq!(only(&p7m.write()).integrity, Integrity::Invalid);
}

#[test]
fn senza_attributi_firmati_su_contenuto_non_generico() {
    let mut p7m = Envelope::open("ordinaria.xml.p7m");
    p7m.signer().children.remove(SIGNED_ATTRIBUTES);
    p7m.sign::<Sha256>();
    *p7m.0.at(&[1, 0, 2, 0]) = Node::oid(TIMESTAMP_TOKEN);
    let expected = "la firma non riporta correttamente il tipo del contenuto";
    assert_eq!(reason(&p7m.write()), expected);
}

#[test]
fn certificato_indicato_dalla_chiave() {
    let mut p7m = Envelope::open("ordinaria.xml.p7m");
    let key_id_extension = Node::oid("2.5.29.14");
    let extensions = &p7m.certificate().at(&[7, 0]).children;
    let extension = extensions
        .iter()
        .find(|e| e.children[0] == key_id_extension)
        .unwrap();
    let id = Node::read(&extension.children[1].value).value;
    p7m.signer().children[ID] = Node::primitive(0x80, &id);
    assert_valid(&only(&p7m.write()), "Test Firmatario");

    p7m.signer().children[ID].value[0] ^= 1;
    assert_eq!(reason(&p7m.write()), NO_CERTIFICATE);
}

// --- Tampering -------------------------------------------------------------

#[test]
fn cades_manomessa() {
    let bytes = fx("ordinaria_manomessa.xml.p7m");
    let differences = bytes.iter().zip(fx("ordinaria.xml.p7m"));
    assert_eq!(differences.filter(|(a, b)| **a != *b).count(), 1);
    let signature = only(&bytes);
    assert_eq!(signature.integrity, Integrity::Invalid);
    assert_eq!(signature.subject, "CN=Test Firmatario, O=Test, C=IT");
}

const SIGNED: [&str; 3] = [
    "ordinaria.xml.p7m",
    "ordinaria_pss.xml.p7m",
    "ordinaria_ec.xml.p7m",
];

#[test]
fn contenuto_alterato() {
    for name in SIGNED {
        let last = Envelope::open(name).content().len() - 1;
        // The first change leaves something that is not XML any more.
        for position in [0, 1, last / 2, last] {
            let mut p7m = Envelope::open(name);
            p7m.content()[position] ^= 1;
            let signature = only(&p7m.write());
            assert_eq!(signature.integrity, Integrity::Invalid, "{name} {position}");
        }
    }
}

#[test]
fn valore_della_firma_alterato() {
    for name in SIGNED {
        let length = Envelope::open(name).signer().children[SIGNATURE]
            .value
            .len();
        for position in 0..length {
            let mut p7m = Envelope::open(name);
            p7m.signer().children[SIGNATURE].value[position] ^= 1;
            let signature = only(&p7m.write());
            assert_eq!(signature.integrity, Integrity::Invalid, "{name} {position}");
        }
    }
}

#[test]
fn attributi_firmati_alterati() {
    for name in SIGNED {
        for oid in [CONTENT_TYPE, MESSAGE_DIGEST, SIGNING_TIME] {
            let mut p7m = Envelope::open(name);
            *p7m.attribute(oid).value.last_mut().unwrap() ^= 1;
            let signature = only(&p7m.write());
            assert_eq!(signature.integrity, Integrity::Invalid, "{name} {oid}");
        }
        // The name of an attribute, instead of its value.
        let mut p7m = Envelope::open(name);
        p7m.signer().at(&[SIGNED_ATTRIBUTES, 0, 0]).value[8] ^= 0x40;
        assert_eq!(only(&p7m.write()).integrity, Integrity::Invalid, "{name}");
    }
}

#[test]
fn impronta_di_un_altro_documento() {
    for name in SIGNED {
        // Content and digest agree, but the digest is not the signed one.
        let mut p7m = Envelope::open(name);
        *p7m.content() = b"<a/>".to_vec();
        p7m.attribute(MESSAGE_DIGEST).value = Sha256::digest(b"<a/>").to_vec();
        assert_eq!(only(&p7m.write()).integrity, Integrity::Invalid, "{name}");

        // The digest is not that of the content.
        let mut p7m = Envelope::open(name);
        p7m.attribute(MESSAGE_DIGEST).value = Sha256::digest(b"<a/>").to_vec();
        assert_eq!(only(&p7m.write()).integrity, Integrity::Invalid, "{name}");
    }
}

#[test]
fn impronta_autentica_ma_di_un_altro_documento() {
    // Properly signed attributes, stating the digest of something else.
    let mut p7m = Envelope::open("ordinaria.xml.p7m");
    p7m.attribute(MESSAGE_DIGEST).value = Sha256::digest(b"<a/>").to_vec();
    p7m.sign::<Sha256>();
    assert_eq!(only(&p7m.write()).integrity, Integrity::Invalid);
}

#[test]
fn attributi_firmati_rimossi() {
    let mut p7m = Envelope::open("ordinaria.xml.p7m");
    p7m.signer().children.remove(SIGNED_ATTRIBUTES);
    assert_eq!(only(&p7m.write()).integrity, Integrity::Invalid);
}

// --- Signatures that cannot be verified ------------------------------------

const NO_CERTIFICATE: &str = "il certificato del firmatario non è incluso o non è leggibile";
const INCONSISTENT: &str = "gli algoritmi dichiarati nella firma non sono coerenti tra loro";

#[test]
fn certificato_mancante() {
    let mut p7m = Envelope::open("ordinaria.xml.p7m");
    p7m.certificates().clear();
    assert_eq!(reason(&p7m.write()), NO_CERTIFICATE);
    let signature = only(&p7m.write());
    assert_eq!(signature.subject, "non disponibile");
    assert_eq!(signature.issuer, "non disponibile");
    assert!(signature.signing_time.is_some());

    // Another certificate must not be taken for the signer's.
    let other = Envelope::open("ordinaria_ec.xml.p7m").certificates()[0].clone();
    p7m.certificates().push(other);
    assert_eq!(reason(&p7m.write()), NO_CERTIFICATE);
}

#[test]
fn certificato_con_altro_numero_di_serie() {
    let mut p7m = Envelope::open("ordinaria.xml.p7m");
    p7m.certificate().children[1].value[5] ^= 1;
    assert_eq!(reason(&p7m.write()), NO_CERTIFICATE);
}

#[test]
fn certificato_diverso_da_quello_firmato() {
    // Same serial number, issuer and key, but another name: the signature holds,
    // its signingCertificateV2 attribute does not.
    let mut p7m = Envelope::open("ordinaria_pss.xml.p7m");
    p7m.certificate().at(&[5, 0, 0, 1]).value[0] = b'P';
    let signature = only(&p7m.write());
    let expected = "il certificato incluso non è quello indicato nella firma";
    assert_eq!(
        signature.integrity,
        Integrity::NotVerified(expected.to_owned())
    );
}

/// The signer's certificate under another name: same issuer, serial number and
/// key.
fn mario_rossi(p7m: &mut Envelope) -> Node {
    let mut certificate = p7m.certificates()[0].clone();
    certificate.at(&[0, 5, 0, 0, 1]).value = b"Mario Rossi".to_vec();
    certificate
}

#[test]
fn certificato_ambiguo() {
    // The impostor before and after the genuine certificate.
    for position in [0, 1] {
        let mut p7m = Envelope::open("ordinaria.xml.p7m");
        let impostor = mario_rossi(&mut p7m);
        p7m.certificates().insert(position, impostor);
        let r = report(&p7m.write());
        assert_eq!(r.signatures.len(), 1);
        let signature = &r.signatures[0];
        let expected = "più certificati diversi corrispondono al firmatario";
        assert_eq!(
            signature.integrity,
            Integrity::NotVerified(expected.to_owned())
        );
        assert_eq!(signature.subject, "non disponibile");
        assert_eq!(signature.issuer, "non disponibile");
        assert!(!format!("{r:?}").contains("Mario Rossi"));
    }
}

#[test]
fn certificato_ripetuto() {
    let mut p7m = Envelope::open("ordinaria.xml.p7m");
    let copy = p7m.certificates()[0].clone();
    p7m.certificates().push(copy);
    assert_valid(&only(&p7m.write()), "Test Firmatario");
}

#[test]
fn certificato_ambiguo_risolto_dalla_firma() {
    // This fixture has the signingCertificateV2 attribute.
    for position in [0, 1] {
        let mut p7m = Envelope::open("ordinaria_pss.xml.p7m");
        let impostor = mario_rossi(&mut p7m);
        p7m.certificates().insert(position, impostor);
        let r = report(&p7m.write());
        assert_eq!(r.signatures.len(), 1);
        assert_valid(&r.signatures[0], "Test Firmatario");
        assert!(!format!("{r:?}").contains("Mario Rossi"));
    }

    // It is of no help when it names neither.
    let mut p7m = Envelope::open("ordinaria_pss.xml.p7m");
    let impostor = mario_rossi(&mut p7m);
    let mut other = impostor.clone();
    other.at(&[0, 5, 0, 0, 1]).value = b"Luigi Verdi".to_vec();
    *p7m.certificates() = vec![impostor, other];
    let expected = "più certificati diversi corrispondono al firmatario";
    assert_eq!(reason(&p7m.write()), expected);
    assert_eq!(only(&p7m.write()).subject, "non disponibile");
}

#[test]
fn firma_separata() {
    let mut p7m = Envelope::open("ordinaria.xml.p7m");
    p7m.0.at(&[1, 0, 2]).children.truncate(1);
    let expected = "il documento firmato non è incluso nel file";
    assert_eq!(reason(&p7m.write()), expected);
    assert_eq!(
        only(&p7m.write()).subject,
        "CN=Test Firmatario, O=Test, C=IT"
    );
}

#[test]
fn algoritmi_insicuri() {
    let cases = [
        (DIGEST_ALGORITHM, SHA1, "SHA-1"),
        (DIGEST_ALGORITHM, "1.2.840.113549.2.5", "MD5"),
        (SIGNATURE_ALGORITHM, "1.2.840.113549.1.1.5", "SHA-1"),
        (SIGNATURE_ALGORITHM, "1.2.840.113549.1.1.4", "MD5"),
        (SIGNATURE_ALGORITHM, "1.2.840.10045.4.1", "SHA-1"),
        // The default parameters of RSASSA-PSS.
        (SIGNATURE_ALGORITHM, "1.2.840.113549.1.1.10", "SHA-1"),
    ];
    for (field, oid, name) in cases {
        let mut p7m = Envelope::open("ordinaria.xml.p7m");
        p7m.signer().children[field] = Node::algorithm(oid);
        let expected = format!("algoritmo non più considerato sicuro: {name}");
        assert_eq!(reason(&p7m.write()), expected, "{oid}");
    }
}

#[test]
fn chiave_rsa_troppo_corta() {
    let mut p7m = Envelope::open("ordinaria.xml.p7m");
    let bits = &mut p7m.certificate().at(&[6, 1]).value;
    // The BIT STRING starts with the number of unused bits.
    let mut key = Node::read(&bits[1..]);
    // A leading zero, then 1024 bits.
    key.children[0].value.drain(1..129);
    key.children[0].value[1] |= 0x80;
    *bits = [vec![0], canonical(key.write())].concat();
    let expected = "algoritmo non più considerato sicuro: RSA a 1024 bit";
    assert_eq!(reason(&p7m.write()), expected);
}

#[test]
fn algoritmi_non_supportati() {
    let cases = [
        // SHA-224, DSA with SHA-256.
        (DIGEST_ALGORITHM, "2.16.840.1.101.3.4.2.4"),
        (SIGNATURE_ALGORITHM, "2.16.840.1.101.3.4.3.2"),
    ];
    for (field, oid) in cases {
        let mut p7m = Envelope::open("ordinaria.xml.p7m");
        p7m.signer().children[field] = Node::algorithm(oid);
        let expected = format!("algoritmo non supportato: {oid}");
        assert_eq!(reason(&p7m.write()), expected);
    }

    // The curve of the key: secp256k1.
    let mut p7m = Envelope::open("ordinaria_ec.xml.p7m");
    *p7m.certificate().at(&[6, 0, 1]) = Node::oid("1.3.132.0.10");
    let expected = "algoritmo non supportato: 1.3.132.0.10";
    assert_eq!(reason(&p7m.write()), expected);
}

#[test]
fn algoritmi_incoerenti() {
    // Digest and signature with different hashes; then an RSA signature with an
    // ECDSA algorithm.
    for oid in [RSA_SHA512, "1.2.840.10045.4.3.2"] {
        let mut p7m = Envelope::open("ordinaria.xml.p7m");
        p7m.signer().children[SIGNATURE_ALGORITHM] = Node::algorithm(oid);
        assert_eq!(reason(&p7m.write()), INCONSISTENT, "{oid}");
    }
}

#[test]
fn parametri_pss() {
    // [0] hash, [1] mask generation and its hash, [2] salt length.
    let expected = "parametri RSASSA-PSS non supportati";
    let parameters = [SIGNATURE_ALGORITHM, 1];

    let mut p7m = Envelope::open("ordinaria_pss.xml.p7m");
    let hash = [&parameters[..], &[1, 0, 1]].concat();
    *p7m.signer().at(&hash) = Node::algorithm(SHA512);
    assert_eq!(reason(&p7m.write()), expected);

    let mut p7m = Envelope::open("ordinaria_pss.xml.p7m");
    let trailer = Node::constructed(0xA3, vec![Node::primitive(0x02, &[2])]);
    p7m.signer().at(&parameters).children.push(trailer);
    assert_eq!(reason(&p7m.write()), expected);

    // The salt length is part of what is verified, however large.
    for length in [&[19][..], &[0x7F, 0xFF]] {
        let mut p7m = Envelope::open("ordinaria_pss.xml.p7m");
        let salt = Node::constructed(0xA2, vec![Node::primitive(0x02, length)]);
        p7m.signer().at(&parameters).children[2] = salt;
        assert_eq!(only(&p7m.write()).integrity, Integrity::Invalid);
    }
}

#[test]
fn impronta_mancante_o_ripetuta() {
    let expected = "la firma non riporta in modo univoco l'impronta del documento";
    let position = |p7m: &mut Envelope| {
        let attributes = &p7m.signer().children[SIGNED_ATTRIBUTES].children;
        let mut attributes = attributes.iter();
        attributes.position(|a| a.children[0] == Node::oid(MESSAGE_DIGEST))
    };

    let mut p7m = Envelope::open("ordinaria.xml.p7m");
    let at = position(&mut p7m).unwrap();
    p7m.signer().at(&[SIGNED_ATTRIBUTES]).children.remove(at);
    p7m.sign::<Sha256>();
    assert_eq!(reason(&p7m.write()), expected);

    let mut p7m = Envelope::open("ordinaria.xml.p7m");
    let attributes = &mut p7m.signer().at(&[SIGNED_ATTRIBUTES]).children;
    attributes.push(attributes[at].clone());
    p7m.sign::<Sha256>();
    assert_eq!(reason(&p7m.write()), expected);
}

#[test]
fn tipo_del_contenuto_diverso() {
    let mut p7m = Envelope::open("ordinaria.xml.p7m");
    *p7m.attribute(CONTENT_TYPE) = Node::oid(TIMESTAMP_TOKEN);
    p7m.sign::<Sha256>();
    let expected = "la firma non riporta correttamente il tipo del contenuto";
    assert_eq!(reason(&p7m.write()), expected);
}

#[test]
fn ordine_degli_attributi_firmati() {
    // The order in the message does not matter: the sorted set is signed.
    let mut p7m = Envelope::open("ordinaria.xml.p7m");
    let attributes = &mut p7m.signer().at(&[SIGNED_ATTRIBUTES]).children;
    attributes.reverse();
    let unsorted = Node::constructed(0x31, attributes.clone());
    assert_eq!(only(&p7m.write()).integrity, Integrity::Valid);

    // Signed as they are, against the standard.
    p7m.set_signature(sign::<Sha256>(&canonical(unsorted.write())));
    let expected = "gli attributi firmati non sono codificati secondo lo standard";
    assert_eq!(reason(&p7m.write()), expected);
}

#[test]
fn firmatario_illeggibile() {
    let mut p7m = Envelope::open("ordinaria.xml.p7m");
    p7m.signer().children.truncate(2);
    let expected = "la struttura della firma non è leggibile";
    assert_eq!(reason(&p7m.write()), expected);
}

// --- Names -----------------------------------------------------------------

#[test]
fn nomi_senza_caratteri_di_controllo() {
    let mut p7m = Envelope::open("ordinaria.xml.p7m");
    let name = "\u{1b}[31mMario\r\n Rossi\u{7}\u{202e}\u{9b}";
    *p7m.certificate().at(&[5, 0, 0, 1]) = Node::primitive(0x0C, name.as_bytes());
    // BMPString and T61String.
    *p7m.certificate().at(&[5, 1, 0, 1]) = Node::primitive(0x1E, &[0, b'S', 0, 0x1B, 0, 0xE0]);
    *p7m.certificate().at(&[5, 2, 0, 1]) = Node::primitive(0x14, b"I\xE0\x1B");
    let signature = only(&p7m.write());
    assert_eq!(signature.subject, "CN=[31mMario Rossi, O=Sà, C=Ià");
}

// --- XAdES -----------------------------------------------------------------

fn assert_xades(signature: &SignatureInfo, name: &str) {
    assert_eq!(signature.kind, SignatureKind::Xades);
    assert_eq!(signature.subject, name);
    assert_eq!(signature.issuer, name);
    let expected = "verifica XAdES non disponibile in questa versione";
    assert_eq!(
        signature.integrity,
        Integrity::NotVerified(expected.to_owned())
    );
}

#[test]
fn xades() {
    let r = verify("a.xml", &fx("ordinaria_xades.xml")).unwrap();
    assert_eq!(r.signatures.len(), 1);
    assert_xades(&r.signatures[0], "CN=Test Firmatario, O=Test, C=IT");
    let time: DateTime<Utc> = "2026-03-16T10:00:00Z".parse().unwrap();
    assert_eq!(r.signatures[0].signing_time, Some(time));
}

#[test]
fn xades_multipla_e_con_certificato_illeggibile() {
    let xml = String::from_utf8(fx("ordinaria_xades.xml")).unwrap();
    let start = xml.find("<ds:Signature ").unwrap();
    let signature = &xml[start..xml.rfind("</p:Fattura").unwrap()];
    let (before, rest) = signature.split_once("<ds:X509Certificate>").unwrap();
    let (_, after) = rest.split_once("</ds:X509Certificate>").unwrap();
    // Not base64, not DER, not a certificate, empty.
    let broken = ["%%%", "AAAA", "MAMCAQU=", ""];
    let mut content = signature.to_owned();
    for certificate in broken {
        content +=
            &format!("{before}<ds:X509Certificate>{certificate}</ds:X509Certificate>{after}");
    }
    content += r#"<Signature xmlns="http://www.w3.org/2000/09/xmldsig#"/>"#;

    let signatures = report(format!("<a>{content}</a>").as_bytes()).signatures;
    assert_eq!(signatures.len(), 6);
    assert_xades(&signatures[0], "CN=Test Firmatario, O=Test, C=IT");
    for signature in &signatures[1..] {
        assert_xades(signature, "non disponibile");
    }
    assert!(signatures[4].signing_time.is_some());
    assert_eq!(signatures[5].signing_time, None);
}

#[test]
fn xades_con_certificato_a_capo_e_senza_riempimento() {
    let xml = String::from_utf8(fx("ordinaria_xades.xml")).unwrap();
    let (before, rest) = xml.split_once("<ds:X509Certificate>").unwrap();
    let (certificate, after) = rest.split_once("</ds:X509Certificate>").unwrap();
    assert!(certificate.ends_with('='));
    let bare = certificate.trim_end_matches('=');
    let lines: Vec<_> = bare.as_bytes().chunks(64).collect();
    let lines = String::from_utf8(lines.join(&b"\r\n"[..])).unwrap();
    let with = |certificate: &str| {
        format!("{before}<ds:X509Certificate>{certificate}</ds:X509Certificate>{after}")
    };
    let r = verify("a.xml", with(&format!("\n{lines}\n")).as_bytes()).unwrap();
    assert_xades(&r.signatures[0], "CN=Test Firmatario, O=Test, C=IT");
    let r = verify("a.xml", with(&lines.replace("\r\n", "\r\n-")).as_bytes()).unwrap();
    assert_xades(&r.signatures[0], "non disponibile");
}

#[test]
fn xades_dentro_cades() {
    let mut p7m = Envelope::open("ordinaria.xml.p7m");
    *p7m.content() = fx("ordinaria_xades.xml");
    p7m.attribute(MESSAGE_DIGEST).value = Sha256::digest(fx("ordinaria_xades.xml")).to_vec();
    p7m.sign::<Sha256>();
    let signatures = report(&p7m.write()).signatures;
    assert_eq!(signatures.len(), 2);
    assert_eq!(signatures[0].integrity, Integrity::Valid);
    assert_xades(&signatures[1], "CN=Test Firmatario, O=Test, C=IT");
}

// --- Timestamps ------------------------------------------------------------

/// Asserts that `timestamp` is what openssl wrote in `marca.tst`.
fn assert_token(timestamp: &TimestampInfo) {
    assert_eq!(timestamp.policy_oid, "1.2.3.4.5");
    let name = "CN=Test Marca, O=Test TSA, C=IT";
    assert_eq!(timestamp.tsa.as_deref(), Some(name));
    // The time is that of the run of tools/gen-fixtures.sh: the first
    // GeneralizedTime of the token, `YYYYMMDDhhmmss.fffZ`.
    let token = fx("marca.tst");
    let at = token.windows(4).position(|w| w == b"\x18\x1320").unwrap();
    let digits: String = timestamp.time.format("%Y%m%d%H%M%S%.3fZ").to_string();
    assert_eq!(digits.as_bytes(), &token[at + 2..at + 2 + 19]);
}

/// A `.tsd` of `content` with one timestamp token as evidence.
fn tsd_with(content: &[u8], token: Node) -> Vec<u8> {
    let mut tsd = Node::read(&timestamped(content));
    tsd.at(&[1, 0, 2]).children = vec![Node::constructed(0x30, vec![token])];
    tsd.write()
}

/// `ordinaria.xml.p7m` with a timestamp of the signature.
fn p7m_with_token() -> Vec<u8> {
    let mut p7m = Envelope::open("ordinaria.xml.p7m");
    let values = Node::constructed(0x31, vec![Node::read(&fx("marca.tst"))]);
    let attribute = Node::constructed(0x30, vec![Node::oid(TIMESTAMP_TOKEN), values]);
    let attributes = Node::constructed(0xA1, vec![attribute]);
    p7m.signer().children.push(attributes);
    p7m.write()
}

#[test]
fn tsd_senza_evidenze() {
    let r = verify("a.xml.p7m.tsd", &timestamped(&fx("ordinaria.xml.p7m"))).unwrap();
    assert_eq!(r.signatures.len(), 1);
    assert_valid(&r.signatures[0], "Test Firmatario");
    assert!(r.timestamps.is_empty());
}

#[test]
fn tsd_con_marca() {
    let mut tsd = Node::read(&timestamped(&fx("ordinaria.xml.p7m")));
    let evidence = Node::constructed(0x30, vec![Node::read(&fx("marca.tst"))]);
    // The second evidence is not a token: it is skipped.
    tsd.at(&[1, 0, 2]).children = vec![evidence, Node::constructed(0x30, vec![])];
    let r = verify("a.xml.p7m.tsd", &tsd.write()).unwrap();
    assert_eq!(r.signatures.len(), 1);
    assert_valid(&r.signatures[0], "Test Firmatario");
    assert_eq!(r.timestamps.len(), 1);
    assert_token(&r.timestamps[0]);
}

#[test]
fn marca_della_firma() {
    let r = report(&p7m_with_token());
    assert_eq!(r.signatures.len(), 1);
    assert_valid(&r.signatures[0], "Test Firmatario");
    assert_eq!(r.timestamps.len(), 1);
    assert_token(&r.timestamps[0]);
}

// --- Files without signatures and hostile files ----------------------------

#[test]
fn nessuna_firma() {
    let r = verify("a.xml", &fx("ordinaria.xml")).unwrap();
    assert!(r.signatures.is_empty() && r.timestamps.is_empty());
    let r = verify("a.xml.p7m", &signed(Some(&fx("ordinaria.xml")))).unwrap();
    assert!(r.signatures.is_empty() && r.timestamps.is_empty());
}

#[test]
fn file_illeggibili() {
    let unreadable = [
        ("a.pdf", b"%PDF-1.7".to_vec()),
        ("a.p7m", b"\x30\x03\x02\x01".to_vec()),
        ("a.xml", b"<a>".to_vec()),
        ("a.xml", fx("xxe.xml")),
        // The signature does not explain why the content is not an invoice.
        ("a.p7m", signed(Some(b"%PDF-1.7"))),
    ];
    for (name, bytes) in unreadable {
        let result = verify(name, &bytes);
        let refused = matches!(
            result,
            Err(UnwrapError::NotAnInvoice
                | UnwrapError::Unsupported(_)
                | UnwrapError::Malformed(_))
        );
        assert!(refused, "{name}: {result:?}");
    }
}

#[test]
fn file_troncati() {
    for name in ["ordinaria.xml.p7m", "ordinaria_ber.xml.p7m"] {
        let bytes = fx(name);
        for end in 0..bytes.len() {
            assert!(verify("a.xml.p7m", &bytes[..end]).is_err(), "{name} {end}");
        }
    }
}

/// The timestamps read from a `.tsd` whose only evidence is `token`.
fn evidence(token: Node) -> Vec<TimestampInfo> {
    verify("a.tsd", &tsd_with(b"<a/>", token))
        .unwrap()
        .timestamps
}

#[test]
fn marche_troncate() {
    let bytes = fx("marca.tst");
    let intact = evidence(Node::read(&bytes));
    assert_eq!(intact.len(), 1);
    assert_token(&intact[0]);

    let mut outcomes = [0, 0];
    let mut check = |token: Node| {
        let timestamps = evidence(token);
        outcomes[timestamps.len()] += 1;
        // What comes after the time may be missing, what is read is genuine.
        for timestamp in timestamps {
            assert_eq!(timestamp.time, intact[0].time);
            assert_eq!(timestamp.policy_oid, intact[0].policy_oid);
        }
    };
    // The token, cut anywhere past its header. The lengths are repaired, or the
    // file would be refused before the token is looked at.
    for end in 4..bytes.len() {
        check(Node::read_all(&bytes[..end]).remove(0));
    }
    // The TSTInfo inside its OCTET STRING, both with and without the repair.
    let content = [1, 0, 2, 1, 0];
    let info = Node::read(&bytes).at(&content).value.clone();
    for end in 0..info.len() {
        let repaired = Node::read_all(&info[..end]);
        for cut in [
            info[..end].to_vec(),
            repaired.iter().flat_map(Node::write).collect(),
        ] {
            let mut token = Node::read(&bytes);
            token.at(&content).value = cut;
            check(token);
        }
    }
    // Both outcomes are common: the cuts do reach the reading of the token.
    assert!(outcomes.iter().all(|&count| count > 100), "{outcomes:?}");
}

/// Changes one to four bytes at a time: nothing panics, and nothing that is not
/// the original document passes for intact.
#[test]
fn file_alterati_a_caso() {
    let mut state = 0x2545_F491_4F6C_DD1Du64;
    let mut random = move |limit: usize| {
        // xorshift64
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % limit as u64) as usize
    };
    let original = fx("ordinaria.xml");
    let files = SIGNED.into_iter().chain(["ordinaria_ber.xml.p7m"]).map(fx);
    let token = Node::read(&fx("marca.tst"));
    let with_token = [p7m_with_token(), tsd_with(&fx("ordinaria.xml.p7m"), token)];
    let (mut read, mut timestamps) = (0, 0);
    for bytes in files.chain(with_token) {
        for _ in 0..500 {
            let mut bytes = bytes.clone();
            for _ in 0..=random(4) {
                let position = random(bytes.len());
                bytes[position] = random(256) as u8;
            }
            let Ok(report) = verify("a.xml.p7m", &bytes) else {
                continue;
            };
            read += 1;
            timestamps += report.timestamps.len();
            if report
                .signatures
                .iter()
                .any(|s| s.integrity == Integrity::Valid)
            {
                let content = unwrap_file("a.xml.p7m", &bytes).unwrap().xml;
                assert_eq!(content, original);
            }
        }
    }
    // Most changes must get past the parsing for this to prove anything.
    assert!(read > 1500, "{read}");
    assert!(timestamps > 100, "{timestamps}");
}
