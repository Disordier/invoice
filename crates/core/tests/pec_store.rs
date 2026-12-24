//! The PEC mailboxes, the progress of their download and their passwords.

use std::fs;
use std::path::PathBuf;

use invoice_core::pec::{MemorySecrets, NewMailbox, Password, Progress, Secrets, system_secrets};
use invoice_core::{Store, StoreError};
use tempfile::TempDir;

fn new_store() -> (TempDir, PathBuf, Store) {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("app.sqlite");
    let store = Store::open(&path).unwrap();
    (dir, path, store)
}

fn mailbox(name: &str) -> NewMailbox {
    NewMailbox {
        name: name.into(),
        host: "imap.example.test".into(),
        port: 993,
        user: "ditta@pec.example.test".into(),
        folder: "INBOX".into(),
        active: true,
    }
}

fn progress(uid_validity: u32, last_uid: u32) -> Progress {
    Progress {
        uid_validity,
        last_uid,
    }
}

#[test]
fn le_caselle_restano_dopo_la_riapertura() {
    let (_dir, path, store) = new_store();
    assert!(store.mailboxes().unwrap().is_empty());
    let second = store.add_mailbox(&mailbox("studio")).unwrap();
    let mut new = mailbox("Ditta");
    new.active = false;
    new.port = u16::MAX;
    let first = store.add_mailbox(&new).unwrap();
    assert_eq!(
        (first.name.as_str(), first.port, first.active),
        ("Ditta", u16::MAX, false)
    );
    assert_ne!(first.id, second.id);
    drop(store);

    let store = Store::open(&path).unwrap();
    // By name, regardless of case.
    assert_eq!(store.mailboxes().unwrap(), [first, second]);
}

#[test]
fn una_casella_si_modifica() {
    let (_dir, _path, store) = new_store();
    let mut changed = store.add_mailbox(&mailbox("uno")).unwrap();
    changed.name = "Uno".into();
    changed.port = 1993;
    changed.active = false;
    // Its own name, with another case, is not a duplicate.
    let before = store.mailboxes().unwrap();
    store.check_update(&changed).unwrap();
    assert_eq!(store.mailboxes().unwrap(), before);
    store.update_mailbox(&changed).unwrap();
    assert_eq!(store.mailboxes().unwrap(), [changed.clone()]);

    changed.id += 1;
    let error = store.check_update(&changed).unwrap_err();
    assert!(matches!(error, StoreError::NoSuchMailbox), "{error:?}");
    let error = store.update_mailbox(&changed).unwrap_err();
    assert!(matches!(error, StoreError::NoSuchMailbox), "{error:?}");
    assert_eq!(error.to_string(), "la casella non esiste");
}

#[test]
fn nomi_doppi_rifiutati() {
    let (_dir, _path, store) = new_store();
    let first = store.add_mailbox(&mailbox("Società")).unwrap();
    let mut second = store.add_mailbox(&mailbox("altra")).unwrap();
    let before = store.mailboxes().unwrap();

    // Also beyond ASCII.
    let error = store.add_mailbox(&mailbox("SOCIETÀ")).unwrap_err();
    assert!(
        matches!(&error, StoreError::DuplicateMailbox(name) if *name == first.name),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "esiste già una casella con il nome «Società»"
    );
    second.name = "società".into();
    let error = store.check_update(&second).unwrap_err();
    assert!(
        matches!(error, StoreError::DuplicateMailbox(_)),
        "{error:?}"
    );
    let error = store.update_mailbox(&second).unwrap_err();
    assert!(
        matches!(error, StoreError::DuplicateMailbox(_)),
        "{error:?}"
    );
    assert_eq!(store.mailboxes().unwrap(), before);
}

