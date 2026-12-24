//! The download from the PEC mailboxes, from a fake server.

#[path = "common/eml.rs"]
mod eml;
#[path = "common/imap_server.rs"]
mod imap_server;

use std::cell::Cell;
use std::fs;
use std::net::TcpListener;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use eml::{attachment, message, pec_envelope};
use imap_server::{ALWAYS, ImapServer, Lie, Omit, PASSWORD, USER};
use invoice_core::pec::testing::{self, Limits};
use invoice_core::pec::{
    self, FetchProgress, FetchReport, Mailbox, NewMailbox, Password, PecError, Progress,
};
use invoice_core::{Index, Store, scan};
use tempfile::TempDir;

fn fx(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    fs::read(path).unwrap()
}

/// An invoice whose content is that of no other `n`.
fn invoice(n: usize) -> Vec<u8> {
    [fx("ordinaria.xml"), format!("<!-- {n} -->").into_bytes()].concat()
}

fn name(n: usize) -> String {
    format!("IT01234567890_{n:05}.xml")
}

fn metadata_name(n: usize) -> String {
    format!("IT01234567890_{n:05}_MT_001.xml")
}

/// What the SdI sends to deliver an invoice.
fn delivery(n: usize) -> String {
    pec_envelope(&[
        attachment(&name(n), &invoice(n)),
        attachment(&metadata_name(n), &fx("metadati_MT.xml")),
    ])
}

fn deliveries(numbers: impl IntoIterator<Item = usize>) -> ImapServer {
    ImapServer::start(numbers.into_iter().map(delivery))
}

struct Env {
    dir: TempDir,
    index: Index,
    store: Store,
    mailbox: Mailbox,
    limits: Limits,
    password: Password,
}

impl Env {
    fn new(server: &ImapServer) -> Env {
        let dir = TempDir::new().unwrap();
        fs::create_dir(dir.path().join("lavoro")).unwrap();
        let store = Store::open(&dir.path().join("app.sqlite")).unwrap();
        let mailbox = store
            .add_mailbox(&NewMailbox {
                name: "Casella".into(),
                host: server.host(),
                port: server.port(),
                user: USER.into(),
                folder: "INBOX".into(),
                active: true,
            })
            .unwrap();
        Env {
            index: Index::open(&dir.path().join("index.sqlite")).unwrap(),
            store,
            mailbox,
            limits: Limits {
                read: Duration::from_secs(1),
                ..Limits::default()
            },
            password: Password::new(PASSWORD.into()),
            dir,
        }
    }

    fn root(&self) -> PathBuf {
        self.dir.path().join("lavoro")
    }

    fn fetch_into(
        &self,
        root: &Path,
        index: &Index,
        stop: &dyn Fn() -> bool,
        on_progress: &mut dyn FnMut(FetchProgress),
    ) -> Result<FetchReport, PecError> {
        testing::fetch(
            self.limits,
            &self.mailbox,
            &self.password,
            root,
            index,
            &self.store,
            stop,
            on_progress,
        )
    }

    fn try_fetch(&self) -> Result<FetchReport, PecError> {
        self.fetch_into(&self.root(), &self.index, &|| false, &mut |_| {})
    }

    fn fetch(&self) -> FetchReport {
        self.try_fetch().unwrap()
    }

    fn scan(&self) {
        let report = scan(
            &self.root(),
            &self.index,
            &mut |_| ControlFlow::Continue(()),
        );
        assert_eq!(report.unwrap().errors, []);
    }

    /// The files of the work folder, `/` separated.
    fn files(&self) -> Vec<String> {
        files_in(&self.root())
    }

    fn progress(&self) -> Option<Progress> {
        let id = self.mailbox.id;
        self.store.pec_progress(id, &self.root()).unwrap()
    }

    fn last_uid(&self) -> Option<u32> {
        self.progress().map(|progress| progress.last_uid)
    }
}

fn files_in(root: &Path) -> Vec<String> {
    let mut files: Vec<String> = walkdir::WalkDir::new(root)
        .into_iter()
        .map(|entry| entry.unwrap())
        .filter(|entry| !entry.file_type().is_dir())
        .map(|entry| {
            let path = entry.path().strip_prefix(root).unwrap();
            path.to_str().unwrap().replace('\\', "/")
        })
        .collect();
    files.sort();
    files
}

/// The invoices and the metadata of the messages with these numbers.
fn downloaded(numbers: impl IntoIterator<Item = usize>) -> Vec<String> {
    let mut files: Vec<String> = numbers
        .into_iter()
        .flat_map(|n| [name(n), metadata_name(n)])
        .map(|name| format!("PEC/Casella/{name}"))
        .collect();
    files.sort();
    files
}

