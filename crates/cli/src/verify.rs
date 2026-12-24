//! The `verify` command.

use std::io::Write;

use chrono::{DateTime, Utc};
use invoice_core::{
    Integrity, SIGNATURE_NOTES, SignatureKind, SignatureReport, is_email_name, verify,
};
use serde_json::{Value, json};

use crate::args::VerifyArgs;
use crate::terminal::{self, clean};
use crate::{Failure, NOT_VALID, document};

pub fn command(args: &VerifyArgs, out: &mut dyn Write) -> Result<u8, Failure> {
    let name = document::name(&args.file);
    let all_valid = match args.body {
        Some(body) => {
            let file = document::invoice(&args.file, body)?.file;
            verify_one(&file.name, &file.bytes, args.json, out)?
        }
        None if is_email_name(&name) => verify_message(args, out)?,
        // What is signed may also be something else than an invoice.
        None => verify_one(&name, &document::read(&args.file)?, args.json, out)?,
    };
    Ok(if args.strict && !all_valid {
        NOT_VALID
    } else {
        0
    })
}

/// Shows the signatures of one file and returns whether they are all valid.
fn verify_one(
    name: &str,
    bytes: &[u8],
    as_json: bool,
    out: &mut dyn Write,
) -> Result<bool, Failure> {
    // Given the file as it is: the signatures are in what unwrapping discards.
    let report = verify(name, bytes).map_err(|e| Failure::runtime(e.to_string()))?;
    if as_json {
        writeln!(out, "{}", terminal::json(&report_json(&report)))?;
    } else {
        write_text(&report, out)?;
    }
    Ok(all_valid(&report))
}

/// Shows the signatures of every invoice file attached to a message and returns
/// whether they are all valid and all the files could be read.
fn verify_message(args: &VerifyArgs, out: &mut dyn Write) -> Result<bool, Failure> {
    let mut ok = true;
    let mut reports = Vec::new();
    let mut files = Vec::new();
    for file in document::files(&args.file)? {
        let problem = match document::open(&file) {
            Ok(_) => None,
            Err(problem) if problem.not_an_invoice => continue,
            Err(problem) => Some(problem),
        };
        if let Some(problem) = &problem {
            document::warn_unreadable(&file, problem);
            ok = false;
        }
        // Signatures can explain why a file cannot be read.
        let report = verify(&file.name, &file.bytes).unwrap_or_default();
        ok &= all_valid(&report);
        let mut entry = report_json(&report);
        entry["member"] = json!(file.name);
        if let Some(problem) = &problem {
            entry["error"] = json!(problem.message);
        }
        files.push(entry);
        if problem.is_none() || !report.signatures.is_empty() {
            reports.push((file.name, report));
        }
    }
    if reports.is_empty() {
        return Err(document::no_invoices());
    }
    if args.json {
        writeln!(out, "{}", terminal::json(&Value::Array(files)))?;
        return Ok(ok);
    }
    for (name, report) in &reports {
        writeln!(out, "File: {}", clean(name))?;
        write_signatures(report, out)?;
        writeln!(out)?;
    }
    write_notes(out)?;
    Ok(ok)
}

fn all_valid(report: &SignatureReport) -> bool {
    let mut signatures = report.signatures.iter();
    signatures.all(|s| s.integrity == Integrity::Valid)
}

fn write_text(report: &SignatureReport, out: &mut dyn Write) -> std::io::Result<()> {
    write_signatures(report, out)?;
    write_notes(out)
}

fn write_notes(out: &mut dyn Write) -> std::io::Result<()> {
    for note in SIGNATURE_NOTES {
        writeln!(out, "{note}")?;
    }
    Ok(())
}

