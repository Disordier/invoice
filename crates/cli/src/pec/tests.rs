//! The commands against a fake server on this computer, with the passwords in
//! memory and without TLS: neither way exists in the program.

#[path = "../../../core/tests/common/eml.rs"]
mod eml;
#[path = "../../../core/tests/common/imap_server.rs"]
mod imap_server;

use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;

use clap::FromArgMatches;
use invoice_core::pec::testing::{self, Limits};
use invoice_core::pec::{MemorySecrets, NewMailbox};
use tempfile::TempDir;

use eml::{attachment, pec_envelope};
use imap_server::{ImapServer, PASSWORD, USER};

use super::*;
use crate::args::{Cli, Command};

/// What the SdI sends to deliver an invoice, whose content is that of no other
/// `n`.
fn delivery(n: usize) -> String {
    let path = format!(
        "{}/../core/tests/fixtures/ordinaria.xml",
        env!("CARGO_MANIFEST_DIR")
    );
    let invoice = [
        fs::read(path).unwrap(),
        format!("<!-- {n} -->").into_bytes(),
    ]
    .concat();
    pec_envelope(&[attachment(&format!("IT01234567890_{n:05}.xml"), &invoice)])
}

fn deliveries(numbers: impl IntoIterator<Item = usize>) -> ImapServer {
    ImapServer::start(numbers.into_iter().map(delivery))
}

struct Env {
    dir: TempDir,
    store: Store,
    secrets: MemorySecrets,
}

/// What a command did.
struct Run {
    code: u8,
    out: String,
    err: String,
    /// The questions asked.
    asked: Vec<String>,
}

impl Env {
    fn new() -> Env {
        let dir = TempDir::new().unwrap();
        fs::create_dir(dir.path().join("lavoro")).unwrap();
        Env {
            store: Store::open(&dir.path().join("app.sqlite")).unwrap(),
            secrets: MemorySecrets::default(),
            dir,
        }
    }

    fn add(&self, name: &str, server: &ImapServer, active: bool) -> Mailbox {
        let mailbox = self
            .store
            .add_mailbox(&NewMailbox {
                name: name.into(),
                host: server.host(),
                port: server.port(),
                user: USER.into(),
                folder: "INBOX".into(),
                active,
            })
            .unwrap();
        let password = Password::new(PASSWORD.into());
        self.secrets.set(mailbox.id, &password).unwrap();
        mailbox
    }

    fn root(&self) -> PathBuf {
        self.dir.path().join("lavoro")
    }

    fn list(&self, extra: &[&str]) -> Run {
        let mut arguments = vec!["list".to_owned()];
        arguments.extend(extra.iter().map(|&a| a.to_owned()));
        self.run(&arguments, None)
    }

    /// `answer` is `None` without a terminal.
    fn fetch(&self, extra: &[&str], answer: Option<&str>) -> Run {
        let index = self.dir.path().join("index.sqlite");
        let mut arguments = vec![
            "fetch".to_owned(),
            self.root().to_str().unwrap().to_owned(),
            "--db".to_owned(),
            index.to_str().unwrap().to_owned(),
        ];
        arguments.extend(extra.iter().map(|&a| a.to_owned()));
        self.run(&arguments, answer)
    }

    fn run(&self, arguments: &[String], answer: Option<&str>) -> Run {
        let line = ["invoice", "pec"].into_iter();
        let matches = crate::italian::command()
            .try_get_matches_from(line.chain(arguments.iter().map(String::as_str)))
            .unwrap();
        let Command::Pec(command) = Cli::from_arg_matches(&matches).unwrap().command else {
            panic!("not a pec command");
        };
        let asked = RefCell::new(Vec::new());
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let mut world = World {
            secrets: &self.secrets,
            download: &|mailbox, password, folder, index, store| {
                testing::fetch(
                    Limits::default(),
                    mailbox,
                    password,
                    folder,
                    index,
                    store,
                    &|| false,
                    &mut |_| {},
                )
            },
            ask: &|question| {
                asked.borrow_mut().push(question.to_owned());
                answer.map(str::to_owned)
            },
            out: &mut out,
            err: &mut err,
        };
        let code = match super::run(&command, &self.store, &mut world) {
            Ok(code) => code,
            Err(failure) => {
                err.extend(crate::terminal::clean(&failure.message).bytes());
                failure.code
            }
        };
        let run = Run {
            code,
            out: String::from_utf8(out).unwrap(),
            err: String::from_utf8(err).unwrap(),
            asked: asked.into_inner(),
        };
        for text in [&run.out, &run.err] {
            assert!(!text.contains(PASSWORD), "{text}");
            assert!(!text.contains("SERVER-DICE"), "{text}");
        }
        run
    }

    fn downloaded(&self, mailbox: &str) -> usize {
        fs::read_dir(self.root().join("PEC").join(mailbox)).map_or(0, |files| files.count())
    }

