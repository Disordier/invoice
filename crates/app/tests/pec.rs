//! The mailboxes and their downloads, from a fake server on this computer and
//! with the passwords in memory: the application has neither way.

mod common;
#[path = "../../core/tests/common/imap_server.rs"]
mod imap_server;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use invoice_app::backend::{Backend, Event, Filter, Mailbox, MailboxInput, PecResult, PecState};
use invoice_core::Store;
use invoice_core::pec::{MemorySecrets, Password, Progress, Secrets};
use serde_json::{Value, json};

use common::eml::{attachment, pec_envelope};
use common::{App, FIXTURES, Lab, PATIENCE, code, index_path};
use imap_server::{ImapServer, PASSWORD, USER};

const MINUTE: Duration = Duration::from_secs(60);

/// Long enough for what must not happen to happen.
const A_WHILE: Duration = Duration::from_millis(300);

/// What the SdI sends to deliver an invoice, whose content is that of no other
/// `n`.
fn delivery(n: usize) -> String {
    pec_envelope(&[
        attachment(&format!("IT01234567890_{n:05}.xml"), &invoice(n)),
        attachment(
            &format!("IT01234567890_{n:05}_MT_001.xml"),
            &fixture("metadati_MT.xml"),
        ),
    ])
}

fn invoice(n: usize) -> Vec<u8> {
    [
        fixture("ordinaria.xml"),
        format!("<!-- {n} -->").into_bytes(),
    ]
    .concat()
}

fn fixture(name: &str) -> Vec<u8> {
    fs::read(Path::new(FIXTURES).join(name)).unwrap()
}

fn deliveries(numbers: impl IntoIterator<Item = usize>) -> ImapServer {
    ImapServer::start(numbers.into_iter().map(delivery))
}

/// A server whose only message takes many seconds to arrive.
fn slow() -> ImapServer {
    let server = deliveries([1]);
    server.state().messages[0].slow = Some(Duration::from_millis(100));
    server
}

fn fields(name: &str, server: &ImapServer) -> Value {
    json!({ "name": name, "host": server.host(), "port": server.port(), "user": USER,
            "folder": "INBOX", "active": true, "password": PASSWORD })
}

/// These fields, with those of `other` in their place.
fn with(mut fields: Value, other: Value) -> Value {
    let other = other.as_object().unwrap().clone();
    fields.as_object_mut().unwrap().extend(other);
    fields
}

fn input(fields: Value) -> MailboxInput {
    serde_json::from_value(fields).unwrap()
}

fn add(app: &App, name: &str, server: &ImapServer) -> Mailbox {
    app.backend
        .save_mailbox(input(fields(name, server)))
        .unwrap()
}

fn wait_for(what: &str, happened: impl Fn() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !happened() {
        assert!(Instant::now() < deadline, "{what}");
        thread::sleep(Duration::from_millis(5));
    }
}

/// How long something is held: what waits for it wrongly must end, to be seen.
const HELD: Duration = Duration::from_secs(20);

fn wait_while(held: &AtomicBool) {
    let deadline = Instant::now() + HELD;
    while held.load(Ordering::Relaxed) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    // Nor at the next event.
    held.store(false, Ordering::Relaxed);
}

/// From now on each scan waits at its first progress, as long as what is
/// returned is true, but not for more than `HELD`.
fn hold_scans(app: &mut App) -> Arc<AtomicBool> {
    let held = Arc::new(AtomicBool::new(true));
    let (sender, events) = mpsc::channel();
    let hold = held.clone();
    app.backend.set_events(Box::new(move |event| {
        let is_progress = matches!(event, Event::ScanProgress { .. });
        let _ = sender.send(event);
        if is_progress {
            wait_while(&hold);
        }
    }));
    app.events = events;
    held
}

/// From now on the keychain does not answer who asks for a password, as long as
/// what is returned first is true but not for more than `HELD`; then, whether
/// somebody has asked.
fn hold_passwords(lab: &Lab) -> (Arc<AtomicBool>, Arc<AtomicBool>) {
    let (held, asked) = (
        Arc::new(AtomicBool::new(true)),
        Arc::new(AtomicBool::new(false)),
    );
    let (hold, ask) = (held.clone(), asked.clone());
    *lab.secrets.before.lock().unwrap() = Some(Arc::new(move |what, _| {
        if what == "get" {
            ask.store(true, Ordering::Relaxed);
            wait_while(&hold);
        }
    }));
    (held, asked)
}

/// The fields of a saved mailbox, without its password.
fn saved(mailbox: &Mailbox) -> Value {
    json!(mailbox)
}

fn opened(lab: &Lab) -> App {
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    app
}

fn password(lab: &Lab, mailbox: i64) -> Option<String> {
    let password = lab.secrets.kept.get(mailbox).unwrap();
    password.map(|password| password.expose().to_owned())
}

fn downloaded(folder: &Path, mailbox: &str) -> usize {
    fs::read_dir(folder.join("PEC").join(mailbox)).map_or(0, |files| files.count())
}

/// Waits until the server has been asked for a message.
fn wait_body(server: &ImapServer) {
    let deadline = Instant::now() + PATIENCE;
    while !server
        .take_commands()
        .iter()
        .any(|command| command.contains("BODY.PEEK[]"))
    {
        assert!(Instant::now() < deadline, "no message asked");
        thread::sleep(Duration::from_millis(5));
    }
}

fn wait_connections(server: &ImapServer, expected: usize) {
    let deadline = Instant::now() + PATIENCE;
    while server.connections() < expected {
        assert!(Instant::now() < deadline, "no connection");
        thread::sleep(Duration::from_millis(5));
    }
}

/// Puts something else in the place of an index.
fn spoil(index: &Path) {
    let _ = fs::rename(index, index.with_extension("da parte"));
    fs::write(index, "not a database, but long enough to look at it").unwrap();
}

fn result(mailbox: &Mailbox, saved: u64) -> PecResult {
    PecResult {
        mailbox_id: mailbox.id,
        name: mailbox.name.clone(),
        saved,
        ..PecResult::default()
    }
}

/// Files in a folder, with those of the folders in it.
fn files(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        match path.is_dir() {
            true => found.extend(files(&path)),
            false => found.push(path),
        }
    }
    found
}

