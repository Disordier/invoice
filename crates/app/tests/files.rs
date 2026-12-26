//! What is done with the files of the invoices: exported, shown in their folder,
//! counted and moved to the trash. The trash is always a fake one.

mod common;

use std::fs;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use invoice_app::backend::{
    Confirmation, DeleteReport, Event, FileCount, Filter, InvoiceId, ViewRef, html_name, plain_path,
};
use invoice_core::{Index, View, render, scan};

use common::{App, FIXTURES, Lab, code, copy_fixture, index_path, write_message};

const CHANGED: &str = "Il file è cambiato: non è stato spostato nel cestino.";
// Its only tests are for Unix.
#[cfg(unix)]
const OUTSIDE: &str = "Il file è fuori dalla cartella di lavoro: non è stato spostato nel cestino.";
const NO_BIN: &str =
    "Il cestino di sistema non è disponibile per questo file, che è rimasto dov'era.";
const FOUND_MEANWHILE: &str =
    "È stata trovata un'altra copia durante l'eliminazione: non è stata spostata nel cestino.";
const OUTDATED: &str = "Il messaggio è cambiato dopo l'ultimo aggiornamento dell'elenco: \
     non è stato spostato nel cestino. Aggiorna l'elenco e riprova.";
// Its only test is for Unix.
#[cfg(unix)]
const NOT_LISTED: &str =
    "La fattura non è in elenco in questo momento: riprova quando l'aggiornamento è terminato.";

/// A scanned folder with these fixtures at these paths.
fn open(files: &[(&str, &str)]) -> (Lab, App) {
    let lab = Lab::empty();
    for (fixture, path) in files {
        copy_fixture(fixture, &lab.root().join(path));
    }
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    (lab, app)
}

/// The same invoice in two folders, and three in one file.
fn two_copies_and_a_lot() -> (Lab, App) {
    open(&[
        ("ordinaria.xml", "a/fattura.xml"),
        ("ordinaria.xml", "b/fattura.xml"),
        ("lotto.xml", "lotto.xml"),
    ])
}

/// The real path of a file, as it is handed to the system.
fn real(lab: &Lab, relative: &str) -> PathBuf {
    plain_path(&fs::canonicalize(lab.root()).unwrap().join(relative))
}

fn taken(lab: &Lab) -> Vec<PathBuf> {
    lab.bin.taken.lock().unwrap().clone()
}

fn total(app: &App) -> u64 {
    app.list(Filter::default()).total
}

fn owned(hashes: &[&str]) -> Vec<String> {
    hashes.iter().map(|hash| hash.to_string()).collect()
}

fn count(app: &App, hashes: &[&str]) -> FileCount {
    app.backend.count_files(&owned(hashes)).unwrap()
}

/// What the user confirms after being told of `count`.
fn confirmed(count: &FileCount) -> Confirmation {
    Confirmation {
        files: count.files,
        invoices: count.invoices,
        also_gone: count.also_gone,
    }
}

/// Asks and confirms at once.
fn delete(app: &App, hashes: &[&str]) -> DeleteReport {
    let confirmation = confirmed(&count(app, hashes));
    let hashes = owned(hashes);
    app.backend.delete_invoices(&hashes, confirmation).unwrap()
}

fn scan_again(app: &App) {
    app.backend.start_scan().unwrap();
    app.wait_finished();
}

#[test]
fn si_contano_tutte_le_copie_e_tutte_le_fatture_dei_file() {
    let (lab, app) = two_copies_and_a_lot();
    let single = app.row("fattura.xml").id.hash;
    let lot = app.row("lotto.xml").id.hash;
    let of = |files, invoices, copied| FileCount {
        files,
        invoices,
        copied,
        emails: 0,
        also_gone: 0,
        gone: Vec::new(),
        stuck: Vec::new(),
    };
    assert_eq!(count(&app, &[&single]), of(2, 1, 1));
    // Once each, however many of their invoices are chosen.
    assert_eq!(count(&app, &[&single, &lot, &lot]), of(3, 4, 1));
    // A file that holds something else is not one of them.
    copy_fixture("semplificata.xml", &lab.root().join("b/fattura.xml"));
    assert_eq!(count(&app, &[&single]), of(1, 1, 0));
    assert!(taken(&lab).is_empty());
}

#[test]
fn si_dice_quali_fatture_non_hanno_piu_il_file_e_quali_non_si_possono_spostare() {
    let (lab, app) = open(&[
        ("ordinaria.xml", "cambiata.xml"),
        ("lotto.xml", "sparita.xml"),
    ]);
    let changed = app.row("cambiata.xml").id.hash;
    let gone = app.row("sparita.xml").id.hash;
    copy_fixture("semplificata.xml", &lab.root().join("cambiata.xml"));
    fs::remove_file(lab.root().join("sparita.xml")).unwrap();
    let expected = FileCount {
        files: 0,
        invoices: 0,
        copied: 0,
        emails: 0,
        also_gone: 0,
        gone: vec![gone.clone()],
        stuck: vec![changed.clone(), "sconosciuta".into()],
    };
    let mut found = count(&app, &[&changed, &gone, "sconosciuta"]);
    found.stuck.sort_by_key(|hash| *hash != changed);
    assert_eq!(found, expected);
}