fn report(saved: u64, already_there: u64, skipped: u64) -> FetchReport {
    FetchReport {
        saved,
        already_there,
        skipped,
        interrupted: false,
    }
}

/// The UIDs whose whole message was asked for.
fn bodies(commands: &[String]) -> Vec<u32> {
    commands
        .iter()
        .filter_map(|command| command.strip_prefix("UID FETCH "))
        .filter_map(|rest| rest.strip_suffix(" (UID BODY.PEEK[])"))
        .map(|uid| uid.parse().unwrap())
        .collect()
}

fn mixed_folder() -> ImapServer {
    let receipt = |headers: &str| {
        // Receipts hold the message that was sent, here with an invoice.
        let sent = message("", "dentro", &[attachment(&name(90), &invoice(90))]);
        message(
            headers,
            "busta",
            &[eml::attached_message("postacert.eml", &sent)],
        )
    };
    ImapServer::start([
        delivery(1),
        receipt("X-Ricevuta: avvenuta-consegna\r\n"),
        pec_envelope(&[
            attachment("IT01234567890_00002.xml.p7m", &fx("ordinaria.xml.p7m")),
            attachment(&metadata_name(2), &fx("metadati_MT.xml")),
        ]),
        receipt("X-Ricevuta: accettazione\r\n"),
        // A notification of the SdI about an invoice that was sent.
        pec_envelope(&[attachment(
            "IT01234567890_00003_RC_001.xml",
            b"<RicevutaConsegna/>",
        )]),
        message("", "x", &[attachment(&name(91), &invoice(91))]),
        delivery(4),
    ])
}

#[test]
fn scarica_le_fatture_sdi() {
    let server = mixed_folder();
    let env = Env::new(&server);
    let steps = Cell::new(Vec::new());
    let result = env.fetch_into(&env.root(), &env.index, &|| false, &mut |step| {
        let mut seen = steps.take();
        seen.push((step.done, step.total));
        steps.set(seen);
    });
    assert_eq!(result.unwrap(), report(3, 0, 0));
    let mut expected = downloaded([1, 2, 4]);
    expected.retain(|file| *file != format!("PEC/Casella/{}", name(2)));
    expected.push("PEC/Casella/IT01234567890_00002.xml.p7m".into());
    expected.sort();
    assert_eq!(env.files(), expected);
    let saved = fs::read(env.root().join("PEC/Casella").join(name(1))).unwrap();
    assert_eq!(saved, invoice(1));
    let steps = steps.take();
    assert_eq!(steps.first(), Some(&(0, 7)));
    assert_eq!(steps.last(), Some(&(7, 7)));
    assert!(steps.is_sorted());
    assert_eq!(
        env.progress(),
        Some(Progress {
            uid_validity: 7,
            last_uid: 7
        })
    );
    // Only the envelopes, not the receipts nor ordinary mail.
    assert_eq!(bodies(&server.take_commands()), [1, 3, 5, 7]);
    env.scan();
}

#[test]
fn sola_lettura() {
    let server = mixed_folder();
    let env = Env::new(&server);
    env.fetch();
    testing::test_connection(env.limits, &env.mailbox, &env.password).unwrap();
    let commands = server.take_commands();
    assert!(commands.len() > 8, "{commands:?}");
    for command in &commands {
        let allowed = ["CAPABILITY", "NOOP", "LOGOUT"].contains(&command.as_str())
            || ["LOGIN ", "EXAMINE ", "UID SEARCH UID "]
                .iter()
                .any(|start| command.starts_with(start))
            || command.strip_prefix("UID FETCH ").is_some_and(|rest| {
                let items = rest.split_once(' ').unwrap().1;
                [
                    "(UID RFC822.SIZE BODY.PEEK[HEADER.FIELDS (X-Trasporto)])",
                    "(UID BODY.PEEK[])",
                ]
                .contains(&items)
            });
        assert!(allowed, "{command}");
    }
    assert_eq!(commands.last().unwrap(), "LOGOUT");
}

#[test]
fn non_riscarica() {
    let server = deliveries(1..=3);
    let env = Env::new(&server);
    assert_eq!(env.fetch(), report(3, 0, 0));
    server.take_commands();
    assert_eq!(env.fetch(), report(0, 0, 0));
    let commands = server.take_commands();
    assert!(
        !commands.iter().any(|c| c.contains("FETCH")),
        "{commands:?}"
    );

    server.add(delivery(4));
    server.add(delivery(5));
    assert_eq!(env.fetch(), report(2, 0, 0));
    assert_eq!(bodies(&server.take_commands()), [4, 5]);
    assert_eq!(env.files(), downloaded(1..=5));
}

