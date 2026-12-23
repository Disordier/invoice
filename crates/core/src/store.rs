//! What the application keeps from one run to the next: its settings and the
//! stylesheets that the user has imported. Unlike the index, nothing here can be
//! rebuilt, so nothing is ever dropped.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use crate::attachments::{safe_file_name, seen};
use crate::index::{
    BUSY_TIMEOUT, Found, IndexError, Registration, look_at, open_databases, open_to_identify,
    use_write_ahead_log,
};
use crate::render::{RenderError, stylesheet_text, validate_stylesheet};

/// Marks a database as a store of ours ("FPAs"); never to be changed.
const APPLICATION_ID: i32 = 0x4650_4173;

/// Largest stylesheet file that can be imported.
pub const MAX_STYLESHEET: usize = 1024 * 1024;

/// Longest name of a stylesheet, in characters, its number included.
const MAX_STYLESHEET_NAME: usize = 80;

// The ids are never reused: a setting may still name a removed stylesheet.
const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS stylesheets (
        id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE,
        content TEXT NOT NULL, added INTEGER NOT NULL);
";

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("errore nell'archivio delle impostazioni")]
    Database(#[from] rusqlite::Error),
    /// The folder for the store cannot be found or created.
    #[error("la cartella dei dati dell'utente non è disponibile")]
    DataFolder(#[source] io::Error),
    /// The file belongs to something else. It has not been modified.
    #[error("il file indicato non è l'archivio delle impostazioni")]
    NotAStore,
    #[error("il foglio di stile supera 1 MB")]
    TooLarge,
    /// The file is not a stylesheet that can be used.
    #[error(transparent)]
    Invalid(RenderError),
    /// A stylesheet with the same content is there, with this name.
    #[error("il foglio di stile è già importato con il nome «{0}»")]
    Duplicate(String),
}

/// A stylesheet imported by the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredStylesheet {
    pub id: i64,
    /// Unique also regardless of case, and without the extension of the file.
    pub name: String,
}

pub struct Store {
    path: PathBuf,
    // Dropped in this order.
    connection: Connection,
    _registration: Option<Registration>,
}

impl Store {
    /// Opens the database, creating it and its tables when missing. A file that
    /// is something else is refused and not modified, as by
    /// [`Index::open`](crate::Index::open).
    pub fn open(path: &Path) -> Result<Store, StoreError> {
        // Held until the end, or another thread could open it after the check.
        let mut open = open_databases();
        let known = fs::canonicalize(path).is_ok_and(|path| open.contains(&path));
        if !known {
            let found = look_at(path, APPLICATION_ID).map_err(|error| match error {
                IndexError::Database(error) => StoreError::Database(error),
                _ => StoreError::NotAStore,
            })?;
            if let Found::Unknown { logged } = found {
                let connection = open_to_identify(path, logged)?;
                let transaction = connection.unchecked_transaction()?;
                is_built(&transaction)?;
            }
        }
        let connection = Connection::open(path)?;
        connection.busy_timeout(BUSY_TIMEOUT)?;
        let built = prepare(&connection)?;
        // Not before: this too writes to the file.
        use_write_ahead_log(&connection)?;
        if built {
            // Brings the application id from the log to the file, where
            // `look_at` reads it.
            connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        }
        let canonical = fs::canonicalize(path).ok();
        open.extend(canonical.clone());
        Ok(Store {
            path: path.to_owned(),
            connection,
            _registration: canonical.map(Registration),
        })
    }

    /// The database, as it was given to [`Store::open`]. The rest of the
    /// application's data is beside it.
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn get(&self, key: &str) -> Result<Option<String>, StoreError> {
        let sql = "SELECT value FROM settings WHERE key = ?1";
        let value = self.connection.query_row(sql, [key], |row| row.get(0));
        Ok(value.optional()?)
    }

    pub fn set(&self, key: &str, value: &str) -> Result<(), StoreError> {
        let sql = "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)";
        self.connection.execute(sql, [key, value])?;
        Ok(())
    }

