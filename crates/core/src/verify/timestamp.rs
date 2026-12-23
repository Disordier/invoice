use der::Tagged;

use super::certificate::{UNKNOWN_NAME, readable_name};
use super::{SignatureReport, TimestampInfo, oid};
use crate::ber::{
    self, Element, children_of, elements, expect, only_child, read_oid, read_time, tag,
};
use crate::unwrap::Envelope;

/// Timestamps in the `temporalEvidence` of a `TimeStampedData`: `[0] SEQUENCE
/// OF SEQUENCE { timeStamp, crl OPTIONAL }` (RFC 5544).
pub(super) fn read_evidence(envelope: &Envelope, report: &mut SignatureReport) {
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
pub(super) fn read_token(token: Element) -> Option<TimestampInfo> {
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