/// A copy that a folder shows twice is one file.
#[cfg(unix)]
#[test]
fn un_file_visto_da_due_percorsi_si_conta_una_volta() {
    let (lab, app) = two_copies_and_a_lot();
    let hash = app.row("fattura.xml").id.hash;
    fs::remove_dir_all(lab.root().join("b")).unwrap();
    std::os::unix::fs::symlink(lab.root().join("a"), lab.root().join("b")).unwrap();
    let found = count(&app, &[&hash]);
    assert_eq!((found.files, found.copied), (1, 0));
    let report = delete(&app, &[&hash]);
    assert_eq!((report.trashed, report.failed), (1, 0));
    assert_eq!(report.removed, [hash]);
}

/// Nothing is moved unless what would be is still what the user was told.
#[test]
fn una_copia_trovata_dopo_la_domanda_ferma_tutto() {
    let (lab, app) = two_copies_and_a_lot();
    let lot = app.row("lotto.xml").id.hash;
    let single = app.row("fattura.xml").id.hash;
    let hashes = [single.as_str(), lot.as_str()];
    let asked = confirmed(&count(&app, &hashes));
    copy_fixture("ordinaria.xml", &lab.root().join("c/fattura.xml"));
    scan_again(&app);
    let outcome = app.backend.delete_invoices(&owned(&hashes), asked);
    assert_eq!(code(outcome), "conferma_superata");
    assert!(taken(&lab).is_empty());
    assert_eq!(total(&app), 4);
}

#[test]
fn una_copia_sparita_dopo_la_domanda_ferma_tutto() {
    let (lab, app) = two_copies_and_a_lot();
    let hash = app.row("fattura.xml").id.hash;
    let asked = confirmed(&count(&app, &[&hash]));
    fs::remove_file(lab.root().join("b/fattura.xml")).unwrap();
    let outcome = app.backend.delete_invoices(&owned(&[&hash]), asked);
    assert_eq!(code(outcome), "conferma_superata");
    assert!(taken(&lab).is_empty());
    assert!(lab.root().join("a/fattura.xml").exists());
    assert_eq!(total(&app), 4);
}

/// Makes a scan find a file that it cannot read, which takes its invoices from
/// the index; then the file can be read again.
#[cfg(unix)]
fn lose(lab: &Lab, app: &App, relative: &str) {
    use std::os::unix::fs::PermissionsExt;
    let path = lab.root().join(relative);
    let set = |mode| fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    // Written again, or the scan would not look at it.
    let bytes = fs::read(&path).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(&path, bytes).unwrap();
    set(0o000);
    scan_again(app);
    set(0o644);
}

#[cfg(unix)]
#[test]
fn una_fattura_uscita_dallelenco_dopo_la_domanda_non_risulta_eliminata() {
    let (lab, app) = open(&[("ordinaria.xml", "a.xml")]);
    let hash = app.row("a.xml").id.hash;
    let asked = confirmed(&count(&app, &[&hash]));
    lose(&lab, &app, "a.xml");
    let outcome = app.backend.delete_invoices(&owned(&[&hash]), asked);
    assert_eq!(code(outcome), "conferma_superata");
    assert!(lab.root().join("a.xml").exists());
}

#[cfg(unix)]
#[test]
fn una_fattura_senza_percorsi_nellindice_conta_tra_le_non_spostate() {
    let (lab, app) = open(&[("ordinaria.xml", "a.xml"), ("lotto.xml", "lotto.xml")]);
    let lost = app.row("a.xml").id.hash;
    let lot = app.row("lotto.xml").id.hash;
    lose(&lab, &app, "a.xml");
    let report = delete(&app, &[&lost, &lot]);
    assert_eq!((report.trashed, report.failed), (1, 1));
    assert_eq!(report.removed, [lot]);
    assert_eq!(report.reasons, [NOT_LISTED]);
    assert!(lab.root().join("a.xml").exists());
}

#[test]
fn si_cestinano_tutte_le_copie_e_la_riga_sparisce() {
    let (lab, app) = two_copies_and_a_lot();
    let hash = app.row("fattura.xml").id.hash;
    let report = delete(&app, &[&hash]);
    let expected = DeleteReport {
        trashed: 2,
        removed: vec![hash.clone()],
        failed: 0,
        reasons: Vec::new(),
    };
    assert_eq!(report, expected);
    assert_eq!(
        taken(&lab),
        [real(&lab, "a/fattura.xml"), real(&lab, "b/fattura.xml")]
    );
    assert_eq!(total(&app), 3);
    assert_eq!(app.next(), Event::LibraryChanged);
    assert!(lab.index(&lab.root()).paths(&hash).unwrap().is_empty());
}

#[test]
fn un_lotto_si_cestina_con_tutte_le_sue_fatture() {
    let (lab, app) = two_copies_and_a_lot();
    let hash = app.row("lotto.xml").id.hash;
    let report = delete(&app, &[&hash, &hash, &hash]);
    assert_eq!((report.trashed, report.removed.len()), (1, 1));
    assert_eq!(taken(&lab), [real(&lab, "lotto.xml")]);
    assert_eq!(total(&app), 1);
}