#[test]
fn a_blocchi_di_50() {
    let ordinary = |_| message("", "x", &[]);
    let server = ImapServer::start((1..=119).map(ordinary));
    server.add(delivery(1));
    let env = Env::new(&server);
    assert_eq!(env.fetch(), report(1, 0, 0));
    let sizes: Vec<usize> = server
        .take_commands()
        .iter()
        .filter(|command| command.contains("HEADER"))
        .map(|command| command.split(' ').nth(2).unwrap().split(',').count())
        .collect();
    assert_eq!(sizes, [50, 50, 20]);
}

#[test]
fn gia_presente_altrove() {
    let server = deliveries([1]);
    let env = Env::new(&server);
    fs::write(env.root().join("a mano.xml"), invoice(1)).unwrap();
    env.scan();
    assert_eq!(env.fetch(), report(0, 1, 0));
    assert_eq!(env.files(), ["a mano.xml"]);
    assert_eq!(env.last_uid(), Some(1));
}

#[test]
fn la_stessa_fattura_due_volte() {
    let server = ImapServer::start([delivery(1), delivery(1)]);
    let env = Env::new(&server);
    assert_eq!(env.fetch(), report(1, 1, 0));
    assert_eq!(env.files(), downloaded([1]));
}

#[test]
fn due_fatture_con_lo_stesso_nome() {
    let other = pec_envelope(&[attachment(&name(1), &invoice(2))]);
    let server = ImapServer::start([delivery(1), other]);
    let env = Env::new(&server);
    assert_eq!(env.fetch(), report(2, 0, 0));
    let mut expected = downloaded([1]);
    expected.push("PEC/Casella/IT01234567890_00001 (2).xml".into());
    expected.sort();
    assert_eq!(env.files(), expected);
}

#[test]
fn eliminata_non_torna() {
    let server = deliveries([1]);
    let env = Env::new(&server);
    env.fetch();
    env.scan();
    fs::remove_dir_all(env.root().join("PEC")).unwrap();
    env.scan();
    assert_eq!(env.fetch(), report(0, 0, 0));
    assert!(env.files().is_empty());

    let id = env.mailbox.id;
    env.store.clear_pec_progress(id, &env.root()).unwrap();
    assert_eq!(env.fetch(), report(1, 0, 0));
    assert_eq!(env.files(), downloaded([1]));
}

#[test]
fn uidvalidity_cambiata() {
    let server = deliveries(1..=3);
    let env = Env::new(&server);
    env.fetch();
    env.scan();
    server.state().uid_validity = 8;
    server.add(delivery(4));
    assert_eq!(env.fetch(), report(1, 3, 0));
    assert_eq!(env.files(), downloaded(1..=4));
    let expected = Progress {
        uid_validity: 8,
        last_uid: 4,
    };
    assert_eq!(env.progress(), Some(expected));
    // The last ones are not in the index yet.
    server.state().uid_validity = 9;
    assert_eq!(env.fetch(), report(0, 4, 0));
    assert_eq!(env.files(), downloaded(1..=4));
}

#[test]
fn search_con_uid_vecchio() {
    let server = deliveries([1, 2]);
    let env = Env::new(&server);
    env.fetch();
    server.take_commands();
    // The server answers 2 to `3:*`, as the protocol wants.
    let mut steps = 0;
    let result = env.fetch_into(&env.root(), &env.index, &|| false, &mut |_| steps += 1);
    assert_eq!(result.unwrap(), report(0, 0, 0));
    assert_eq!(steps, 0);
    let commands = server.take_commands();
    assert!(
        commands.contains(&"UID SEARCH UID 3:*".into()),
        "{commands:?}"
    );
    assert_eq!(commands.last().unwrap(), "LOGOUT");
    assert_eq!(env.last_uid(), Some(2));
}

#[test]
fn caduta_a_meta() {
    let server = deliveries(1..=10);
    server.state().drop_at_body = Some(4);
    let env = Env::new(&server);
    let error = env.try_fetch().unwrap_err();
    assert!(matches!(error, PecError::Connection), "{error:?}");
    assert_eq!(env.last_uid(), Some(3));
    assert_eq!(env.files(), downloaded(1..=3));

    assert_eq!(env.fetch(), report(7, 0, 0));
    assert_eq!(env.files(), downloaded(1..=10));

    server.state().drop_after = Some(2);
    let error = env.try_fetch().unwrap_err();
    assert!(matches!(error, PecError::Connection), "{error:?}");
    assert_eq!(env.last_uid(), Some(10));
}

