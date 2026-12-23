//! The persistent SQLite index of the invoices found in the working folder.
//!
//! All the SQL lives here; `scan` decides what to write.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use chrono::Datelike;
use rusqlite::types::Value;
use rusqlite::{Connection, Transaction, params, params_from_iter};

use crate::model::{Container, DocFormat, InvoiceSummary, Party};

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS files (
        path TEXT PRIMARY KEY, size INTEGER, mtime_ns INTEGER, content_hash TEXT,
        container TEXT, status TEXT, error TEXT);
    CREATE INDEX IF NOT EXISTS files_hash ON files (content_hash, path);
    CREATE TABLE IF NOT EXISTS invoices (
        content_hash TEXT, body_index INTEGER, body_count INTEGER, format TEXT,
        doc_type TEXT, number TEXT, date TEXT, year INTEGER, month INTEGER,
        supplier_name TEXT, supplier_id TEXT, customer_name TEXT, customer_id TEXT,
        causale TEXT, attachment_count INTEGER, signed INTEGER, timestamped INTEGER,
        from_pec INTEGER, search TEXT,
        PRIMARY KEY (content_hash, body_index));
    CREATE INDEX IF NOT EXISTS invoices_period ON invoices (year, month);
    CREATE INDEX IF NOT EXISTS invoices_supplier ON invoices (supplier_id);
    CREATE INDEX IF NOT EXISTS invoices_customer ON invoices (customer_id);
    CREATE TABLE IF NOT EXISTS flags (content_hash TEXT PRIMARY KEY);
";

/// Whether any copy of a content is in the PEC folder. A range rather than
/// `LIKE`, which ignores case and cannot use the index.
macro_rules! from_pec {
    ($hash:literal) => {
        concat!(
            "EXISTS (SELECT 1 FROM files f WHERE f.content_hash = ",
            $hash,
            " AND f.path >= 'PEC/' AND f.path < 'PEC0')"
        )
    };
}

#[derive(Debug, thiserror::Error)]
pub enum IndexError {
    #[error("errore nell'indice delle fatture")]
    Database(#[from] rusqlite::Error),
    /// The working folder is missing or cannot be listed.
    #[error("la cartella di lavoro non è leggibile")]
    Folder(#[source] std::io::Error),
}

/// Which invoices to consider; the default selects all of them.
#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub year: Option<i32>,
    pub month: Option<u32>,
    pub supplier_id: Option<String>,
    pub customer_id: Option<String>,
    pub flagged: Option<bool>,
    /// Words that must all appear, ignoring case.
    pub text: Option<String>,
}

/// Size and modification time: a file is read again only when they change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stamp {
    pub size: i64,
    pub mtime_ns: i64,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum FileStatus {
    Ok,
    NotInvoice,
    Error,
}

/// A row of the `files` table.
pub(crate) struct FileRecord<'a> {
    /// Relative to the working folder, `/` separated.
    pub path: &'a str,
    /// `None` makes the next scan read the file again.
    pub stamp: Option<Stamp>,
    pub content_hash: Option<&'a str>,
    pub container: Option<Container>,
    pub status: FileStatus,
    pub error: Option<&'a str>,
}

pub struct Index {
    connection: Connection,
}

impl Index {
    /// Opens the database, creating it and its tables when missing.
    pub fn open(db_path: &Path) -> Result<Index, IndexError> {
        let connection = Connection::open(db_path)?;
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.execute_batch(SCHEMA)?;
        Ok(Index { connection })
    }

    /// Flags are tied to the content, so they outlive the files.
    pub fn set_flag(&self, content_hash: &str, flagged: bool) -> Result<(), IndexError> {
        let sql = if flagged {
            "INSERT OR IGNORE INTO flags (content_hash) VALUES (?1)"
        } else {
            "DELETE FROM flags WHERE content_hash = ?1"
        };
        self.connection.execute(sql, [content_hash])?;
        Ok(())
    }

    /// Number of invoices selected by the filter.
    pub fn count(&self, f: &Filter) -> Result<u64, IndexError> {
        let (condition, values) = where_clause(f);
        let sql = format!("SELECT count(*) FROM invoices i WHERE {condition}");
        let count: i64 = self
            .connection
            .query_row(&sql, params_from_iter(values), |row| row.get(0))?;
        Ok(count as u64)
    }

