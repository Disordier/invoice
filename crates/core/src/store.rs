//! What the application keeps from one run to the next: its settings, the
//! stylesheets that the user has imported, the PEC mailboxes and how far their
//! download has arrived. Unlike the index, nothing here can be rebuilt, so
//! nothing is dropped unless asked for.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use crate::attachments::{is_control_or_bidi, safe_file_name, seen};
use crate::index::{
    BUSY_TIMEOUT, Found, IndexError, Registration, look_at, open_databases, open_to_identify,
    use_write_ahead_log,
};
use crate::pec::{Mailbox, NewMailbox, Progress};
use crate::render::{RenderError, stylesheet_text, validate_stylesheet};

/// Marks a database as a store of ours ("FPAs"); never to be changed.
const APPLICATION_ID: i32 = 0x4650_4173;

/// Largest stylesheet file that can be imported.
pub const MAX_STYLESHEET: usize = 1024 * 1024;

/// Longest name of a stylesheet, in characters, its number included.
const MAX_STYLESHEET_NAME: usize = 80;

/// Longest name of a mailbox, in characters.
const MAX_MAILBOX_NAME: usize = 60;

// The ids are never reused: a setting may still name a removed stylesheet.
const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS stylesheets (
        id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE,
        content TEXT NOT NULL, added INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS mailboxes (
        id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE,
        host TEXT NOT NULL, port INTEGER NOT NULL, user TEXT NOT NULL,
        folder TEXT NOT NULL, active INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS pec_progress (
        mailbox INTEGER NOT NULL, work_folder BLOB NOT NULL,
        uid_validity INTEGER NOT NULL, last_uid INTEGER NOT NULL,
        PRIMARY KEY (mailbox, work_folder));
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
    /// A mailbox has this name already, perhaps with another case.
    #[error("esiste già una casella con il nome «{0}»")]
    DuplicateMailbox(String),
    /// What is wrong with a mailbox, for the user.
    #[error("{0}")]
    InvalidMailbox(&'static str),
    #[error("la casella non esiste")]
    NoSuchMailbox,
}

/// A stylesheet imported by the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredStylesheet {
    pub id: i64,
    /// Unique also regardless of case, and without the extension of the file.
    pub name: String,
}

/// The text of a stylesheet that can be imported.
pub struct CheckedStylesheet(String);

impl CheckedStylesheet {
    /// Checks the stylesheet file with content `xsl`, of at most 1 MB. It can take
    /// long: better not while a [`Store`] is locked.
    pub fn new(xsl: &[u8]) -> Result<CheckedStylesheet, StoreError> {
        if xsl.len() > MAX_STYLESHEET {
            return Err(StoreError::TooLarge);
        }
        let text = stylesheet_text(xsl).map_err(StoreError::Invalid)?;
        validate_stylesheet(text.as_bytes()).map_err(StoreError::Invalid)?;
        Ok(CheckedStylesheet(text))
    }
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
    /// nothing; the stylesheets and the mailboxes stay.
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

    /// Imports the stylesheet file with content `xsl`, as
    /// [`add_checked_stylesheet`](Store::add_checked_stylesheet) does after
    /// [`CheckedStylesheet::new`].
    pub fn add_stylesheet(&self, name: &str, xsl: &[u8]) -> Result<StoredStylesheet, StoreError> {
        self.add_checked_stylesheet(name, &CheckedStylesheet::new(xsl)?)
    }

    /// Imports a stylesheet. `name` is the name of the file: it is made safe,
    /// loses its extension, is shortened and gets a number if another has it
    /// already. A content that is there already is refused.
    pub fn add_checked_stylesheet(
        &self,
        name: &str,
        CheckedStylesheet(text): &CheckedStylesheet,
    ) -> Result<StoredStylesheet, StoreError> {
        let base = visible_name(name);
        // Another process must not take the name between the search and the insert.
        let behavior = TransactionBehavior::Immediate;
        let transaction = Transaction::new_unchecked(&self.connection, behavior)?;
        let sql = "SELECT name FROM stylesheets WHERE content = ?1";
        let same = transaction.query_row(sql, [text], |row| row.get(0));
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

    /// The PEC mailboxes, by name.
    pub fn mailboxes(&self) -> Result<Vec<Mailbox>, StoreError> {
        let mut statement = self.connection.prepare(
            "SELECT id, name, host, port, user, folder, active FROM mailboxes
             ORDER BY name COLLATE NOCASE, id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(Mailbox {
                id: row.get(0)?,
                name: row.get(1)?,
                host: row.get(2)?,
                port: row.get(3)?,
                user: row.get(4)?,
                folder: row.get(5)?,
                active: row.get(6)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Adds a mailbox, after checking its fields.
    pub fn add_mailbox(&self, new: &NewMailbox) -> Result<Mailbox, StoreError> {
        let mut mailbox = Mailbox {
            id: 0,
            name: new.name.clone(),
            host: new.host.clone(),
            port: new.port,
            user: new.user.clone(),
            folder: new.folder.clone(),
            active: new.active,
        };
        check_mailbox(&mailbox)?;
        // Another process must not take the name between the search and the insert.
        let behavior = TransactionBehavior::Immediate;
        let transaction = Transaction::new_unchecked(&self.connection, behavior)?;
        self.check_name_is_free(&mailbox.name, None)?;
        transaction.execute(
            "INSERT INTO mailboxes (name, host, port, user, folder, active)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                mailbox.name,
                mailbox.host,
                mailbox.port,
                mailbox.user,
                mailbox.folder,
                mailbox.active
            ],
        )?;
        mailbox.id = transaction.last_insert_rowid();
        transaction.commit()?;
        Ok(mailbox)
    }

    /// Fails as [`Store::update_mailbox`] would, without writing: for who has
    /// something else to change before it.
    pub fn check_update(&self, mailbox: &Mailbox) -> Result<(), StoreError> {
        check_mailbox(mailbox)?;
        if !self.mailboxes()?.iter().any(|own| own.id == mailbox.id) {
            return Err(StoreError::NoSuchMailbox);
        }
        self.check_name_is_free(&mailbox.name, Some(mailbox.id))
    }

    /// Writes the fields of the mailbox with this `id`. Another server, user or
    /// folder has other messages: the progress of the download is then dropped.
    pub fn update_mailbox(&self, mailbox: &Mailbox) -> Result<(), StoreError> {
        check_mailbox(mailbox)?;
        let behavior = TransactionBehavior::Immediate;
        let transaction = Transaction::new_unchecked(&self.connection, behavior)?;
        let sql = "SELECT host, user, folder FROM mailboxes WHERE id = ?1";
        let before = transaction.query_row(sql, [mailbox.id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        });
        let Some((host, user, folder)) = before.optional()? else {
            return Err(StoreError::NoSuchMailbox);
        };
        self.check_name_is_free(&mailbox.name, Some(mailbox.id))?;
        transaction.execute(
            "UPDATE mailboxes SET name = ?2, host = ?3, port = ?4, user = ?5,
             folder = ?6, active = ?7 WHERE id = ?1",
            params![
                mailbox.id,
                mailbox.name,
                mailbox.host,
                mailbox.port,
                mailbox.user,
                mailbox.folder,
                mailbox.active
            ],
        )?;
        if (&host, &user, &folder) != (&mailbox.host, &mailbox.user, &mailbox.folder) {
            let sql = "DELETE FROM pec_progress WHERE mailbox = ?1";
            transaction.execute(sql, [mailbox.id])?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Removes a mailbox and the progress of its download, not its password nor
    /// what has been downloaded. Does nothing if there is no such mailbox.
    pub fn remove_mailbox(&self, id: i64) -> Result<(), StoreError> {
        let behavior = TransactionBehavior::Immediate;
        let transaction = Transaction::new_unchecked(&self.connection, behavior)?;
        transaction.execute("DELETE FROM pec_progress WHERE mailbox = ?1", [id])?;
        transaction.execute("DELETE FROM mailboxes WHERE id = ?1", [id])?;
        transaction.commit()?;
        Ok(())
    }

    /// How far the download of a mailbox into a work folder has arrived. It holds
    /// only while the UIDVALIDITY of the IMAP folder is the one given with it.
    pub fn pec_progress(
        &self,
        mailbox: i64,
        work_folder: &Path,
    ) -> Result<Option<Progress>, StoreError> {
        let sql = "SELECT uid_validity, last_uid FROM pec_progress
                   WHERE mailbox = ?1 AND work_folder = ?2";
        let key = folder_key(work_folder);
        let progress = self
            .connection
            .query_row(sql, params![mailbox, key], |row| {
                Ok(Progress {
                    uid_validity: row.get(0)?,
                    last_uid: row.get(1)?,
                })
            });
        Ok(progress.optional()?)
    }

    /// Fails with [`StoreError::NoSuchMailbox`] if the mailbox has been removed.
    pub fn set_pec_progress(
        &self,
        mailbox: i64,
        work_folder: &Path,
        progress: Progress,
    ) -> Result<(), StoreError> {
        // One statement: the mailbox cannot go away in between.
        let sql = "INSERT OR REPLACE INTO pec_progress
                   (mailbox, work_folder, uid_validity, last_uid)
                   SELECT id, ?2, ?3, ?4 FROM mailboxes WHERE id = ?1";
        let written = self.connection.execute(
            sql,
            params![
                mailbox,
                folder_key(work_folder),
                progress.uid_validity,
                progress.last_uid
            ],
        )?;
        if written == 0 {
            return Err(StoreError::NoSuchMailbox);
        }
        Ok(())
    }

    /// Like [`Store::set_pec_progress`], for a download that started with
    /// `mailbox` as it is given. Returns `false`, writing nothing, if meanwhile
    /// the mailbox has been removed or has another server, user or folder: the
    /// messages that were dealt with are not those of the mailbox as it is now.
    pub fn save_pec_progress(
        &self,
        mailbox: &Mailbox,
        work_folder: &Path,
        progress: Progress,
    ) -> Result<bool, StoreError> {
        // One statement: the mailbox cannot change between the check and the
        // write.
        let sql = "INSERT OR REPLACE INTO pec_progress
                   (mailbox, work_folder, uid_validity, last_uid)
                   SELECT id, ?2, ?3, ?4 FROM mailboxes
                   WHERE id = ?1 AND host = ?5 AND user = ?6 AND folder = ?7";
        let written = self.connection.execute(
            sql,
            params![
                mailbox.id,
                folder_key(work_folder),
                progress.uid_validity,
                progress.last_uid,
                mailbox.host,
                mailbox.user,
                mailbox.folder
            ],
        )?;
        Ok(written > 0)
    }

    /// Forgets how far the download into a work folder has arrived.
    pub fn clear_pec_progress(&self, mailbox: i64, work_folder: &Path) -> Result<(), StoreError> {
        let sql = "DELETE FROM pec_progress WHERE mailbox = ?1 AND work_folder = ?2";
        let key = folder_key(work_folder);
        self.connection.execute(sql, params![mailbox, key])?;
        Ok(())
    }

    /// Refuses a name that a mailbox other than `own` has, regardless of case.
    fn check_name_is_free(&self, name: &str, own: Option<i64>) -> Result<(), StoreError> {
        // Not by the database, which tells the cases apart beyond ASCII.
        let name = name.to_lowercase();
        let taken = self
            .mailboxes()?
            .into_iter()
            .find(|other| Some(other.id) != own && other.name.to_lowercase() == name);
        match taken {
            Some(other) => Err(StoreError::DuplicateMailbox(other.name)),
            None => Ok(()),
        }
    }
}

/// Whether the fields of a mailbox can be used, its name apart from the others'.
fn check_mailbox(mailbox: &Mailbox) -> Result<(), StoreError> {
    let Mailbox {
        name,
        host,
        port,
        user,
        folder,
        ..
    } = mailbox;
    // A line break would start another command to the server.
    let blank = |text: &str| text.trim().is_empty() || text.chars().any(is_control_or_bidi);
    let problem = if name.trim().is_empty() {
        "manca il nome della casella"
    } else if name.chars().count() > MAX_MAILBOX_NAME {
        "il nome della casella supera i 60 caratteri"
    } else if *name != safe_file_name(name, None, u32::MAX) {
        "il nome della casella non può essere il nome di una cartella"
    } else if blank(host) || host.contains(|c: char| c.is_whitespace() || c == '/') {
        "il server non è valido"
    } else if *port == 0 {
        "la porta non è valida"
    } else if blank(user) {
        "l'utente non è valido"
    } else if blank(folder) {
        "la cartella della casella non è valida"
    } else {
        return Ok(());
    };
    Err(StoreError::InvalidMailbox(problem))
}

/// What tells one work folder from another: its canonical path or, if it cannot
/// be had now, the path as it is.
fn folder_key(work_folder: &Path) -> Vec<u8> {
    let path = fs::canonicalize(work_folder).unwrap_or_else(|_| work_folder.to_owned());
    path.into_os_string().into_encoded_bytes()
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

/// Whether a store has the tables that came after the first ones.
fn is_current(connection: &Connection) -> Result<bool, StoreError> {
    let sql = "SELECT count(*) FROM sqlite_master
               WHERE type = 'table' AND name IN ('mailboxes', 'pec_progress')";
    let tables: i64 = connection.query_row(sql, [], |row| row.get(0))?;
    Ok(tables == 2)
}

/// Creates the tables of an empty database, and those that a store of an earlier
/// version does not have. Returns whether the database has just become a store.
fn prepare(connection: &Connection) -> Result<bool, StoreError> {
    {
        let transaction = connection.unchecked_transaction()?;
        if is_built(&transaction)? && is_current(&transaction)? {
            return Ok(false);
        }
    }
    // Locked before looking again: another process may be doing the same.
    let transaction = Transaction::new_unchecked(connection, TransactionBehavior::Immediate)?;
    let built = is_built(&transaction)?;
    transaction.execute_batch(SCHEMA)?;
    if !built {
        transaction.pragma_update(None, "application_id", APPLICATION_ID)?;
    }
    transaction.commit()?;
    Ok(!built)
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
