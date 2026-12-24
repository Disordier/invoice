//! What is done with the files of the invoices: replaced by an export, shown in
//! their folder, counted and moved to the trash.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Component, Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU32, Ordering};

use invoice_core::{
    EmailFile, ReadError, content_hash, invoice_files, is_email_name, is_invoice,
    read_invoice_file, safe_file_name,
};

use super::dto::{Confirmation, DeleteReport, FileCount, file_name};
use super::{AppError, Backend, Session};
use crate::logging::{log_path, write_to};

/// Why a file stays where it is, for the user. No names in them.
const CHANGED: &str = "Il file è cambiato: non è stato spostato nel cestino.";
const OUTDATED: &str = "Il messaggio è cambiato dopo l'ultimo aggiornamento dell'elenco: \
     non è stato spostato nel cestino. Aggiorna l'elenco e riprova.";
const OUTSIDE: &str = "Il file è fuori dalla cartella di lavoro: non è stato spostato nel cestino.";
const UNREADABLE: &str = "Impossibile leggere il file: non è stato spostato nel cestino.";
const NO_BIN: &str =
    "Il cestino di sistema non è disponibile per questo file, che è rimasto dov'era.";
const NO_INDEX: &str = "Impossibile aggiornare l'elenco delle fatture.";
const FOUND_MEANWHILE: &str =
    "È stata trovata un'altra copia durante l'eliminazione: non è stata spostata nel cestino.";
const SEVERAL_FOUND_MEANWHILE: &str = "Sono state trovate altre copie durante l'eliminazione: \
     non sono state spostate nel cestino.";
const NOT_LISTED: &str =
    "La fattura non è in elenco in questo momento: riprova quando l'aggiornamento è terminato.";

/// Longest path, in bytes, that Windows takes without the verbatim prefix.
const MAX_PLAIN: usize = 259;

/// Where deleted files go.
pub trait Bin: Send + Sync {
    /// Moves one file to the trash, or fails leaving it where it is: nothing is
    /// ever removed for good.
    fn trash(&self, path: &Path) -> io::Result<()>;
}

/// The trash of the system.
pub struct SystemBin;

impl Bin for SystemBin {
    fn trash(&self, path: &Path) -> io::Result<()> {
        // The text of the error names the file: it goes no further.
        system_trash(path).map_err(|_| ErrorKind::Other.into())
    }
}

/// Not through the Finder, which is the default: it needs a permission, and
/// where there is no trash it offers to delete for good.
#[cfg(target_os = "macos")]
fn system_trash(path: &Path) -> Result<(), trash::Error> {
    use trash::macos::{DeleteMethod, TrashContextExtMacos};

    let mut context = trash::TrashContext::new();
    context.set_delete_method(DeleteMethod::NsFileManager);
    context.delete(path)
}

/// On Windows this only ever moves to the Recycle Bin, and elsewhere to the
/// trash of the freedesktop specification: both fail where there is none.
#[cfg(not(target_os = "macos"))]
fn system_trash(path: &Path) -> Result<(), trash::Error> {
    trash::delete(path)
}

/// The name proposed for the export of an invoice file.
pub fn html_name(file_name: &str) -> String {
    let name = safe_file_name(&format!("{file_name}.html"), None, 0);
    // Nothing was left but the extension.
    if name.ends_with(".html") {
        name
    } else {
        "fattura.html".into()
    }
}

/// The file that saving on `chosen` writes: for a link, that which it leads to.
pub(super) fn destination(chosen: &Path) -> Result<PathBuf, AppError> {
    let refused = |message| AppError::new("destinazione", message);
    let is_link = chosen
        .symlink_metadata()
        .is_ok_and(|found| found.is_symlink());
    let target = if is_link {
        fs::canonicalize(chosen)
            .map_err(|_| refused("Il collegamento scelto non porta a nessun file."))?
    } else {
        chosen.to_owned()
    };
    if target.is_dir() {
        return Err(refused("La destinazione scelta è una cartella."));
    }
    Ok(target)
}

