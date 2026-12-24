//! The certified-mail (PEC) mailboxes from which invoices are downloaded. They
//! are kept by the [`Store`](crate::Store), their passwords by the system.

mod connection;
mod imap;
mod response;
mod sdi;
mod secrets;

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use crate::attachments::safe_file_name;
use crate::index::{Index, IndexError};
use crate::save::{is_written, remove_leftovers, write_new_file};
use crate::scan::content_hash;
use crate::store::{Store, StoreError};
use connection::{Limits, Stream, open_tls};
use imap::{Body, Client, Folder, Head};
use sdi::Invoice;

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

/// Why nothing, or not everything, was downloaded. The messages are for the user
/// and never say the server, the user of the mailbox, or what the server said.
#[derive(Debug, thiserror::Error)]
pub enum PecError {
    /// The server cannot be reached, does not answer in time, or has closed the
    /// connection.
    #[error("la connessione con il server della casella non è riuscita o si è interrotta")]
    Connection,
    #[error("il certificato del server della casella non è valido: la connessione non è sicura")]
    Certificate,
    #[error("il server della casella ha rifiutato l'utente o la password")]
    Login,
    /// It refuses everybody, or this user, only for now; or it lets the user in
    /// and then gives none of the messages.
    #[error("il server della casella non è disponibile in questo momento")]
    Unavailable,
    #[error("la cartella indicata non esiste nella casella o non si può aprire")]
    Folder,
    #[error(transparent)]
    Keychain(#[from] SecretError),
    /// The server does not follow the protocol, or refuses what it should not.
    #[error("il server della casella ha dato una risposta non prevista")]
    Protocol,
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Index(#[from] IndexError),
    /// `PEC`, or the folder of the mailbox in it, is a link or a file: what is
    /// downloaded would not be in the work folder.
    #[error(
        "la cartella «PEC» della cartella di lavoro, o quella della casella al suo interno, \
         non è una cartella normale: non vi si può scaricare"
    )]
    DownloadFolder,
    /// In the work folder.
    #[error("non è stato possibile scrivere nella cartella di lavoro")]
    Io(#[from] io::Error),
}

/// What a download did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FetchReport {
    /// Invoices written to the work folder.
    pub saved: u64,
    /// Invoices that were in the work folder already.
    pub already_there: u64,
    /// Messages given up: PEC envelopes that are too large, that the server did
    /// not deliver or that could not be read, wholly or in part, and messages of
    /// which the server would not say whether they are.
    pub skipped: u64,
    /// It was asked to stop, or the mailbox was changed or removed meanwhile.
    pub interrupted: bool,
}

/// Messages, not invoices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FetchProgress {
    pub done: u64,
    pub total: u64,
}

/// Why a download does not go on.
#[derive(Debug)]
enum Halt {
    /// It was asked to stop.
    Stopped,
    Failed(PecError),
}

impl<E: Into<PecError>> From<E> for Halt {
    fn from(error: E) -> Halt {
        Halt::Failed(error.into())
    }
}

/// How many messages are looked at together.
const BLOCK: usize = 50;

/// After so many messages given up because of the server, with none delivered in
/// between, the fault is not of the messages: going on would skip them all, and
/// log in again for each.
const MAX_GIVEN_UP: u32 = 5;

/// How many messages the folder has: logs in, opens it for reading only, logs
/// out.
pub fn test_connection(mailbox: &Mailbox, password: &Password) -> Result<u32, PecError> {
    let limits = Limits::default();
    test_through(&tls_to(mailbox, &limits), limits, mailbox, password)
}