    /// How many invoices the index has.
    fn indexed(&self) -> u64 {
        let index = Index::open(&self.dir.path().join("index.sqlite")).unwrap();
        index.count(&Default::default()).unwrap()
    }
}

#[test]
fn list_says_neither_server_nor_user_unless_asked() {
    let server = deliveries([1, 2]);
    let env = Env::new();
    env.add("Ditta", &server, true);
    env.add("Archivio", &server, false);

    let run = env.list(&[]);
    assert_eq!(run.code, 0, "{}", run.err);
    assert_eq!(run.out, "Archivio  attiva: no\nDitta  attiva: sì\n");
    assert!(run.err.is_empty(), "{}", run.err);
    assert_eq!(server.connections(), 0);

    let folder = env.root();
    let folder = folder.to_str().unwrap();
    env.fetch(&[], None);
    assert_eq!(
        env.list(&[folder]).out,
        "Archivio  attiva: no  ultima posizione: nessuna\n\
         Ditta  attiva: sì  ultima posizione: 2\n"
    );

    let out = env.list(&["--dettagli"]).out;
    assert_eq!(
        out.lines().next().unwrap(),
        format!(
            "Archivio  attiva: no  server: {}:{}  utente: {USER}  cartella IMAP: INBOX",
            server.host(),
            server.port()
        )
    );
}

#[test]
fn list_of_a_folder_that_cannot_be_read_is_an_error() {
    let env = Env::new();
    env.add("Ditta", &deliveries([]), true);
    let run = env.list(&["/non/esiste"]);
    assert_eq!(run.code, 1);
    assert_eq!(run.err, "La cartella «/non/esiste» non è leggibile.");
    assert_eq!(run.out, "");
}

#[test]
fn without_mailboxes_it_says_where_to_configure_them() {
    let env = Env::new();
    for run in [env.list(&[]), env.fetch(&[], None)] {
        assert_eq!(run.code, 0);
        assert_eq!(run.out, "");
        assert_eq!(
            run.err,
            "Nessuna casella PEC configurata: le caselle si aggiungono dall'app.\n"
        );
    }
}

#[test]
fn fetch_downloads_from_the_named_mailbox_and_scans() {
    let (first, second) = (deliveries([1, 2]), deliveries([3]));
    let env = Env::new();
    env.add("Ditta", &first, true);
    env.add("Altra", &second, true);

    // Without regard to case, as the names are unique.
    let run = env.fetch(&["--casella", "dITTA"], None);
    assert_eq!(run.code, 0, "{}", run.err);
    assert_eq!(run.out, "Ditta: 2 nuove, 0 già presenti, 0 saltate\n");
    assert!(run.err.contains("Scansione: 2 aggiunti"), "{}", run.err);
    assert_eq!((env.downloaded("Ditta"), env.indexed()), (2, 2));
    assert_eq!(second.connections(), 0);
}

#[test]
fn fetch_takes_the_active_mailboxes_and_a_named_one_even_if_not() {
    let (first, second) = (deliveries([1]), deliveries([2]));
    let env = Env::new();
    env.add("Ditta", &first, true);
    env.add("Ferma", &second, false);

    let run = env.fetch(&[], None);
    assert_eq!(run.out, "Ditta: 1 nuova, 0 già presenti, 0 saltate\n");
    assert_eq!(second.connections(), 0);

    let run = env.fetch(&["--casella", "Ferma"], None);
    assert_eq!(run.out, "Ferma: 1 nuova, 0 già presenti, 0 saltate\n");
}

#[test]
fn fetch_without_active_mailboxes_says_so() {
    let server = deliveries([1]);
    let env = Env::new();
    env.add("Ferma", &server, false);
    let run = env.fetch(&[], None);
    assert_eq!(run.code, 0);
    assert_eq!(
        run.err,
        "Nessuna casella PEC attiva: si attivano dall'app, oppure se ne indica una con \
         --casella.\n"
    );
    assert_eq!(server.connections(), 0);
}

#[test]
fn an_unknown_mailbox_is_an_error_that_names_the_others() {
    let server = deliveries([1]);
    let env = Env::new();
    env.add("Ditta", &server, true);
    env.add("Altra", &server, false);
    let run = env.fetch(&["--casella", "Nessuna\u{1b}[31m"], None);
    assert_eq!(run.code, 1);
    assert_eq!(
        run.err,
        "La casella «Nessuna?» non esiste. Caselle disponibili: Altra, Ditta."
    );
    assert_eq!(server.connections(), 0);
}

