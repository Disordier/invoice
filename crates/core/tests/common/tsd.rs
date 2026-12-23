//! In-memory CMS envelopes, for the cases openssl does not produce.

use der::asn1::{ObjectIdentifier, OctetString};
use der::{Any, Encode, Tag, TagNumber};

const ID_DATA: &str = "1.2.840.113549.1.7.1";
const ID_SIGNED_DATA: &str = "1.2.840.113549.1.7.2";
const ID_TIMESTAMPED_DATA: &str = "1.2.840.113549.1.9.16.1.31";

const CONTEXT_0: Tag = Tag::ContextSpecific {
    constructed: true,
    number: TagNumber::N0,
};

fn node(tag: Tag, parts: &[Vec<u8>]) -> Vec<u8> {
    Any::new(tag, parts.concat()).unwrap().to_der().unwrap()
}

fn oid(value: &str) -> Vec<u8> {
    ObjectIdentifier::new_unwrap(value).to_der().unwrap()
}

fn octets(content: &[u8]) -> Vec<u8> {
    OctetString::new(content).unwrap().to_der().unwrap()
}

fn version_1() -> Vec<u8> {
    1u8.to_der().unwrap()
}

fn content_info(content_type: &str, content: Vec<u8>) -> Vec<u8> {
    node(
        Tag::Sequence,
        &[oid(content_type), node(CONTEXT_0, &[content])],
    )
}

/// `ContentInfo` holding a `TimeStampedData` with no temporal evidence.
pub fn timestamped(content: &[u8]) -> Vec<u8> {
    let data = node(
        Tag::Sequence,
        &[version_1(), octets(content), node(CONTEXT_0, &[])],
    );
    content_info(ID_TIMESTAMPED_DATA, data)
}

/// `SignedData` without signers; `None` gives a detached signature.
pub fn signed(content: Option<&[u8]>) -> Vec<u8> {
    let mut encapsulated = vec![oid(ID_DATA)];
    if let Some(content) = content {
        encapsulated.push(node(CONTEXT_0, &[octets(content)]));
    }
    let data = node(
        Tag::Sequence,
        &[
            version_1(),
            node(Tag::Set, &[]),
            node(Tag::Sequence, &encapsulated),
            node(Tag::Set, &[]),
        ],
    );
    content_info(ID_SIGNED_DATA, data)
}