/// The files were written and the program ended before it could take note.
#[test]
fn riprende_senza_doppioni_da_file_senza_progresso() {
    let server = deliveries([1, 2]);
    let env = Env::new(&server);
    env.fetch();
    let id = env.mailbox.id;
    env.store.clear_pec_progress(id, &env.root()).unwrap();
    let folder = env.root().join("PEC/Casella");
    fs::remove_file(folder.join(name(2))).unwrap();
    assert_eq!(env.fetch(), report(1, 1, 0));
    assert_eq!(env.files(), downloaded([1, 2]));
}

#[test]
fn interruzione() {
    let server = deliveries(1..=5);
    let env = Env::new(&server);
    let done = Cell::new(0);
    let result = env.fetch_into(
        &env.root(),
        &env.index,
        &|| done.get() == 2,
        &mut |progress| done.set(progress.done),
    );
    let mut expected = report(2, 0, 0);
    expected.interrupted = true;
    assert_eq!(result.unwrap(), expected);
    assert_eq!(env.last_uid(), Some(2));
    assert_eq!(server.take_commands().last().unwrap(), "LOGOUT");
    assert_eq!(env.fetch(), report(3, 0, 0));
}

#[test]
fn casella_cambiata_durante_lo_scaricamento() {
    let server = deliveries(1..=5);
    let env = Env::new(&server);
    for field in 0..4 {
        let mut changed = env.mailbox.clone();
        match field {
            0 => changed.host = "imap.altro.test".into(),
            1 => changed.user = "altro@pec.example.test".into(),
            2 => changed.folder = "Altra".into(),
            _ => {}
        }
        let result = env.fetch_into(&env.root(), &env.index, &|| false, &mut |step| {
            if step.done == 2 {
                match field {
                    3 => env.store.remove_mailbox(changed.id).unwrap(),
                    _ => env.store.update_mailbox(&changed).unwrap(),
                }
            }
        });
        let result = result.unwrap();
        assert!(result.interrupted, "{field}");
        assert_eq!(result.saved + result.already_there, 3, "{field}");
        assert_eq!(env.progress(), None, "{field}");
        if field < 3 {
            env.store.update_mailbox(&env.mailbox).unwrap();
        }
    }
}

#[test]
fn server_muto() {
    let server = deliveries([1]);
    server.state().silent = true;
    let env = Env::new(&server);
    let start = Instant::now();
    let error = env.try_fetch().unwrap_err();
    assert!(matches!(error, PecError::Connection), "{error:?}");
    assert!(start.elapsed() < Duration::from_secs(10));
    assert_eq!(env.progress(), None);
}

#[test]
fn letterale_bugiardo() {
    let server = deliveries(1..=7);
    for (position, lie) in [(1, Lie::More), (3, Lie::Fewer), (5, Lie::Huge)] {
        server.state().messages[position].lie = Some(lie);
    }
    let env = Env::new(&server);
    assert_eq!(env.fetch(), report(4, 0, 3));
    assert_eq!(env.files(), downloaded([1, 3, 5, 7]));
    assert_eq!(env.last_uid(), Some(7));
    // One, and another after each lie.
    assert_eq!(server.connections(), 4);
}

#[test]
fn messaggio_enorme() {
    let server = deliveries(1..=3);
    let mut env = Env::new(&server);
    env.limits.message = 1_000_000;
    {
        let mut state = server.state();
        state.messages[1].declared_size = Some(1_000_001);
        // Not an envelope: it does not count, however large.
        let ordinary = message("", "x", &[]);
        state.messages[2].text = ordinary.into();
        state.messages[2].declared_size = Some(u64::from(u32::MAX) * 4);
    }
    assert_eq!(env.fetch(), report(1, 0, 1));
    assert_eq!(bodies(&server.take_commands()), [1]);
    assert_eq!(env.last_uid(), Some(3));
}

#[test]
fn un_messaggio_sempre_rifiutato_si_salta() {
    for head in [false, true] {
        let server = deliveries(1..=4);
        {
            let refusals = &mut server.state().messages[1].refusals;
            match head {
                true => refusals.head = ALWAYS,
                false => refusals.body = ALWAYS,
            }
        }
        let env = Env::new(&server);
        assert_eq!(env.fetch(), report(3, 0, 1), "{head}");
        assert_eq!(env.files(), downloaded([1, 3, 4]));
        assert_eq!(env.last_uid(), Some(4));
        // Asked again once, after logging in again.
        assert_eq!(server.connections(), 2);

        server.take_commands();
        assert_eq!(env.fetch(), report(0, 0, 0));
        let commands = server.take_commands();
        assert!(
            !commands.iter().any(|c| c.contains("FETCH")),
            "{commands:?}"
        );
    }
}

