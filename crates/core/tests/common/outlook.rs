//! Synthetic `.msg` messages. Included by path: each test uses a part of it.
#![allow(dead_code)]

use std::io::{Cursor, Write};

use cfb::{CompoundFile, Version};

pub const LONG_NAME: &str = "3707001F";
pub const SHORT_NAME: &str = "3704001F";
pub const DATA: &str = "__substg1.0_37010102";
const EMBEDDED: &str = "__substg1.0_3701000D";

pub enum Attachment {
    /// Name streams, by property tag, and the bytes.
    File(Vec<(&'static str, Vec<u8>)>, Vec<u8>),
    /// A message embedded in the message.
    Message(Vec<Attachment>),
    /// An embedded message that has a name.
    NamedMessage(&'static str, Vec<Attachment>),
}

pub fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

pub fn file(name: &str, bytes: &[u8]) -> Attachment {
    Attachment::File(vec![(LONG_NAME, utf16(name))], bytes.to_vec())
}

fn put(file: &mut CompoundFile<Cursor<Vec<u8>>>, path: &str, bytes: &[u8]) {
    file.create_stream(path).unwrap().write_all(bytes).unwrap();
}

fn fill(out: &mut CompoundFile<Cursor<Vec<u8>>>, storage: &str, attachments: &[Attachment]) {
    put(out, &format!("{storage}/__properties_version1.0"), &[0; 32]);
    for (index, attachment) in attachments.iter().enumerate() {
        let at = format!("{storage}/__attach_version1.0_#{index:08X}");
        out.create_storage(&at).unwrap();
        match attachment {
            Attachment::File(names, bytes) => {
                for (tag, name) in names {
                    put(out, &format!("{at}/__substg1.0_{tag}"), name);
                }
                put(out, &format!("{at}/{DATA}"), bytes);
            }
            Attachment::NamedMessage(name, inner) => {
                put(out, &format!("{at}/__substg1.0_{LONG_NAME}"), &utf16(name));
                let at = format!("{at}/{EMBEDDED}");
                out.create_storage(&at).unwrap();
                fill(out, &at, inner);
            }
            Attachment::Message(inner) => {
                let at = format!("{at}/{EMBEDDED}");
                out.create_storage(&at).unwrap();
                fill(out, &at, inner);
            }
        }
    }
}

/// A message as Outlook saves it, with sectors of 512 bytes.
pub fn msg(attachments: &[Attachment]) -> Vec<u8> {
    let mut out = CompoundFile::create_with_version(Version::V3, Cursor::new(Vec::new())).unwrap();
    fill(&mut out, "", attachments);
    out.flush().unwrap();
    out.into_inner().into_inner()
}