    /// Starts a transaction covering the writes made until it is committed.
    pub(crate) fn begin(&self) -> Result<Transaction<'_>, IndexError> {
        Ok(self.connection.unchecked_transaction()?)
    }

    /// Every known path with the stamp it had when it was last read.
    pub(crate) fn files(&self) -> Result<HashMap<String, Option<Stamp>>, IndexError> {
        let mut statement = self
            .connection
            .prepare("SELECT path, size, mtime_ns FROM files")?;
        let rows = statement.query_map([], |row| {
            let size: Option<i64> = row.get(1)?;
            let mtime_ns: Option<i64> = row.get(2)?;
            let stamp = size
                .zip(mtime_ns)
                .map(|(size, mtime_ns)| Stamp { size, mtime_ns });
            Ok((row.get(0)?, stamp))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub(crate) fn save_file(&self, file: &FileRecord) -> Result<(), IndexError> {
        let container = file.container.map(|c| match c {
            Container::Xml => "xml",
            Container::P7m => "p7m",
            Container::Tsd => "tsd",
        });
        let status = match file.status {
            FileStatus::Ok => "ok",
            FileStatus::NotInvoice => "not_invoice",
            FileStatus::Error => "error",
        };
        self.connection
            .prepare_cached(
                "INSERT OR REPLACE INTO files
                 (path, size, mtime_ns, content_hash, container, status, error)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?
            .execute(params![
                file.path,
                file.stamp.map(|s| s.size),
                file.stamp.map(|s| s.mtime_ns),
                file.content_hash,
                container,
                status,
                file.error,
            ])?;
        Ok(())
    }

    /// Writes one invoice body; the file holding it must be saved first.
    pub(crate) fn save_invoice(
        &self,
        content_hash: &str,
        invoice: &InvoiceSummary,
        signed: bool,
        timestamped: bool,
    ) -> Result<(), IndexError> {
        let format = match invoice.format {
            DocFormat::Ordinaria => "ordinaria",
            DocFormat::Semplificata => "semplificata",
        };
        let (supplier, customer) = (&invoice.supplier, &invoice.customer);
        self.connection
            .prepare_cached(concat!(
                "INSERT OR REPLACE INTO invoices
                 (content_hash, body_index, body_count, format, doc_type, number, date,
                  year, month, supplier_name, supplier_id, customer_name, customer_id,
                  causale, attachment_count, signed, timestamped, from_pec, search)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14,
                  ?15, ?16, ?17, ",
                from_pec!("?1"),
                ", ?18)"
            ))?
            .execute(params![
                content_hash,
                invoice.body_index,
                invoice.body_count,
                format,
                invoice.doc_type,
                invoice.number,
                invoice.date.map(|d| d.to_string()),
                invoice.date.map(|d| d.year()),
                invoice.date.map(|d| d.month()),
                supplier.name,
                party_id(supplier),
                customer.name,
                party_id(customer),
                invoice.causale,
                invoice.attachment_count,
                signed,
                timestamped,
                search_text(invoice),
            ])?;
        Ok(())
    }

    pub(crate) fn remove_file(&self, path: &str) -> Result<(), IndexError> {
        self.connection
            .prepare_cached("DELETE FROM files WHERE path = ?1")?
            .execute([path])?;
        Ok(())
    }

    /// Brings the invoices in line with the files: drops those left without
    /// any file and updates the PEC origin of the others.
    pub(crate) fn prune(&self) -> Result<(), IndexError> {
        self.connection.execute_batch(concat!(
            "DELETE FROM invoices WHERE NOT EXISTS
                 (SELECT 1 FROM files f WHERE f.content_hash = invoices.content_hash);
             UPDATE invoices SET from_pec = NOT from_pec WHERE from_pec <> ",
            from_pec!("invoices.content_hash"),
            ";"
        ))?;
        Ok(())
    }
}

/// The condition on `invoices i` matching the filter, with its parameters.
fn where_clause(f: &Filter) -> (String, Vec<Value>) {
    let mut conditions = vec!["1"];
    let mut values = Vec::new();
    let mut add = |condition, value: Value| {
        conditions.push(condition);
        values.push(value);
    };

    if let Some(year) = f.year {
        add("i.year = ?", year.into());
    }
    if let Some(month) = f.month {
        add("i.month = ?", month.into());
    }
    if let Some(id) = &f.supplier_id {
        add("i.supplier_id = ?", id.clone().into());
    }
    if let Some(id) = &f.customer_id {
        add("i.customer_id = ?", id.clone().into());
    }
    for word in f.text.iter().flat_map(|text| text.split_whitespace()) {
        add("instr(i.search, ?) > 0", word.to_lowercase().into());
    }
    if let Some(flagged) = f.flagged {
        conditions.push(if flagged {
            "EXISTS (SELECT 1 FROM flags g WHERE g.content_hash = i.content_hash)"
        } else {
            "NOT EXISTS (SELECT 1 FROM flags g WHERE g.content_hash = i.content_hash)"
        });
    }
    (conditions.join(" AND "), values)
}

/// VAT number, or tax code, or the name in lower case.
fn party_id(party: &Party) -> String {
    party
        .vat_id
        .clone()
        .or_else(|| party.tax_code.clone())
        .unwrap_or_else(|| party.name.to_lowercase())
}

/// What the text filter looks into, in lower case.
fn search_text(invoice: &InvoiceSummary) -> String {
    let parties = [&invoice.supplier, &invoice.customer];
    let mut parts = vec![invoice.number.as_str()];
    for party in parties {
        parts.push(&party.name);
        parts.extend(party.vat_id.as_deref());
        parts.extend(party.tax_code.as_deref());
    }
    parts.extend(invoice.causale.as_deref());
    parts.join("\n").to_lowercase()
}