#[test]
fn un_messaggio_rifiutato_una_volta_si_salva() {
    let server = deliveries(1..=3);
    server.state().messages[1].refusals.body = 1;
    // Alone too, after the whole block.
    server.state().messages[2].refusals.head = 2;
    let env = Env::new(&server);
    assert_eq!(env.fetch(), report(3, 0, 0));
    assert_eq!(env.files(), downloaded(1..=3));
}

/// Refuses the bodies of the messages at these positions, always.
fn refuse(server: &ImapServer, positions: impl IntoIterator<Item = usize>) {
    for position in positions {
        server.state().messages[position].refusals.body = ALWAYS;
    }
}

#[test]
fn un_server_che_rifiuta_tutto_si_lascia() {
    for head in [false, true] {
        let server = deliveries(1..=2);
        let env = Env::new(&server);
        assert_eq!(env.fetch(), report(2, 0, 0));
        for n in 3..=20 {
            server.add(delivery(n));
        }
        for message in &mut server.state().messages[2..] {
            match head {
                true => message.refusals.head = ALWAYS,
                false => message.refusals.body = ALWAYS,
            }
        }
        for _ in 0..2 {
            server.take_commands();
            let before = server.connections();
            let error = env.try_fetch().unwrap_err();
            assert!(matches!(error, PecError::Unavailable), "{error:?}");
            // The first, and another to try again each of the 5 messages.
            assert_eq!(server.connections() - before, 6, "{head}");
            let commands = server.take_commands();
            let mut tried: Vec<&str> = commands
                .iter()
                .filter_map(|command| command.strip_prefix("UID FETCH "))
                .map(|rest| rest.split_once(' ').unwrap().0)
                .filter(|set| !set.contains(','))
                .collect();
            assert_eq!(tried.len(), 10);
            tried.dedup();
            assert_eq!(tried, ["3", "4", "5", "6", "7"]);
            assert_eq!(env.last_uid(), Some(2));
        }
        // Nothing has been lost.
        for message in &mut server.state().messages {
            message.refusals = Default::default();
        }
        assert_eq!(env.fetch(), report(18, 0, 0));
    }
}

#[test]
fn quattro_rifiutati_di_seguito_si_saltano() {
    let server = deliveries(1..=12);
    // The last ones too, with nothing after them.
    refuse(&server, (0..4).chain(5..9).chain(10..12));
    let env = Env::new(&server);
    assert_eq!(env.fetch(), report(2, 0, 10));
    assert_eq!(env.files(), downloaded([5, 10]));
    assert_eq!(env.last_uid(), Some(12));
    assert_eq!(env.fetch(), report(0, 0, 0));
}

#[test]
fn i_rifiuti_si_contano_anche_attraverso_altri_messaggi() {
    let server = deliveries([1]);
    let ordinary = || message("", "x", &[]);
    // The refusals are in two blocks.
    for _ in 2..=48 {
        server.add(ordinary());
    }
    server.add(delivery(49));
    server.add(ordinary());
    server.add(delivery(51));
    let large = server.add(delivery(52));
    server.state().messages[large as usize - 1].declared_size = Some(u64::from(u32::MAX));
    server.add(delivery(53));
    // Delivered as it should be, but damaged.
    server.add(pec_envelope(&[attachment(&name(54), b"<rotto")]));
    server.add(delivery(55));
    server.add(delivery(56));
    server.add(delivery(57));
    refuse(&server, [48, 50, 52, 54, 55]);
    let env = Env::new(&server);
    let error = env.try_fetch().unwrap_err();
    assert!(matches!(error, PecError::Unavailable), "{error:?}");
    // Before the first refused, and with what was saved before it.
    assert_eq!(env.last_uid(), Some(48));
    assert_eq!(env.files(), downloaded([1]));
}

#[test]
fn una_caduta_dopo_un_rifiuto_non_lo_fa_saltare() {
    let server = deliveries(1..=5);
    refuse(&server, [1, 2]);
    // The first is 1, and those refused are not sent.
    server.state().drop_at_body = Some(2);
    let env = Env::new(&server);
    let error = env.try_fetch().unwrap_err();
    assert!(matches!(error, PecError::Connection), "{error:?}");
    assert_eq!(env.last_uid(), Some(1));
    assert_eq!(env.fetch(), report(2, 0, 2));
    assert_eq!(env.last_uid(), Some(5));
}