/// Downloads to the work folder the invoices of the messages that have not been
/// dealt with yet.
///
/// They go to `PEC/<name of the mailbox>/`, with their metadata. The mailbox is
/// only read. `stop` is asked before each message and, at least every second,
/// while the server is waited for; `on_progress` is called at the
/// start, if there are messages, and after each. How far the download has arrived
/// is kept in `store` after each message, once its files are on the disk: also
/// after an error, the next download goes on from there.
///
/// A message that the server will not give is skipped; after several with none
/// delivered in between this fails with [`PecError::Unavailable`], and the next
/// download starts again from the first of them.
///
/// `index` tells which invoices the work folder has. It is not updated: that is
/// for a scan, to be done also after an error.
#[allow(clippy::too_many_arguments)]
pub fn fetch(
    mailbox: &Mailbox,
    password: &Password,
    work_folder: &Path,
    index: &Index,
    store: &Store,
    stop: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(FetchProgress),
) -> Result<FetchReport, PecError> {
    let limits = Limits::default();
    fetch_through(
        &tls_to(mailbox, &limits),
        limits,
        mailbox,
        password,
        work_folder,
        index,
        store,
        stop,
        on_progress,
    )
}

/// The way to the server without TLS, for the tests of this and of the other
/// crates, which have a server on this same computer. It is not in the programs:
/// the feature that adds it is enabled only by development dependencies.
#[cfg(feature = "testing")]
#[doc(hidden)]
pub mod testing {
    use super::*;

    pub use super::connection::Limits;

    /// [`test_connection`](super::test_connection) without TLS.
    pub fn test_connection(
        limits: Limits,
        mailbox: &Mailbox,
        password: &Password,
    ) -> Result<u32, PecError> {
        let connect = || connection::open_tcp(&mailbox.host, mailbox.port, &limits);
        test_through(&connect, limits, mailbox, password)
    }

    /// [`fetch`](super::fetch) without TLS.
    #[allow(clippy::too_many_arguments)]
    pub fn fetch(
        limits: Limits,
        mailbox: &Mailbox,
        password: &Password,
        work_folder: &Path,
        index: &Index,
        store: &Store,
        stop: &dyn Fn() -> bool,
        on_progress: &mut dyn FnMut(FetchProgress),
    ) -> Result<FetchReport, PecError> {
        fetch_through(
            &|| connection::open_tcp(&mailbox.host, mailbox.port, &limits),
            limits,
            mailbox,
            password,
            work_folder,
            index,
            store,
            stop,
            on_progress,
        )
    }
}

/// How to connect to a server.
type Connect<'a, S> = dyn Fn() -> Result<S, PecError> + 'a;

fn tls_to(
    mailbox: &Mailbox,
    limits: &Limits,
) -> impl Fn() -> Result<connection::TlsStream, PecError> {
    || open_tls(&mailbox.host, mailbox.port, limits)
}

/// Connects, logs in and opens the folder of a mailbox.
fn enter<'a, S: Stream>(
    connect: &Connect<S>,
    limits: Limits,
    mailbox: &Mailbox,
    password: &Password,
    stop: &'a dyn Fn() -> bool,
) -> Result<(Client<'a, S>, Folder), Halt> {
    let mut client = Client::log_in(connect()?, limits, &mailbox.user, password, stop)?;
    let folder = client.examine(&mailbox.folder)?;
    Ok((client, folder))
}

fn test_through<S: Stream>(
    connect: &Connect<S>,
    limits: Limits,
    mailbox: &Mailbox,
    password: &Password,
) -> Result<u32, PecError> {
    match enter(connect, limits, mailbox, password, &|| false) {
        Ok((client, folder)) => {
            client.log_out();
            Ok(folder.messages)
        }
        Err(Halt::Failed(error)) => Err(error),
        // Nobody asks it to.
        Err(Halt::Stopped) => Err(PecError::Connection),
    }
}

#[allow(clippy::too_many_arguments)]
fn fetch_through<S: Stream>(
    connect: &Connect<S>,
    limits: Limits,
    mailbox: &Mailbox,
    password: &Password,
    work_folder: &Path,
    index: &Index,
    store: &Store,
    stop: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(FetchProgress),
) -> Result<FetchReport, PecError> {
    Download {
        connect,
        limits,
        mailbox,
        password,
        work_folder,
        index,
        store,
        stop,
        on_progress,
        report: FetchReport::default(),
        found: HashSet::new(),
        given_up: 0,
        unsaved: None,
    }
    .run()
}