#[test]
fn campi_non_validi_rifiutati_senza_scrivere() {
    let (_dir, _path, store) = new_store();
    let good = store.add_mailbox(&mailbox(&"è".repeat(60))).unwrap();
    let workdir = TempDir::new().unwrap();
    store
        .set_pec_progress(good.id, workdir.path(), progress(1, 2))
        .unwrap();

    let long = "a".repeat(61);
    let mut wrong: Vec<NewMailbox> = Vec::new();
    // Not the name of a folder.
    for name in [
        "",
        "   ",
        long.as_str(),
        "a/b",
        "a\\b",
        "..",
        "a.",
        " a",
        "CON",
        "a\nb",
        "a:b",
        "a\u{202e}b",
    ] {
        wrong.push(mailbox(name));
    }
    for host in ["", "imap example.test", "imap.example.test/x", "a\r\nb"] {
        let mut new = mailbox("x");
        new.host = host.into();
        wrong.push(new);
    }
    let mut new = mailbox("x");
    new.port = 0;
    wrong.push(new);
    // A line break would start another IMAP command.
    for text in ["", "  ", "a\r\nDELETE INBOX", "a\0b"] {
        let mut new = mailbox("x");
        new.user = text.into();
        wrong.push(new);
        let mut new = mailbox("x");
        new.folder = text.into();
        wrong.push(new);
    }

    let before = store.mailboxes().unwrap();
    for new in wrong {
        let error = store.add_mailbox(&new).unwrap_err();
        assert!(
            matches!(error, StoreError::InvalidMailbox(_)),
            "{new:?}: {error:?}"
        );
        let mut changed = good.clone();
        changed.name = new.name.clone();
        changed.host = new.host.clone();
        changed.port = new.port;
        changed.user = new.user.clone();
        changed.folder = new.folder.clone();
        if changed.name == "x" {
            changed.name = good.name.clone();
        }
        let error = store.check_update(&changed).unwrap_err();
        assert!(
            matches!(error, StoreError::InvalidMailbox(_)),
            "{new:?}: {error:?}"
        );
        let error = store.update_mailbox(&changed).unwrap_err();
        assert!(
            matches!(error, StoreError::InvalidMailbox(_)),
            "{new:?}: {error:?}"
        );
    }
    assert_eq!(store.mailboxes().unwrap(), before);
    assert_eq!(
        store.pec_progress(good.id, workdir.path()).unwrap(),
        Some(progress(1, 2))
    );
}

#[test]
fn il_progresso_e_di_ogni_cartella_di_lavoro() {
    let (_dir, path, store) = new_store();
    let id = store.add_mailbox(&mailbox("uno")).unwrap().id;
    let other = store.add_mailbox(&mailbox("due")).unwrap().id;
    let work = TempDir::new().unwrap();
    let (a, b) = (work.path().join("a"), work.path().join("b"));
    fs::create_dir(&a).unwrap();
    fs::create_dir(&b).unwrap();

    assert_eq!(store.pec_progress(id, &a).unwrap(), None);
    store.set_pec_progress(id, &a, progress(7, 1)).unwrap();
    store
        .set_pec_progress(id, &a, progress(u32::MAX, u32::MAX))
        .unwrap();
    store.set_pec_progress(id, &b, progress(7, 3)).unwrap();
    store.set_pec_progress(other, &a, progress(9, 9)).unwrap();
    drop(store);

    let store = Store::open(&path).unwrap();
    // The same folder, said in another way.
    let again = b.join("..").join("a");
    assert_eq!(
        store.pec_progress(id, &again).unwrap(),
        Some(progress(u32::MAX, u32::MAX))
    );
    assert_eq!(store.pec_progress(id, &b).unwrap(), Some(progress(7, 3)));

    store.clear_pec_progress(id, &again).unwrap();
    assert_eq!(store.pec_progress(id, &a).unwrap(), None);
    assert_eq!(store.pec_progress(id, &b).unwrap(), Some(progress(7, 3)));
    assert_eq!(store.pec_progress(other, &a).unwrap(), Some(progress(9, 9)));
}