#[test]
fn uidvalidity_cambiata_durante_il_nuovo_tentativo() {
    let server = deliveries(1..=3);
    server.state().messages[1].refusals.body = 1;
    let env = Env::new(&server);
    let error = env
        .fetch_into(&env.root(), &env.index, &|| false, &mut |step| {
            if step.done == 1 {
                server.state().uid_validity = 8;
            }
        })
        .unwrap_err();
    assert!(matches!(error, PecError::Protocol), "{error:?}");
    assert_eq!(env.last_uid(), Some(1));
    assert_eq!(env.fetch(), report(2, 1, 0));
}

#[test]
fn buste_non_consegnate() {
    let server = deliveries(1..=5);
    for (position, omit) in [(1, Omit::Head), (2, Omit::Body), (3, Omit::BodyUid)] {
        server.state().messages[position].omit = Some(omit);
    }
    let env = Env::new(&server);
    assert_eq!(env.fetch(), report(2, 0, 3));
    assert_eq!(env.files(), downloaded([1, 5]));
    assert_eq!(env.last_uid(), Some(5));
}

#[test]
fn un_messaggio_troppo_lento() {
    let server = deliveries(1..=3);
    server.state().messages[1].slow = Some(Duration::from_millis(100));
    let mut env = Env::new(&server);
    env.limits.message_time = Duration::from_millis(1500);
    let start = Instant::now();
    let error = env.try_fetch().unwrap_err();
    assert!(matches!(error, PecError::Connection), "{error:?}");
    assert!(start.elapsed() < Duration::from_secs(4));
    assert_eq!(env.last_uid(), Some(1));
    server.state().messages[1].slow = None;
    assert_eq!(env.fetch(), report(2, 0, 0));
}

#[test]
fn interruzione_durante_un_messaggio() {
    for silent in [false, true] {
        let server = deliveries(1..=3);
        server.state().messages[1].slow = Some(match silent {
            // Nothing arrives for a long time.
            true => Duration::from_secs(20),
            false => Duration::from_millis(100),
        });
        let mut env = Env::new(&server);
        env.limits.read = Duration::from_secs(60);
        let asked = Cell::new(None);
        let stop = || {
            asked
                .get()
                .is_some_and(|since: Instant| since.elapsed() > Duration::from_millis(500))
        };
        let start = Instant::now();
        let result = env.fetch_into(&env.root(), &env.index, &stop, &mut |step| {
            if step.done == 1 {
                asked.set(Some(Instant::now()));
            }
        });
        let mut expected = report(1, 0, 0);
        expected.interrupted = true;
        assert_eq!(result.unwrap(), expected);
        assert!(start.elapsed() < Duration::from_secs(5));
        assert_eq!(env.last_uid(), Some(1));
        assert_eq!(env.files(), downloaded([1]));
    }
}

#[test]
fn accesso_non_possibile_per_ora() {
    let server = deliveries([1]);
    let env = Env::new(&server);
    let try_with = |answer: &str| {
        server.state().login_answer = Some(answer.into());
        let error = env.try_fetch().unwrap_err();
        says_nothing(&error, &env);
        error
    };
    for answer in [
        "TAG NO [UNAVAILABLE] SERVER-DICE no\r\n",
        "TAG NO [alert] SERVER-DICE no\r\n",
        "TAG NO [LIMIT] SERVER-DICE no\r\n",
        "* BYE SERVER-DICE no\r\n",
    ] {
        let error = try_with(answer);
        assert!(
            matches!(error, PecError::Unavailable),
            "{answer}: {error:?}"
        );
    }
    for answer in [
        "TAG NO SERVER-DICE no\r\n",
        "TAG NO [AUTHENTICATIONFAILED] SERVER-DICE no\r\n",
        "* BYE SERVER-DICE no\r\nTAG NO SERVER-DICE no\r\n",
    ] {
        let error = try_with(answer);
        assert!(matches!(error, PecError::Login), "{answer}: {error:?}");
    }
    let error = try_with("");
    assert!(matches!(error, PecError::Connection), "{error:?}");
}