#[test]
fn salva_e_rilegge() {
    let lab = Lab::empty();
    let app = lab.app();
    let server = deliveries([]);
    let ditta = add(&app, "Ditta", &server);
    let json = json!({ "id": ditta.id, "name": "Ditta", "host": server.host(),
        "port": server.port(), "user": USER, "folder": "INBOX", "active": true,
        "hasPassword": true });
    assert_eq!(json!(ditta), json);
    assert_eq!(json!(app.backend.mailboxes().unwrap()), json!([json]));

    // Without a password, that of before stays.
    let changed = json!({ "name": "Nuova", "active": false, "folder": "Altra" });
    let changed = with(saved(&ditta), changed);
    let changed = app.backend.save_mailbox(input(changed)).unwrap();
    assert!(changed.has_password && !changed.active);
    assert_eq!(password(&lab, ditta.id).as_deref(), Some(PASSWORD));
    for (given, kept) in [("altra", "altra"), ("", "altra")] {
        let with_password = with(saved(&changed), json!({ "password": given }));
        app.backend.save_mailbox(input(with_password)).unwrap();
        assert_eq!(password(&lab, ditta.id).as_deref(), Some(kept));
    }
    app.close();
    assert_eq!(
        json!(lab.app().backend.mailboxes().unwrap()),
        json!([changed])
    );
}

#[test]
fn campi_non_validi() {
    let lab = Lab::empty();
    let app = lab.app();
    let server = deliveries([]);
    let ditta = add(&app, "Ditta", &server);
    let altra = add(&app, "Altra", &server);
    let save = |fields: Value| app.backend.save_mailbox(input(fields));
    for wrong in [
        json!({ "name": "" }),
        json!({ "name": "a/b" }),
        json!({ "host": "a b" }),
        json!({ "port": 0 }),
        json!({ "port": 65536 }),
        json!({ "port": -1 }),
        json!({ "user": "a\nb" }),
        json!({ "folder": "" }),
    ] {
        let new = with(fields("Terza", &server), wrong.clone());
        assert_eq!(code(save(new)), "casella_non_valida", "{wrong}");
    }
    assert_eq!(code(save(fields("DITTA", &server))), "casella_doppia");

    // A change that is refused leaves the password too as it was.
    let refused = with(saved(&altra), json!({ "name": "ditta", "password": "x" }));
    assert_eq!(code(save(refused)), "casella_doppia");
    assert_eq!(password(&lab, altra.id).as_deref(), Some(PASSWORD));
    let gone = with(saved(&altra), json!({ "id": 99, "password": "x" }));
    assert_eq!(code(save(gone)), "casella_assente");
    assert_eq!(password(&lab, 99), None);

    assert_eq!(
        json!(app.backend.mailboxes().unwrap()),
        json!([altra, ditta])
    );
}

#[test]
fn password_nel_portachiavi_non_nell_archivio() {
    let lab = Lab::empty();
    let server = deliveries([1]);
    let refusing = deliveries([2]);
    refusing.state().password = "cambiata".into();
    let app = opened(&lab);
    let ditta = add(&app, "Ditta", &server);
    add(&app, "Rifiutata", &refusing);
    app.backend.fetch_pec(None).unwrap();
    let results = app.wait_fetched();
    app.wait_finished();
    let state = app.backend.pec_state();
    let shown = format!("{results:?}{state:?}{}{}", json!(results), json!(state));
    assert_eq!(password(&lab, ditta.id).as_deref(), Some(PASSWORD));

    // With the application open: also what is not in the database yet.
    let data = files(&lab.temp.path().join("dati"));
    assert!(data.iter().any(|file| file.ends_with("invoice.log")));
    let holds = |bytes: &[u8], text: &str| bytes.windows(text.len()).any(|w| w == text.as_bytes());
    for file in data.iter().chain(&files(&lab.root())) {
        assert!(!holds(&fs::read(file).unwrap(), PASSWORD), "{file:?}");
    }
    let log = fs::read_to_string(lab.temp.path().join("dati/invoice.log")).unwrap();
    assert!(
        log.ends_with(" pec mailbox 2: error pec_accesso\n"),
        "{log}"
    );
    for text in [&log, &shown] {
        for secret in [PASSWORD, USER, "SERVER-DICE", &server.host()] {
            assert!(!text.contains(secret), "{text}");
        }
    }
}

const CHANGED: &str = "Server o utente sono cambiati: inserisci di nuovo la password.";

/// What makes the password another's.
fn elsewhere(mailbox: &Mailbox, other: &ImapServer) -> [Value; 3] {
    [
        json!({ "host": "localhost" }),
        json!({ "port": other.port() }),
        json!({ "user": "altro" }),
    ]
    .map(|change| with(saved(mailbox), change))
}

#[test]
fn la_password_salvata_non_segue_un_altro_server() {
    let lab = Lab::empty();
    let app = lab.app();
    let (server, other) = (deliveries([]), deliveries([]));
    let ditta = add(&app, "Ditta", &server);
    for changed in elsewhere(&ditta, &other) {
        let error = app.backend.save_mailbox(input(changed)).unwrap_err();
        assert_eq!(
            (error.code, &*error.message),
            ("casella_non_valida", CHANGED)
        );
    }
    assert_eq!(
        app.backend.mailboxes().unwrap(),
        std::slice::from_ref(&ditta)
    );
    // With a password it is a change as any other.
    for changed in elsewhere(&ditta, &other) {
        let changed = with(changed, json!({ "password": "nuova" }));
        app.backend.save_mailbox(input(changed)).unwrap();
        assert_eq!(password(&lab, ditta.id).as_deref(), Some("nuova"));
    }
    assert_eq!((server.connections(), other.connections()), (0, 0));
}

#[test]
fn la_prova_non_manda_la_password_salvata_a_un_altro_server() {
    let lab = Lab::empty();
    let app = lab.app();
    let (server, other) = (deliveries([]), deliveries([]));
    let ditta = add(&app, "Ditta", &server);
    for changed in elsewhere(&ditta, &other) {
        let error = app.backend.test_mailbox(input(changed)).unwrap_err();
        assert_eq!(
            (error.code, &*error.message),
            ("casella_non_valida", CHANGED)
        );
    }
    let gone = with(saved(&ditta), json!({ "id": 99 }));
    assert_eq!(
        code(app.backend.test_mailbox(input(gone))),
        "casella_assente"
    );
    assert_eq!((server.connections(), other.connections()), (0, 0));
}

