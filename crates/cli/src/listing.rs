//! The `scan` and `list` commands.

use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::ops::ControlFlow;
use std::path::Path;

use invoice_core::{
    DocFormat, Filter, Index, IndexError, Party, Row, ScanReport, default_index_path,
    doc_type_label, scan,
};
use serde_json::{Value, json};

use crate::Failure;
use crate::args::{IndexArgs, ListArgs, ScanArgs};
use crate::terminal::{self, clean, clean_path, warn};

const GONE: &str = "(file non più presente)";

pub fn scan_command(args: &ScanArgs, out: &mut dyn Write) -> Result<u8, Failure> {
    let (index, report) = scanned_index(&args.index, args.rebind)?;
    writeln!(out, "{}", summary(&report))?;
    for line in errors_of_scan(&index, &report)? {
        warn(&line);
    }
    Ok(0)
}

pub fn list_command(args: &ListArgs, out: &mut dyn Write) -> Result<u8, Failure> {
    let (index, report) = scanned_index(&args.index, false)?;
    warn(&summary(&report));
    let errors = indexed_errors(&index)?;
    warn(&total_in_error(errors.len(), !args.errors));
    if args.errors {
        for (path, message) in &errors {
            warn_error(Path::new(path), message);
        }
        // Folders that cannot be listed and names that are not valid text have
        // no place in the index, but every scan meets them again.
        let indexed: HashSet<&Path> = errors.iter().map(|(path, _)| Path::new(path)).collect();
        let mut others = report.errors.clone();
        others.retain(|(path, _)| !indexed.contains(path.as_path()));
        if !others.is_empty() {
            warn(&total_not_accessible(others.len()));
        }
        for (path, message) in &others {
            warn_error(path, message);
        }
    }

    let filter = Filter {
        year: args.year,
        month: args.month,
        supplier_id: args.supplier.clone(),
        customer_id: args.customer.clone(),
        flagged: (args.flagged || args.unflagged).then_some(args.flagged),
        text: args.text.clone(),
    };
    let rows = index
        .query(&filter, args.limit, args.offset)
        .map_err(|e| Failure::runtime(e.to_string()))?;
    let matching = index
        .count(&filter)
        .map_err(|e| Failure::runtime(e.to_string()))?;
    if u64::from(args.offset) + (rows.len() as u64) < matching {
        warn(&format!(
            "Righe mostrate: {} di {matching} corrispondenti (vedi --limit e --offset).",
            rows.len()
        ));
    }
    if args.json {
        let rows: Value = rows.iter().map(row_json).collect();
        writeln!(out, "{}", terminal::json(&rows))?;
    } else {
        for row in &rows {
            writeln!(out, "{}", line(row))?;
        }
    }
    Ok(0)
}

/// What a scan could not read, then how many files are in error in all.
pub(crate) fn errors_of_scan(index: &Index, report: &ScanReport) -> Result<Vec<String>, Failure> {
    let errors = report.errors.iter();
    let mut lines: Vec<String> = errors
        .map(|(path, message)| error_line(path, message))
        .collect();
    lines.push(total_in_error(indexed_errors(index)?.len(), true));
    Ok(lines)
}