#[test]
fn un_file_cambiato_resta_dove_e_con_la_sua_riga() {
    let (lab, app) = two_copies_and_a_lot();
    let hash = app.row("fattura.xml").id.hash;
    copy_fixture("semplificata.xml", &lab.root().join("b/fattura.xml"));
    let report = delete(&app, &[&hash]);
    assert_eq!((report.trashed, report.failed), (1, 1));
    assert!(report.removed.is_empty());
    assert_eq!(report.reasons, [CHANGED]);
    assert_eq!(taken(&lab), [real(&lab, "a/fattura.xml")]);
    assert!(lab.root().join("b/fattura.xml").exists());
    assert_eq!(total(&app), 4);
}

/// Each copy is read again just before it is taken, not all of them at the start.
#[test]
fn una_copia_cambiata_mentre_si_cestina_non_si_tocca() {
    let (lab, app) = two_copies_and_a_lot();
    let hash = app.row("fattura.xml").id.hash;
    let second = lab.root().join("b/fattura.xml");
    let other = second.clone();
    *lab.bin.before.lock().unwrap() = Some(Box::new(move |_| {
        copy_fixture("semplificata.xml", &other);
    }));
    let report = delete(&app, &[&hash]);
    assert_eq!((report.trashed, report.failed), (1, 1));
    assert!(second.exists());
}

#[test]
fn un_file_gia_sparito_conta_come_eliminato() {
    let (lab, app) = two_copies_and_a_lot();
    let hash = app.row("lotto.xml").id.hash;
    fs::remove_file(lab.root().join("lotto.xml")).unwrap();
    let report = delete(&app, &[&hash]);
    assert_eq!((report.trashed, report.failed), (0, 0));
    assert_eq!(report.removed, [hash]);
    assert_eq!(total(&app), 1);
    assert!(taken(&lab).is_empty());
}

#[cfg(unix)]
#[test]
fn un_percorso_che_esce_dalla_cartella_si_rifiuta() {
    let (lab, app) = open(&[("ordinaria.xml", "sub/fattura.xml")]);
    let hash = app.row("fattura.xml").id.hash;
    let outside = lab.temp.path().join("fuori");
    fs::rename(lab.root().join("sub"), &outside).unwrap();
    std::os::unix::fs::symlink(&outside, lab.root().join("sub")).unwrap();
    let report = delete(&app, &[&hash]);
    assert_eq!((report.trashed, report.failed), (0, 1));
    assert_eq!(report.reasons, [OUTSIDE]);
    assert!(outside.join("fattura.xml").exists());
    assert!(taken(&lab).is_empty());
    assert_eq!(total(&app), 1);
}

/// The scan does not follow links: one in place of a file was put there later.
#[cfg(unix)]
#[test]
fn un_collegamento_al_posto_del_file_non_si_segue() {
    let (lab, app) = open(&[("ordinaria.xml", "fattura.xml")]);
    let hash = app.row("fattura.xml").id.hash;
    let elsewhere = lab.root().join("altrove.bin");
    fs::rename(lab.root().join("fattura.xml"), &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, lab.root().join("fattura.xml")).unwrap();
    let report = delete(&app, &[&hash]);
    assert_eq!((report.trashed, report.failed), (0, 1));
    assert!(elsewhere.exists());
    assert!(taken(&lab).is_empty());
}

#[test]
fn senza_cestino_il_file_resta_e_resta_in_elenco() {
    let (lab, app) = two_copies_and_a_lot();
    let hash = app.row("fattura.xml").id.hash;
    lab.bin.broken.store(true, Ordering::Relaxed);
    let report = delete(&app, &[&hash]);
    assert_eq!((report.trashed, report.failed), (0, 2));
    assert!(report.removed.is_empty());
    // Once, although it is of two files.
    assert_eq!(report.reasons, [NO_BIN]);
    assert!(lab.root().join("a/fattura.xml").exists());
    assert!(lab.root().join("b/fattura.xml").exists());
    assert_eq!(total(&app), 4);
}

/// An unplugged drive looks like files that are gone.
#[test]
fn senza_la_cartella_non_si_toglie_nulla() {
    let (lab, app) = two_copies_and_a_lot();
    let hash = app.row("fattura.xml").id.hash;
    let away = lab.temp.path().join("via");
    fs::rename(lab.root(), &away).unwrap();
    let asked = Confirmation {
        files: 2,
        invoices: 1,
        also_gone: 0,
    };
    let outcome = app.backend.delete_invoices(&[hash], asked);
    assert_eq!(code(outcome), "nessuna_cartella");
    fs::rename(&away, lab.root()).unwrap();
    assert_eq!(total(&app), 4);
}

#[test]
fn il_registro_conta_senza_nomi() {
    let (lab, app) = two_copies_and_a_lot();
    let hash = app.row("fattura.xml").id.hash;
    delete(&app, &[&hash]);
    let log = app.backend.app_info().log_path;
    let log = fs::read_to_string(log).unwrap();
    assert!(log.contains("delete: 2 trashed, 0 failed"), "{log}");
    assert!(!log.contains("fattura") && !log.contains(&hash), "{log}");
    drop(lab);
}