/// Puts `bytes` in place of `target`, if it exists, in one step: a failure
/// leaves it as it was.
pub(super) fn replace_file(target: &Path, bytes: &[u8]) -> io::Result<()> {
    static NEXT: AtomicU32 = AtomicU32::new(0);

    let folder = target.parent().ok_or(ErrorKind::InvalidInput)?;
    let (temporary, mut file) = loop {
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = folder.join(format!(".fatture-{}-{number}.tmp", process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => break (path, file),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    };
    let written = keep_permissions(target, &file)
        .and_then(|()| file.write_all(bytes))
        .and_then(|()| file.sync_all());
    // Windows does not rename an open file.
    drop(file);
    let result = written.and_then(|()| fs::rename(&temporary, target));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

/// Gives to a new file the permissions of the one that it is to replace.
#[cfg(unix)]
fn keep_permissions(old: &Path, new: &fs::File) -> io::Result<()> {
    match fs::metadata(old) {
        Ok(found) => new.set_permissions(found.permissions()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// Windows has no modes, and does not replace a file marked as read only.
#[cfg(not(unix))]
fn keep_permissions(_old: &Path, _new: &fs::File) -> io::Result<()> {
    Ok(())
}

/// The path without the `\\?\` that the real paths of Windows begin with, which
/// not every program of the system takes; unchanged if without it the path
/// would name something else.
#[doc(hidden)]
pub fn plain_path(path: &Path) -> PathBuf {
    let Some(rest) = path.to_str().and_then(|text| text.strip_prefix(r"\\?\")) else {
        return path.to_owned();
    };
    let (plain, names) = match rest.strip_prefix(r"UNC\") {
        Some(share) => (format!(r"\\{share}"), share),
        None => match rest.split_once(r":\") {
            Some((drive, names)) if drive.len() == 1 => (rest.to_owned(), names),
            _ => return path.to_owned(),
        },
    };
    let ordinary = |name: &str| {
        let stem = name.split('.').next().unwrap_or_default().trim_end();
        let device = ["CON", "PRN", "AUX", "NUL"]
            .iter()
            .any(|device| stem.eq_ignore_ascii_case(device))
            || stem.len() == 4
                && stem.get(..3).is_some_and(|start| {
                    start.eq_ignore_ascii_case("COM") || start.eq_ignore_ascii_case("LPT")
                })
                && stem.ends_with(|c: char| c.is_ascii_digit());
        !name.is_empty() && !name.ends_with(['.', ' ']) && !device
    };
    if plain.len() > MAX_PLAIN || !names.split('\\').all(ordinary) {
        return path.to_owned();
    }
    plain.into()
}

/// What is now at a path of the index.
#[derive(Debug, PartialEq, Eq)]
enum Found {
    Gone,
    /// A file that still holds some of the contents that were looked for.
    Here {
        /// Its real path.
        path: PathBuf,
        /// All that it holds: a message can have several, and have lost some
        /// of those that were looked for.
        held: BTreeSet<String>,
    },
    /// Something that is not to be touched, and why.
    Refused(&'static str),
}

/// A file on disk and what is in it: itself or, if it is a message, the files
/// attached to it, each with its hash.
struct OnDisk {
    path: PathBuf,
    files: Vec<(String, EmailFile)>,
}

impl OnDisk {
    /// What this file is for who looks for these contents.
    fn found(self, wanted: &BTreeSet<&str>) -> Found {
        let held: BTreeSet<_> = self.files.into_iter().map(|(hash, _)| hash).collect();
        if held.iter().any(|hash| wanted.contains(hash.as_str())) {
            Found::Here {
                path: self.path,
                held,
            }
        } else {
            Found::Refused(CHANGED)
        }
    }

    /// Whether an invoice is attached to it that is not among those `listed` for
    /// it. Receipts and other documents never are, and do not count.
    fn has_unlisted(&self, listed: &[String]) -> bool {
        let mut others = self.files.iter().filter(|(hash, _)| !listed.contains(hash));
        others.any(|(_, file)| is_invoice(&file.name, &file.bytes))
    }
}

/// Looks in a file, or in what is attached to it, for these contents.
fn look(folder: &Path, relative: &Path, wanted: &BTreeSet<&str>) -> Found {
    match open(folder, relative) {
        Ok(on_disk) => on_disk.found(wanted),
        Err(found) => found,
    }
}

/// Reads what is at a path of the index; if it cannot, says why.
fn open(folder: &Path, relative: &Path) -> Result<OnDisk, Found> {
    let mut parts = relative.components();
    if !parts.all(|part| matches!(part, Component::Normal(_))) {
        return Err(Found::Refused(OUTSIDE));
    }
    let path = folder.join(relative);
    match fs::symlink_metadata(&path) {
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            return Err(Found::Gone);
        }
        Err(_) => return Err(Found::Refused(UNREADABLE)),
        // The scan does not follow links: this one was put here afterwards.
        Ok(metadata) if metadata.is_symlink() => return Err(Found::Refused(CHANGED)),
        Ok(_) => {}
    }
    // One of the folders of the path can be a link that leads out.
    let (Ok(real), Ok(root)) = (fs::canonicalize(&path), fs::canonicalize(folder)) else {
        return Err(Found::Refused(UNREADABLE));
    };
    if !real.starts_with(root) {
        return Err(Found::Refused(OUTSIDE));
    }
    if !real.is_file() {
        return Err(Found::Refused(CHANGED));
    }
    match read_invoice_file(&real) {
        Ok(bytes) => {
            // What cannot be read as a message any more holds nothing.
            let files = invoice_files(&file_name(relative), bytes).unwrap_or_default();
            let files = files.into_iter();
            Ok(OnDisk {
                path: real,
                files: files
                    .map(|file| (content_hash(&file.bytes), file))
                    .collect(),
            })
        }
        Err(ReadError::TooLarge) => Err(Found::Refused(CHANGED)),
        Err(ReadError::Io(error)) if error.kind() == ErrorKind::NotFound => Err(Found::Gone),
        Err(ReadError::Io(_)) => Err(Found::Refused(UNREADABLE)),
    }
}

/// Looks for contents not chosen, reading each file once: the same message can
/// have many of them.
struct Search<'a> {
    folder: &'a Path,
    seen: BTreeMap<PathBuf, Result<(PathBuf, BTreeSet<String>), Found>>,
}

impl<'a> Search<'a> {
    fn new(folder: &'a Path) -> Search<'a> {
        Search {
            folder,
            seen: BTreeMap::new(),
        }
    }

    /// The real path of the file and the contents in it.
    fn at(&mut self, relative: &Path) -> &Result<(PathBuf, BTreeSet<String>), Found> {
        self.seen.entry(relative.to_owned()).or_insert_with(|| {
            let on_disk = open(self.folder, relative)?;
            let held = on_disk.files.into_iter().map(|(hash, _)| hash).collect();
            Ok((on_disk.path, held))
        })
    }

    /// Whether the content is at this path, in none of the files `leaving`.
    fn is_left(&mut self, hash: &str, relative: &Path, leaving: &BTreeSet<&Path>) -> bool {
        let found = self.at(relative);
        matches!(found, Ok((path, held)) if held.contains(hash) && !leaving.contains(path.as_path()))
    }

    /// Whether the content is at this path, or may be: it could not be read.
    fn may_be(&mut self, hash: &str, relative: &Path) -> bool {
        match self.at(relative) {
            Ok((_, held)) => held.contains(hash),
            Err(found) => matches!(found, Found::Refused(_)),
        }
    }
}

/// One of the contents to delete.
struct Content<'a> {
    hash: &'a str,
    /// The paths that the index has for it.
    paths: Vec<PathBuf>,
    /// The invoices that it holds, as far as the index knows.
    invoices: u64,
}

/// Contents, by hash, and paths of the index.
type Paths = BTreeMap<String, BTreeSet<PathBuf>>;

/// What is on disk of the contents to delete.
struct Survey<'a> {
    contents: Vec<Content<'a>>,
    /// The files at all their paths. The same message can be of several.
    files: BTreeMap<PathBuf, Found>,
    /// The other contents of the files to move, with all the paths that the
    /// index has for them.
    others: Paths,
    /// The invoices of those that have no copy but in those files.
    also_gone: u64,
}

impl Survey<'_> {
    /// The files to move for a content, once each however many paths lead to them.
    fn movable(&self, content: &Content) -> BTreeSet<&Path> {
        let found = content.paths.iter().map(|path| &self.files[path]);
        found
            .filter_map(|found| match found {
                Found::Here { path, held } if held.contains(content.hash) => Some(path.as_path()),
                _ => None,
            })
            .collect()
    }

    /// Whether no file holds a content any more, nor will be left at its paths:
    /// a message that has lost it may have to go for another one.
    fn is_gone(&self, content: &Content) -> bool {
        let mut found = content.paths.iter().map(|path| &self.files[path]);
        !content.paths.is_empty()
            && found.all(|found| match found {
                Found::Gone => true,
                Found::Here { held, .. } => !held.contains(content.hash),
                Found::Refused(_) => false,
            })
    }
}

/// The contents to look for at each path: a message is read once for all those
/// that are in it.
fn wanted_at<'a>(contents: &[Content<'a>]) -> BTreeMap<PathBuf, BTreeSet<&'a str>> {
    let mut wanted: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
    for content in contents {
        for path in &content.paths {
            wanted.entry(path.clone()).or_default().insert(content.hash);
        }
    }
    wanted
}

/// Looks at every file of these contents, moving nothing.
fn survey<'a>(session: &Session, hashes: &'a [String]) -> Result<Survey<'a>, AppError> {
    let folder = session.folder();
    let mut contents = Vec::new();
    for hash in hashes.iter().collect::<BTreeSet<_>>() {
        let index = session.index();
        let row = index.get(hash, 0)?;
        contents.push(Content {
            hash,
            paths: index.paths(hash)?,
            invoices: row.map_or(0, |row| u64::from(row.summary.body_count)),
        });
    }
    let mut files = BTreeMap::new();
    for (path, wanted) in wanted_at(&contents) {
        let found = match open(folder, &path) {
            Err(found) => found,
            Ok(on_disk) => {
                // A plain file is the one that was chosen, or is refused.
                let is_email = is_email_name(&file_name(&path));
                // Asked after reading: a scan can only have listed more.
                if is_email && on_disk.has_unlisted(&session.index().contents(&path)?) {
                    Found::Refused(OUTDATED)
                } else {
                    on_disk.found(&wanted)
                }
            }
        };
        files.insert(path, found);
    }
    let (others, also_gone) = others(session, &files, hashes)?;
    Ok(Survey {
        contents,
        files,
        others,
        also_gone,
    })
}

