//! The `scan` and `list` commands.

use std::fs;
use std::io::{self, Write};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use etcetera::base_strategy::{BaseStrategy, choose_native_strategy};
use invoice_core::{DocFormat, Filter, Index, Party, Row, ScanReport, doc_type_label, scan};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::Failure;
use crate::args::{ListArgs, ScanArgs};
use crate::terminal::{self, clean, clean_path, warn};

const GONE: &str = "(file non più presente)";

pub fn scan_command(args: &ScanArgs, out: &mut dyn Write) -> Result<u8, Failure> {
    let (_, report) = scanned_index(args)?;
    writeln!(out, "{}", summary(&report))?;
    warn_errors(&report);
    Ok(0)
}

pub fn list_command(args: &ListArgs, out: &mut dyn Write) -> Result<u8, Failure> {
    let (index, report) = scanned_index(&args.scan)?;
    warn(&summary(&report));
    if args.errors {
        warn_errors(&report);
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

/// Opens the index of the folder and brings it up to date.
fn scanned_index(args: &ScanArgs) -> Result<(Index, ScanReport), Failure> {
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
        None => {
            let dirs = choose_native_strategy().map_err(|_| {
                Failure::runtime("Cartella dei dati utente non trovata: usare --db.")
            })?;
            default_db(&dirs.data_dir(), &args.folder).map_err(|_| unreadable())?
        }
    };
    let failed = || Failure::runtime(format!("Impossibile usare l'indice «{}».", db.display()));
    if let Some(parent) = db.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|_| failed())?;
    }
    let index = Index::open(&db).map_err(|_| failed())?;
    let report = scan(&args.folder, &index, &mut |_| ControlFlow::Continue(()))
        .map_err(|e| Failure::runtime(e.to_string()))?;
    Ok((index, report))
}

/// One index for each working folder, however its path is written.
fn default_db(data_dir: &Path, folder: &Path) -> io::Result<PathBuf> {
    let canonical = fs::canonicalize(folder)?;
    let digest = Sha256::digest(canonical.as_os_str().as_encoded_bytes());
    let hex: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
    Ok(data_dir.join("invoice").join(format!("index-{hex}.sqlite")))
}

fn summary(report: &ScanReport) -> String {
    format!(
        "Scansione: {} aggiunti, {} aggiornati, {} rimossi, {} invariati, \
         {} non fatture, {} saltati per errori.",
        report.added,
        report.updated,
        report.removed,
        report.unchanged,
        report.skipped_not_invoice,
        report.errors.len()
    )
}

fn warn_errors(report: &ScanReport) {
    for (path, message) in &report.errors {
        warn(&format!("  {}: {}", clean_path(path), clean(message)));
    }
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

    let path = match row.path.as_os_str().is_empty() {
        true => GONE.to_owned(),
        false => clean_path(&row.path),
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
    json!({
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
    })
}

#[cfg(test)]
mod tests {
    use invoice_core::InvoiceSummary;

    use super::*;

    fn row(path: &str) -> Row {
        let party = |name: &str| Party {
            name: name.to_owned(),
            vat_id: None,
            tax_code: None,
        };
        Row {
            content_hash: "abc".to_owned(),
            path: path.into(),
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

    #[test]
    fn each_folder_has_its_own_default_index() {
        let temp = tempfile::tempdir().unwrap();
        let (one, two) = (temp.path().join("uno"), temp.path().join("due"));
        fs::create_dir(&one).unwrap();
        fs::create_dir(&two).unwrap();
        let data = Path::new("dati");

        let first = default_db(data, &one).unwrap();
        assert_eq!(first.parent().unwrap(), data.join("invoice"));
        assert_eq!(first.extension().unwrap(), "sqlite");
        assert_eq!(default_db(data, &two.join("../uno")).unwrap(), first);
        assert_ne!(default_db(data, &two).unwrap(), first);
    }
}