/// Runs `change` on the folder while the first file is being moved, then a scan.
fn meanwhile(lab: &Lab, change: impl FnOnce(&Path) + Send + 'static) {
    let root = lab.root();
    let data = lab.temp.path().join("dati");
    let mut change = Some(change);
    *lab.bin.before.lock().unwrap() = Some(Box::new(move |_| {
        let Some(change) = change.take() else {
            return;
        };
        change(&root);
        let index = Index::open(&index_path(&data, &root).unwrap()).unwrap();
        scan(&root, &index, &mut |_| ControlFlow::Continue(())).unwrap();
    }));
}

/// The row stays, and the user must know why.
#[test]
fn una_copia_trovata_mentre_si_cestina_resta_e_si_dice() {
    let (lab, app) = two_copies_and_a_lot();
    let hash = app.row("fattura.xml").id.hash;
    meanwhile(&lab, |root| {
        copy_fixture("ordinaria.xml", &root.join("c/fattura.xml"));
    });
    let report = delete(&app, &[&hash]);
    assert_eq!((report.trashed, report.failed), (2, 1));
    assert!(report.removed.is_empty());
    assert_eq!(report.reasons, [FOUND_MEANWHILE]);
    assert!(lab.root().join("c/fattura.xml").exists());
    assert_eq!(total(&app), 4);
}

#[test]
fn di_piu_copie_trovate_si_dice_al_plurale() {
    let (lab, app) = two_copies_and_a_lot();
    let hash = app.row("fattura.xml").id.hash;
    meanwhile(&lab, |root| {
        for folder in ["c", "d"] {
            copy_fixture("ordinaria.xml", &root.join(folder).join("fattura.xml"));
        }
    });
    let report = delete(&app, &[&hash]);
    assert_eq!((report.trashed, report.failed), (2, 2));
    assert_eq!(
        report.reasons,
        ["Sono state trovate altre copie durante l'eliminazione: \
          non sono state spostate nel cestino."]
    );
}

/// A scan can take a row from the index while its file is being refused.
#[test]
fn un_file_rifiutato_non_risulta_eliminato_anche_se_esce_dallindice() {
    let (lab, app) = open(&[("ordinaria.xml", "a.xml"), ("semplificata.xml", "b.xml")]);
    // They are moved in the order of their hashes.
    let mut files = ["a.xml", "b.xml"].map(|name| (app.row(name).id.hash, name));
    files.sort();
    let [(first, _), (second, name)] = files;
    meanwhile(&lab, move |root| {
        copy_fixture("rotto.xml", &root.join(name))
    });
    let report = delete(&app, &[&first, &second]);
    assert_eq!((report.trashed, report.failed), (1, 1));
    assert_eq!(report.removed, [first]);
    assert_eq!(report.reasons, [CHANGED]);
    assert!(lab.root().join(name).exists());
}

/// A message with one invoice and a lot of three, which is chosen or not.
fn message_with_two_files() -> (Lab, App, [String; 2]) {
    let lab = Lab::empty();
    write_message(
        &lab.root().join("posta/a.eml"),
        &[("ordinaria.xml", "uno.xml"), ("lotto.xml", "lotto.xml")],
    );
    copy_fixture("semplificata.xml", &lab.root().join("altra.xml"));
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    let hashes = ["uno.xml", "lotto.xml"].map(|name| app.row(name).id.hash);
    (lab, app, hashes)
}

#[test]
fn conta_i_messaggi() {
    let (lab, app, [single, lot]) = message_with_two_files();
    let other = app.row("altra.xml").id.hash;
    let of = |files, invoices, copied, emails, also_gone| FileCount {
        files,
        invoices,
        copied,
        emails,
        also_gone,
        gone: Vec::new(),
        stuck: Vec::new(),
    };
    assert_eq!(count(&app, &[&single]), of(1, 4, 0, 1, 3));
    assert_eq!(count(&app, &[&lot]), of(1, 4, 0, 1, 1));
    // The message counts once, and what is chosen is not among the others.
    assert_eq!(count(&app, &[&single, &lot]), of(1, 4, 0, 1, 0));
    assert_eq!(count(&app, &[&single, &other]), of(2, 5, 0, 1, 3));
    assert_eq!(count(&app, &[&other]), of(1, 1, 0, 0, 0));

    // The lot has a copy that stays; the chosen one has two that go.
    copy_fixture("lotto.xml", &lab.root().join("lotto.xml"));
    copy_fixture("ordinaria.xml", &lab.root().join("uno.xml"));
    scan_again(&app);
    assert_eq!(count(&app, &[&single]), of(2, 1, 1, 1, 0));
    assert!(taken(&lab).is_empty());
}

#[test]
fn elimina_il_messaggio() {
    let (lab, app, [single, lot]) = message_with_two_files();
    let report = delete(&app, &[&single]);
    let expected = DeleteReport {
        trashed: 1,
        removed: vec![single, lot],
        failed: 0,
        reasons: Vec::new(),
    };
    assert_eq!(report, expected);
    assert_eq!(taken(&lab), [real(&lab, "posta/a.eml")]);
    assert_eq!(total(&app), 1);
}