/// The keychain is slow to give the password of a test, and the user changes
/// both the server and the password meanwhile.
#[test]
fn la_prova_non_manda_la_password_nuova_al_vecchio_server() {
    let lab = Lab::empty();
    let app = lab.app();
    let (old, new) = (deliveries([]), deliveries([]));
    let ditta = add(&app, "Ditta", &old);
    let (asked, saved_now) = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicBool::new(false)),
    );
    let (ask, done) = (asked.clone(), saved_now.clone());
    *lab.secrets.before.lock().unwrap() = Some(Arc::new(move |what, _| {
        // Only the first: the change asks too.
        if what == "get" && !ask.swap(true, Ordering::Relaxed) {
            let start = Instant::now();
            while !done.load(Ordering::Relaxed) && start.elapsed() < A_WHILE {
                thread::sleep(Duration::from_millis(5));
            }
        }
    }));
    thread::scope(|scope| {
        let test = scope.spawn(|| app.backend.test_mailbox(input(saved(&ditta))));
        wait_for("no password asked", || asked.load(Ordering::Relaxed));
        let changed = json!({ "port": new.port(), "password": "nuova-segreta" });
        let changed = with(saved(&ditta), changed);
        app.backend.save_mailbox(input(changed)).unwrap();
        saved_now.store(true, Ordering::Relaxed);
        let result = test.join().unwrap();
        let commands = old.take_commands();
        assert!(
            !commands.iter().any(|c| c.contains("nuova-segreta")),
            "{commands:?}"
        );
        assert_eq!(result.unwrap().messages, 0);
    });
    assert_eq!(password(&lab, ditta.id).as_deref(), Some("nuova-segreta"));
}

/// The keychain is not even asked.
#[test]
fn una_modifica_rifiutata_non_tocca_il_portachiavi() {
    let lab = Lab::empty();
    let app = lab.app();
    let server = deliveries([]);
    add(&app, "Altra", &server);
    let ditta = add(&app, "Ditta", &server);
    let asked = Arc::new(Mutex::new(Vec::new()));
    let ask = asked.clone();
    *lab.secrets.before.lock().unwrap() = Some(Arc::new(move |what, _| {
        ask.lock().unwrap().push(what);
    }));
    for (wrong, expected) in [
        (json!({ "name": "ALTRA" }), "casella_doppia"),
        (json!({ "name": "" }), "casella_non_valida"),
        (json!({ "host": "a b" }), "casella_non_valida"),
        (json!({ "port": 0 }), "casella_non_valida"),
        (json!({ "id": 99 }), "casella_assente"),
    ] {
        let changed = with(saved(&ditta), json!({ "password": "nuova" }));
        let changed = app.backend.save_mailbox(input(with(changed, wrong)));
        assert_eq!(code(changed), expected);
    }
    assert_eq!(*asked.lock().unwrap(), [] as [&str; 0]);
    assert_eq!(password(&lab, ditta.id).as_deref(), Some(PASSWORD));
}

/// Makes the store of the application refuse something.
fn break_store(lab: &Lab, what: &str) {
    let database = rusqlite::Connection::open(lab.temp.path().join("dati/app.sqlite")).unwrap();
    let trigger =
        format!("CREATE TRIGGER rotto BEFORE {what} BEGIN SELECT RAISE(ABORT, 'no'); END");
    database.execute_batch(&trigger).unwrap();
}

#[test]
fn se_la_password_di_prima_non_si_rimette_lo_si_dice() {
    let lab = Lab::empty();
    let app = lab.app();
    let server = deliveries([]);
    let ditta = add(&app, "Ditta", &server);
    break_store(&lab, "UPDATE ON mailboxes");
    let change = || {
        let changed = json!({ "host": "localhost", "password": "nuova" });
        let changed = with(saved(&ditta), changed);
        app.backend.save_mailbox(input(changed)).unwrap_err()
    };
    let error = change();
    assert_eq!(error.message, "Errore nell'archivio delle impostazioni.");
    assert_eq!(password(&lab, ditta.id).as_deref(), Some(PASSWORD));

    // The keychain goes away after it has taken the new one.
    let (missing, sets) = (lab.secrets.missing.clone(), Mutex::new(0));
    *lab.secrets.before.lock().unwrap() = Some(Arc::new(move |what, _| {
        if what == "set" {
            let mut sets = sets.lock().unwrap();
            *sets += 1;
            missing.store(*sets > 1, Ordering::Relaxed);
        }
    }));
    let error = change();
    assert_eq!(error.code, "impostazioni");
    assert_eq!(
        error.message,
        "Errore nell'archivio delle impostazioni. La casella è rimasta com'era, ma non è stato \
         possibile rimettere la sua password: inseriscila di nuovo."
    );
}

#[test]
fn un_ripristino_a_meta_dice_che_le_caselle_non_ci_sono_piu() {
    let lab = Lab::empty();
    let app = lab.app();
    let server = deliveries([]);
    add(&app, "A", &server);
    add(&app, "B", &server);
    app.backend.set_setting("zoom", "150").unwrap();
    break_store(&lab, "DELETE ON settings");
    lab.secrets.missing.store(true, Ordering::Relaxed);
    let error = app.backend.reset_settings().unwrap_err();
    assert_eq!(error.code, "impostazioni");
    assert_eq!(
        error.message,
        "Errore nell'archivio delle impostazioni. Caselle eliminate: «A», «B». Le altre \
         impostazioni non sono state ripristinate. Il portachiavi del sistema non è \
         disponibile: le password delle caselle eliminate possono esservi rimaste."
    );
    // Of mailboxes there is nothing more to say.
    let error = app.backend.reset_settings().unwrap_err();
    assert_eq!(
        error.message,
        "Errore nell'archivio delle impostazioni. Le altre impostazioni non sono state \
         ripristinate."
    );
    assert_eq!(app.backend.get_settings().unwrap()["zoom"], "150");
}

/// If the application ends while the keychain asks the user something, what
/// there is of the mailbox can send nothing to its server.
#[test]
fn una_casella_non_si_usa_prima_della_sua_password() {
    let lab = Lab::empty();
    let app = lab.app();
    let server = deliveries([]);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (seen_by, store) = (seen.clone(), Mutex::new(lab.store()));
    let host = server.host();
    *lab.secrets.before.lock().unwrap() = Some(Arc::new(move |what, _| {
        let mailboxes = store.lock().unwrap().mailboxes().unwrap();
        let usable = mailboxes.iter().any(|m| m.active || m.host == host);
        seen_by.lock().unwrap().push((what, usable));
    }));
    let ditta = add(&app, "Ditta", &server);
    assert_eq!(*seen.lock().unwrap(), [("delete", false), ("set", false)]);
    assert!(ditta.active && ditta.host == server.host() && ditta.has_password);
    *lab.secrets.before.lock().unwrap() = None;
    assert_eq!(app.backend.mailboxes().unwrap(), [ditta]);
    // Nothing is left of one that is refused.
    lab.secrets.missing.store(true, Ordering::Relaxed);
    let new = app.backend.save_mailbox(input(fields("Nuova", &server)));
    assert_eq!(code(new), "pec_portachiavi");
    lab.secrets.missing.store(false, Ordering::Relaxed);
    let wrong = with(fields("Nuova", &server), json!({ "host": "a b" }));
    assert_eq!(
        code(app.backend.save_mailbox(input(wrong))),
        "casella_non_valida"
    );
    assert_eq!(app.backend.mailboxes().unwrap().len(), 1);
    assert_eq!((password(&lab, 2), password(&lab, 3)), (None, None));
}

