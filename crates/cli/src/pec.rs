//! The `pec list` and `pec fetch` commands.

use std::fs;
use std::io::{self, IsTerminal, Write};
use std::ops::ControlFlow;
use std::path::Path;

use invoice_core::pec::{self, FetchReport, Mailbox, Password, PecError, Secrets, system_secrets};
use invoice_core::{Index, Store, default_store_path, scan};

use crate::args::{PecCommand, PecFetchArgs, PecListArgs};
use crate::listing::{errors_of_scan, scanned_index, summary};
use crate::terminal::clean;
use crate::{Failure, RUNTIME_ERROR};

#[cfg(test)]
mod tests;

type Download<'a> =
    dyn Fn(&Mailbox, &Password, &Path, &Index, &Store) -> Result<FetchReport, PecError> + 'a;

/// What the commands use of the computer and its user, so that the tests can
/// put other things in its place. The program has only one way to make it.
pub struct World<'a> {
    pub secrets: &'a dyn Secrets,
    pub download: &'a Download<'a>,
    /// Asks a question on the terminal; `None` if there is no terminal.
    pub ask: &'a dyn Fn(&str) -> Option<String>,
    pub out: &'a mut dyn Write,
    pub err: &'a mut dyn Write,
}

const NONE_CONFIGURED: &str = "Nessuna casella PEC configurata: le caselle si aggiungono dall'app.";
const NONE_ACTIVE: &str = "Nessuna casella PEC attiva: si attivano dall'app, oppure se ne \
                           indica una con --casella.";

/// The commands on the mailboxes of the user, with the passwords of the
/// keychain and over TLS.
pub fn system_command(command: &PecCommand, out: &mut dyn Write) -> Result<u8, Failure> {
    let store = default_store_path()
        .and_then(|path| Store::open(&path))
        .map_err(|e| Failure::runtime(e.to_string()))?;
    let secrets = system_secrets();
    let mut world = World {
        secrets: secrets.as_ref(),
        download: &|mailbox, password, folder, index, store| {
            // Ctrl-C ends the program: the progress is kept after each message.
            pec::fetch(
                mailbox,
                password,
                folder,
                index,
                store,
                &|| false,
                &mut |_| {},
            )
        },
        ask: &ask_on_terminal,
        out,
        err: &mut io::stderr(),
    };
    run(command, &store, &mut world)
}

pub fn run(command: &PecCommand, store: &Store, world: &mut World) -> Result<u8, Failure> {
    match command {
        PecCommand::List(args) => list(args, store, world),
        PecCommand::Fetch(args) => fetch(args, store, world),
    }
}

fn list(args: &PecListArgs, store: &Store, world: &mut World) -> Result<u8, Failure> {
    // Or a mistyped folder would look like one never downloaded to.
    if let Some(folder) = &args.folder
        && fs::read_dir(folder).is_err()
    {
        return Err(Failure::runtime(format!(
            "La cartella «{}» non è leggibile.",
            folder.display()
        )));
    }
    let mailboxes = mailboxes(store)?;
    if mailboxes.is_empty() {
        warn(world, NONE_CONFIGURED);
    }
    for mailbox in mailboxes {
        let active = if mailbox.active { "sì" } else { "no" };
        let mut line = format!("{}  attiva: {active}", clean(&mailbox.name));
        if let Some(folder) = &args.folder {
            let progress = store
                .pec_progress(mailbox.id, folder)
                .map_err(|e| Failure::runtime(e.to_string()))?;
            let last = progress.map_or("nessuna".to_owned(), |p| p.last_uid.to_string());
            line.push_str(&format!("  ultima posizione: {last}"));
        }
        if args.details {
            line.push_str(&format!(
                "  server: {}:{}  utente: {}  cartella IMAP: {}",
                clean(&mailbox.host),
                mailbox.port,
                clean(&mailbox.user),
                clean(&mailbox.folder)
            ));
        }
        writeln!(world.out, "{line}")?;
    }
    Ok(0)
}