/// The contents not `chosen` of the files to move, and how many invoices go with
/// them: those of which no other copy is found on disk, whatever the index says.
fn others(
    session: &Session,
    files: &BTreeMap<PathBuf, Found>,
    chosen: &[String],
) -> Result<(Paths, u64), AppError> {
    let leaving = files.iter().filter_map(|(relative, found)| match found {
        Found::Here { path, .. } => Some((relative, path.as_path())),
        _ => None,
    });
    let (relatives, leaving): (Vec<_>, BTreeSet<_>) = leaving.unzip();
    let mut others = Paths::new();
    let mut invoices = BTreeMap::new();
    {
        let index = session.index();
        for relative in relatives {
            for hash in index.contents(relative)? {
                if others.contains_key(&hash) {
                    continue;
                }
                let row = index.get(&hash, 0)?;
                let count = row.map_or(0, |row| u64::from(row.summary.body_count));
                invoices.insert(hash.clone(), count);
                let paths = index.paths(&hash)?.into_iter().collect();
                others.insert(hash, paths);
            }
        }
    }
    for hash in chosen {
        others.remove(hash);
    }
    let mut search = Search::new(session.folder());
    let mut also_gone = 0;
    for (hash, paths) in &others {
        if !paths
            .iter()
            .any(|path| search.is_left(hash, path, &leaving))
        {
            also_gone += invoices[hash];
        }
    }
    Ok((others, also_gone))
}

