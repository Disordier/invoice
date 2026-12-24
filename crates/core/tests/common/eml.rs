//! Synthetic `.eml` messages. Included by path: each test uses a part of it.
#![allow(dead_code)]

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

/// A base64 body, in lines as mail programs write them.
pub fn base64(bytes: &[u8]) -> String {
    let encoded = STANDARD.encode(bytes);
    let lines: Vec<_> = encoded
        .as_bytes()
        .chunks(76)
        .map(|line| std::str::from_utf8(line).unwrap())
        .collect();
    lines.join("\r\n")
}

/// A part with the given header lines.
pub fn part(headers: &str, body: &str) -> String {
    format!("{headers}\r\n\r\n{body}")
}

pub fn attachment(name: &str, bytes: &[u8]) -> String {
    part(
        &format!(
            "Content-Type: application/octet-stream\r\n\
             Content-Disposition: attachment; filename=\"{name}\"\r\n\
             Content-Transfer-Encoding: base64"
        ),
        &base64(bytes),
    )
}

/// A `multipart/mixed` message; `boundary` must differ from the nested ones.
pub fn message(headers: &str, boundary: &str, parts: &[String]) -> String {
    let mut text = format!(
        "From: a@example.com\r\nSubject: prova\r\nMIME-Version: 1.0\r\n{headers}\
         Content-Type: multipart/mixed; boundary=\"{boundary}\"\r\n\r\n"
    );
    for part in parts {
        text.push_str(&format!("--{boundary}\r\n{part}\r\n"));
    }
    text.push_str(&format!("--{boundary}--\r\n"));
    text
}

/// A message attached to another.
pub fn attached_message(name: &str, inner: &str) -> String {
    part(
        &format!(
            "Content-Type: message/rfc822; name=\"{name}\"\r\n\
             Content-Disposition: attachment; filename=\"{name}\""
        ),
        inner,
    )
}

/// The envelope in which PEC delivers a message with these attachments.
pub fn pec_envelope(attachments: &[String]) -> String {
    let inner = message("", "dentro", attachments);
    message(
        "X-Trasporto: posta-certificata\r\n",
        "busta",
        &[
            attachment("daticert.xml", b"<postacert/>"),
            attached_message("postacert.eml", &inner),
        ],
    )
}