fn write_signatures(report: &SignatureReport, out: &mut dyn Write) -> std::io::Result<()> {
    if report.signatures.is_empty() {
        writeln!(out, "Nessuna firma presente.")?;
    }
    for (signature, number) in report.signatures.iter().zip(1..) {
        writeln!(out, "Firma {number}")?;
        writeln!(out, "  Tipo: {}", kind(signature.kind))?;
        writeln!(out, "  Soggetto: {}", clean(&signature.subject))?;
        writeln!(out, "  Emittente: {}", clean(&signature.issuer))?;
        let time = signature
            .signing_time
            .map_or("non indicata".to_owned(), date_time);
        writeln!(out, "  Data: {time}")?;
        let result = result(&signature.integrity);
        match &signature.integrity {
            Integrity::NotVerified(reason) => {
                writeln!(out, "  Esito: {result}: {}", clean(reason))?;
            }
            _ => writeln!(out, "  Esito: {result}")?,
        }
    }
    if !report.timestamps.is_empty() {
        writeln!(out, "Marche temporali (non verificate)")?;
    }
    for timestamp in &report.timestamps {
        writeln!(out, "  Data: {}", date_time(timestamp.time))?;
        writeln!(out, "    Policy: {}", clean(&timestamp.policy_oid))?;
        let tsa = timestamp.tsa.as_deref().unwrap_or("non indicata");
        writeln!(out, "    TSA: {}", clean(tsa))?;
    }
    Ok(())
}

fn kind(kind: SignatureKind) -> &'static str {
    match kind {
        SignatureKind::Cades => "CAdES",
        SignatureKind::Xades => "XAdES",
    }
}

fn result(integrity: &Integrity) -> &'static str {
    match integrity {
        Integrity::Valid => "valida",
        Integrity::Invalid => "NON valida",
        Integrity::NotVerified(_) => "non verificata",
    }
}

fn date_time(time: DateTime<Utc>) -> String {
    time.format("%d/%m/%Y %H:%M:%S UTC").to_string()
}

fn report_json(report: &SignatureReport) -> Value {
    let signatures: Value = report
        .signatures
        .iter()
        .map(|s| {
            let reason = match &s.integrity {
                Integrity::NotVerified(reason) => Some(reason),
                _ => None,
            };
            json!({
                "type": kind(s.kind),
                "subject": s.subject,
                "issuer": s.issuer,
                "signing_time": s.signing_time.map(|t| t.to_rfc3339()),
                "result": result(&s.integrity),
                "reason": reason,
            })
        })
        .collect();
    let timestamps: Value = report
        .timestamps
        .iter()
        .map(|t| {
            json!({
                "time": t.time.to_rfc3339(),
                "policy": t.policy_oid,
                "tsa": t.tsa,
                "verified": false,
            })
        })
        .collect();
    json!({ "signatures": signatures, "timestamps": timestamps, "notes": SIGNATURE_NOTES })
}

#[cfg(test)]
mod tests {
    use invoice_core::{SignatureInfo, TimestampInfo};

    use super::*;

    #[test]
    fn timestamps_are_declared_unverified_and_names_are_cleaned() {
        let time = DateTime::from_timestamp(0, 0).unwrap();
        let report = SignatureReport {
            signatures: vec![SignatureInfo {
                kind: SignatureKind::Cades,
                subject: "CN=A\u{1b}[31m\nB".to_owned(),
                issuer: "CN=C".to_owned(),
                signing_time: None,
                integrity: Integrity::Invalid,
            }],
            timestamps: vec![TimestampInfo {
                time,
                policy_oid: "1.2.3".to_owned(),
                tsa: Some("TSA\r".to_owned()),
            }],
        };
        let mut out = Vec::new();
        write_text(&report, &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        let expected = "Firma 1\n  Tipo: CAdES\n  Soggetto: CN=A??B\n  Emittente: CN=C\n  \
                        Data: non indicata\n  Esito: NON valida\n\
                        Marche temporali (non verificate)\n  Data: 01/01/1970 00:00:00 UTC\n    \
                        Policy: 1.2.3\n    TSA: TSA?\n";
        assert_eq!(
            text,
            format!("{expected}{}\n{}\n", SIGNATURE_NOTES[0], SIGNATURE_NOTES[1])
        );
    }
}