/// Downloads from the mailboxes, one after the other, then scans the folder.
fn fetch(args: &PecFetchArgs, store: &Store, world: &mut World) -> Result<u8, Failure> {
    let mut chosen = mailboxes(store)?;
    if chosen.is_empty() {
        warn(world, NONE_CONFIGURED);
        return Ok(0);
    }
    match &args.mailbox {
        Some(name) => chosen = vec![named(chosen, name)?],
        None => chosen.retain(|mailbox| mailbox.active),
    }
    if chosen.is_empty() {
        warn(world, NONE_ACTIVE);
        return Ok(0);
    }
    // Scanned first: the download asks the index which invoices the folder has,
    // and a folder or an index that cannot be used stops it before the server.
    let (index, _) = scanned_index(&args.index, false)?;
    if args.again && !args.yes {
        confirm(&chosen, world)?;
    }

    let folder = &args.index.folder;
    let mut code = 0;
    for mailbox in &chosen {
        let name = clean(&mailbox.name);
        match download(mailbox, args, store, &index, world) {
            Ok(report) => {
                writeln!(world.out, "{name}: {}", counts(&report))?;
                // Nobody asks it to stop: the mailbox has changed under it.
                if report.interrupted {
                    code = RUNTIME_ERROR;
                }
            }
            Err(problem) => {
                warn(world, &format!("{name}: {problem}"));
                code = RUNTIME_ERROR;
            }
        }
        // Before the next mailbox, which can take long.
        world.out.flush()?;
    }

    // Also after an error: files may have been saved before it.
    let report = scan(folder, &index, &mut |_| ControlFlow::Continue(()))
        .map_err(|e| Failure::runtime(e.to_string()))?;
    warn(world, &summary(&report));
    for line in errors_of_scan(&index, &report)? {
        warn(world, &line);
    }
    Ok(code)
}

/// What the download of a mailbox did, or why it failed, for the user.
fn download(
    mailbox: &Mailbox,
    args: &PecFetchArgs,
    store: &Store,
    index: &Index,
    world: &World,
) -> Result<FetchReport, String> {
    let password = world
        .secrets
        .get(mailbox.id)
        .map_err(|e| e.to_string())?
        .ok_or("manca la password: si imposta dall'app")?;
    let folder = &args.index.folder;
    // Only now, when the download can begin. No other is running: they are
    // done one at a time.
    if args.again {
        store
            .clear_pec_progress(mailbox.id, folder)
            .map_err(|e| e.to_string())?;
    }
    (world.download)(mailbox, &password, folder, index, store).map_err(|e| e.to_string())
}

fn mailboxes(store: &Store) -> Result<Vec<Mailbox>, Failure> {
    store
        .mailboxes()
        .map_err(|e| Failure::runtime(e.to_string()))
}

/// The mailbox with this name, without regard to case, as the names are unique.
fn named(mailboxes: Vec<Mailbox>, name: &str) -> Result<Mailbox, Failure> {
    let wanted = name.to_lowercase();
    let names: Vec<&str> = mailboxes.iter().map(|m| m.name.as_str()).collect();
    let names = names.join(", ");
    mailboxes
        .into_iter()
        .find(|mailbox| mailbox.name.to_lowercase() == wanted)
        .ok_or_else(|| {
            Failure::runtime(format!(
                "La casella «{name}» non esiste. Caselle disponibili: {names}."
            ))
        })
}

fn confirm(chosen: &[Mailbox], world: &World) -> Result<(), Failure> {
    let names: Vec<String> = chosen.iter().map(|m| clean(&m.name)).collect();
    let question = format!(
        "Rileggere tutti i messaggi di: {}? [s/N] ",
        names.join(", ")
    );
    let Some(answer) = (world.ask)(&question) else {
        return Err(Failure::usage(
            "«--riscarica-tutto» chiede conferma: senza un terminale aggiungere --si.",
        ));
    };
    match answer.trim().to_lowercase().as_str() {
        "s" | "si" | "sì" => Ok(()),
        _ => Err(Failure::runtime("Annullato: non è stato scaricato nulla.")),
    }
}

/// The answer typed to `question`; `None` if nobody can be asked.
fn ask_on_terminal(question: &str) -> Option<String> {
    let mut stderr = io::stderr();
    if !io::stdin().is_terminal() || !stderr.is_terminal() {
        return None;
    }
    write!(stderr, "{question}").ok()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer).ok()?;
    Some(answer)
}

fn counts(report: &FetchReport) -> String {
    let word = |n: u64, one: &'static str, many: &'static str| if n == 1 { one } else { many };
    let mut counts = format!(
        "{} {}, {} {}, {} {}",
        report.saved,
        word(report.saved, "nuova", "nuove"),
        report.already_there,
        word(report.already_there, "già presente", "già presenti"),
        report.skipped,
        word(report.skipped, "saltata", "saltate"),
    );
    if report.interrupted {
        counts.push_str(" (interrotto: la casella è stata modificata o rimossa)");
    }
    counts
}

/// Like [`crate::terminal::warn`], on the error stream of `world`.
fn warn(world: &mut World, line: &str) {
    let _ = writeln!(world.err, "{line}");
}