#[test]
fn una_fattura_del_messaggio_con_un_altra_copia_resta() {
    let (lab, app, [single, lot]) = message_with_two_files();
    copy_fixture("lotto.xml", &lab.root().join("lotto.xml"));
    scan_again(&app);
    let report = delete(&app, &[&single]);
    assert_eq!(report.removed, [single]);
    assert_eq!(app.row("lotto.xml").id.hash, lot);
    assert!(lab.root().join("lotto.xml").exists());
}

/// More invoices of the same message are one file, also when it stays.
#[test]
fn il_messaggio_di_piu_fatture_si_sposta_una_volta() {
    let (lab, app, [single, lot]) = message_with_two_files();
    lab.bin.broken.store(true, Ordering::Relaxed);
    let report = delete(&app, &[&single, &lot]);
    assert_eq!((report.trashed, report.failed), (0, 1));
    assert_eq!(report.reasons, [NO_BIN]);
    assert!(report.removed.is_empty());
    assert_eq!(total(&app), 5);

    lab.bin.broken.store(false, Ordering::Relaxed);
    let mut report = delete(&app, &[&single, &lot]);
    assert_eq!((report.trashed, report.failed), (1, 0));
    report.removed.sort();
    let mut both = [single, lot];
    both.sort();
    assert_eq!(report.removed, both);
    assert_eq!(taken(&lab), [real(&lab, "posta/a.eml")]);
}

#[test]
fn conferma_superata_se_il_messaggio_cambia() {
    let (lab, app, [single, _]) = message_with_two_files();
    let message = lab.root().join("posta/a.eml");
    let hashes = owned(&[&single]);
    let refused = |asked| {
        let outcome = app.backend.delete_invoices(&hashes, asked);
        assert_eq!(code(outcome), "conferma_superata");
        assert!(taken(&lab).is_empty());
    };

    // Another invoice would go with it.
    let asked = confirmed(&count(&app, &[&single]));
    write_message(
        &message,
        &[
            ("ordinaria.xml", "uno.xml"),
            ("lotto.xml", "lotto.xml"),
            ("win1252.xml", "nuova.xml"),
        ],
    );
    scan_again(&app);
    refused(asked);

    // The chosen one is not in it any more, and no scan has seen it.
    let asked = confirmed(&count(&app, &[&single]));
    write_message(&message, &[("lotto.xml", "lotto.xml")]);
    refused(asked);
    assert!(message.exists());
}

/// The totals are the same: which invoices they are is not.
#[test]
fn conferma_superata_se_cambiano_solo_le_altre_fatture() {
    let (lab, app, [single, _]) = message_with_two_files();
    let message = lab.root().join("posta/a.eml");
    let two = [("ordinaria.xml", "uno.xml"), ("win1252.xml", "due.xml")];
    write_message(&message, &two);
    scan_again(&app);
    let second = app.row("due.xml").id.hash;
    let hashes = [single.as_str(), second.as_str()];
    let asked = confirmed(&count(&app, &hashes));
    assert_eq!((asked.files, asked.invoices, asked.also_gone), (1, 2, 0));

    let two = [
        ("ordinaria.xml", "uno.xml"),
        ("prefisso_ns2.xml", "tre.xml"),
    ];
    write_message(&message, &two);
    scan_again(&app);
    let now = count(&app, &hashes);
    assert_eq!((now.files, now.invoices, now.also_gone), (1, 2, 1));
    let outcome = app.backend.delete_invoices(&owned(&hashes), asked);
    assert_eq!(code(outcome), "conferma_superata");
    assert!(message.exists());
}

/// The message with an invoice more, that no scan has seen.
fn add_unlisted(lab: &Lab) {
    let attached = [
        ("ordinaria.xml", "uno.xml"),
        ("lotto.xml", "lotto.xml"),
        ("win1252.xml", "nuova.xml"),
    ];
    write_message(&lab.root().join("posta/a.eml"), &attached);
}

#[test]
fn una_fattura_arrivata_nel_messaggio_prima_della_domanda_lo_ferma() {
    let (lab, app, [single, _]) = message_with_two_files();
    let other = app.row("altra.xml").id.hash;
    add_unlisted(&lab);
    // With nothing else to move there is no question: the reason is told.
    let refused = app.backend.count_files(&owned(&[&single])).unwrap_err();
    assert_eq!(
        (refused.code, refused.message.as_str()),
        ("elenco_superato", OUTDATED)
    );

    // Only that message is refused.
    let found = count(&app, &[&single, &other]);
    assert_eq!((found.files, found.emails, found.also_gone), (1, 0, 0));
    assert_eq!(found.stuck, owned(&[&single]));
    let report = delete(&app, &[&single, &other]);
    assert_eq!((report.trashed, report.failed), (1, 1));
    assert_eq!(report.removed, [other]);
    assert_eq!(report.reasons, [OUTDATED]);
    assert!(lab.root().join("posta/a.eml").exists());

    scan_again(&app);
    let found = count(&app, &[&single]);
    assert_eq!((found.files, found.invoices, found.also_gone), (1, 5, 4));
}