/// A download while it runs.
struct Download<'a, S> {
    connect: &'a Connect<'a, S>,
    limits: Limits,
    mailbox: &'a Mailbox,
    password: &'a Password,
    work_folder: &'a Path,
    index: &'a Index,
    store: &'a Store,
    stop: &'a dyn Fn() -> bool,
    on_progress: &'a mut dyn FnMut(FetchProgress),
    report: FetchReport,
    /// The contents that this download has met, which the index may not have.
    found: HashSet<String>,
    /// How many messages have been given up since the last delivered.
    given_up: u32,
    /// The last message dealt with, if this has not been kept yet.
    unsaved: Option<u32>,
}

impl<'a, S: Stream> Download<'a, S> {
    fn run(mut self) -> Result<FetchReport, PecError> {
        // An unplugged drive must not be taken for an empty folder.
        fs::read_dir(self.work_folder)?;
        // Before asking anything of the server.
        if self.has_folder()? {
            remove_leftovers(&self.folder());
        }
        match self.messages() {
            Ok(()) => {}
            Err(Halt::Stopped) => self.report.interrupted = true,
            Err(Halt::Failed(error)) => return Err(error),
        }
        Ok(self.report)
    }

    fn messages(&mut self) -> Result<(), Halt> {
        let (mut client, folder) = self.enter()?;
        let before = self.store.pec_progress(self.mailbox.id, self.work_folder)?;
        let last = before
            .filter(|before| before.uid_validity == folder.uid_validity)
            .map_or(0, |before| before.last_uid);
        let uids = client.uids_after(last)?;

        let total = uids.len() as u64;
        if total > 0 {
            (self.on_progress)(FetchProgress { done: 0, total });
        }
        let mut client = Some(client);
        let mut done = 0;
        let mut result = Ok(());
        for block in uids.chunks(BLOCK) {
            result = self.block(&mut client, folder, block, &mut done, total);
            // Those given up last are passed over only at the end of them all.
            let mut saved = Ok(());
            if self.given_up == 0 || result.is_ok() && done == total {
                saved = self.save_progress(folder);
            }
            // What stopped the messages comes first.
            result = result.and(saved.map_err(Halt::from));
            if result.is_err() || self.report.interrupted {
                break;
            }
        }
        if let Some(client) = client
            && !matches!(result, Err(Halt::Failed(_)))
        {
            client.log_out();
        }
        result
    }

    fn enter(&self) -> Result<(Client<'a, S>, Folder), Halt> {
        enter(
            self.connect,
            self.limits,
            self.mailbox,
            self.password,
            self.stop,
        )
    }

    /// Deals with some messages. `client` is `None` when another connection is
    /// needed.
    fn block(
        &mut self,
        client: &mut Option<Client<'a, S>>,
        folder: Folder,
        uids: &[u32],
        done: &mut u64,
        total: u64,
    ) -> Result<(), Halt> {
        self.check_stop()?;
        // Without them, each message is asked about alone.
        let heads = self.connected(client, folder)?.heads(uids)?;
        for &uid in uids {
            let head = heads.as_ref().map(|heads| heads.get(&uid).copied());
            let handled = self.message(client, folder, uid, head)?;
            self.take_note(folder, uid, handled)?;
            if self.report.interrupted {
                return Ok(());
            }
            *done += 1;
            (self.on_progress)(FetchProgress { done: *done, total });
        }
        Ok(())
    }

    /// Counts the messages given up one after the other, and keeps the progress.
    /// While there are some it stays before the first: whether they are to be
    /// passed over is known only when another is delivered, or none is left.
    fn take_note(&mut self, folder: Folder, uid: u32, handled: Handled) -> Result<(), Halt> {
        match handled {
            Handled::Delivered => self.given_up = 0,
            Handled::Passed | Handled::Unfit => {}
            Handled::GivenUp => {
                if self.given_up == 0 {
                    self.save_progress(folder)?;
                }
                self.given_up += 1;
                if self.given_up == MAX_GIVEN_UP {
                    return Err(PecError::Unavailable.into());
                }
            }
        }
        self.unsaved = Some(uid);
        // The messages of no interest are kept together: they can be thousands.
        if self.given_up == 0 && !matches!(handled, Handled::Passed) {
            self.save_progress(folder)?;
        }
        Ok(())
    }

