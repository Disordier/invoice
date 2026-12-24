//! The passwords of the mailboxes, which are kept only by the keychain of the
//! system.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Mutex, MutexGuard, PoisonError};

use keyring::{Entry, Error};
use zeroize::{Zeroize, Zeroizing};

/// The name under which the passwords are in the keychain.
const SERVICE: &str = "invoice-pec";

/// A password. It is not printed, and it is erased from memory when dropped.
pub struct Password(String);

impl Password {
    pub fn new(password: String) -> Password {
        Password(password)
    }

    /// The password itself, for the server or the keychain: never for a log or a
    /// message.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password(…)")
    }
}

impl Drop for Password {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

/// Where the passwords are, by the number of the mailbox.
pub trait Secrets: Send + Sync {
    /// `None` if the mailbox has no password.
    fn get(&self, mailbox: i64) -> Result<Option<Password>, SecretError>;
    fn set(&self, mailbox: i64, password: &Password) -> Result<(), SecretError>;
    /// Does nothing if the mailbox has no password.
    fn delete(&self, mailbox: i64) -> Result<(), SecretError>;
}

/// Why the keychain did not do what was asked. Nothing of the error of the
/// system is kept: it could quote what was being written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SecretError {
    /// There is no keychain, or it does not answer.
    #[error("il portachiavi del sistema non è disponibile")]
    Unavailable,
    /// The keychain is locked, or does not take or give the password.
    #[error("il portachiavi del sistema ha rifiutato l'operazione")]
    Refused,
}

/// The keychain of the system: Keychain on macOS, the Credential Manager on
/// Windows, the Secret Service elsewhere. It is looked for at the first use, and
/// if it is not found there it stays unavailable until the program is restarted.
pub fn system_secrets() -> Box<dyn Secrets> {
    Box::new(SystemSecrets)
}

struct SystemSecrets;

fn entry(mailbox: i64) -> Result<Entry, SecretError> {
    Entry::new(SERVICE, &format!("casella-{mailbox}")).map_err(secret_error)
}

fn secret_error(error: Error) -> SecretError {
    match error {
        Error::NoDefaultStore | Error::PlatformFailure(_) => SecretError::Unavailable,
        // What was read, if it is not text, is the password all the same.
        Error::BadEncoding(bytes) | Error::BadDataFormat(bytes, _) => {
            drop(Zeroizing::new(bytes));
            SecretError::Refused
        }
        _ => SecretError::Refused,
    }
}

impl Secrets for SystemSecrets {
    fn get(&self, mailbox: i64) -> Result<Option<Password>, SecretError> {
        match entry(mailbox)?.get_password() {
            Ok(password) => Ok(Some(Password(password))),
            Err(Error::NoEntry) => Ok(None),
            Err(error) => Err(secret_error(error)),
        }
    }

    fn set(&self, mailbox: i64, password: &Password) -> Result<(), SecretError> {
        let entry = entry(mailbox)?;
        entry.set_password(password.expose()).map_err(secret_error)
    }

    fn delete(&self, mailbox: i64) -> Result<(), SecretError> {
        match entry(mailbox)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(error) => Err(secret_error(error)),
        }
    }
}

/// Passwords kept in memory, for the tests.
#[doc(hidden)]
#[derive(Default)]
pub struct MemorySecrets(Mutex<HashMap<i64, Password>>);

impl MemorySecrets {
    fn passwords(&self) -> MutexGuard<'_, HashMap<i64, Password>> {
        // Each change is a single call: a panic cannot leave it half done.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Secrets for MemorySecrets {
    fn get(&self, mailbox: i64) -> Result<Option<Password>, SecretError> {
        let passwords = self.passwords();
        let password = passwords.get(&mailbox);
        Ok(password.map(|password| Password(password.0.clone())))
    }

    fn set(&self, mailbox: i64, password: &Password) -> Result<(), SecretError> {
        let password = Password(password.0.clone());
        self.passwords().insert(mailbox, password);
        Ok(())
    }

    fn delete(&self, mailbox: i64) -> Result<(), SecretError> {
        self.passwords().remove(&mailbox);
        Ok(())
    }
}