/// The numbers start again if the store is lost, the keychain does not.
#[test]
fn una_casella_nuova_non_eredita_una_password() {
    let lab = Lab::empty();
    let app = lab.app();
    let server = deliveries([]);
    let old = Password::new("vecchia".into());
    lab.secrets.kept.set(1, &old).unwrap();
    lab.secrets.kept.set(2, &old).unwrap();
    let mut without = fields("Senza", &server);
    without.as_object_mut().unwrap().remove("password");
    let without = app.backend.save_mailbox(input(without)).unwrap();
    assert_eq!((without.id, without.has_password), (1, false));
    assert_eq!(password(&lab, 1), None);
    assert_eq!(add(&app, "Completa", &server).id, 2);
    assert_eq!(password(&lab, 2).as_deref(), Some(PASSWORD));
}

#[test]
fn elimina_la_casella_con_progresso_e_password() {
    let lab = Lab::empty();
    let app = opened(&lab);
    let server = deliveries([1]);
    let ditta = add(&app, "Ditta", &server);
    app.backend.fetch_pec(None).unwrap();
    app.wait_fetched();
    app.wait_finished();
    let progress = || lab.store().pec_progress(ditta.id, &lab.root()).unwrap();
    assert!(progress().is_some());

    let removed = app.backend.delete_mailbox(ditta.id).unwrap();
    assert_eq!(json!(removed), json!({}));
    assert_eq!(json!(app.backend.mailboxes().unwrap()), json!([]));
    assert_eq!((password(&lab, ditta.id), progress()), (None, None));
    assert_eq!(
        json!(app.backend.pec_state()),
        json!({ "fetching": false, "lastResults": [] })
    );
    // The files stay.
    assert_eq!(downloaded(&lab.root(), "Ditta"), 2);
    app.backend.delete_mailbox(ditta.id).unwrap();
}

#[test]
fn prova_della_casella() {
    let lab = Lab::empty();
    let app = lab.app();
    let server = deliveries([1, 2]);
    let test = |fields: Value| app.backend.test_mailbox(input(fields));
    let good = fields("", &server);
    assert_eq!(json!(test(good.clone()).unwrap()), json!({ "messages": 2 }));
    assert_eq!(app.backend.mailboxes().unwrap(), []);

    for (wrong, expected) in [
        (json!({ "password": "no" }), "pec_accesso"),
        (json!({ "password": "" }), "casella_non_valida"),
        (json!({ "folder": "Altro" }), "pec_cartella"),
        (json!({ "port": 70000 }), "casella_non_valida"),
        (json!({ "port": 1 }), "pec_connessione"),
    ] {
        assert_eq!(code(test(with(good.clone(), wrong))), expected);
    }

    // The saved password, unless one is given.
    let ditta = saved(&add(&app, "Ditta", &server));
    assert_eq!(test(ditta.clone()).unwrap().messages, 2);
    let error = test(with(ditta.clone(), json!({ "password": "no" }))).unwrap_err();
    assert_eq!(error.code, "pec_accesso");
    assert!(!error.message.contains(USER) && !error.message.contains("SERVER"));
    lab.secrets.missing.store(true, Ordering::Relaxed);
    assert_eq!(code(test(ditta)), "pec_portachiavi");
}

/// The way of the application, whoever keeps the passwords.
#[test]
fn senza_tls_non_si_parla() {
    let lab = Lab::empty();
    let store = Store::open(&lab.temp.path().join("dati/app.sqlite")).unwrap();
    let backend = Backend::with_secrets(store, Box::new(MemorySecrets::default()));
    let server = deliveries([]);
    let result = backend.test_mailbox(input(fields("Ditta", &server)));
    assert_eq!(code(result), "pec_connessione");
    assert!(!server.take_commands().iter().any(|c| c.contains("LOGIN")));
}

#[test]
fn scarica_e_scandisce() {
    let lab = Lab::empty();
    let app = lab.app();
    let server = deliveries([1, 2, 3]);
    let ditta = add(&app, "Ditta", &server);
    assert_eq!(code(app.backend.fetch_pec(None)), "nessuna_cartella");
    app.open(&lab.root());
    app.wait_finished();
    assert_eq!(code(app.backend.fetch_pec(Some(99))), "casella_assente");

    app.backend.fetch_pec(None).unwrap();
    // The list is brought up to date first.
    assert_eq!(app.wait_finished().added, 0);
    let Event::PecProgress(progress) = app.next() else {
        panic!("no progress");
    };
    assert_eq!(
        json!(progress),
        json!({ "mailboxId": ditta.id, "done": 0, "total": 3 })
    );
    let results = app.wait_fetched();
    assert_eq!(
        json!(results),
        json!([{ "mailboxId": ditta.id, "name": "Ditta", "saved": 3, "alreadyThere": 0,
                 "skipped": 0, "interrupted": false }])
    );
    let last = PecState {
        fetching: false,
        last_results: results,
    };
    assert_eq!(app.backend.pec_state(), last);
    assert_eq!(app.wait_finished().added, 3);
    let rows = app.list(Filter::default()).rows;
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|row| row.from_pec));
}

/// The scan may have already been where the new files are.
#[test]
fn una_scansione_durante_lo_scaricamento_ne_fa_seguire_un_altra() {
    let lab = Lab::with_fixtures();
    let mut app = opened(&lab);
    let server = deliveries([1]);
    server.state().messages[0].slow = Some(Duration::from_millis(5));
    add(&app, "Ditta", &server);
    app.backend.fetch_pec(None).unwrap();
    wait_body(&server);
    // The scan has its list of files, and waits.
    let held = hold_scans(&mut app);
    let start = Instant::now();
    app.backend.start_scan().unwrap();
    app.wait_progress();
    assert_eq!(app.wait_fetched()[0].saved, 1);
    // The scan is asked for just after that is told: this waits for it.
    app.backend.fetch_pec(None).unwrap();
    // But not for the one that is held.
    assert!(start.elapsed() < HELD / 2, "{:?}", start.elapsed());
    app.backend.cancel_fetch();
    held.store(false, Ordering::Relaxed);
    app.wait_fetched();
    wait_for("not scanned", || app.list(Filter::default()).total == 7);
}