#[test]
fn togliere_una_casella_toglie_il_progresso() {
    let (_dir, path, store) = new_store();
    let gone = store.add_mailbox(&mailbox("uno")).unwrap().id;
    let kept = store.add_mailbox(&mailbox("due")).unwrap().id;
    let work = TempDir::new().unwrap();
    store
        .set_pec_progress(gone, work.path(), progress(1, 2))
        .unwrap();
    store
        .set_pec_progress(kept, work.path(), progress(1, 3))
        .unwrap();

    store.remove_mailbox(gone).unwrap();
    // Already gone.
    store.remove_mailbox(gone).unwrap();
    assert_eq!(store.pec_progress(gone, work.path()).unwrap(), None);
    assert_eq!(
        store.pec_progress(kept, work.path()).unwrap(),
        Some(progress(1, 3))
    );
    let rows: i64 = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row("SELECT count(*) FROM pec_progress", [], |row| row.get(0))
        .unwrap();
    assert_eq!(rows, 1);

    // A download that ends after the removal leaves nothing behind.
    let error = store
        .set_pec_progress(gone, work.path(), progress(1, 4))
        .unwrap_err();
    assert!(matches!(error, StoreError::NoSuchMailbox), "{error:?}");
    // The number, and so the password in the keychain, is not taken again.
    store.remove_mailbox(kept).unwrap();
    let next = store.add_mailbox(&mailbox("tre")).unwrap().id;
    assert!(next != gone && next != kept);
}

#[test]
fn cambiare_server_utente_o_cartella_azzera_il_progresso() {
    let (_dir, _path, store) = new_store();
    let mut changed = store.add_mailbox(&mailbox("uno")).unwrap();
    let other = store.add_mailbox(&mailbox("due")).unwrap().id;
    let work = TempDir::new().unwrap();
    store
        .set_pec_progress(other, work.path(), progress(1, 9))
        .unwrap();
    let set = || {
        store
            .set_pec_progress(changed.id, work.path(), progress(1, 2))
            .unwrap();
    };
    set();

    changed.name = "tre".into();
    changed.port = 1993;
    changed.active = false;
    store.update_mailbox(&changed).unwrap();
    assert_eq!(
        store.pec_progress(changed.id, work.path()).unwrap(),
        Some(progress(1, 2))
    );

    for field in 0..3 {
        store
            .set_pec_progress(changed.id, work.path(), progress(1, 2))
            .unwrap();
        match field {
            0 => changed.host = "imap.altro.test".into(),
            1 => changed.user = "altro@pec.example.test".into(),
            _ => changed.folder = "Fatture".into(),
        }
        store.update_mailbox(&changed).unwrap();
        assert_eq!(store.pec_progress(changed.id, work.path()).unwrap(), None);
    }
    assert_eq!(
        store.pec_progress(other, work.path()).unwrap(),
        Some(progress(1, 9))
    );
}

#[test]
fn il_progresso_si_salva_solo_se_la_casella_e_la_stessa() {
    let (_dir, _path, store) = new_store();
    let started = store.add_mailbox(&mailbox("uno")).unwrap();
    let work = TempDir::new().unwrap();
    let save = |uid| {
        store
            .save_pec_progress(&started, work.path(), progress(1, uid))
            .unwrap()
    };
    assert!(save(2));
    // What does not say which messages there are.
    let mut changed = started.clone();
    changed.name = "due".into();
    changed.port = 1993;
    changed.active = false;
    store.update_mailbox(&changed).unwrap();
    assert!(save(3));
    let saved = || store.pec_progress(started.id, work.path()).unwrap();
    assert_eq!(saved(), Some(progress(1, 3)));

    for field in 0..3 {
        let mut other = started.clone();
        match field {
            0 => other.host = "imap.altro.test".into(),
            1 => other.user = "altro@pec.example.test".into(),
            _ => other.folder = "Fatture".into(),
        }
        store.update_mailbox(&other).unwrap();
        assert!(!save(4), "{field}");
        assert_eq!(saved(), None, "{field}");
        store.update_mailbox(&started).unwrap();
    }
    store.remove_mailbox(started.id).unwrap();
    assert!(!save(5));
    assert_eq!(saved(), None);
}