/// What the user is told before deleting.
fn tally(survey: &Survey) -> FileCount {
    let mut count = FileCount {
        files: 0,
        invoices: survey.also_gone,
        copied: 0,
        emails: 0,
        also_gone: survey.also_gone,
        gone: Vec::new(),
        stuck: Vec::new(),
    };
    let mut files = BTreeSet::new();
    for content in &survey.contents {
        let movable = survey.movable(content);
        if !movable.is_empty() {
            count.invoices += content.invoices;
            if movable.len() > 1 {
                count.copied += content.invoices;
            }
            files.extend(movable);
        } else if survey.is_gone(content) {
            count.gone.push(content.hash.to_owned());
        } else {
            count.stuck.push(content.hash.to_owned());
        }
    }
    let emails = files.iter().filter(|path| is_email_name(&file_name(path)));
    count.emails = emails.count() as u64;
    count.files = files.len() as u64;
    count
}

impl DeleteReport {
    fn refuse(&mut self, reason: &str) {
        self.failed += 1;
        self.explain(reason);
    }

    fn explain(&mut self, reason: &str) {
        if !self.reasons.iter().any(|given| given == reason) {
            self.reasons.push(reason.to_owned());
        }
    }
}

/// Moving the files that were counted, each once: a message can be of several of
/// the contents.
struct Removal<'a> {
    bin: &'a dyn Bin,
    folder: &'a Path,
    wanted: BTreeMap<PathBuf, BTreeSet<&'a str>>,
    counted: &'a BTreeMap<PathBuf, Found>,
    /// Whether there is nothing any more at the paths already seen.
    left: BTreeMap<PathBuf, bool>,
    /// The real paths of the files that could not be moved.
    stayed: BTreeSet<PathBuf>,
}