#[test]
fn una_fattura_arrivata_nel_messaggio_dopo_la_domanda_ferma_tutto() {
    let (lab, app, [single, _]) = message_with_two_files();
    let asked = confirmed(&count(&app, &[&single]));
    add_unlisted(&lab);
    let outcome = app.backend.delete_invoices(&owned(&[&single]), asked);
    assert_eq!(code(outcome), "conferma_superata");
    assert!(taken(&lab).is_empty());
    assert!(lab.root().join("posta/a.eml").exists());
}

/// The index does not have what is attached and is not an invoice.
#[test]
fn un_messaggio_con_una_ricevuta_si_elimina() {
    let lab = Lab::empty();
    let attached = [
        ("ordinaria.xml", "uno.xml"),
        ("metadati_MT.xml", "IT01234567890_00001_MT_001.xml"),
        ("rotto.xml", "rotto.xml"),
    ];
    write_message(&lab.root().join("a.eml"), &attached);
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    let hash = app.row("uno.xml").id.hash;
    let found = count(&app, &[&hash]);
    assert_eq!((found.files, found.invoices, found.also_gone), (1, 1, 0));
    let report = delete(&app, &[&hash]);
    assert_eq!((report.trashed, report.failed), (1, 0));
    assert_eq!(taken(&lab), [real(&lab, "a.eml")]);
}

/// The index says that there is another copy, the disk that there is not.
#[test]
fn una_copia_che_e_solo_nellindice_non_e_una_copia_che_resta() {
    let (lab, app, [single, _]) = message_with_two_files();
    let copy = lab.root().join("lotto.xml");
    let message = lab.root().join("posta/z.eml");
    copy_fixture("lotto.xml", &copy);
    write_message(&message, &[("lotto.xml", "lotto.xml")]);
    scan_again(&app);
    let also_gone = || count(&app, &[&single]).also_gone;
    assert_eq!(also_gone(), 0);
    copy_fixture("rotto.xml", &copy);
    // Still in the other message.
    assert_eq!(also_gone(), 0);
    write_message(&message, &[("win1252.xml", "lotto.xml")]);
    assert_eq!(also_gone(), 3);
    fs::remove_file(&copy).unwrap();
    assert_eq!(also_gone(), 3);
    copy_fixture("lotto.xml", &copy);
    assert_eq!(also_gone(), 0);
}

/// Another path to the message that goes is not another copy.
#[cfg(unix)]
#[test]
fn un_messaggio_visto_da_un_altro_percorso_non_e_una_copia_che_resta() {
    let (lab, app, [single, _]) = message_with_two_files();
    let other = lab.root().join("z");
    write_message(&other.join("a.eml"), &[("lotto.xml", "lotto.xml")]);
    scan_again(&app);
    assert_eq!(count(&app, &[&single]).also_gone, 0);
    fs::remove_dir_all(&other).unwrap();
    std::os::unix::fs::symlink(lab.root().join("posta"), &other).unwrap();
    assert_eq!(count(&app, &[&single]).also_gone, 3);
}

/// The scan drops a message that it cannot read, but the message is there.
#[cfg(unix)]
#[test]
fn una_fattura_non_scelta_ancora_su_disco_non_risulta_eliminata() {
    use std::os::unix::fs::PermissionsExt;
    let (lab, app, [single, _]) = message_with_two_files();
    let attached = [("ordinaria.xml", "uno.xml"), ("lotto.xml", "lotto.xml")];
    let second = lab.root().join("posta/b.eml");
    write_message(&second, &attached);
    scan_again(&app);
    meanwhile(&lab, move |root| {
        let second = root.join("posta/b.eml");
        // Written again, or the scan would not look at it.
        fs::write(&second, fs::read_to_string(&second).unwrap() + "\r\n").unwrap();
        fs::set_permissions(&second, fs::Permissions::from_mode(0o000)).unwrap();
    });
    let report = delete(&app, &[&single]);
    assert_eq!((report.trashed, report.failed), (1, 1));
    assert!(report.removed.is_empty(), "{:?}", report.removed);
    assert!(second.exists());
}

#[test]
fn un_messaggio_senza_piu_la_fattura_resta_dove_e() {
    let (lab, app, [single, lot]) = message_with_two_files();
    let message = lab.root().join("posta/a.eml");
    write_message(&message, &[("lotto.xml", "lotto.xml")]);
    let found = count(&app, &[&single]);
    assert_eq!((found.files, found.stuck), (0, vec![single.clone()]));
    let report = delete(&app, &[&single]);
    assert_eq!((report.trashed, report.failed), (0, 1));
    assert_eq!(report.reasons, [CHANGED]);
    assert!(report.removed.is_empty());
    assert!(message.exists());

    // It goes for the other one: the lost one leaves the list with it.
    let found = count(&app, &[&single, &lot]);
    assert_eq!((found.files, found.invoices), (1, 3));
    assert_eq!((found.gone, found.stuck), (vec![single.clone()], vec![]));
    let report = delete(&app, &[&single, &lot]);
    assert_eq!((report.trashed, report.failed), (1, 0));
    assert_eq!(report.removed.len(), 2);
    assert_eq!(total(&app), 1);
}