#[test]
fn a_failed_mailbox_does_not_stop_the_others() {
    let (refusing, good) = (deliveries([1]), deliveries([2]));
    refusing.state().password = "cambiata".into();
    let env = Env::new();
    env.add("A rifiuta", &refusing, true);
    let without = env.add("B senza password", &good, true);
    env.secrets.delete(without.id).unwrap();
    env.add("C riesce", &good, true);

    let run = env.fetch(&[], None);
    assert_eq!(run.code, 1);
    assert_eq!(run.out, "C riesce: 1 nuova, 0 già presenti, 0 saltate\n");
    assert!(
        run.err.starts_with(
            "A rifiuta: il server della casella ha rifiutato l'utente o la password\n\
             B senza password: manca la password: si imposta dall'app\n"
        ),
        "{}",
        run.err
    );
    assert_eq!(env.indexed(), 1);
}

#[test]
fn what_was_saved_before_an_error_is_scanned() {
    let server = deliveries([1, 2]);
    let env = Env::new();
    env.add("Ditta", &server, true);
    {
        let mut state = server.state();
        state.drop_at_body = Some(2);
    }

    let run = env.fetch(&[], None);
    assert_eq!(run.code, 1);
    assert_eq!(run.out, "");
    assert!(run.err.starts_with("Ditta: la connessione"), "{}", run.err);
    assert_eq!((env.downloaded("Ditta"), env.indexed()), (1, 1));
}

#[test]
fn what_is_already_in_the_folder_is_not_downloaded_again() {
    let server = deliveries([1]);
    let env = Env::new();
    env.add("Ditta", &server, true);
    env.fetch(&[], None);
    // Moved by the user, and not scanned since.
    let downloaded = env.root().join("PEC/Ditta/IT01234567890_00001.xml");
    fs::rename(downloaded, env.root().join("spostata.xml")).unwrap();
    fs::remove_file(env.dir.path().join("index.sqlite")).unwrap();

    let run = env.fetch(&["--riscarica-tutto", "--si"], None);
    assert_eq!(run.out, "Ditta: 0 nuove, 1 già presente, 0 saltate\n");
    assert_eq!(env.downloaded("Ditta"), 0);
}

#[test]
fn downloading_again_wants_a_confirmation() {
    let server = deliveries([1]);
    let env = Env::new();
    let mailbox = env.add("Ditta", &server, true);
    env.fetch(&[], None);
    server.take_commands();
    let connections = server.connections();
    let position = || env.store.pec_progress(mailbox.id, &env.root()).unwrap();
    let before = position();

    let run = env.fetch(&["--riscarica-tutto"], None);
    assert_eq!(run.code, 2);
    assert_eq!(
        run.err,
        "«--riscarica-tutto» chiede conferma: senza un terminale aggiungere --si."
    );

    for answer in ["", "n", "forse"] {
        let run = env.fetch(&["--riscarica-tutto"], Some(answer));
        assert_eq!(run.code, 1, "{answer}");
        assert_eq!(run.err, "Annullato: non è stato scaricato nulla.");
        assert_eq!(run.asked, ["Rileggere tutti i messaggi di: Ditta? [s/N] "]);
    }
    assert_eq!(server.connections(), connections);
    assert_eq!(position(), before);

    for (extra, answer, questions) in [
        (&["--riscarica-tutto"][..], Some(" Sì\n"), 1),
        (&["--riscarica-tutto"][..], Some("s\n"), 1),
        (&["--riscarica-tutto", "--si"][..], None, 0),
    ] {
        let run = env.fetch(extra, answer);
        assert_eq!(run.code, 0, "{}", run.err);
        assert_eq!(run.out, "Ditta: 0 nuove, 1 già presente, 0 saltate\n");
        assert_eq!(run.asked.len(), questions);
        let commands = server.take_commands();
        assert!(
            commands.iter().any(|c| c.contains("BODY.PEEK[]")),
            "{commands:?}"
        );
    }
}

#[test]
fn downloading_again_touches_only_the_chosen_mailbox() {
    let server = deliveries([1]);
    let env = Env::new();
    env.add("Ditta", &server, true);
    let other = env.add("Altra", &server, true);
    env.fetch(&[], None);
    let position = || env.store.pec_progress(other.id, &env.root()).unwrap();
    let before = position();
    server.add(delivery(2));

    env.fetch(&["--casella", "Ditta", "--riscarica-tutto", "--si"], None);
    assert_eq!(position(), before);
}

#[test]
fn the_counts_agree_in_number_and_tell_an_interruption() {
    let report = FetchReport {
        saved: 0,
        already_there: 2,
        skipped: 1,
        interrupted: true,
    };
    assert_eq!(
        counts(&report),
        "0 nuove, 2 già presenti, 1 saltata (interrotto: la casella è stata modificata o rimossa)"
    );
}

#[test]
fn a_folder_that_cannot_be_read_stops_before_the_server() {
    let server = deliveries([1]);
    let env = Env::new();
    env.add("Ditta", &server, true);
    fs::remove_dir(env.root()).unwrap();
    let run = env.fetch(&[], None);
    assert_eq!(run.code, 1);
    assert!(run.err.contains("non è leggibile"), "{}", run.err);
    assert_eq!(server.connections(), 0);
    assert!(!env.dir.path().join("index.sqlite").exists());
}