#[test]
fn cio_che_e_gia_nella_cartella_non_si_salva_di_nuovo() {
    let lab = Lab::empty();
    let app = opened(&lab);
    let server = deliveries([1]);
    let ditta = add(&app, "Ditta", &server);
    // No scan has seen it.
    fs::write(lab.root().join("mia.xml"), invoice(1)).unwrap();
    app.backend.fetch_pec(None).unwrap();
    let there = PecResult {
        already_there: 1,
        ..result(&ditta, 0)
    };
    assert_eq!(app.wait_fetched(), std::slice::from_ref(&there));
    app.close();

    // Nor at the start, when the first scan runs too.
    lab.store()
        .clear_pec_progress(ditta.id, &lab.root())
        .unwrap();
    fs::rename(lab.root().join("mia.xml"), lab.root().join("tua.xml")).unwrap();
    server.add(delivery(2));
    fs::write(lab.root().join("altra.xml"), invoice(2)).unwrap();
    let app = lab.app();
    app.backend.library_state();
    let there = PecResult {
        already_there: 2,
        ..there
    };
    assert_eq!(app.wait_fetched(), [there]);
    assert_eq!(files(&lab.root()).len(), 2);
}

#[test]
fn nessun_doppione_durante_la_prima_scansione() {
    let lab = Lab::with_many(1500);
    for n in 1..=5 {
        fs::write(lab.root().join(format!("zz{n}.xml")), invoice(n)).unwrap();
    }
    let app = lab.app();
    let server = deliveries(1..=5);
    let ditta = add(&app, "Ditta", &server);
    app.open(&lab.root());
    app.backend.fetch_pec(None).unwrap();
    assert!(app.backend.pec_state().fetching);
    let there = PecResult {
        already_there: 5,
        ..result(&ditta, 0)
    };
    assert_eq!(app.wait_fetched(), [there]);
    assert!(!lab.root().join("PEC").exists());
}

#[test]
fn se_la_scansione_si_annulla_non_si_scarica() {
    let lab = Lab::with_fixtures();
    let mut app = lab.gated();
    let server = deliveries([1]);
    add(&app, "Ditta", &server);
    app.open(&lab.root());
    app.wait_progress();
    app.backend.fetch_pec(None).unwrap();
    thread::sleep(A_WHILE);
    assert!(app.backend.pec_state().fetching);
    app.backend.cancel_scan();
    app.gate = None;
    let results = app.wait_fetched();
    assert_eq!(
        results[0].problem.as_deref(),
        Some(
            "Non è stato possibile aggiornare l'elenco delle fatture: per non salvarne di \
             doppie non è stato scaricato nulla."
        )
    );
    assert!(!results[0].interrupted);
    assert_eq!(server.connections(), 0);
    // The next one makes a scan of its own.
    app.backend.fetch_pec(None).unwrap();
    assert_eq!(app.wait_fetched()[0].saved, 1);
}

#[test]
fn se_la_scansione_fallisce_non_si_scarica() {
    let lab = Lab::empty();
    let app = opened(&lab);
    let server = deliveries([1]);
    add(&app, "A", &server);
    add(&app, "B", &server);
    spoil(&index_path(&lab.temp.path().join("dati"), &lab.root()).unwrap());
    app.backend.fetch_pec(None).unwrap();
    let results = app.wait_fetched();
    assert_eq!(results.len(), 2);
    for result in &results {
        let problem = result.problem.as_deref().unwrap();
        assert!(problem.starts_with("Non è stato possibile aggiornare l'elenco"));
        assert!(!result.interrupted);
    }
    assert_eq!(server.connections(), 0);
    assert!(app.backend.library_state().folder_problem.is_some());
}

#[test]
fn annulla_mentre_si_aspetta_la_scansione() {
    let lab = Lab::with_fixtures();
    let app = lab.gated();
    let server = deliveries([1]);
    let ditta = add(&app, "Ditta", &server);
    app.open(&lab.root());
    app.wait_progress();
    app.backend.fetch_pec(None).unwrap();
    let start = Instant::now();
    app.backend.cancel_fetch();
    // The scan is still held.
    let interrupted = PecResult {
        interrupted: true,
        ..result(&ditta, 0)
    };
    assert_eq!(app.wait_fetched(), [interrupted]);
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(server.connections(), 0);
    assert!(app.backend.library_state().scanning);
}

/// Opening it again cancels its scan and starts another.
#[test]
fn la_cartella_riaperta_mentre_si_aspetta_la_scansione() {
    let lab = Lab::with_fixtures();
    let mut app = opened(&lab);
    let server = deliveries([1]);
    add(&app, "Ditta", &server);
    let held = hold_scans(&mut app);
    app.backend.start_scan().unwrap();
    app.wait_progress();
    app.backend.fetch_pec(None).unwrap();
    thread::scope(|scope| {
        let backend = &app.backend;
        let root = lab.root();
        let open = scope.spawn(move || backend.open_folder(root.to_str().unwrap()));
        // It waits for the scan, which waits for this.
        thread::sleep(A_WHILE);
        held.store(false, Ordering::Relaxed);
        open.join().unwrap().unwrap();
    });
    let results = app.wait_fetched();
    assert_eq!((&results[0].problem, results[0].saved), (&None, 1));
}

#[test]
fn una_casella_fallisce() {
    let lab = Lab::empty();
    let app = opened(&lab);
    let (refusing, first, second) = (deliveries([1]), deliveries([2]), deliveries([3]));
    refusing.state().password = "cambiata".into();
    let refused = add(&app, "A", &refusing);
    let b = add(&app, "B", &first);
    let c = add(&app, "C", &second);
    let still = with(fields("D", &refusing), json!({ "active": false }));
    app.backend.save_mailbox(input(still)).unwrap();

    app.backend.fetch_pec(None).unwrap();
    let mut results = app.wait_fetched();
    let problem = results[0].problem.take();
    assert_eq!(
        problem.as_deref(),
        Some("Il server della casella ha rifiutato l'utente o la password.")
    );
    assert_eq!(results, [result(&refused, 0), result(&b, 1), result(&c, 1)]);
    assert_eq!(app.wait_finished().added, 2);
}

#[test]
fn cio_che_e_salvato_prima_di_un_errore_si_vede() {
    let lab = Lab::empty();
    let app = opened(&lab);
    let server = deliveries([1, 2]);
    add(&app, "Ditta", &server);
    server.state().drop_at_body = Some(2);
    app.backend.fetch_pec(None).unwrap();
    assert!(app.wait_fetched()[0].problem.is_some());
    assert_eq!(app.wait_finished().added, 1);
}

#[test]
fn una_sola_casella_anche_se_non_attiva() {
    let lab = Lab::empty();
    let app = opened(&lab);
    let (first, second) = (deliveries([1]), deliveries([2]));
    add(&app, "Attiva", &first);
    let still = with(fields("Ferma", &second), json!({ "active": false }));
    let still = app.backend.save_mailbox(input(still)).unwrap();
    app.backend.fetch_pec(Some(still.id)).unwrap();
    assert_eq!(app.wait_fetched(), [result(&still, 1)]);
    assert_eq!(first.connections(), 0);
}

