//! The `attachments` command.

use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

use invoice_core::{AttachmentInfo, list_attachments, read_attachment};
use serde_json::{Value, json};

use crate::args::AttachmentsArgs;
use crate::terminal::{self, clean, clean_path, warn};
use crate::{Failure, RUNTIME_ERROR, document};

/// Longest file name, in bytes, that file systems accept.
const MAX_NAME_BYTES: usize = 255;

pub fn command(args: &AttachmentsArgs, out: &mut dyn Write) -> Result<u8, Failure> {
    let xml = document::xml(&args.file)?;
    let body = document::body_index(&xml, args.body)?;
    let list = list_attachments(&xml, body).map_err(|e| Failure::runtime(e.to_string()))?;
    match &args.extract {
        Some(dir) => extract(&xml, body, &list, dir, args.json, out),
        None => {
            show(&list, args.json, out)?;
            Ok(0)
        }
    }
}

fn show(list: &[AttachmentInfo], as_json: bool, out: &mut dyn Write) -> io::Result<()> {
    if as_json {
        let list: Value = list
            .iter()
            .map(|a| {
                json!({
                    "index": a.index + 1,
                    "name": a.name,
                    "format": a.format,
                    "compression": a.compression,
                    "size": a.size,
                })
            })
            .collect();
        return writeln!(out, "{}", terminal::json(&list));
    }
    if list.is_empty() {
        return writeln!(out, "Nessun allegato.");
    }
    for a in list {
        writeln!(
            out,
            "{}  {}  {}  {}  {} byte",
            a.index + 1,
            clean(&a.name),
            clean(a.format.as_deref().unwrap_or("-")),
            clean(a.compression.as_deref().unwrap_or("-")),
            a.size
        )?;
    }
    Ok(())
}

/// Writes every attachment that can be decoded, printing where.
fn extract(
    xml: &[u8],
    body: u32,
    list: &[AttachmentInfo],
    dir: &Path,
    as_json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    fs::create_dir_all(dir).map_err(|_| {
        Failure::runtime(format!(
            "Impossibile creare la cartella «{}».",
            dir.display()
        ))
    })?;
    let mut code = 0;
    let mut written = Vec::new();
    for info in list {
        let number = info.index + 1;
        let Ok(attachment) = read_attachment(xml, body, info.index) else {
            warn(&format!(
                "Allegato {number}: impossibile decodificare il contenuto."
            ));
            code = RUNTIME_ERROR;
            continue;
        };
        match write_new(dir, &attachment.file_name, &attachment.bytes) {
            Ok(path) => {
                if !as_json {
                    writeln!(out, "{}", clean_path(&path))?;
                }
                written.push(json!({ "index": number, "path": path.to_string_lossy() }));
            }
            Err(_) => {
                warn(&format!("Allegato {number}: impossibile scrivere il file."));
                code = RUNTIME_ERROR;
            }
        }
    }
    if as_json {
        writeln!(out, "{}", terminal::json(&Value::Array(written)))?;
    }
    Ok(code)
}

/// Writes a file that did not exist, numbering the name if it is taken.
/// Creating it anew also refuses to follow a symbolic link.
fn write_new(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    for copy in 1..10_000 {
        let path = dir.join(numbered(name, copy));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                if let Err(error) = file.write_all(bytes) {
                    // Ours, and incomplete.
                    let _ = fs::remove_file(&path);
                    return Err(error);
                }
                return Ok(path);
            }
            // Windows reports a folder with that name as access denied.
            Err(_) if path.symlink_metadata().is_ok() => {}
            Err(error) => return Err(error),
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

/// `name (copy).ext` from the second copy on, never longer than a name can be.
fn numbered(name: &str, copy: u32) -> String {
    if copy == 1 {
        return name.to_owned();
    }
    let dot = name.rfind('.').filter(|&at| at > 0).unwrap_or(name.len());
    let (stem, extension) = name.split_at(dot);
    let suffix = format!(" ({copy}){extension}");
    let mut stem = stem.to_owned();
    while stem.len() + suffix.len() > MAX_NAME_BYTES && stem.pop().is_some() {}
    stem + &suffix
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_copies_before_the_extension() {
        assert_eq!(numbered("nota.txt", 1), "nota.txt");
        assert_eq!(numbered("nota.txt", 2), "nota (2).txt");
        assert_eq!(numbered("a.b.pdf", 3), "a.b (3).pdf");
        assert_eq!(numbered("senza", 2), "senza (2)");
    }

    #[test]
    fn a_copy_of_the_longest_name_still_fits() {
        let name = format!("{}.pdf", "è".repeat(125));
        let copy = numbered(&name, 2);
        assert!(copy.len() <= MAX_NAME_BYTES);
        assert!(copy.ends_with(" (2).pdf"));
    }

    #[test]
    fn a_folder_with_the_name_is_stepped_over() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir(temp.path().join("nota.txt")).unwrap();
        let path = write_new(temp.path(), "nota.txt", b"x").unwrap();
        assert_eq!(path, temp.path().join("nota (2).txt"));
    }
}