/// Opens the index of the folder and brings it up to date. `rebind` takes it from
/// the folder it was of, if that is another.
pub(crate) fn scanned_index(
    args: &IndexArgs,
    rebind: bool,
) -> Result<(Index, ScanReport), Failure> {
    let unreadable = || {
        Failure::runtime(format!(
            "La cartella «{}» non è leggibile.",
            args.folder.display()
        ))
    };
    // Checked first, so that no index is created for a mistyped folder.
    fs::read_dir(&args.folder).map_err(|_| unreadable())?;
    let db = match &args.db {
        Some(db) => db.clone(),
        None => default_index_path(&args.folder).map_err(|e| {
            Failure::runtime(format!(
                "Impossibile preparare l'indice predefinito: {e}. Usare --db."
            ))
        })?,
    };
    let failed = || Failure::runtime(format!("Impossibile usare l'indice «{}».", db.display()));
    if let Some(parent) = db.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|_| failed())?;
    }
    let index = Index::open(&db).map_err(|error| match error {
        IndexError::NotAnIndex => Failure::runtime(format!(
            "Il file «{}» non è un indice delle fatture e non è stato modificato: \
             indicarne un altro con --db.",
            db.display()
        )),
        IndexError::InUse => Failure::runtime(format!(
            "Il file «{}» sembra in uso o lasciato incompleto da un altro programma \
             e non è stato modificato: indicarne un altro con --db.",
            db.display()
        )),
        _ => failed(),
    })?;
    if rebind {
        index
            .rebind(&args.folder)
            .map_err(|e| Failure::runtime(e.to_string()))?;
    }
    let report =
        scan(&args.folder, &index, &mut |_| ControlFlow::Continue(())).map_err(|error| {
            Failure::runtime(match error {
                IndexError::OtherFolder { folder } => format!(
                    "L'indice «{}» appartiene a un'altra cartella di lavoro: «{folder}». \
                     Se quella cartella è stata spostata o rinominata, i contrassegni sono \
                     ancora in questo indice: per associarlo alla nuova posizione ripetere \
                     'invoice scan' con --rebind. Altrimenti indicare un altro indice con --db.",
                    db.display()
                ),
                _ => error.to_string(),
            })
        })?;
    Ok((index, report))
}

pub(crate) fn summary(report: &ScanReport) -> String {
    let count = |n: u64, one: &str, many: &str| {
        let word = if n == 1 { one } else { many };
        format!("{n} {word}")
    };
    let counters = [
        count(report.added, "aggiunto", "aggiunti"),
        count(report.updated, "aggiornato", "aggiornati"),
        count(report.removed, "rimosso", "rimossi"),
        count(report.unchanged, "invariato", "invariati"),
        count(report.skipped_not_invoice, "non fattura", "non fatture"),
        count(
            report.errors.len() as u64,
            "saltato per errore",
            "saltati per errori",
        ),
    ];
    format!("Scansione: {}.", counters.join(", "))
}

/// Every file in error, not only those met by the last scan.
fn indexed_errors(index: &Index) -> Result<Vec<(String, String)>, Failure> {
    index.errors().map_err(|e| Failure::runtime(e.to_string()))
}

/// `with_hint` tells how to list the files, if there are any.
fn total_in_error(count: usize, with_hint: bool) -> String {
    let what = if count == 1 {
        "file saltato per errore"
    } else {
        "file saltati per errori"
    };
    let hint = if with_hint && count > 0 {
        " (per l'elenco: list --errors)"
    } else {
        ""
    };
    format!("Nell'indice: {count} {what}{hint}.")
}

fn total_not_accessible(count: usize) -> String {
    if count == 1 {
        "Non accessibile in questa scansione: 1 cartella o nome di file.".to_owned()
    } else {
        format!("Non accessibili in questa scansione: {count} cartelle o nomi di file.")
    }
}

fn warn_error(path: &Path, message: &str) {
    warn(&error_line(path, message));
}

fn error_line(path: &Path, message: &str) -> String {
    format!("  {}: {}", clean_path(path), clean(message))
}

/// `data  tipo  numero  cedente  cessionario  segni  file`
fn line(row: &Row) -> String {
    let invoice = &row.summary;
    let date = invoice
        .date
        .map_or("-".to_owned(), |d| d.format("%d/%m/%Y").to_string());

    let mut marks = String::new();
    for (set, mark) in [
        (row.signed, "[F]"),
        (row.timestamped, "[M]"),
        (row.from_pec, "[P]"),
    ] {
        if set {
            marks.push_str(mark);
        }
    }
    if invoice.body_count > 1 {
        let position = invoice.body_index + 1;
        marks.push_str(&format!("[L {position}/{}]", invoice.body_count));
    }
    if row.flagged {
        marks.push_str("[*]");
    }

    let path = match (&row.member_name, row.path.as_os_str().is_empty()) {
        (_, true) => GONE.to_owned(),
        (None, _) => clean_path(&row.path),
        (Some(name), _) => format!("{} › {}", clean_path(&row.path), clean(name)),
    };
    let mut fields = vec![
        date,
        clean(&invoice.doc_type),
        clean(&invoice.number),
        clean(&invoice.supplier.name),
        clean(&invoice.customer.name),
    ];
    if !marks.is_empty() {
        fields.push(marks);
    }
    fields.push(path);
    fields.join("  ")
}