    fn check_stop(&self) -> Result<(), Halt> {
        match (self.stop)() {
            true => Err(Halt::Stopped),
            false => Ok(()),
        }
    }

    /// Deals with a message. `head` is `None` if it has still to be asked for,
    /// and `Some(None)` if the server has said nothing of the message.
    fn message(
        &mut self,
        client: &mut Option<Client<'a, S>>,
        folder: Folder,
        uid: u32,
        head: Option<Option<Head>>,
    ) -> Result<Handled, Halt> {
        self.check_stop()?;
        let head = match head {
            Some(head) => head,
            None => self.head(client, folder, uid)?,
        };
        let Some(head) = head else {
            self.report.skipped += 1;
            return Ok(Handled::GivenUp);
        };
        if !head.envelope {
            return Ok(Handled::Passed);
        }
        if head.size > self.limits.message {
            self.report.skipped += 1;
            return Ok(Handled::Unfit);
        }
        let Some(body) = self.body(client, folder, uid)? else {
            self.report.skipped += 1;
            return Ok(Handled::GivenUp);
        };
        let Ok(delivery) = sdi::delivery(&body) else {
            self.report.skipped += 1;
            return Ok(Handled::Unfit);
        };
        drop(body);
        for invoice in &delivery.invoices {
            if self.save(invoice)? {
                self.report.saved += 1;
            } else {
                self.report.already_there += 1;
            }
        }
        if delivery.unreadable {
            self.report.skipped += 1;
            return Ok(Handled::Unfit);
        }
        Ok(Handled::Delivered)
    }

    /// Asks about a message alone, twice if the first time is of no use; `None`
    /// if the second is not either, or if the server says nothing of it.
    fn head(
        &self,
        client: &mut Option<Client<'a, S>>,
        folder: Folder,
        uid: u32,
    ) -> Result<Option<Head>, Halt> {
        for attempt in 0..2 {
            if attempt > 0 {
                leave(client);
            }
            if let Some(heads) = self.connected(client, folder)?.heads(&[uid])? {
                return Ok(heads.get(&uid).copied());
            }
        }
        Ok(None)
    }

    /// Downloads a message, trying again on a new connection if the server
    /// refuses: it may be a passing fault. `None` if it cannot be had.
    fn body(
        &self,
        client: &mut Option<Client<'a, S>>,
        folder: Folder,
        uid: u32,
    ) -> Result<Option<Vec<u8>>, Halt> {
        for attempt in 0..2 {
            if attempt > 0 {
                leave(client);
            }
            match self.connected(client, folder)?.body(uid)? {
                Body::Message(message) => return Ok(Some(message)),
                Body::Refused => {}
                Body::Missing | Body::Unreadable => return Ok(None),
            }
        }
        Ok(None)
    }

    /// Keeps which message was dealt with last, if it has not been done yet. The
    /// download is interrupted if the mailbox is no longer the one that it
    /// started with.
    fn save_progress(&mut self, folder: Folder) -> Result<(), PecError> {
        let Some(last_uid) = self.unsaved.take() else {
            return Ok(());
        };
        let progress = Progress {
            uid_validity: folder.uid_validity,
            last_uid,
        };
        let same = self
            .store
            .save_pec_progress(self.mailbox, self.work_folder, progress)?;
        self.report.interrupted |= !same;
        Ok(())
    }