impl Removal<'_> {
    /// Whether there is nothing any more at this path, after moving its file if
    /// it is still what was counted. If not, the report says why.
    fn remove(&mut self, relative: &Path, report: &mut DeleteReport) -> bool {
        if let Some(&left) = self.left.get(relative) {
            return left;
        }
        let left = match look(self.folder, relative, &self.wanted[relative]) {
            // An unplugged drive too looks like this.
            Found::Gone if fs::read_dir(self.folder).is_err() => {
                report.refuse(UNREADABLE);
                false
            }
            Found::Gone => true,
            // Another path to a file that stayed.
            Found::Here { path, .. } if self.stayed.contains(&path) => false,
            found @ Found::Here { .. } if found != self.counted[relative] => {
                report.refuse(match self.counted[relative] {
                    Found::Refused(reason) => reason,
                    _ => CHANGED,
                });
                false
            }
            Found::Here { path, .. } => match self.bin.trash(&plain_path(&path)) {
                Ok(()) => {
                    report.trashed += 1;
                    true
                }
                Err(_) => {
                    report.refuse(NO_BIN);
                    self.stayed.insert(path);
                    false
                }
            },
            Found::Refused(reason) => {
                report.refuse(reason);
                false
            }
        };
        self.left.insert(relative.to_owned(), left);
        left
    }
}

impl Backend {
    /// Gives to `show` the file of an invoice, or the message that it is
    /// attached to, to be shown in its folder: a copy that was just checked, and
    /// never one that the interface names.
    pub fn reveal<E>(
        &self,
        hash: &str,
        show: impl FnOnce(&Path) -> Result<(), E>,
    ) -> Result<(), AppError> {
        let source = self.session()?.source(hash)?;
        show(&plain_path(&source.path))
            .map_err(|_| AppError::new("mostra", "Impossibile aprire il gestore dei file."))
    }

    /// What deleting these invoices would move to the trash, and what it would
    /// not. If there is nothing to move, and a message is the reason that only
    /// needs the list to be brought up to date, it fails saying so.
    pub fn count_files(&self, hashes: &[String]) -> Result<FileCount, AppError> {
        let session = self.session()?;
        let survey = survey(&session, hashes)?;
        let count = tally(&survey);
        let outdated = Found::Refused(OUTDATED);
        if count.files == 0 && survey.files.values().any(|found| *found == outdated) {
            return Err(AppError::new("elenco_superato", OUTDATED));
        }
        Ok(count)
    }