fn row_json(row: &Row) -> Value {
    let invoice = &row.summary;
    let party = |party: &Party| {
        json!({
            "name": party.name,
            "vat_id": party.vat_id,
            "tax_code": party.tax_code,
        })
    };
    let path = (!row.path.as_os_str().is_empty()).then(|| row.path.to_string_lossy());
    let mut value = json!({
        "date": invoice.date.map(|d| d.to_string()),
        "doc_type": invoice.doc_type,
        "doc_type_label": doc_type_label(&invoice.doc_type),
        "number": invoice.number,
        "supplier": party(&invoice.supplier),
        "customer": party(&invoice.customer),
        "causale": invoice.causale,
        "format": match invoice.format {
            DocFormat::Ordinaria => "ordinaria",
            DocFormat::Semplificata => "semplificata",
        },
        "body": invoice.body_index + 1,
        "body_count": invoice.body_count,
        "attachment_count": invoice.attachment_count,
        "signed": row.signed,
        "timestamped": row.timestamped,
        "from_pec": row.from_pec,
        "flagged": row.flagged,
        "content_hash": row.content_hash,
        "path": path,
    });
    if let Some(name) = &row.member_name {
        value["member"] = json!(name);
    }
    value
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use invoice_core::InvoiceSummary;

    use super::*;

    fn row(path: &str) -> Row {
        let party = |name: &str| {
            Arc::new(Party {
                name: name.to_owned(),
                vat_id: None,
                tax_code: None,
            })
        };
        Row {
            content_hash: "abc".to_owned(),
            path: path.into(),
            member_name: None,
            summary: InvoiceSummary {
                body_index: 1,
                body_count: 3,
                format: DocFormat::Ordinaria,
                doc_type: "TD01".to_owned(),
                number: "7\u{1b}[31m\n".to_owned(),
                date: None,
                supplier: party("ALFA"),
                customer: party("BETA"),
                causale: None,
                attachment_count: 0,
                has_xmldsig: false,
            },
            signed: true,
            timestamped: true,
            from_pec: true,
            flagged: true,
        }
    }

    #[test]
    fn the_summary_agrees_in_number() {
        let report = ScanReport {
            added: 1,
            updated: 1,
            removed: 1,
            unchanged: 1,
            skipped_not_invoice: 1,
            errors: vec![("a".into(), "b".to_owned())],
            interrupted: false,
        };
        assert_eq!(
            summary(&report),
            "Scansione: 1 aggiunto, 1 aggiornato, 1 rimosso, 1 invariato, 1 non fattura, \
             1 saltato per errore."
        );
        assert_eq!(
            summary(&ScanReport::default()),
            "Scansione: 0 aggiunti, 0 aggiornati, 0 rimossi, 0 invariati, 0 non fatture, \
             0 saltati per errori."
        );
    }

    #[test]
    fn a_row_has_all_the_marks_and_no_control_characters() {
        assert_eq!(
            line(&row("PEC/a\nb.xml")),
            "-  TD01  7??  ALFA  BETA  [F][M][P][L 2/3][*]  PEC/a?b.xml"
        );
    }

    #[test]
    fn a_row_whose_file_is_gone_says_so() {
        assert!(line(&row("")).ends_with("  (file non più presente)"));
        assert_eq!(row_json(&row(""))["path"], Value::Null);
    }
}