    /// The client, connecting again if needed.
    fn connected<'c>(
        &self,
        client: &'c mut Option<Client<'a, S>>,
        folder: Folder,
    ) -> Result<&'c mut Client<'a, S>, Halt> {
        if !client.as_ref().is_some_and(Client::is_usable) {
            // The old connection is closed before another is opened.
            *client = None;
            let (new, now) = self.enter()?;
            // The UIDs that are being dealt with are of the folder as it was.
            if now.uid_validity != folder.uid_validity {
                return Err(PecError::Protocol.into());
            }
            *client = Some(new);
        }
        // Just put there if it was missing.
        client.as_mut().ok_or(PecError::Connection.into())
    }

    /// Writes an invoice and its metadata; `false` if the work folder has the
    /// invoice already.
    fn save(&mut self, invoice: &Invoice) -> Result<bool, PecError> {
        let Invoice { file, metadata } = invoice;
        let hash = content_hash(&file.bytes);
        if self.found.contains(&hash) || self.index.contains(&hash)? {
            return Ok(false);
        }
        let folder = self.folder();
        let there = self.has_folder()?;
        // A download that ended before it could keep its progress, and that no
        // scan has followed.
        if there && is_written(&folder, &file.name, &file.bytes)? {
            self.found.insert(hash);
            return Ok(false);
        }
        if !there {
            self.create_folder()?;
        }
        // Before the invoice, or if the program ended in between it would be
        // missing for ever.
        let metadata = match metadata {
            Some(metadata) if !is_written(&folder, &metadata.name, &metadata.bytes)? => {
                Some(write(&folder, &metadata.name, &metadata.bytes)?)
            }
            _ => None,
        };
        if let Err(error) = write(&folder, &file.name, &file.bytes) {
            // The metadata are of no use alone.
            if let Some(path) = metadata {
                let _ = fs::remove_file(path);
            }
            return Err(error.into());
        }
        self.found.insert(hash);
        Ok(true)
    }

    /// Where the invoices of the mailbox go: `PEC/<name>`. The store takes only
    /// names that are safe already, but this one may not come from there.
    fn folder(&self) -> PathBuf {
        let name = safe_file_name(&self.mailbox.name, None, 0);
        self.work_folder.join("PEC").join(name)
    }

    /// Whether that folder is there. Fails if it, or `PEC`, is something else.
    fn has_folder(&self) -> Result<bool, PecError> {
        Ok(is_real_folder(&self.work_folder.join("PEC"))? && is_real_folder(&self.folder())?)
    }

    fn create_folder(&self) -> Result<(), PecError> {
        for folder in [self.work_folder.join("PEC"), self.folder()] {
            match fs::create_dir(&folder) {
                Err(error) if error.kind() != ErrorKind::AlreadyExists => return Err(error.into()),
                _ => {}
            }
            // Before going into it.
            is_real_folder(&folder)?;
        }
        Ok(())
    }
}

/// What was done with a message.
#[derive(Clone, Copy)]
enum Handled {
    /// Nothing: it is not a PEC envelope.
    Passed,
    /// The server has delivered the envelope, and what was in it is in the work
    /// folder.
    Delivered,
    /// The envelope is skipped for what it is: too large, or damaged.
    Unfit,
    /// The message is skipped because of the server, which has refused it, not
    /// given it or answered in a way that cannot be read.
    GivenUp,
}

/// Closes a connection that may still be good.
fn leave<S: Stream>(client: &mut Option<Client<S>>) {
    if let Some(client) = client.take() {
        client.log_out();
    }
}

/// Whether there is a folder at `path`. Fails if there is something else, which
/// a link to a folder is: in Windows also a junction, that the standard library
/// tells as a symbolic link, but not a folder kept in a cloud.
fn is_real_folder(path: &Path) -> Result<bool, PecError> {
    match path.symlink_metadata() {
        Ok(metadata) if metadata.is_dir() => Ok(true),
        Ok(_) => Err(PecError::DownloadFolder),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// Writes a new file. The progress, which is kept after it, must not outlive it:
/// its name too must be on the disk, where a folder can be opened to ask so. Not
/// every disk can do it.
fn write(folder: &Path, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    let path = write_new_file(folder, name, bytes)?;
    if cfg!(unix)
        && let Ok(folder) = File::open(folder)
    {
        let _ = folder.sync_all();
    }
    Ok(path)
}