#[test]
fn uno_alla_volta() {
    let lab = Lab::empty();
    let app = opened(&lab);
    let server = slow();
    let ditta = add(&app, "Ditta", &server);
    app.backend.fetch_pec(None).unwrap();
    wait_body(&server);
    app.backend.fetch_pec(None).unwrap();
    app.backend.fetch_pec(Some(ditta.id)).unwrap();
    assert!(app.backend.pec_state().fetching);

    // Nor can what it uses change meanwhile.
    let before = json!(app.backend.mailboxes().unwrap());
    let changed = with(saved(&ditta), json!({ "user": "altro", "password": "x" }));
    let changed = app.backend.save_mailbox(input(changed));
    assert_eq!(code(changed), "pec_in_corso");
    assert_eq!(code(app.backend.delete_mailbox(ditta.id)), "pec_in_corso");
    assert_eq!(code(app.backend.refetch_all(ditta.id)), "pec_in_corso");
    assert_eq!(json!(app.backend.mailboxes().unwrap()), before);
    assert_eq!(password(&lab, ditta.id).as_deref(), Some(PASSWORD));

    app.backend.cancel_fetch();
    assert_eq!(app.wait_fetched().len(), 1);
    assert_eq!(server.connections(), 1);
    let rest = app.close();
    assert!(!rest.iter().any(|e| matches!(e, Event::PecFinished(_))));
}

/// Clicks, and the timer, all together.
#[test]
fn uno_solo_anche_se_chiesto_da_molti_insieme() {
    let lab = Lab::empty();
    let app = opened(&lab);
    let server = slow();
    add(&app, "Ditta", &server);
    for _ in 0..5 {
        server.take_commands();
        let before = server.connections();
        let barrier = Barrier::new(9);
        thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    barrier.wait();
                    app.backend.fetch_pec(None).unwrap();
                });
            }
            barrier.wait();
            after(&lab, &app, 15 * MINUTE);
        });
        wait_body(&server);
        thread::sleep(A_WHILE);
        assert_eq!(server.connections(), before + 1);
        app.backend.cancel_fetch();
        app.wait_fetched();
        assert!(!app.backend.pec_state().fetching);
    }
    let rest = app.close();
    assert!(!rest.iter().any(|e| matches!(e, Event::PecFinished(_))));
}

#[test]
fn annulla() {
    let lab = Lab::empty();
    let app = opened(&lab);
    // Without a download it does nothing, also to the next.
    app.backend.cancel_fetch();
    let (first, second) = (slow(), deliveries([2]));
    let a = add(&app, "A", &first);
    let b = add(&app, "B", &second);
    app.backend.fetch_pec(None).unwrap();
    wait_body(&first);
    let start = Instant::now();
    app.backend.cancel_fetch();
    let results = app.wait_fetched();
    assert!(start.elapsed() < Duration::from_secs(2));
    let interrupted = |mailbox| PecResult {
        interrupted: true,
        ..result(mailbox, 0)
    };
    assert_eq!(results, [interrupted(&a), interrupted(&b)]);
    assert_eq!(second.connections(), 0);
    assert!(!app.backend.pec_state().fetching);
}

#[test]
fn cambio_cartella_durante_lo_scaricamento() {
    let lab = Lab::empty();
    let app = opened(&lab);
    let server = deliveries([1, 2]);
    server.state().messages[1].slow = Some(Duration::from_millis(100));
    add(&app, "Ditta", &server);
    app.backend.fetch_pec(None).unwrap();
    // The second message is on its way: the first is there.
    let deadline = Instant::now() + PATIENCE;
    while downloaded(&lab.root(), "Ditta") < 2 {
        assert!(Instant::now() < deadline, "nothing downloaded");
        thread::sleep(Duration::from_millis(5));
    }
    let other = lab.temp.path().join("altra");
    fs::create_dir(&other).unwrap();
    app.open(&other);
    let results = app.wait_fetched();
    assert_eq!((results[0].saved, results[0].interrupted), (1, true));
    assert_eq!(files(&other), [] as [PathBuf; 0]);
    assert_eq!(downloaded(&lab.root(), "Ditta"), 2);
    // They are found when that folder is opened again, and the next download
    // goes on from there.
    app.open(&lab.root());
    while app.list(Filter::default()).total == 0 {
        app.wait_finished();
    }
}

/// It is not another folder: the download goes on.
#[test]
fn la_stessa_cartella_riaperta_non_ferma_lo_scaricamento() {
    let lab = Lab::empty();
    let app = opened(&lab);
    let server = deliveries([1]);
    server.state().messages[0].slow = Some(Duration::from_millis(2));
    add(&app, "Ditta", &server);
    app.backend.fetch_pec(None).unwrap();
    wait_body(&server);
    app.open(&lab.root());
    let results = app.wait_fetched();
    assert_eq!((results[0].saved, results[0].interrupted), (1, false));
    while app.list(Filter::default()).total == 0 {
        app.wait_finished();
    }
}

#[test]
fn portachiavi_assente() {
    let lab = Lab::empty();
    let app = opened(&lab);
    let server = deliveries([1]);
    let ditta = add(&app, "Ditta", &server);
    lab.secrets.missing.store(true, Ordering::Relaxed);

    app.backend.fetch_pec(None).unwrap();
    let results = app.wait_fetched();
    let problem = results[0].problem.as_deref().unwrap();
    assert!(problem.starts_with("Il portachiavi del sistema non è disponibile. "));
    assert!(problem.contains("riavviarla"), "{problem}");
    assert_eq!(server.connections(), 0);

    // Nothing is saved.
    let new = app.backend.save_mailbox(input(fields("Nuova", &server)));
    assert_eq!(code(new), "pec_portachiavi");
    let changed = with(saved(&ditta), json!({ "name": "Altra", "password": "x" }));
    let changed = app.backend.save_mailbox(input(changed));
    assert_eq!(code(changed), "pec_portachiavi");
    let mailboxes = app.backend.mailboxes().unwrap();
    let unknown = Mailbox {
        has_password: false,
        ..ditta
    };
    assert_eq!(mailboxes, [unknown]);
}

/// Or whoever has lost the keychain would keep the mailboxes for ever.
#[test]
fn senza_portachiavi_si_elimina_con_un_avviso() {
    let lab = Lab::empty();
    let app = lab.app();
    let server = deliveries([]);
    let [a, _, _] = ["A", "B", "C"].map(|name| add(&app, name, &server));
    lab.secrets.missing.store(true, Ordering::Relaxed);
    let removed = app.backend.delete_mailbox(a.id).unwrap();
    assert_eq!(
        json!(removed),
        json!({ "warning": "Il portachiavi del sistema non è disponibile: la password della \
                            casella eliminata può esservi rimasta." })
    );
    assert_eq!(app.backend.mailboxes().unwrap().len(), 2);

    app.backend.set_setting("zoom", "150").unwrap();
    let removed = app.backend.reset_settings().unwrap();
    assert_eq!(
        json!(removed),
        json!({ "warning": "Il portachiavi del sistema non è disponibile: le password delle \
                            caselle eliminate possono esservi rimaste." })
    );
    assert_eq!(app.backend.mailboxes().unwrap(), []);
    assert!(app.backend.get_settings().unwrap().is_empty());
}