/// Each message is read again just before it is taken.
#[test]
fn un_messaggio_cambiato_mentre_si_cestina_non_si_tocca() {
    let (lab, app, [single, _]) = message_with_two_files();
    write_message(
        &lab.root().join("posta/b.eml"),
        &[("ordinaria.xml", "uno.xml")],
    );
    scan_again(&app);
    let second = lab.root().join("posta/b.eml");
    let other = second.clone();
    *lab.bin.before.lock().unwrap() = Some(Box::new(move |_| {
        write_message(&other, &[("semplificata.xml", "uno.xml")]);
    }));
    let report = delete(&app, &[&single]);
    assert_eq!((report.trashed, report.failed), (1, 1));
    assert_eq!(report.reasons, [CHANGED]);
    assert!(second.exists());
}

/// What has arrived in it meanwhile was not in the numbers.
#[test]
fn un_messaggio_con_una_fattura_in_piu_mentre_si_cestina_non_si_tocca() {
    let (lab, app, [single, _]) = message_with_two_files();
    let second = lab.root().join("posta/b.eml");
    write_message(&second, &[("ordinaria.xml", "uno.xml")]);
    scan_again(&app);
    let other = second.clone();
    *lab.bin.before.lock().unwrap() = Some(Box::new(move |_| {
        let attached = [("ordinaria.xml", "uno.xml"), ("win1252.xml", "nuova.xml")];
        write_message(&other, &attached);
    }));
    let report = delete(&app, &[&single]);
    assert_eq!((report.trashed, report.failed), (1, 1));
    assert_eq!(report.reasons, [CHANGED]);
    assert!(second.exists());
}

#[test]
fn un_messaggio_gia_sparito_porta_via_tutte_le_sue_fatture() {
    let (lab, app, [single, lot]) = message_with_two_files();
    fs::remove_file(lab.root().join("posta/a.eml")).unwrap();
    let found = count(&app, &[&single]);
    assert_eq!((found.files, found.emails, found.also_gone), (0, 0, 0));
    assert_eq!(found.gone, owned(&[&single]));
    let report = delete(&app, &[&single]);
    assert_eq!((report.trashed, report.failed), (0, 0));
    assert_eq!(report.removed, [single, lot]);
    assert_eq!(total(&app), 1);
}

#[cfg(unix)]
#[test]
fn un_messaggio_fuori_dalla_cartella_non_si_tocca() {
    let (lab, app, [single, _]) = message_with_two_files();
    let outside = lab.temp.path().join("fuori");
    fs::rename(lab.root().join("posta"), &outside).unwrap();
    std::os::unix::fs::symlink(&outside, lab.root().join("posta")).unwrap();
    let report = delete(&app, &[&single]);
    assert_eq!((report.trashed, report.failed), (0, 1));
    assert_eq!(report.reasons, [OUTSIDE]);
    assert!(outside.join("a.eml").exists());
}

#[test]
fn di_una_fattura_in_un_messaggio_si_mostra_il_messaggio() {
    let (lab, app, [single, _]) = message_with_two_files();
    let mut shown = None;
    let show = |path: &Path| {
        shown = Some(path.to_owned());
        Ok::<(), ()>(())
    };
    app.backend.reveal(&single, show).unwrap();
    assert_eq!(shown, Some(real(&lab, "posta/a.eml")));
}

fn expected_page(fixture: &str, body: u32, view: &View) -> String {
    let xml = fs::read(Path::new(FIXTURES).join(fixture)).unwrap();
    render(&xml, Some(body), view).unwrap()
}

fn export(app: &App, id: &InvoiceId, view: ViewRef, path: &Path) {
    let path = path.to_str().unwrap();
    app.backend.export_html(id, &view, path).unwrap();
}

#[test]
fn si_esporta_la_pagina_del_motore_nella_vista_scelta() {
    let (lab, app) = open(&[("lotto.xml", "lotto.xml")]);
    let hash = app.row("lotto.xml").id.hash;
    let id = InvoiceId { hash, body: 1 };
    let target = lab.temp.path().join("esportata.html");
    for (view, engine) in [
        (ViewRef::Semplificata, View::Semplificata),
        (ViewRef::Completa, View::Completa),
    ] {
        // The second time over the first, as the save dialog has confirmed.
        export(&app, &id, view, &target);
        let page = fs::read_to_string(&target).unwrap();
        assert_eq!(page, expected_page("lotto.xml", 1, &engine));
        // The preview's additions are not of the file.
        assert!(!page.contains("<base"));
    }
}

#[test]
fn un_foglio_importato_si_esporta_con_la_sua_politica() {
    let (lab, app) = open(&[("ordinaria.xml", "a.xml")]);
    let xsl = fs::read(Path::new(FIXTURES).join("foglio_sintetico.xsl")).unwrap();
    let id = lab.store().add_stylesheet("Prova", &xsl).unwrap().id;
    let target = lab.temp.path().join("a.html");
    export(&app, &app.row("a.xml").id, ViewRef::Custom { id }, &target);
    let page = fs::read_to_string(&target).unwrap();
    assert!(page.contains("Content-Security-Policy"));
    assert!(!page.contains("<base"));
}

