//! The persistent SQLite index of the invoices found in the working folder.
//!
//! All the SQL lives here; `scan` decides what to write.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use chrono::Datelike;
use rusqlite::types::Value;
use rusqlite::{
    Connection, ErrorCode, OpenFlags, OptionalExtension, Transaction, TransactionBehavior, params,
    params_from_iter,
};

use crate::model::{Container, DocFormat, InvoiceSummary, Party};

/// Bump when tables change or when parsing/unwrapping accepts more or reads
/// differently: files that have not changed, including those in error, are not
/// read again. A database of another version is rebuilt by the next scan.
const SCHEMA_VERSION: i64 = 7;

/// How long to wait for another process that is using the database.
pub(crate) const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// Most text that one file may put in `invoices`, in bytes of UTF-8. The parties
/// are written once in a file but stored with every invoice, twice: without a
/// limit a small file could fill the disk.
const MAX_STORED_TEXT: usize = 8 * 1024 * 1024;

/// Marks a database as an index of ours ("FPAi"); never to be changed.
const APPLICATION_ID: i32 = 0x4650_4169;

/// Size of the header of an SQLite database.
const HEADER_SIZE: u64 = 100;

/// The tables of the first indexes, which had no application id, with their
/// columns; never to be changed, whatever the present tables are.
const UNMARKED_TABLES: [(&str, &[&str]); 3] = [
    (
        "files",
        &[
            "path",
            "size",
            "mtime_ns",
            "content_hash",
            "container",
            "status",
            "error",
        ],
    ),
    ("flags", &["content_hash"]),
    (
        "invoices",
        &[
            "content_hash",
            "body_index",
            "body_count",
            "format",
            "doc_type",
            "number",
            "date",
            "year",
            "month",
            "supplier_name",
            "supplier_id",
            "supplier_vat_id",
            "supplier_tax_code",
            "customer_name",
            "customer_id",
            "customer_vat_id",
            "customer_tax_code",
            "causale",
            "attachment_count",
            "has_xmldsig",
            "signed",
            "timestamped",
            "from_pec",
            "search",
        ],
    ),
];

/// In `files`, `member` is empty for the file on disk itself. An email message
/// has no `content_hash` there, but a row more for each invoice file attached
/// to it: `member` and `content_hash` are both the hash of that file,
/// `member_name` its name, `pec` whether it was in a PEC envelope. What decides
/// whether the message is read again is only in its own row.
const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS files (
        path TEXT NOT NULL, member TEXT NOT NULL, size INTEGER, mtime_ns INTEGER,
        content_hash TEXT, container TEXT, status TEXT, error TEXT, member_name TEXT,
        pec INTEGER NOT NULL, PRIMARY KEY (path, member));
    CREATE INDEX IF NOT EXISTS files_hash ON files (content_hash, member, path);
    CREATE TABLE IF NOT EXISTS invoices (
        content_hash TEXT, body_index INTEGER, body_count INTEGER, format TEXT,
        doc_type TEXT, number TEXT, number_key TEXT, date TEXT, year INTEGER, month INTEGER,
        supplier_name TEXT, supplier_id TEXT, supplier_vat_id TEXT, supplier_tax_code TEXT,
        customer_name TEXT, customer_id TEXT, customer_vat_id TEXT, customer_tax_code TEXT,
        causale TEXT, attachment_count INTEGER, has_xmldsig INTEGER NOT NULL,
        signed INTEGER, timestamped INTEGER, from_pec INTEGER, search TEXT,
        PRIMARY KEY (content_hash, body_index));
    CREATE INDEX IF NOT EXISTS invoices_order
        ON invoices (date DESC, number_key DESC, content_hash, body_index);
    CREATE INDEX IF NOT EXISTS invoices_period ON invoices (year, month);
    CREATE INDEX IF NOT EXISTS invoices_supplier ON invoices (supplier_id);
    CREATE INDEX IF NOT EXISTS invoices_customer ON invoices (customer_id);
    CREATE TABLE IF NOT EXISTS flags (content_hash TEXT PRIMARY KEY);
    CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value BLOB);
";

/// Whether any copy of a content is in the PEC folder or was in a PEC envelope.
/// A range rather than `LIKE`, which ignores case.
macro_rules! from_pec {
    ($hash:literal) => {
        concat!(
            "EXISTS (SELECT 1 FROM files f WHERE f.content_hash = ",
            $hash,
            " AND (f.pec OR f.path >= 'PEC/' AND f.path < 'PEC0'))"
        )
    };
}

/// What `read_row` expects, from `invoices i`. The first copy is that of
/// `Index::copies`.
const ROW_COLUMNS: &str = "
    i.content_hash,
    (SELECT f.path FROM files f WHERE f.content_hash = i.content_hash
     ORDER BY f.member, f.path LIMIT 1),
    i.body_index, i.body_count, i.format, i.doc_type, i.number, i.date,
    i.supplier_name, i.supplier_vat_id, i.supplier_tax_code,
    i.customer_name, i.customer_vat_id, i.customer_tax_code,
    i.causale, i.attachment_count, i.has_xmldsig, i.signed, i.timestamped, i.from_pec,
    EXISTS (SELECT 1 FROM flags g WHERE g.content_hash = i.content_hash),
    (SELECT f.member_name FROM files f WHERE f.content_hash = i.content_hash
     ORDER BY f.member, f.path LIMIT 1)";