/// Each mailbox goes with its password or stays with it.
#[test]
fn un_portachiavi_che_rifiuta_lascia_la_casella_intera() {
    let lab = Lab::empty();
    let app = lab.app();
    let server = deliveries([]);
    let [a, b, c] = ["A", "B", "C"].map(|name| add(&app, name, &server));
    lab.secrets.refusing.lock().unwrap().push(b.id);
    assert_eq!(code(app.backend.delete_mailbox(b.id)), "pec_portachiavi");
    assert_eq!(app.backend.mailboxes().unwrap().len(), 3);

    app.backend.set_setting("zoom", "150").unwrap();
    let error = app.backend.reset_settings().unwrap_err();
    assert_eq!(error.code, "pec_portachiavi");
    assert_eq!(
        error.message,
        "Il portachiavi del sistema ha rifiutato l'operazione. Caselle rimaste: «B». Caselle \
         eliminate: «A», «C». Le altre impostazioni non sono state ripristinate."
    );
    assert_eq!(app.backend.mailboxes().unwrap(), std::slice::from_ref(&b));
    let passwords = [a.id, b.id, c.id].map(|id| password(&lab, id).is_some());
    assert_eq!(passwords, [false, true, false]);
    assert_eq!(app.backend.get_settings().unwrap()["zoom"], "150");

    // Once it lets go, the rest goes too.
    lab.secrets.refusing.lock().unwrap().clear();
    assert_eq!(json!(app.backend.reset_settings().unwrap()), json!({}));
    assert_eq!(app.backend.mailboxes().unwrap(), []);
}

/// The same fault has the same code wherever it is found.
#[test]
fn un_indice_che_non_si_apre_e_un_problema_della_casella() {
    let lab = Lab::empty();
    let app = opened(&lab);
    let server = deliveries([1]);
    add(&app, "Ditta", &server);
    let index = index_path(&lab.temp.path().join("dati"), &lab.root()).unwrap();
    // After the scan, which needs it.
    *lab.secrets.before.lock().unwrap() = Some(Arc::new(move |_, _| spoil(&index)));
    app.backend.fetch_pec(None).unwrap();
    assert!(app.wait_fetched()[0].problem.is_some());
    let log = fs::read_to_string(lab.temp.path().join("dati/invoice.log")).unwrap();
    assert!(log.ends_with(" pec mailbox 1: error pec\n"), "{log}");
}

#[test]
fn senza_password_non_si_scarica() {
    let lab = Lab::empty();
    let app = opened(&lab);
    let server = deliveries([1]);
    let ditta = add(&app, "Ditta", &server);
    lab.secrets.kept.delete(ditta.id).unwrap();
    app.backend.fetch_pec(None).unwrap();
    let problem = app.wait_fetched()[0].problem.take();
    assert_eq!(problem.as_deref(), Some("Manca la password della casella."));
    // Nothing can be new: no scan follows.
    assert_eq!(app.close(), []);
}

/// Moves the clock of the timer.
fn after(lab: &Lab, app: &App, time: Duration) {
    lab.clock.advance(time);
    app.backend.look_at_the_clock();
}

#[test]
fn intervallo() {
    let lab = Lab::empty();
    let app = opened(&lab);
    let server = deliveries([]);
    add(&app, "Ditta", &server);
    // Not when a folder is chosen, but for the interval after the start.
    thread::sleep(A_WHILE);
    assert_eq!(server.connections(), 0);
    after(&lab, &app, 15 * MINUTE);
    app.wait_fetched();

    // From the end of the last one, whoever started it.
    after(&lab, &app, 14 * MINUTE);
    app.backend.fetch_pec(None).unwrap();
    app.wait_fetched();
    after(&lab, &app, 14 * MINUTE);
    thread::sleep(A_WHILE);
    assert_eq!(server.connections(), 2);
    after(&lab, &app, MINUTE);
    app.wait_fetched();
    assert_eq!(server.connections(), 3);

    // A new interval counts at once.
    app.backend.set_setting("pec_interval", "0").unwrap();
    after(&lab, &app, 60 * 24 * MINUTE);
    thread::sleep(A_WHILE);
    assert_eq!(server.connections(), 3);
    app.backend.set_setting("pec_interval", "60").unwrap();
    app.wait_fetched();
    after(&lab, &app, 59 * MINUTE);
    thread::sleep(A_WHILE);
    assert_eq!(server.connections(), 4);
}

/// The interval does not count the time of the download.
#[test]
fn l_intervallo_conta_dalla_fine() {
    let lab = Lab::empty();
    let app = opened(&lab);
    let server = slow();
    add(&app, "Ditta", &server);
    app.backend.fetch_pec(None).unwrap();
    wait_body(&server);
    after(&lab, &app, 60 * MINUTE);
    app.backend.cancel_fetch();
    app.wait_fetched();
    after(&lab, &app, 14 * MINUTE);
    thread::sleep(A_WHILE);
    assert_eq!(server.connections(), 1);
    after(&lab, &app, MINUTE);
    wait_connections(&server, 2);
}

#[test]
fn all_avvio_scarica_una_volta_anche_senza_intervallo() {
    let lab = Lab::empty();
    let app = opened(&lab);
    let server = deliveries([1]);
    add(&app, "Ditta", &server);
    app.backend.set_setting("pec_interval", "0").unwrap();
    app.close();

    let app = lab.app();
    app.backend.library_state();
    assert_eq!(app.wait_fetched()[0].saved, 1);
    after(&lab, &app, 60 * 24 * MINUTE);
    thread::sleep(A_WHILE);
    assert_eq!(server.connections(), 1);
}

/// Without active mailboxes, or without the folder, nobody is told anything.
#[test]
fn da_solo_non_scarica_se_non_c_e_da_dove_o_dove() {
    let lab = Lab::empty();
    let app = opened(&lab);
    after(&lab, &app, 15 * MINUTE);
    thread::sleep(A_WHILE);
    let server = deliveries([1]);
    add(&app, "Ditta", &server);
    fs::remove_dir(lab.root()).unwrap();
    after(&lab, &app, 15 * MINUTE);
    thread::sleep(A_WHILE);
    assert_eq!(server.connections(), 0);
    assert_eq!(app.close(), []);
}

