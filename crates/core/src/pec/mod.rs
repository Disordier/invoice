//! The certified-mail (PEC) mailboxes from which invoices are downloaded. They
//! are kept by the [`Store`](crate::Store), their passwords by the system.

mod secrets;

pub use secrets::{MemorySecrets, Password, SecretError, Secrets, system_secrets};

/// A mailbox as it is kept. The password is not here: see [`Secrets`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mailbox {
    /// Never given to another mailbox.
    pub id: i64,
    /// Unique also regardless of case; it is the name of a folder.
    pub name: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    /// The IMAP folder.
    pub folder: String,
    pub active: bool,
}

/// A mailbox to be added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewMailbox {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub folder: String,
    pub active: bool,
}

/// How far the download of a mailbox has arrived.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// The UIDVALIDITY of the folder: with another one, `last_uid` says nothing.
    pub uid_validity: u32,
    /// The last message that has been dealt with.
    pub last_uid: u32,
}