#[derive(Debug, thiserror::Error)]
pub enum IndexError {
    #[error("errore nell'indice delle fatture")]
    Database(#[from] rusqlite::Error),
    /// The working folder is missing or cannot be listed.
    #[error("la cartella di lavoro non è leggibile")]
    Folder(#[source] std::io::Error),
    /// The folder for the default index cannot be found or created.
    #[error("la cartella dei dati dell'utente non è disponibile")]
    DataFolder(#[source] std::io::Error),
    /// The file belongs to something else. It has not been modified.
    #[error("il file indicato non è un indice delle fatture")]
    NotAnIndex,
    /// The file belongs to something else that is using it, or was stopped before
    /// it finished writing. It has only been looked at, not opened as a database.
    #[error("il file indicato sembra in uso o lasciato incompleto da un altro programma")]
    InUse,
    /// The index was made for another working folder, or for this one before it
    /// was moved: in this case [`Index::rebind`] makes it usable again.
    #[error("l'indice appartiene a un'altra cartella di lavoro")]
    OtherFolder {
        /// Its path, only to be shown. It can hold characters that are not
        /// safe to display: see [`is_control_or_bidi`](crate::is_control_or_bidi).
        folder: String,
    },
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

/// One invoice of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub content_hash: String,
    /// The file on disk of the first of [`Index::copies`], relative to the
    /// working folder and `/` separated. Empty if there is none, which a scan
    /// never leaves.
    pub path: PathBuf,
    /// The name of the attached file, if that copy is inside a message.
    pub member_name: Option<String>,
    pub summary: InvoiceSummary,
    pub signed: bool,
    pub timestamped: bool,
    /// Whether any copy is in the PEC folder or was in a PEC envelope.
    pub from_pec: bool,
    pub flagged: bool,
}

/// Where a copy of a content is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copy {
    /// The file on disk, relative to the working folder and `/` separated.
    pub path: PathBuf,
    /// The name of the attached file, if the copy is inside a message.
    pub member_name: Option<String>,
}

/// A supplier or customer that can be filtered on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facet {
    /// The value for `Filter::supplier_id` or `Filter::customer_id`.
    pub id: String,
    pub label: String,
    /// Number of invoices.
    pub count: u64,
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

/// What was found in a file on disk: its rows of the `files` table and its
/// invoices.
pub(crate) struct FileRecord {
    /// Relative to the working folder, `/` separated.
    pub path: String,
    /// `None` makes the next scan read the file again.
    pub stamp: Option<Stamp>,
    /// `None` also for a message, whose own bytes are not an invoice.
    pub content_hash: Option<String>,
    pub container: Option<Container>,
    pub status: FileStatus,
    pub error: Option<String>,
    pub invoices: Invoices,
    /// The invoice files attached to it, if it is a message; there can be some
    /// even if it is in error.
    pub members: Vec<Member>,
}

/// An invoice file attached to a message.
pub(crate) struct Member {
    pub content_hash: String,
    pub name: String,
    pub container: Container,
    /// Whether it was in a PEC envelope.
    pub from_pec: bool,
    pub invoices: Invoices,
}

/// The invoices of one content.
#[derive(Default)]
pub(crate) struct Invoices {
    /// Whether the container is signed.
    pub signed: bool,
    pub timestamped: bool,
    pub summaries: Vec<InvoiceSummary>,
}

pub struct Index {
    // Dropped in this order.
    connection: Connection,
    _registration: Option<Registration>,
}

/// The databases that this process has open, once for each `Index`.
///
/// On Unix, closing any handle on a file drops all the locks that the process
/// has on it, SQLite's included (<https://www.sqlite.org/howtocorrupt.html>
/// §2.2): the header of a database must not be read while it is in this list.
static OPEN: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

pub(crate) fn open_databases() -> MutexGuard<'static, Vec<PathBuf>> {
    OPEN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Keeps a path in `OPEN`.
pub(crate) struct Registration(pub(crate) PathBuf);

impl Drop for Registration {
    fn drop(&mut self) {
        let mut open = open_databases();
        if let Some(position) = open.iter().position(|path| *path == self.0) {
            open.swap_remove(position);
        }
    }
}

impl Index {
    /// Opens the database, creating it and its tables when missing. A file that
    /// is something else is refused and not modified.
    ///
    /// What cannot be excluded is that another program starts writing to a file
    /// of its own in the instants between the checks and the refusal.
    pub fn open(db_path: &Path) -> Result<Index, IndexError> {
        // Held until the end, or another thread could open it after the check.
        let mut open = open_databases();
        let known = fs::canonicalize(db_path).is_ok_and(|path| open.contains(&path));
        if !known && let Found::Unknown { logged } = look_at(db_path, APPLICATION_ID)? {
            identify(db_path, logged)?;
        }
        let connection = Connection::open(db_path)?;
        connection.busy_timeout(BUSY_TIMEOUT)?;
        let built = prepare(&connection)?;
        // Not before: this too writes to the file.
        use_write_ahead_log(&connection)?;
        if built {
            // Brings the application id from the log to the file, where
            // `look_at` reads it. If others are using the index they will do it.
            connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        }
        // Databases in memory have no path.
        let path = fs::canonicalize(db_path).ok();
        open.extend(path.clone());
        Ok(Index {
            connection,
            _registration: path.map(Registration),
        })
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

    /// Adds the flags of the index at `from`, whatever version it is of, to
    /// those that are here already, and returns how many were missing. A file
    /// that is something else is refused and not modified, like by `open`.
    /// Others may be using the index at `from`, in this process too.
    pub fn import_flags(&self, from: &Path) -> Result<u64, IndexError> {
        let flags = read_flags(from)?;
        if flags.is_empty() {
            return Ok(0);
        }
        let transaction = self.begin()?;
        let mut added = 0;
        for hash in flags {
            added += transaction
                .prepare_cached("INSERT OR IGNORE INTO flags (content_hash) VALUES (?1)")?
                .execute([hash])?;
        }
        transaction.commit()?;
        Ok(added as u64)
    }

    /// Forgets copies of a content that are not in the folder any more, with its
    /// invoices if no copy is left. A message goes with all that is in it. A path
    /// that meanwhile does not hold the content stays. For who removes files
    /// without waiting for the next scan.
    pub fn forget(&self, content_hash: &str, paths: &[PathBuf]) -> Result<(), IndexError> {
        let transaction = self.begin()?;
        for path in paths.iter().filter_map(|path| path.to_str()) {
            if self
                .hashes_of(path)?
                .iter()
                .any(|hash| hash == content_hash)
            {
                self.remove(path)?;
            }
        }
        transaction.commit()?;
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

    /// A page of the invoices selected by the filter, newest first; those
    /// without a date come last. On the same day the highest number comes first,
    /// comparing the digits in it as numbers.
    pub fn query(&self, f: &Filter, limit: u32, offset: u32) -> Result<Vec<Row>, IndexError> {
        let (condition, mut values) = where_clause(f);
        values.push(limit.into());
        values.push(offset.into());
        // The last two columns make the pages stable.
        let sql = format!(
            "SELECT {ROW_COLUMNS} FROM invoices i WHERE {condition}
             ORDER BY i.date DESC, i.number_key DESC, i.content_hash, i.body_index
             LIMIT ? OFFSET ?"
        );
        let mut statement = self.connection.prepare(&sql)?;
        let rows = statement.query_map(params_from_iter(values), read_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn get(&self, content_hash: &str, body_index: u32) -> Result<Option<Row>, IndexError> {
        let sql = format!(
            "SELECT {ROW_COLUMNS} FROM invoices i
             WHERE i.content_hash = ?1 AND i.body_index = ?2"
        );
        let row = self
            .connection
            .query_row(&sql, params![content_hash, body_index], read_row)
            .optional()?;
        Ok(row)
    }

    /// All the copies of a content: first those that are files of their own, then
    /// those inside messages, both in alphabetical order of path.
    pub fn copies(&self, content_hash: &str) -> Result<Vec<Copy>, IndexError> {
        // All the copies inside messages have the same `member`.
        let mut statement = self.connection.prepare_cached(
            "SELECT path, member_name FROM files WHERE content_hash = ?1 ORDER BY member, path",
        )?;
        let rows = statement.query_map([content_hash], |row| {
            Ok(Copy {
                path: row.get::<_, String>(0)?.into(),
                member_name: row.get(1)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The files on disk that hold a content, each once, in the order of
    /// [`Index::copies`].
    pub fn paths(&self, content_hash: &str) -> Result<Vec<PathBuf>, IndexError> {
        // A message has one row for each content.
        let copies = self.copies(content_hash)?.into_iter();
        Ok(copies.map(|copy| copy.path).collect())
    }

    /// Whether any file, or any invoice file attached to a message, has this
    /// content. The files that are not invoices count too.
    pub fn contains(&self, content_hash: &str) -> Result<bool, IndexError> {
        let sql = "SELECT EXISTS (SELECT 1 FROM files WHERE content_hash = ?1)";
        let mut statement = self.connection.prepare_cached(sql)?;
        Ok(statement.query_row([content_hash], |row| row.get(0))?)
    }

    /// The contents of a file on disk: its own or, if it is a message, those of
    /// the invoice files attached to it.
    pub fn contents(&self, path: &Path) -> Result<Vec<String>, IndexError> {
        path.to_str()
            .map_or(Ok(Vec::new()), |path| self.hashes_of(path))
    }

    /// How many invoices, of contents other than `except`, would be left without
    /// a copy if these files were removed: a message can hold several.
    pub fn only_in(&self, paths: &[PathBuf], except: &[String]) -> Result<u64, IndexError> {
        // Reads the same state throughout, whatever others write.
        let transaction = self.connection.unchecked_transaction()?;
        let paths: HashSet<&Path> = paths.iter().map(PathBuf::as_path).collect();
        let mut seen: HashSet<String> = except.iter().cloned().collect();
        let mut invoices = 0;
        for path in paths.iter().filter_map(|path| path.to_str()) {
            for hash in self.hashes_of(path)? {
                if seen.contains(&hash) {
                    continue;
                }
                let copies = self.copies(&hash)?;
                if copies
                    .iter()
                    .all(|copy| paths.contains(copy.path.as_path()))
                {
                    invoices += transaction
                        .prepare_cached("SELECT count(*) FROM invoices WHERE content_hash = ?1")?
                        .query_row([&hash], |row| row.get::<_, i64>(0))?;
                }
                seen.insert(hash);
            }
        }
        Ok(invoices as u64)
    }

    /// The files that could not be read as invoices when they were last looked
    /// at, whichever scan that was: the path relative to the working folder,
    /// `/` separated, and a message for the user. In alphabetical order. A
    /// message is among them also if only some of its attached files are in
    /// error.
    pub fn errors(&self) -> Result<Vec<(String, String)>, IndexError> {
        let mut statement = self.connection.prepare(
            "SELECT path, ifnull(error, '') FROM files WHERE status = 'error' ORDER BY path",
        )?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The years with invoices, latest first.
    pub fn years(&self) -> Result<Vec<i32>, IndexError> {
        let mut statement = self.connection.prepare(
            "SELECT DISTINCT year FROM invoices WHERE year IS NOT NULL ORDER BY year DESC",
        )?;
        let rows = statement.query_map([], |row| row.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The years with invoices selected by the filter, whatever its `year` and
    /// `month`, latest first.
    pub fn years_of(&self, f: &Filter) -> Result<Vec<i32>, IndexError> {
        let filter = Filter {
            year: None,
            month: None,
            ..f.clone()
        };
        let (condition, values) = where_clause(&filter);
        let sql = format!(
            "SELECT DISTINCT i.year FROM invoices i \
             WHERE {condition} AND i.year IS NOT NULL ORDER BY i.year DESC"
        );
        let mut statement = self.connection.prepare(&sql)?;
        let rows = statement.query_map(params_from_iter(values), |row| row.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The months of a year with invoices, in calendar order.
    pub fn months(&self, year: i32) -> Result<Vec<u32>, IndexError> {
        let mut statement = self
            .connection
            .prepare("SELECT DISTINCT month FROM invoices WHERE year = ?1 ORDER BY month")?;
        let rows = statement.query_map([year], |row| row.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The months with invoices selected by the filter, whatever its `month`,
    /// and how many each has, in calendar order.
    pub fn month_counts(&self, f: &Filter) -> Result<Vec<(u32, u64)>, IndexError> {
        let filter = Filter {
            month: None,
            ..f.clone()
        };
        let (condition, values) = where_clause(&filter);
        let sql = format!(
            "SELECT i.month, count(*) FROM invoices i \
             WHERE {condition} AND i.month IS NOT NULL GROUP BY i.month ORDER BY i.month"
        );
        let mut statement = self.connection.prepare(&sql)?;
        let rows = statement.query_map(params_from_iter(values), |row| {
            Ok((row.get(0)?, row.get::<_, i64>(1)? as u64))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The suppliers of the invoices selected by the filter, whatever its
    /// `supplier_id`, sorted by name. `search` narrows them by name or
    /// identifier, as `Filter::text` does.
    pub fn suppliers(&self, f: &Filter, search: Option<&str>) -> Result<Vec<Facet>, IndexError> {
        let filter = Filter {
            supplier_id: None,
            ..f.clone()
        };
        self.facets("supplier_id", "supplier_name", &filter, search)
    }

    /// Like `suppliers`, for the customers.
    pub fn customers(&self, f: &Filter, search: Option<&str>) -> Result<Vec<Facet>, IndexError> {
        let filter = Filter {
            customer_id: None,
            ..f.clone()
        };
        self.facets("customer_id", "customer_name", &filter, search)
    }

    /// Groups by party. Names are matched and sorted here rather than in SQL,
    /// which ignores the case of ASCII letters only.
    fn facets(
        &self,
        id: &str,
        name: &str,
        filter: &Filter,
        search: Option<&str>,
    ) -> Result<Vec<Facet>, IndexError> {
        let (condition, values) = where_clause(filter);
        // The same party can be spelled in several ways: one of them is shown.
        let sql = format!(
            "SELECT i.{id}, min(i.{name}), count(*) FROM invoices i
             WHERE {condition} GROUP BY i.{id}"
        );
        let mut statement = self.connection.prepare(&sql)?;
        let rows = statement.query_map(params_from_iter(values), |row| {
            Ok(Facet {
                id: row.get(0)?,
                label: row.get(1)?,
                count: row.get::<_, i64>(2)? as u64,
            })
        })?;

        let words: Vec<String> = search
            .iter()
            .flat_map(|text| text.split_whitespace())
            .map(str::to_lowercase)
            .collect();
        let mut facets = Vec::new();
        for facet in rows {
            let facet = facet?;
            let searched = format!("{}\n{}", facet.label, facet.id).to_lowercase();
            if words.iter().all(|word| searched.contains(word)) {
                facets.push(facet);
            }
        }
        facets.sort_by_cached_key(|facet| (facet.label.to_lowercase(), facet.id.clone()));
        Ok(facets)
    }

    /// Ties the index to a working folder, by its canonical path, the first time;
    /// afterwards fails for any other, whose files would replace the present ones.
    pub(crate) fn claim(&self, root: &Path) -> Result<(), IndexError> {
        let root = root.as_os_str().as_encoded_bytes();
        // Another process may write it first: what counts is what is stored.
        let stored = || {
            self.connection
                .query_row("SELECT value FROM meta WHERE key = 'root'", [], |row| {
                    row.get::<_, Vec<u8>>(0)
                })
                .optional()
        };
        if stored()?.is_none() {
            self.connection.execute(
                "INSERT OR IGNORE INTO meta (key, value) VALUES ('root', ?1)",
                [root],
            )?;
        }
        match stored()? {
            Some(stored) if stored != root => {
                let folder = String::from_utf8_lossy(&stored);
                // Windows writes canonical paths in a form nobody types.
                let folder = match folder.strip_prefix(r"\\?\UNC\") {
                    Some(share) => format!(r"\\{share}"),
                    None => folder.strip_prefix(r"\\?\").unwrap_or(&folder).to_owned(),
                };
                Err(IndexError::OtherFolder { folder })
            }
            _ => Ok(()),
        }
    }

    /// Makes the index belong to `folder`, whatever folder it was of: to be used
    /// when that was moved or renamed. The next scan brings the invoices up to
    /// date; the flags are tied to their content and stay.
    pub fn rebind(&self, folder: &Path) -> Result<(), IndexError> {
        let root = fs::canonicalize(folder).map_err(IndexError::Folder)?;
        self.connection.execute(
            "INSERT OR REPLACE INTO meta (key, value) VALUES ('root', ?1)",
            [root.as_os_str().as_encoded_bytes()],
        )?;
        Ok(())
    }

    /// Starts a transaction covering the writes made until it is committed.
    /// Waits for its turn here: SQLite does not wait for one that has already
    /// read when it comes to write.
    pub(crate) fn begin(&self) -> Result<Transaction<'_>, IndexError> {
        let behavior = TransactionBehavior::Immediate;
        Ok(Transaction::new_unchecked(&self.connection, behavior)?)
    }

    /// Every known path with the stamp it had when it was last read.
    pub(crate) fn files(&self) -> Result<HashMap<String, Option<Stamp>>, IndexError> {
        let mut statement = self
            .connection
            .prepare("SELECT path, size, mtime_ns FROM files WHERE member = ''")?;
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

    /// Writes a file and its invoices in place of what was known of its path.
    /// To be called in a transaction.
    pub(crate) fn save(&self, file: &FileRecord) -> Result<(), IndexError> {
        let previous = self.hashes_of(&file.path)?;
        self.delete_rows(&file.path)?;
        // All the rows come first: the invoices take their PEC origin from them.
        self.save_file(file)?;
        for member in &file.members {
            self.save_member(&file.path, member)?;
        }
        let own = file.content_hash.iter().map(|hash| (hash, &file.invoices));
        let members = file.members.iter().map(|m| (&m.content_hash, &m.invoices));
        let mut held = HashSet::new();
        for (hash, invoices) in own.chain(members) {
            held.insert(hash);
            for invoice in &invoices.summaries {
                let signed = invoices.signed || invoice.has_xmldsig;
                self.save_invoice(hash, invoice, signed, invoices.timestamped)?;
            }
        }
        for hash in previous.iter().filter(|hash| !held.contains(hash)) {
            self.settle(hash)?;
        }
        Ok(())
    }

    /// Forgets a file and all that is in it, with the invoices that have no other
    /// copy. To be called in a transaction.
    pub(crate) fn remove(&self, path: &str) -> Result<(), IndexError> {
        let hashes = self.hashes_of(path)?;
        self.delete_rows(path)?;
        for hash in &hashes {
            self.settle(hash)?;
        }
        Ok(())
    }

    /// The contents of a file on disk: its own, or those attached to it.
    fn hashes_of(&self, path: &str) -> Result<Vec<String>, IndexError> {
        let mut statement = self.connection.prepare_cached(
            "SELECT content_hash FROM files WHERE path = ?1 AND content_hash IS NOT NULL",
        )?;
        let hashes = statement.query_map([path], |row| row.get(0))?;
        Ok(hashes.collect::<Result<_, _>>()?)
    }

    fn delete_rows(&self, path: &str) -> Result<(), IndexError> {
        self.connection
            .prepare_cached("DELETE FROM files WHERE path = ?1")?
            .execute([path])?;
        Ok(())
    }

    /// Brings the invoices of a content in line with the files after one of them
    /// ceased to hold it: drops them if it was the last, otherwise updates their
    /// PEC origin.
    fn settle(&self, content_hash: &str) -> Result<(), IndexError> {
        self.connection
            .prepare_cached(
                "DELETE FROM invoices WHERE content_hash = ?1
                 AND NOT EXISTS (SELECT 1 FROM files f WHERE f.content_hash = ?1)",
            )?
            .execute([content_hash])?;
        self.connection
            .prepare_cached(concat!(
                "UPDATE invoices SET from_pec = NOT from_pec
                 WHERE content_hash = ?1 AND from_pec <> ",
                from_pec!("?1")
            ))?
            .execute([content_hash])?;
        Ok(())
    }

    fn save_file(&self, file: &FileRecord) -> Result<(), IndexError> {
        let status = match file.status {
            FileStatus::Ok => "ok",
            FileStatus::NotInvoice => "not_invoice",
            FileStatus::Error => "error",
        };
        self.connection
            .prepare_cached(
                "INSERT INTO files
                 (path, member, size, mtime_ns, content_hash, container, status, error, pec)
                 VALUES (?1, '', ?2, ?3, ?4, ?5, ?6, ?7, 0)",
            )?
            .execute(params![
                file.path,
                file.stamp.map(|s| s.size),
                file.stamp.map(|s| s.mtime_ns),
                file.content_hash,
                file.container.map(container_name),
                status,
                file.error,
            ])?;
        Ok(())
    }

    fn save_member(&self, path: &str, member: &Member) -> Result<(), IndexError> {
        self.connection
            .prepare_cached(
                "INSERT INTO files
                 (path, member, content_hash, container, status, member_name, pec)
                 VALUES (?1, ?2, ?2, ?3, 'ok', ?4, ?5)",
            )?
            .execute(params![
                path,
                member.content_hash,
                container_name(member.container),
                member.name,
                member.from_pec,
            ])?;
        Ok(())
    }

    /// Writes one invoice body; the file holding it must be saved first.
    fn save_invoice(
        &self,
        content_hash: &str,
        invoice: &InvoiceSummary,
        signed: bool,
        timestamped: bool,
    ) -> Result<(), IndexError> {
        let (supplier, customer) = (&invoice.supplier, &invoice.customer);
        self.connection
            .prepare_cached(concat!(
                "INSERT OR REPLACE INTO invoices
                 (content_hash, body_index, body_count, format, doc_type, number,
                  number_key, date, year, month, supplier_name, supplier_id, supplier_vat_id,
                  supplier_tax_code, customer_name, customer_id, customer_vat_id,
                  customer_tax_code, causale, attachment_count, has_xmldsig, signed,
                  timestamped, from_pec, search)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14,
                  ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ",
                from_pec!("?1"),
                ", ?24)"
            ))?
            .execute(params![
                content_hash,
                invoice.body_index,
                invoice.body_count,
                format_name(invoice.format),
                invoice.doc_type,
                invoice.number,
                number_key(&invoice.number),
                invoice.date.map(|d| d.to_string()),
                invoice.date.map(|d| d.year()),
                invoice.date.map(|d| d.month()),
                supplier.name,
                party_id(supplier),
                supplier.vat_id,
                supplier.tax_code,
                customer.name,
                party_id(customer),
                customer.vat_id,
                customer.tax_code,
                invoice.causale,
                invoice.attachment_count,
                invoice.has_xmldsig,
                signed,
                timestamped,
                search_text(invoice),
            ])?;
        Ok(())
    }
}

/// What a file is, as far as it can be told without SQLite.
pub(crate) enum Found {
    /// No file, or an empty one: there is no data to protect.
    Nothing,
    /// A database with the application id that was looked for.
    Ours,
    /// Any other database.
    Unknown {
        /// Whether it uses a write-ahead log.
        logged: bool,
    },
}

/// Reads the header of the file. SQLite would do more: opening a database whose
/// program was killed completes or undoes what that program was writing.
pub(crate) fn look_at(db_path: &Path, ours: i32) -> Result<Found, IndexError> {
    // Also for folders and devices.
    let unreadable = || IndexError::Database(rusqlite::Error::InvalidPath(db_path.to_owned()));
    let real = match fs::canonicalize(db_path) {
        Ok(real) => real,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Found::Nothing),
        Err(_) => return Err(unreadable()),
    };
    if !fs::metadata(&real).is_ok_and(|m| m.is_file()) {
        return Err(unreadable());
    }
    let mut header = Vec::new();
    File::open(&real)
        .and_then(|file| file.take(HEADER_SIZE).read_to_end(&mut header))
        .map_err(|_| unreadable())?;
    if header.is_empty() {
        return Ok(Found::Nothing);
    }
    if header.len() as u64 != HEADER_SIZE || !header.starts_with(b"SQLite format 3\0") {
        return Err(IndexError::NotAnIndex);
    }
    // https://www.sqlite.org/fileformat.html#the_database_header
    let (write_version, application_id) = (header[18], &header[68..72]);
    if application_id == ours.to_be_bytes() {
        return Ok(Found::Ours);
    }
    // Beside the file itself or, on Windows, beside the link that leads to it.
    let has_side_file = [real.as_path(), db_path].into_iter().any(|path| {
        ["-journal", "-wal"].into_iter().any(|suffix| {
            let mut name = path.as_os_str().to_owned();
            name.push(suffix);
            Path::new(&name).symlink_metadata().is_ok()
        })
    });
    if has_side_file {
        return Err(IndexError::InUse);
    }
    Ok(Found::Unknown {
        logged: write_version == 2,
    })
}

/// Fails if a database without our application id is not to be used as an index.
fn identify(db_path: &Path, logged: bool) -> Result<(), IndexError> {
    let connection = open_to_identify(db_path, logged)?;
    let transaction = connection.unchecked_transaction()?;
    match contents(&transaction)? {
        Contents::Current | Contents::ToBuild => Ok(()),
        Contents::Foreign => Err(IndexError::NotAnIndex),
    }
}

/// The flags of an index that may be of another version, or not an index.
fn read_flags(db_path: &Path) -> Result<Vec<String>, IndexError> {
    // Held until the connection is closed, so that it needs no place in the
    // list: nobody can be reading the header meanwhile.
    let open = open_databases();
    let known = fs::canonicalize(db_path).is_ok_and(|path| open.contains(&path));
    let logged = if known {
        true
    } else {
        match look_at(db_path, APPLICATION_ID)? {
            Found::Nothing => return Err(IndexError::NotAnIndex),
            Found::Ours => true,
            Found::Unknown { logged } => logged,
        }
    };
    let connection = open_to_identify(db_path, logged)?;
    let transaction = connection.unchecked_transaction()?;
    // Also when it is in the list, where there are databases of other kinds.
    if let Contents::Foreign = contents(&transaction)? {
        return Err(IndexError::NotAnIndex);
    }
    let sql = "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'flags'";
    if transaction.query_row(sql, [], |row| row.get::<_, i64>(0))? == 0 {
        return Err(IndexError::NotAnIndex);
    }
    let mut statement = transaction.prepare("SELECT content_hash FROM flags")?;
    let flags = statement.query_map([], |row| row.get(0))?;
    Ok(flags.collect::<Result<_, _>>()?)
}

/// Opens a database that may not be ours, only to read what it holds.
pub(crate) fn open_to_identify(db_path: &Path, logged: bool) -> rusqlite::Result<Connection> {
    // Read-only when possible. With a write-ahead log it would leave behind the
    // side files that SQLite creates to read; nothing is written anyway.
    let access = if logged {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let connection = Connection::open_with_flags(db_path, access)?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    Ok(connection)
}

/// What a database is, as far as opening it as an index is concerned.
enum Contents {
    /// An index of this version.
    Current,
    /// Empty, or an index to be rebuilt.
    ToBuild,
    /// Not ours: it must not be written to.
    Foreign,
}

/// Must run in a transaction: it takes several queries.
fn contents(connection: &Connection) -> rusqlite::Result<Contents> {
    let number = |sql| connection.query_row(sql, [], |row| row.get::<_, i64>(0));
    if number("PRAGMA application_id")? == i64::from(APPLICATION_ID) {
        let version = number("PRAGMA user_version")?;
        return Ok(if version == SCHEMA_VERSION {
            Contents::Current
        } else {
            Contents::ToBuild
        });
    }
    let empty = number("SELECT count(*) FROM sqlite_master")? == 0;
    let unmarked = number("PRAGMA application_id")? == 0;
    Ok(if empty || (unmarked && has_unmarked_tables(connection)?) {
        Contents::ToBuild
    } else {
        Contents::Foreign
    })
}

/// Whether the tables are exactly `UNMARKED_TABLES`.
fn has_unmarked_tables(connection: &Connection) -> rusqlite::Result<bool> {
    let names = |sql: &str, table: &[&str]| -> rusqlite::Result<Vec<String>> {
        let mut statement = connection.prepare(sql)?;
        let names = statement.query_map(params_from_iter(table), |row| row.get(0))?;
        names.collect()
    };
    let tables = names(
        "SELECT name FROM sqlite_master
         WHERE type = 'table' AND substr(name, 1, 7) <> 'sqlite_' ORDER BY name",
        &[],
    )?;
    if !tables
        .iter()
        .eq(UNMARKED_TABLES.iter().map(|(name, _)| name))
    {
        return Ok(false);
    }
    for (table, columns) in UNMARKED_TABLES {
        let found = names(
            "SELECT name FROM pragma_table_info(?1) ORDER BY cid",
            &[table],
        )?;
        if !found.iter().eq(columns) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Creates the tables. Those of an index of another version are dropped first:
/// they only cache what a scan reads again, unlike `flags`, which is the user's.
/// Returns whether anything had to be done.
fn prepare(connection: &Connection) -> Result<bool, IndexError> {
    let transaction = connection.unchecked_transaction()?;
    match contents(&transaction)? {
        Contents::Current => return Ok(false),
        Contents::Foreign => return Err(IndexError::NotAnIndex),
        Contents::ToBuild => drop(transaction),
    }
    // Locked before looking again: another process may be doing the same.
    let transaction = Transaction::new_unchecked(connection, TransactionBehavior::Immediate)?;
    match contents(&transaction)? {
        Contents::Current => return Ok(false),
        Contents::Foreign => return Err(IndexError::NotAnIndex),
        Contents::ToBuild => {}
    }
    transaction.execute_batch("DROP TABLE IF EXISTS files; DROP TABLE IF EXISTS invoices;")?;
    transaction.execute_batch(SCHEMA)?;
    transaction.pragma_update(None, "application_id", APPLICATION_ID)?;
    transaction.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    transaction.commit()?;
    Ok(true)
}

/// SQLite does not wait on its own for the lock that the change of mode takes,
/// which another process opening a new index at the same time may hold.
pub(crate) fn use_write_ahead_log(connection: &Connection) -> rusqlite::Result<()> {
    let start = Instant::now();
    loop {
        match connection.pragma_update(None, "journal_mode", "WAL") {
            Err(error)
                if error.sqlite_error_code() == Some(ErrorCode::DatabaseBusy)
                    && start.elapsed() < BUSY_TIMEOUT =>
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            result => return result,
        }
    }
}

/// A row made of `ROW_COLUMNS`.
fn read_row(row: &rusqlite::Row) -> rusqlite::Result<Row> {
    let party = |first: usize| -> rusqlite::Result<Arc<Party>> {
        Ok(Arc::new(Party {
            name: row.get(first)?,
            vat_id: row.get(first + 1)?,
            tax_code: row.get(first + 2)?,
        }))
    };
    let path: Option<String> = row.get(1)?;
    let format = match row.get::<_, String>(4)?.as_str() {
        "semplificata" => DocFormat::Semplificata,
        _ => DocFormat::Ordinaria,
    };
    let date: Option<String> = row.get(7)?;
    Ok(Row {
        content_hash: row.get(0)?,
        path: path.unwrap_or_default().into(),
        summary: InvoiceSummary {
            body_index: row.get(2)?,
            body_count: row.get(3)?,
            format,
            doc_type: row.get(5)?,
            number: row.get(6)?,
            date: date.and_then(|d| d.parse().ok()),
            supplier: party(8)?,
            customer: party(11)?,
            causale: row.get(14)?,
            attachment_count: row.get(15)?,
            has_xmldsig: row.get(16)?,
        },
        signed: row.get(17)?,
        timestamped: row.get(18)?,
        from_pec: row.get(19)?,
        flagged: row.get(20)?,
        member_name: row.get(21)?,
    })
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

/// How much text one file on disk may still put in `invoices`, up to
/// `MAX_STORED_TEXT` for all the contents in it.
pub(crate) struct Room(usize);

impl Room {
    pub(crate) fn new() -> Room {
        Room(MAX_STORED_TEXT)
    }

    /// Makes place for the invoices of one content; `false`, taking nothing, if
    /// there is not enough.
    pub(crate) fn take(&mut self, invoices: &[InvoiceSummary]) -> bool {
        let left = invoices.iter().try_fold(self.0, |left, invoice| {
            left.checked_sub(stored_text(invoice))
        });
        if let Some(left) = left {
            self.0 = left;
        }
        left.is_some()
    }
}

/// Bytes of all the texts that `save_invoice` writes, without making the long
/// ones.
fn stored_text(invoice: &InvoiceSummary) -> usize {
    let lower = |text: &str| -> usize {
        let chars = text.chars().flat_map(char::to_lowercase);
        chars.map(char::len_utf8).sum()
    };
    // Each text once in its column and once in `search`, with a separator.
    let twice = |text: &str| text.len() + lower(text) + 1;
    let party = |party: &Party| {
        let codes = [&party.vat_id, &party.tax_code].into_iter().flatten();
        let id = match party.vat_id.as_ref().or(party.tax_code.as_ref()) {
            Some(code) => code.len(),
            None => lower(&party.name),
        };
        twice(&party.name) + codes.map(|code| twice(code)).sum::<usize>() + id
    };
    const HASH: usize = 64;
    const DATE: usize = 10;
    HASH + format_name(invoice.format).len()
        + invoice.doc_type.len()
        + invoice.date.map_or(0, |_| DATE)
        // The first text of `search`, without separator.
        + invoice.number.len()
        + lower(&invoice.number)
        + number_key(&invoice.number).len()
        + party(&invoice.supplier)
        + party(&invoice.customer)
        + invoice.causale.as_deref().map_or(0, twice)
}

fn container_name(container: Container) -> &'static str {
    match container {
        Container::Xml => "xml",
        Container::P7m => "p7m",
        Container::Tsd => "tsd",
        Container::Eml => "eml",
        Container::Msg => "msg",
    }
}

fn format_name(format: DocFormat) -> &'static str {
    match format {
        DocFormat::Ordinaria => "ordinaria",
        DocFormat::Semplificata => "semplificata",
    }
}

/// VAT number, or tax code, or the name in lower case.
fn party_id(party: &Party) -> String {
    party
        .vat_id
        .clone()
        .or_else(|| party.tax_code.clone())
        .unwrap_or_else(|| party.name.to_lowercase())
}

/// Text that sorts as the number does when its digits are read as numbers and
/// case is ignored: "FT 2" before "ft 10".
fn number_key(number: &str) -> String {
    /// Digits a run is padded to: the longest number allowed by the format.
    const WIDTH: usize = 20;
    let mut key = String::new();
    let mut rest = number;
    while !rest.is_empty() {
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let (run, after) = rest.split_at(digits);
        if !run.is_empty() {
            key.extend(std::iter::repeat_n('0', WIDTH.saturating_sub(run.len())));
            key.push_str(run);
        }
        let (text, after) = after.split_at(
            after
                .find(|c: char| c.is_ascii_digit())
                .unwrap_or(after.len()),
        );
        key.push_str(&text.to_lowercase());
        rest = after;
    }
    key
}

/// What the text filter looks into, in lower case.
fn search_text(invoice: &InvoiceSummary) -> String {
    let parties = [&*invoice.supplier, &*invoice.customer];
    let mut parts = vec![invoice.number.as_str()];
    for party in parties {
        parts.push(&party.name);
        parts.extend(party.vat_id.as_deref());
        parts.extend(party.tax_code.as_deref());
    }
    parts.extend(invoice.causale.as_deref());
    parts.join("\n").to_lowercase()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn number_keys() {
        let zeros = |n| "0".repeat(n);
        assert_eq!(number_key(""), "");
        assert_eq!(number_key("Ft È"), "ft è");
        assert_eq!(
            number_key("FT 07/B2"),
            format!("ft {}7/b{}2", zeros(19), zeros(19))
        );
        // Longer than allowed: kept whole.
        assert_eq!(number_key(&"9".repeat(30)), "9".repeat(30));
    }

    #[test]
    fn the_size_of_the_stored_text_is_exact() {
        // A real file: the name of an in-memory database is not a valid path on Windows.
        let dir = tempfile::tempdir().unwrap();
        let index = Index::open(&dir.path().join("index.sqlite")).unwrap();
        let party = |name: &str, vat_id: Option<&str>, tax_code: Option<&str>| {
            Arc::new(Party {
                name: name.to_owned(),
                vat_id: vat_id.map(str::to_owned),
                tax_code: tax_code.map(str::to_owned),
            })
        };
        let full = InvoiceSummary {
            body_index: 0,
            body_count: 2,
            format: DocFormat::Semplificata,
            doc_type: "TD07".to_owned(),
            number: "7/È".to_owned(),
            date: "2026-03-15".parse().ok(),
            supplier: party("ΣΑΣ", Some("IT1"), Some("CF")),
            // Longer in lower case.
            customer: party("ȺİSTANBUL", None, None),
            causale: Some("Prima €".to_owned()),
            attachment_count: 0,
            has_xmldsig: false,
        };
        let bare = InvoiceSummary {
            body_index: 1,
            format: DocFormat::Ordinaria,
            doc_type: String::new(),
            number: String::new(),
            date: None,
            supplier: party("", None, None),
            customer: party("", None, Some("CF")),
            causale: None,
            ..full.clone()
        };
        for invoice in [&full, &bare] {
            index
                .save_invoice(&"0".repeat(64), invoice, false, false)
                .unwrap();
        }

        let columns = [
            "content_hash",
            "format",
            "doc_type",
            "number",
            "number_key",
            "date",
            "supplier_name",
            "supplier_id",
            "supplier_vat_id",
            "supplier_tax_code",
            "customer_name",
            "customer_id",
            "customer_vat_id",
            "customer_tax_code",
            "causale",
            "search",
        ];
        let sizes = columns.map(|c| format!("ifnull(octet_length({c}), 0)"));
        let sql = format!(
            "SELECT {} FROM invoices ORDER BY body_index",
            sizes.join(" + ")
        );
        let mut statement = index.connection.prepare(&sql).unwrap();
        let stored = statement.query_map([], |row| row.get(0)).unwrap();
        let stored: Vec<i64> = stored.map(Result::unwrap).collect();
        assert_eq!(
            stored,
            [&full, &bare].map(|invoice| stored_text(invoice) as i64)
        );
    }
}