#[test]
fn avanzamento_non_inonda() {
    let lab = Lab::empty();
    let app = opened(&lab);
    let server = ImapServer::start((0..3000).map(|_| "Subject: no\r\n\r\nciao".to_owned()));
    add(&app, "Ditta", &server);
    let told = Arc::new(Mutex::new((0, 0, false)));
    let listener = told.clone();
    app.backend.set_events(Box::new(move |event| {
        let mut told = listener.lock().unwrap();
        match event {
            Event::PecProgress(_) => told.0 += 1,
            Event::PecFinished(results) => {
                told.1 = results.len();
                told.2 = true;
            }
            _ => {}
        }
    }));
    let start = Instant::now();
    app.backend.fetch_pec(None).unwrap();
    while !told.lock().unwrap().2 {
        assert!(start.elapsed() < PATIENCE);
        thread::sleep(Duration::from_millis(1));
    }
    let most = start.elapsed().as_millis() / 100 + 1;
    let (progress, results, _) = *told.lock().unwrap();
    assert_eq!(results, 1);
    assert!((1..=most).contains(&progress), "{progress} of {most}");
}

#[test]
fn refetch_all() {
    let lab = Lab::empty();
    let app = opened(&lab);
    let (first, second) = (deliveries([1]), deliveries([2]));
    let ditta = add(&app, "Ditta", &first);
    let altra = add(&app, "Altra", &second);
    app.backend.fetch_pec(None).unwrap();
    app.wait_fetched();
    app.wait_finished();
    let elsewhere = lab.temp.path().join("altrove");
    fs::create_dir(&elsewhere).unwrap();
    let far = Progress {
        uid_validity: 7,
        last_uid: 40,
    };
    let store = lab.store();
    for (mailbox, folder) in [(ditta.id, &elsewhere), (altra.id, &lab.root())] {
        store.set_pec_progress(mailbox, folder, far).unwrap();
    }

    app.backend.refetch_all(ditta.id).unwrap();
    let again = PecResult {
        already_there: 1,
        ..result(&ditta, 0)
    };
    assert_eq!(app.wait_fetched(), [again]);
    assert_eq!(second.connections(), 1);
    let progress = |mailbox, folder: &Path| store.pec_progress(mailbox, folder).unwrap();
    assert_eq!(progress(ditta.id, &elsewhere), Some(far));
    assert_eq!(progress(altra.id, &lab.root()), Some(far));
    assert_eq!(progress(ditta.id, &lab.root()).unwrap().last_uid, 1);
    assert_eq!(code(app.backend.refetch_all(99)), "casella_assente");
}

#[test]
fn ripristino() {
    let lab = Lab::empty();
    let app = opened(&lab);
    let (first, second) = (deliveries([1]), slow());
    let ditta = add(&app, "Ditta", &first);
    let lenta = add(&app, "Lenta", &second);
    app.backend.fetch_pec(None).unwrap();
    wait_body(&second);

    app.backend.reset_settings().unwrap();
    let state = json!({ "fetching": false, "lastResults": [] });
    assert_eq!(json!(app.backend.pec_state()), state);
    assert_eq!(app.backend.mailboxes().unwrap(), []);
    for id in [ditta.id, lenta.id] {
        assert_eq!(password(&lab, id), None);
        assert_eq!(lab.store().pec_progress(id, &lab.root()).unwrap(), None);
    }
    assert_eq!(downloaded(&lab.root(), "Ditta"), 2);
}

#[test]
fn la_chiusura_ferma_lo_scaricamento() {
    let lab = Lab::empty();
    let app = opened(&lab);
    let server = slow();
    add(&app, "Ditta", &server);
    app.backend.fetch_pec(None).unwrap();
    wait_body(&server);
    let start = Instant::now();
    app.backend.shut_down();
    assert!(start.elapsed() < Duration::from_secs(5));
    assert!(app.wait_fetched()[0].interrupted);
    // No other starts, by hand or by itself.
    app.backend.fetch_pec(None).unwrap();
    after(&lab, &app, 60 * MINUTE);
    thread::sleep(A_WHILE);
    assert!(!app.backend.pec_state().fetching);
    assert_eq!(server.connections(), 1);
    let rest = app.close();
    assert!(!rest.iter().any(|e| matches!(e, Event::PecFinished(_))));
}

/// Here the keychain asks the user something, who has gone away.
#[test]
fn la_chiusura_aspetta_cinque_secondi_e_non_di_piu() {
    let lab = Lab::empty();
    let app = opened(&lab);
    let server = deliveries([1]);
    add(&app, "Ditta", &server);
    let (held, asked) = hold_passwords(&lab);
    app.backend.fetch_pec(None).unwrap();
    wait_for("no password asked", || asked.load(Ordering::Relaxed));
    let start = Instant::now();
    app.backend.shut_down();
    // Well before what is held is let go.
    let waited = start.elapsed().as_secs_f32();
    assert!((4.9..7.0).contains(&waited), "{waited}");
    assert!(app.backend.pec_state().fetching);
    held.store(false, Ordering::Relaxed);
    assert!(app.wait_fetched()[0].interrupted);
    assert_eq!(server.connections(), 0);
}

/// Nor does the reset wait for it for ever, and what it says later is not kept.
#[test]
fn il_ripristino_lascia_indietro_uno_scaricamento_che_non_finisce() {
    let lab = Lab::empty();
    let app = opened(&lab);
    let server = deliveries([1]);
    add(&app, "Ditta", &server);
    let (held, asked) = hold_passwords(&lab);
    app.backend.fetch_pec(None).unwrap();
    wait_for("no password asked", || asked.load(Ordering::Relaxed));
    let start = Instant::now();
    app.backend.reset_settings().unwrap();
    assert!(start.elapsed() < Duration::from_secs(7));
    assert_eq!(app.backend.mailboxes().unwrap(), []);
    held.store(false, Ordering::Relaxed);
    app.wait_fetched();
    assert_eq!(
        json!(app.backend.pec_state()),
        json!({ "fetching": false, "lastResults": [] })
    );
    assert_eq!(server.connections(), 0);
    assert_eq!(files(&lab.root()), [] as [PathBuf; 0]);
}

/// The server accepts and says nothing, and would be waited for a minute.
#[test]
fn la_chiusura_non_aspetta_un_server_muto() {
    let lab = Lab::empty();
    let app = opened(&lab);
    let server = deliveries([]);
    server.state().silent = true;
    add(&app, "Ditta", &server);
    app.backend.fetch_pec(None).unwrap();
    wait_connections(&server, 1);
    let start = Instant::now();
    app.close();
    assert!(start.elapsed() < Duration::from_secs(4));
}