/// The new file takes the place of the old one in one step.
#[test]
fn il_file_di_prima_non_si_riscrive_ma_si_sostituisce() {
    let (lab, app) = open(&[("ordinaria.xml", "a.xml")]);
    let folder = lab.temp.path().join("scelta");
    fs::create_dir(&folder).unwrap();
    let target = folder.join("a.html");
    fs::write(&target, "di prima").unwrap();
    let link = lab.temp.path().join("stesso-file");
    fs::hard_link(&target, &link).unwrap();
    export(&app, &app.row("a.xml").id, ViewRef::Semplificata, &target);
    assert_eq!(fs::read_to_string(&link).unwrap(), "di prima");
    assert_ne!(fs::read_to_string(&target).unwrap(), "di prima");
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
}

#[test]
fn un_esportazione_fallita_non_lascia_nulla() {
    let (lab, app) = open(&[("ordinaria.xml", "a.xml")]);
    let id = app.row("a.xml").id;
    let folder = lab.temp.path().join("scelta");
    fs::create_dir_all(folder.join("occupata.html")).unwrap();
    let export = |path: &str| app.backend.export_html(&id, &ViewRef::Semplificata, path);
    let taken = folder.join("occupata.html");
    assert_eq!(code(export(taken.to_str().unwrap())), "destinazione");
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
    assert_eq!(code(export("relativo.html")), "cartella");
    let missing = folder.join("non/c'è.html");
    assert_eq!(code(export(missing.to_str().unwrap())), "cartella");

    let old = folder.join("vecchio.html");
    fs::write(&old, "di prima").unwrap();
    fs::remove_file(lab.root().join("a.xml")).unwrap();
    assert_eq!(code(export(old.to_str().unwrap())), "file_assente");
    assert_eq!(fs::read_to_string(&old).unwrap(), "di prima");
}

/// Who saves on a link means the file that it leads to.
#[cfg(unix)]
#[test]
fn su_un_collegamento_si_scrive_il_file_a_cui_porta() {
    let (lab, app) = open(&[("ordinaria.xml", "a.xml")]);
    let id = app.row("a.xml").id;
    let [chosen, elsewhere] = ["scelta", "altrove"].map(|name| lab.temp.path().join(name));
    fs::create_dir(&chosen).unwrap();
    fs::create_dir(&elsewhere).unwrap();
    let real = elsewhere.join("vera.html");
    fs::write(&real, "di prima").unwrap();
    let link = chosen.join("a.html");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    export(&app, &id, ViewRef::Semplificata, &link);
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert!(fs::read_to_string(&real).unwrap().starts_with("<html"));
    for folder in [&chosen, &elsewhere] {
        assert_eq!(fs::read_dir(folder).unwrap().count(), 1);
    }

    // To a folder, or to nothing.
    let write = |path: &Path| {
        let path = path.to_str().unwrap();
        app.backend.export_html(&id, &ViewRef::Semplificata, path)
    };
    let to_folder = chosen.join("cartella.html");
    std::os::unix::fs::symlink(&elsewhere, &to_folder).unwrap();
    assert_eq!(code(write(&to_folder)), "destinazione");
    let to_nothing = chosen.join("rotto.html");
    std::os::unix::fs::symlink(elsewhere.join("non-c-e"), &to_nothing).unwrap();
    assert_eq!(code(write(&to_nothing)), "destinazione");
    assert!(!elsewhere.join("non-c-e").exists());
}

#[cfg(unix)]
#[test]
fn il_file_sostituito_tiene_i_suoi_permessi() {
    use std::os::unix::fs::PermissionsExt;
    let (lab, app) = open(&[("ordinaria.xml", "a.xml")]);
    let target = lab.temp.path().join("a.html");
    fs::write(&target, "di prima").unwrap();
    for mode in [0o600, 0o640, 0o755] {
        fs::set_permissions(&target, fs::Permissions::from_mode(mode)).unwrap();
        export(&app, &app.row("a.xml").id, ViewRef::Semplificata, &target);
        let found = fs::metadata(&target).unwrap().permissions().mode();
        assert_eq!(found & 0o7777, mode);
    }
}

#[test]
fn il_nome_proposto_e_quello_del_file_reso_sicuro() {
    assert_eq!(html_name("IT01_A.xml.p7m"), "IT01_A.xml.p7m.html");
    assert_eq!(html_name("a\"b\\c:d\u{202e}e.xml"), "abcde.xml.html");
    // It can be missing for a moment during a scan.
    assert_eq!(html_name(""), "fattura.html");
    let long = html_name(&format!("{}.xml", "n".repeat(400)));
    assert!(long.ends_with(".html") && long.len() <= 255, "{long}");
}

#[test]
fn si_mostra_il_file_vero_della_fattura_e_nessun_altro() {
    let (lab, app) = two_copies_and_a_lot();
    let hash = app.row("fattura.xml").id.hash;
    let mut shown = Vec::new();
    let mut show = |hash: &str, works: bool| {
        app.backend.reveal(hash, |path| {
            shown.push(path.to_owned());
            works.then_some(()).ok_or(())
        })
    };
    show(&hash, true).unwrap();
    assert_eq!(code(show(&hash, false)), "mostra");
    assert_eq!(code(show("sconosciuta", true)), "file_assente");
    let first = real(&lab, "a/fattura.xml");
    assert_eq!(shown, [first.clone(), first]);
}
