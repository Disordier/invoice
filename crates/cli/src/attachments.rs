//! The `attachments` command.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use invoice_core::{AttachmentInfo, list_attachments, read_attachment, write_new_file};
use serde_json::{Value, json};

use crate::args::AttachmentsArgs;
use crate::document::Invoice;
use crate::terminal::{self, clean, clean_path, warn};
use crate::{Failure, RUNTIME_ERROR, document};

pub fn command(args: &AttachmentsArgs, out: &mut dyn Write) -> Result<u8, Failure> {
    let Invoice { xml, body, .. } = document::invoice(&args.file, args.body)?;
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
        match write_new_file(dir, &attachment.file_name, &attachment.bytes) {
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