/// The files would be out of the work folder, where no scan sees them.
#[cfg(unix)]
#[test]
fn una_cartella_pec_che_e_un_collegamento() {
    use std::os::unix::fs::symlink;

    let server = deliveries([1]);
    for inner in [false, true] {
        let env = Env::new(&server);
        let outside = env.dir.path().join("fuori");
        fs::create_dir_all(outside.join("Casella")).unwrap();
        // Not to be tidied up either.
        fs::write(outside.join("Casella/.invoice-1-1.tmp"), b"x").unwrap();
        let link = match inner {
            true => {
                fs::create_dir(env.root().join("PEC")).unwrap();
                env.root().join("PEC/Casella")
            }
            false => env.root().join("PEC"),
        };
        symlink(outside.join(if inner { "Casella" } else { "" }), &link).unwrap();
        let before = files_in(&outside);
        let error = env.try_fetch().unwrap_err();
        assert!(matches!(error, PecError::DownloadFolder), "{error:?}");
        assert_eq!(files_in(&outside), before);
        assert_eq!(env.progress(), None);

        fs::remove_file(link).unwrap();
        assert_eq!(env.fetch(), report(1, 0, 0));
        assert_eq!(env.files(), downloaded([1]));
    }
    // A file in its place.
    let env = Env::new(&server);
    fs::write(env.root().join("PEC"), b"").unwrap();
    let error = env.try_fetch().unwrap_err();
    assert!(matches!(error, PecError::DownloadFolder), "{error:?}");
}

#[test]
fn i_resti_di_uno_scaricamento_caduto_si_tolgono() {
    let server = deliveries([1]);
    let env = Env::new(&server);
    let folder = env.root().join("PEC/Casella");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(".invoice-123-4.tmp"), b"<Fatt").unwrap();
    for name in [".invoice-mio.tmp", "appunti.tmp", ".invoice-1-2.xml"] {
        fs::write(folder.join(name), b"x").unwrap();
    }
    assert_eq!(env.fetch(), report(1, 0, 0));
    let mut expected = downloaded([1]);
    for name in [".invoice-mio.tmp", "appunti.tmp", ".invoice-1-2.xml"] {
        expected.push(format!("PEC/Casella/{name}"));
    }
    expected.sort();
    assert_eq!(env.files(), expected);
}

/// Here because of the folder; on Windows, another program that has it open.
#[cfg(unix)]
#[test]
fn un_resto_che_non_si_toglie_non_ferma() {
    use std::os::unix::fs::PermissionsExt;

    let server = deliveries([1]);
    let env = Env::new(&server);
    env.fetch();
    let folder = env.root().join("PEC/Casella");
    fs::write(folder.join(".invoice-1-1.tmp"), b"x").unwrap();
    let set = |mode| fs::set_permissions(&folder, fs::Permissions::from_mode(mode)).unwrap();
    set(0o500);
    let result = env.try_fetch();
    set(0o700);
    assert_eq!(result.unwrap(), report(0, 0, 0));
}

/// Neither the user, nor the server, nor what it has said.
fn says_nothing(error: &PecError, env: &Env) {
    let text = format!("{error} {error:?}");
    for secret in [&env.mailbox.user, &env.mailbox.host, "SERVER-DICE"] {
        assert!(!text.contains(secret), "{text}");
    }
}

#[test]
fn accesso_rifiutato() {
    let server = deliveries([1]);
    let mut env = Env::new(&server);
    env.password = Password::new("sbagliata".into());
    let error = env.try_fetch().unwrap_err();
    assert!(matches!(error, PecError::Login), "{error:?}");
    says_nothing(&error, &env);
    assert!(!format!("{error} {error:?}").contains("sbagliata"));
    let error = testing::test_connection(env.limits, &env.mailbox, &env.password).unwrap_err();
    assert!(matches!(error, PecError::Login), "{error:?}");
}

#[test]
fn cartella_inesistente() {
    let server = deliveries([1]);
    let mut env = Env::new(&server);
    env.mailbox.folder = "Altra".into();
    let error = env.try_fetch().unwrap_err();
    assert!(matches!(error, PecError::Folder), "{error:?}");
    says_nothing(&error, &env);
}

#[test]
fn prova_della_connessione() {
    let server = deliveries(1..=3);
    let env = Env::new(&server);
    let messages = testing::test_connection(env.limits, &env.mailbox, &env.password);
    assert_eq!(messages.unwrap(), 3);
    let commands = server.take_commands();
    assert_eq!(commands[1..], ["EXAMINE \"INBOX\"", "LOGOUT"]);
}

#[test]
fn password_e_cartelle_con_caratteri_speciali() {
    let server = deliveries([1]);
    for password in [
        "con \"virgolette\" e \\ barra",
        "perché no €",
        "riga\r\nA9 DELETE INBOX",
        "{5}",
        "",
    ] {
        server.state().password = password.into();
        let mut env = Env::new(&server);
        env.password = Password::new(password.into());
        assert_eq!(env.fetch(), report(1, 0, 0), "{password}");
        // Nothing in it has become a command.
        assert_eq!(server.take_commands().len(), 6, "{password}");
    }

    server.state().password = PASSWORD.into();
    // RFC 3501, 5.1.3.
    server.state().folder = "Gi&AOA- &- \"visti\"".into();
    let mut env = Env::new(&server);
    env.mailbox.folder = "Già & \"visti\"".into();
    env.store.update_mailbox(&env.mailbox).unwrap();
    assert_eq!(env.fetch(), report(1, 0, 0));
}

