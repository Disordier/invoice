use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chrono::DateTime;
use roxmltree::Node;

use super::certificate::{Certificate, readable_name, unknown_name};
use super::{SignatureInfo, SignatureKind, not_verified};
use crate::ber::{self, elements};
use crate::parse::{self, child, children, text_of};
use crate::text::decode;

const XMLDSIG_NS: &str = "http://www.w3.org/2000/09/xmldsig#";
const XADES: &str = "verifica XAdES non disponibile in questa versione";

/// The signatures embedded in the XML; `None` if it cannot be parsed.
pub(super) fn xades_signatures(xml: &[u8]) -> Option<Vec<SignatureInfo>> {
    let text = decode(xml).ok()?;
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