#[test]
fn il_reset_non_tocca_le_caselle() {
    let (_dir, _path, store) = new_store();
    let added = store.add_mailbox(&mailbox("uno")).unwrap();
    let work = TempDir::new().unwrap();
    store
        .set_pec_progress(added.id, work.path(), progress(1, 2))
        .unwrap();
    store.set("theme", "dark").unwrap();

    store.reset(|_| Default::default()).unwrap();
    assert!(store.all().unwrap().is_empty());
    assert_eq!(
        store.pec_progress(added.id, work.path()).unwrap(),
        Some(progress(1, 2))
    );
    assert_eq!(store.mailboxes().unwrap(), [added]);
}

#[test]
fn un_archivio_della_fase_2_guadagna_le_tabelle() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("app.sqlite");
    // As the previous version made it.
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE stylesheets (
                 id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE,
                 content TEXT NOT NULL, added INTEGER NOT NULL);
             INSERT INTO settings VALUES ('theme', 'dark');
             INSERT INTO stylesheets (name, content, added) VALUES ('mio', 'x', 0);
             PRAGMA application_id = 1179664755;",
        )
        .unwrap();

    let store = Store::open(&path).unwrap();
    assert_eq!(store.get("theme").unwrap().as_deref(), Some("dark"));
    assert_eq!(store.stylesheets().unwrap()[0].name, "mio");
    assert!(store.mailboxes().unwrap().is_empty());
    let added = store.add_mailbox(&mailbox("uno")).unwrap();
    store
        .set_pec_progress(added.id, dir.path(), progress(1, 2))
        .unwrap();
    drop(store);
    assert_eq!(Store::open(&path).unwrap().mailboxes().unwrap(), [added]);
}

#[test]
fn la_password_non_si_stampa() {
    let password = Password::new("segretissima".into());
    let text = format!("{password:?} {password:#?}");
    assert_eq!(text, "Password(…) Password(…)");
    assert_eq!(password.expose(), "segretissima");
}

#[test]
fn il_portachiavi_in_memoria_va_e_torna() {
    let secrets: Box<dyn Secrets> = Box::new(MemorySecrets::default());
    let get = |mailbox| {
        let password = secrets.get(mailbox).unwrap();
        password.map(|password| password.expose().to_owned())
    };
    assert_eq!(get(1), None);
    secrets.set(1, &Password::new("una".into())).unwrap();
    secrets.set(1, &Password::new("due".into())).unwrap();
    secrets.set(2, &Password::new("tre".into())).unwrap();
    assert_eq!(get(1).as_deref(), Some("due"));
    secrets.delete(1).unwrap();
    // Already gone.
    secrets.delete(1).unwrap();
    assert_eq!(get(1), None);
    assert_eq!(get(2).as_deref(), Some("tre"));
}

/// To be run by hand, on a desktop session with a keychain:
/// `cargo test -p invoice-core --test pec_store -- --ignored`
#[test]
#[ignore = "writes in the keychain of the system"]
fn il_portachiavi_del_sistema() {
    // Not the number of a mailbox that someone may have.
    let mailbox = i64::MAX;
    let secrets = system_secrets();
    secrets
        .set(mailbox, &Password::new("prova è 1".into()))
        .unwrap();
    let read = secrets.get(mailbox).unwrap().unwrap();
    assert_eq!(read.expose(), "prova è 1");
    secrets.delete(mailbox).unwrap();
    assert!(secrets.get(mailbox).unwrap().is_none());
    secrets.delete(mailbox).unwrap();
}