#[test]
fn nomi_ostili() {
    let server = ImapServer::start([
        pec_envelope(&[
            attachment("../../IT01234567890_00009.xml", &invoice(9)),
            attachment("..\\..\\IT01234567890_00009_MT_001.xml", b"<x/>"),
        ]),
        pec_envelope(&[attachment("/tmp/fuori.xml", &invoice(8))]),
    ]);
    let env = Env::new(&server);
    let before = files_in(env.dir.path()).len();
    assert_eq!(env.fetch(), report(1, 0, 0));
    assert_eq!(env.files(), downloaded([9]));
    assert_eq!(files_in(env.dir.path()).len(), before + 2);
}

#[test]
fn buste_che_non_si_leggono() {
    let server = ImapServer::start([
        // With the metadata, which are not saved on their own.
        pec_envelope(&[
            attachment(&name(1), b"non una fattura"),
            attachment(&metadata_name(1), &fx("metadati_MT.xml")),
        ]),
        // One bad file does not hide the other.
        pec_envelope(&[
            attachment(&name(2), b"<rotto"),
            attachment(&name(3), &invoice(3)),
        ]),
        // An invoice, but not by its name.
        pec_envelope(&[attachment("fattura.xml", &invoice(4))]),
    ]);
    let env = Env::new(&server);
    assert_eq!(env.fetch(), report(1, 0, 2));
    assert_eq!(env.files(), [format!("PEC/Casella/{}", name(3))]);
}

#[test]
fn cartella_di_lavoro_diversa() {
    let server = deliveries([1, 2]);
    let env = Env::new(&server);
    env.fetch();
    let other = env.dir.path().join("altra");
    fs::create_dir(&other).unwrap();
    let index = Index::open(&env.dir.path().join("altro.sqlite")).unwrap();
    let result = env.fetch_into(&other, &index, &|| false, &mut |_| {});
    assert_eq!(result.unwrap(), report(2, 0, 0));
    assert_eq!(files_in(&other), downloaded([1, 2]));
}

#[test]
fn cartella_di_lavoro_mancante() {
    let server = deliveries([1]);
    let env = Env::new(&server);
    let missing = env.dir.path().join("scollegata");
    let error = env
        .fetch_into(&missing, &env.index, &|| false, &mut |_| {})
        .unwrap_err();
    assert!(matches!(error, PecError::Io(_)), "{error:?}");
    assert!(!missing.exists());
    assert_eq!(server.connections(), 0);
}

/// The way that the programs use, with the certificates of the system.
#[test]
fn certificato_non_fidato() {
    let certified = rcgen::generate_simple_self_signed(vec!["127.0.0.1".into()]).unwrap();
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let key = rustls::pki_types::PrivateKeyDer::try_from(certified.signing_key.serialize_der());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![certified.cert.der().clone()], key.unwrap())
        .unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut connection = rustls::ServerConnection::new(Arc::new(config)).unwrap();
        while connection.is_handshaking() {
            if connection.complete_io(&mut stream).is_err() {
                return false;
            }
        }
        true
    });
    let mailbox = Mailbox {
        id: 1,
        name: "Casella".into(),
        host: "127.0.0.1".into(),
        port,
        user: USER.into(),
        folder: "INBOX".into(),
        active: true,
    };
    let password = Password::new(PASSWORD.into());
    let error = pec::test_connection(&mailbox, &password).unwrap_err();
    assert!(matches!(error, PecError::Certificate), "{error:?}");
    assert!(!server.join().unwrap(), "the server was trusted");
}

#[test]
fn mai_in_chiaro() {
    let server = deliveries([1]);
    let env = Env::new(&server);
    let error = pec::test_connection(&env.mailbox, &env.password).unwrap_err();
    assert!(matches!(error, PecError::Connection), "{error:?}");
    let error = pec::fetch(
        &env.mailbox,
        &env.password,
        &env.root(),
        &env.index,
        &env.store,
        &|| false,
        &mut |_| {},
    )
    .unwrap_err();
    assert!(matches!(error, PecError::Connection), "{error:?}");
    let received = server.take_commands().concat();
    assert!(!received.contains("LOGIN") && !received.contains(PASSWORD));
}