    /// Moves to the trash every copy of these files, and takes from the list
    /// the invoices of those that have no copy left. A copy attached to a message
    /// goes with the whole message, and so do the other invoices in it. Nothing
    /// is moved unless the numbers are still those that the user `confirmed`,
    /// and then only what was counted, each file checked right before. It can
    /// take long: no lock is held meanwhile.
    pub fn delete_invoices(
        &self,
        hashes: &[String],
        confirmed: Confirmation,
    ) -> Result<DeleteReport, AppError> {
        let session = self.session()?;
        let survey = survey(&session, hashes)?;
        let now = tally(&survey);
        let now_confirmed = Confirmation {
            files: now.files,
            invoices: now.invoices,
            also_gone: now.also_gone,
        };
        if now_confirmed != confirmed {
            return Err(AppError::new(
                "conferma_superata",
                "Nel frattempo i file delle fatture sono cambiati: \
                 controlla i nuovi numeri e conferma di nuovo.",
            ));
        }
        let mut report = DeleteReport::default();
        let mut found_meanwhile = 0;
        let mut removal = Removal {
            bin: &*self.bin,
            folder: session.folder(),
            wanted: wanted_at(&survey.contents),
            counted: &survey.files,
            left: BTreeMap::new(),
            stayed: BTreeSet::new(),
        };
        // What else was in the files that are not there any more.
        let mut others = Paths::new();
        for content in &survey.contents {
            let hash = content.hash;
            // Where its files are is not known: nothing can be said of them.
            if content.paths.is_empty() {
                report.refuse(NOT_LISTED);
                continue;
            }
            let mut gone = Vec::new();
            for relative in &content.paths {
                if removal.remove(relative, &mut report) {
                    gone.push(relative.clone());
                }
            }
            // A scan can take from the index a file that was just refused.
            let refused = gone.len() < content.paths.len();
            // What fails from here on is told in the report, which also says
            // what was already done.
            let index = session.index();
            let mut forget = || {
                for relative in &gone {
                    for hash in index.contents(relative)? {
                        let paths = index.paths(&hash)?;
                        others.entry(hash).or_default().extend(paths);
                    }
                }
                index.forget(hash, &gone)?;
                index.paths(hash)
            };
            match forget() {
                // Why it stays is said already.
                Ok(_) if refused => {}
                Ok(left) if left.is_empty() => report.removed.push(hash.to_owned()),
                // A scan has added these meanwhile.
                Ok(left) => found_meanwhile += left.len() as u64,
                Err(_) => report.explain(NO_INDEX),
            }
        }
        for content in &survey.contents {
            others.remove(content.hash);
        }
        let mut search = Search::new(session.folder());
        for (hash, paths) in &others {
            let contains = session.index().contains(hash);
            match contains {
                Ok(true) => {}
                Ok(false) => {
                    // A scan can take from the index a file that stayed.
                    let counted = survey.others.get(hash).into_iter().flatten();
                    if !paths
                        .iter()
                        .chain(counted)
                        .any(|path| search.may_be(hash, path))
                    {
                        report.removed.push(hash.clone());
                    }
                }
                Err(_) => report.explain(NO_INDEX),
            }
        }
        // Said once, when all of them are known.
        if found_meanwhile > 0 {
            report.failed += found_meanwhile;
            report.explain(match found_meanwhile {
                1 => FOUND_MEANWHILE,
                _ => SEVERAL_FOUND_MEANWHILE,
            });
        }
        let data = self.data_folder();
        let (trashed, failed) = (report.trashed, report.failed);
        write_to(
            &log_path(&data),
            &format!("delete: {trashed} trashed, {failed} failed"),
        );
        self.changed();
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use invoice_core::content_hash;

    use super::*;

    #[test]
    fn a_path_of_the_index_with_dots_is_refused_even_if_the_content_matches() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("fatture");
        fs::create_dir_all(folder.join("sub")).unwrap();
        fs::write(temp.path().join("fuori.xml"), "uguale").unwrap();
        fs::write(folder.join("dentro.xml"), "uguale").unwrap();
        let hash = content_hash(b"uguale");
        let wanted = BTreeSet::from([hash.as_str()]);
        let look = |relative: &str| look(&folder, Path::new(relative), &wanted);
        assert!(matches!(look("dentro.xml"), Found::Here { .. }));
        assert!(matches!(look("../fuori.xml"), Found::Refused(_)));
        assert!(matches!(look("sub/../dentro.xml"), Found::Refused(_)));
        let outside = temp.path().join("fuori.xml");
        assert!(matches!(look(outside.to_str().unwrap()), Found::Refused(_)));
        assert!(matches!(look("no.xml"), Found::Gone));
    }

    #[test]
    fn the_verbatim_prefix_of_windows_is_removed_where_it_changes_nothing() {
        for (given, plain) in [
            (r"\\?\C:\Fatture\a b.xml", r"C:\Fatture\a b.xml"),
            (r"\\?\UNC\server\dati\a.xml", r"\\server\dati\a.xml"),
            ("/home/prova/a.xml", "/home/prova/a.xml"),
            (r"C:\a.xml", r"C:\a.xml"),
        ] {
            assert_eq!(plain_path(Path::new(given)), Path::new(plain), "{given}");
        }
        // Without the prefix these would name something else.
        let long = format!(r"\\?\C:\{}\a.xml", "n".repeat(260));
        for kept in [
            r"\\?\Volume{0f0f}\a.xml",
            r"\\?\C:\punto.\a.xml",
            r"\\?\C:\spazio \a.xml",
            r"\\?\C:\NUL.xml",
            r"\\?\C:\com1\a.xml",
            long.as_str(),
        ] {
            assert_eq!(plain_path(Path::new(kept)), Path::new(kept), "{kept}");
        }
    }
}