    /// Every setting that has a value.
    pub fn all(&self) -> Result<BTreeMap<String, String>, StoreError> {
        let mut statement = self.connection.prepare("SELECT key, value FROM settings")?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Does nothing if the setting has no value.
    pub fn remove(&self, key: &str) -> Result<(), StoreError> {
        let sql = "DELETE FROM settings WHERE key = ?1";
        self.connection.execute(sql, [key])?;
        Ok(())
    }

    /// Puts in place of the settings what `change` makes of them, all of it or
    /// nothing; the stylesheets stay.
    pub fn reset(
        &self,
        change: impl FnOnce(BTreeMap<String, String>) -> BTreeMap<String, String>,
    ) -> Result<(), StoreError> {
        let behavior = TransactionBehavior::Immediate;
        let transaction = Transaction::new_unchecked(&self.connection, behavior)?;
        let settings = change(self.all()?);
        transaction.execute("DELETE FROM settings", [])?;
        for (key, value) in &settings {
            self.set(key, value)?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// The imported stylesheets, by name.
    pub fn stylesheets(&self) -> Result<Vec<StoredStylesheet>, StoreError> {
        let mut statement = self
            .connection
            .prepare("SELECT id, name FROM stylesheets ORDER BY name COLLATE NOCASE, id")?;
        let rows = statement.query_map([], |row| {
            Ok(StoredStylesheet {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Imports the stylesheet file with content `xsl`, of at most 1 MB, after
    /// checking that it can be used. `name` is the name of the file: it is made
    /// safe, loses its extension, is shortened and gets a number if another has
    /// it already. A content that is there already is refused.
    pub fn add_stylesheet(&self, name: &str, xsl: &[u8]) -> Result<StoredStylesheet, StoreError> {
        if xsl.len() > MAX_STYLESHEET {
            return Err(StoreError::TooLarge);
        }
        let text = stylesheet_text(xsl).map_err(StoreError::Invalid)?;
        validate_stylesheet(text.as_bytes()).map_err(StoreError::Invalid)?;

        let base = visible_name(name);
        // Another process must not take the name between the search and the insert.
        let behavior = TransactionBehavior::Immediate;
        let transaction = Transaction::new_unchecked(&self.connection, behavior)?;
        let sql = "SELECT name FROM stylesheets WHERE content = ?1";
        let same = transaction.query_row(sql, [&text], |row| row.get(0));
        if let Some(name) = same.optional()? {
            return Err(StoreError::Duplicate(name));
        }
        let taken: Vec<String> = transaction
            .prepare("SELECT name FROM stylesheets")?
            .query_map([], |row| row.get::<_, String>(0))?
            .map(|name| name.map(|name| name.to_lowercase()))
            .collect::<Result<_, _>>()?;
        let mut name = shortened(&base, "");
        let mut number = 1;
        while taken.contains(&name.to_lowercase()) {
            number += 1;
            name = shortened(&base, &format!(" ({number})"));
        }
        transaction.execute(
            "INSERT INTO stylesheets (name, content, added) VALUES (?1, ?2, unixepoch())",
            params![name, text],
        )?;
        let id = transaction.last_insert_rowid();
        transaction.commit()?;
        Ok(StoredStylesheet { id, name })
    }

    /// The text of a stylesheet, for [`View::Custom`](crate::View::Custom).
    pub fn stylesheet(&self, id: i64) -> Result<Option<Arc<str>>, StoreError> {
        let sql = "SELECT content FROM stylesheets WHERE id = ?1";
        let text = self
            .connection
            .query_row(sql, [id], |row| row.get::<_, String>(0));
        Ok(text.optional()?.map(Arc::from))
    }

    /// Does nothing if there is no such stylesheet.
    pub fn remove_stylesheet(&self, id: i64) -> Result<(), StoreError> {
        self.connection
            .execute("DELETE FROM stylesheets WHERE id = ?1", [id])?;
        Ok(())
    }
}

/// Whether the database is a store already; `false` if it is empty and can
/// become one. Fails for anything else, which must not be written to. Must run in
/// a transaction: it takes several queries.
fn is_built(connection: &Connection) -> Result<bool, StoreError> {
    let number = |sql| connection.query_row(sql, [], |row| row.get::<_, i64>(0));
    let application_id = number("PRAGMA application_id")?;
    if application_id == i64::from(APPLICATION_ID) {
        return Ok(true);
    }
    if application_id == 0 && number("SELECT count(*) FROM sqlite_master")? == 0 {
        return Ok(false);
    }
    Err(StoreError::NotAStore)
}

/// Creates the tables of an empty database. Returns whether it had to.
fn prepare(connection: &Connection) -> Result<bool, StoreError> {
    if is_built(&*connection.unchecked_transaction()?)? {
        return Ok(false);
    }
    // Locked before looking again: another process may be doing the same.
    let transaction = Transaction::new_unchecked(connection, TransactionBehavior::Immediate)?;
    if is_built(&transaction)? {
        return Ok(false);
    }
    transaction.execute_batch(SCHEMA)?;
    transaction.pragma_update(None, "application_id", APPLICATION_ID)?;
    transaction.commit()?;
    Ok(true)
}

/// `name` followed by `tail`, with as much of `name` as fits.
fn shortened(name: &str, tail: &str) -> String {
    let room = MAX_STYLESHEET_NAME - tail.chars().count();
    let kept: String = name.chars().take(room).collect();
    format!("{}{tail}", kept.trim_end())
}

/// The name to show for the stylesheet file called `file_name`.
fn visible_name(file_name: &str) -> String {
    // What `safe_file_name` answers when nothing is left, which here is said
    // otherwise. No attachment has this index.
    let clean = |name: &str| {
        let safe = safe_file_name(name, None, u32::MAX);
        (safe != safe_file_name("", None, u32::MAX)).then_some(safe)
    };
    // What cannot be seen goes first: it would hide where the extension is, or
    // that nothing is left without it.
    let seen = seen(file_name);
    let seen = seen.trim_end();
    let stem = seen.rsplit_once('.').filter(|(_, extension)| {
        extension.eq_ignore_ascii_case("xsl") || extension.eq_ignore_ascii_case("xslt")
    });
    clean(stem.map_or(seen, |(stem, _)| stem)).unwrap_or_else(|| "foglio".into())
}
