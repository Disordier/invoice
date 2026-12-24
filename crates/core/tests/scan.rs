mod common;
#[path = "common/eml.rs"]
mod eml;
#[path = "common/outlook.rs"]
mod outlook;

use std::cell::Cell;
use std::fs;
use std::ops::ControlFlow::{Break, Continue};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use common::tsd::{signed, timestamped};
use invoice_core::{
    Filter, Index, ScanReport, content_hash, find_content, invoice_files, scan, scan_until,
};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

fn fx(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    fs::read(path).unwrap()
}

/// A working folder and, outside it, the index database.
struct Env {
    // Dropped first: Windows cannot delete a database that is still open.
    ix: Index,
    root: TempDir,
    db: TempDir,
}

impl Env {
    fn new() -> Env {
        let root = tempfile::tempdir().unwrap();
        let db = tempfile::tempdir().unwrap();
        let ix = Index::open(&db.path().join("index.sqlite")).unwrap();
        Env { root, db, ix }
    }

    /// The five files of the first scan.
    fn populated() -> Env {
        let env = Env::new();
        for name in [
            "ordinaria.xml",
            "lotto.xml",
            "ordinaria.xml.p7m",
            "metadati_MT.xml",
            "rotto.xml",
        ] {
            env.add(name, name);
        }
        env
    }

    /// Another connection to the same database.
    fn second(&self) -> Index {
        Index::open(&self.db.path().join("index.sqlite")).unwrap()
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.root.path().join(relative)
    }

    fn write(&self, relative: &str, bytes: &[u8]) {
        let path = self.path(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn add(&self, relative: &str, fixture: &str) {
        self.write(relative, &fx(fixture));
    }

    fn remove(&self, relative: &str) {
        fs::remove_file(self.path(relative)).unwrap();
    }

    fn scan(&self) -> ScanReport {
        scan(self.root.path(), &self.ix, &mut |_| Continue(())).unwrap()
    }

    fn count(&self) -> u64 {
        self.ix.count(&Filter::default()).unwrap()
    }

    fn matching(&self, filter: Filter) -> u64 {
        self.ix.count(&filter).unwrap()
    }

    fn flagged(&self) -> u64 {
        self.matching(Filter {
            flagged: Some(true),
            ..Filter::default()
        })
    }

    fn text(&self, words: &str) -> u64 {
        self.matching(Filter {
            text: Some(words.into()),
            ..Filter::default()
        })
    }

    /// First column of every row, read straight from the database.
    fn column(&self, sql: &str) -> Vec<String> {
        let db = rusqlite::Connection::open(self.db.path().join("index.sqlite")).unwrap();
        let mut statement = db.prepare(sql).unwrap();
        let rows = statement.query_map([], |row| row.get(0)).unwrap();
        rows.map(Result::unwrap).collect()
    }
}

fn ordinaria_numbered(number: &str) -> Vec<u8> {
    let text = String::from_utf8(fx("ordinaria.xml")).unwrap();
    let from = "<Numero>42/A</Numero>";
    assert!(text.contains(from));
    text.replace(from, &format!("<Numero>{number}</Numero>"))
        .into_bytes()
}

#[test]
fn prima_scansione() {
    let env = Env::populated();
    let r = env.scan();
    assert_eq!((r.added, r.skipped_not_invoice, r.errors.len()), (3, 1, 1));
    assert_eq!((r.updated, r.removed, r.unchanged), (0, 0, 0));
    assert!(!r.interrupted);
    assert_eq!(r.errors[0].0, Path::new("rotto.xml"));
    assert!(r.errors[0].1.starts_with("fattura non leggibile: "));
    // 1 + 3 + 1: the p7m has a different hash than the xml inside it
    assert_eq!(env.count(), 5);
}

#[test]
fn seconda_scansione_non_rilegge() {
    let env = Env::populated();
    env.scan();
    let r = env.scan();
    assert_eq!((r.unchanged, r.added, r.updated, r.removed), (5, 0, 0, 0));
    assert_eq!((r.skipped_not_invoice, r.errors.len()), (0, 0));
    assert_eq!(env.count(), 5);
}

#[test]
fn copia_identica_non_duplica() {
    let env = Env::new();
    env.add("a/fattura.xml", "ordinaria.xml");
    env.scan();
    env.add("b/fattura.XML", "ordinaria.xml");
    let r = env.scan();
    assert_eq!((r.added, r.unchanged), (1, 1));
    assert_eq!(env.count(), 1);
}

#[test]
fn file_rimosso() {
    let env = Env::populated();
    env.scan();
    env.remove("lotto.xml");
    let r = env.scan();
    assert_eq!((r.removed, r.unchanged), (1, 4));
    assert_eq!(env.count(), 2);
}

#[test]
fn copia_rimossa_una_resta() {
    let env = Env::new();
    env.add("a/fattura.xml", "ordinaria.xml");
    env.add("b/fattura.xml", "ordinaria.xml");
    env.scan();
    env.remove("a/fattura.xml");
    assert_eq!(env.scan().removed, 1);
    assert_eq!(env.count(), 1);
}

#[test]
fn file_modificato() {
    let env = Env::new();
    env.add("fattura.xml", "ordinaria.xml");
    env.scan();
    env.write("fattura.xml", &ordinaria_numbered("999/BIS"));
    let r = env.scan();
    assert_eq!((r.updated, r.added, r.removed), (1, 0, 0));
    assert_eq!(env.count(), 1);
    assert_eq!(env.text("999/bis"), 1);
    assert_eq!(env.text("42/a"), 0);
}

#[test]
fn interruzione() {
    let env = Env::populated();
    let mut calls = 0;
    let r = scan(env.root.path(), &env.ix, &mut |p| {
        calls += 1;
        assert_eq!((p.done, p.total), (1, 5));
        Break(())
    })
    .unwrap();
    assert!(r.interrupted);
    assert_eq!(calls, 1);
    // What was not written yet is dropped, and not told as done.
    assert_eq!(r.added + r.skipped_not_invoice + r.errors.len() as u64, 0);
    assert!(env.column("SELECT path FROM files").is_empty());

    let r = env.scan();
    assert!(!r.interrupted);
    assert_eq!(r.unchanged, 0);
    assert_eq!(env.count(), 5);
}

#[test]
fn interruzione_non_rimuove() {
    let env = Env::populated();
    env.scan();
    env.remove("lotto.xml");
    let r = scan(env.root.path(), &env.ix, &mut |_| Break(())).unwrap();
    assert_eq!((r.interrupted, r.removed), (true, 0));
    assert_eq!(env.count(), 5);
}

#[test]
fn progresso_oltre_una_transazione() {
    let env = Env::new();
    for i in 0..1001 {
        env.write(&format!("{i:04}.xml"), &ordinaria_numbered(&i.to_string()));
    }
    let mut seen = Vec::new();
    let r = scan(env.root.path(), &env.ix, &mut |p| {
        seen.push((p.done, p.total));
        if p.done == 700 {
            Break(())
        } else {
            Continue(())
        }
    })
    .unwrap();
    // The first group, of 500 files, was written: the rest is dropped.
    assert_eq!((r.added, seen.len()), (500, 700));
    assert_eq!(seen.last(), Some(&(700, 1001)));
    assert_eq!(env.count(), 500);

    let r = env.scan();
    assert_eq!((r.unchanged, r.added), (500, 501));
    assert_eq!(env.count(), 1001);
}

/// As many files as make two groups and part of a third.
fn many(env: &Env, files: u64) {
    for i in 0..files {
        env.write(&format!("{i:04}.xml"), &ordinaria_numbered(&i.to_string()));
    }
}

/// True from the time after the `calls`th that it is asked.
fn after(calls: u64) -> impl Fn() -> bool {
    let asked = Cell::new(0);
    move || {
        asked.set(asked.get() + 1);
        asked.get() > calls
    }
}

/// A request to stop that arrives while a group is being written: only a
/// few rows more are written, not the group.
#[test]
fn richiesta_di_fermarsi_durante_la_scrittura() {
    let env = Env::new();
    many(&env, 1200);
    let stop = after(10);
    let mut read = 0;
    let r = scan_until(env.root.path(), &env.ix, &stop, &mut |p| {
        read = p.done;
        Continue(())
    })
    .unwrap();
    let written = env.column("SELECT path FROM files").len() as u64;
    assert!((1..=10).contains(&written), "{written}");
    assert!(r.interrupted);
    assert_eq!((read, r.added), (500, written));
    assert_eq!(env.count(), written);

    let r = env.scan();
    assert_eq!((r.unchanged, r.added), (written, 1200 - written));
    assert_eq!(env.count(), 1200);
}

#[test]
fn richiesta_di_fermarsi_durante_le_rimozioni() {
    let env = Env::new();
    many(&env, 600);
    env.scan();
    for i in 0..600 {
        env.remove(&format!("{i:04}.xml"));
    }
    let stop = after(10);
    let r = scan_until(env.root.path(), &env.ix, &stop, &mut |_| Continue(())).unwrap();
    let left = env.count();
    assert!((590..600).contains(&left), "{left}");
    assert!(r.interrupted);
    assert_eq!(r.removed, 600 - left);

    assert_eq!(env.scan().removed, left);
    assert_eq!(env.count(), 0);
}

/// The app lists and flags invoices from one thread while another scans.
#[test]
fn contrassegno_durante_la_scansione() {
    const FILES: u64 = 2_000;
    const CALLS: u64 = 50;
    let env = Env::new();
    let mut hashes = Vec::new();
    for i in 0..FILES {
        let bytes = ordinaria_numbered(&i.to_string());
        env.write(&format!("{i:04}.xml"), &bytes);
        let hash = Sha256::digest(&bytes);
        hashes.push(hash.iter().map(|b| format!("{b:02x}")).collect::<String>());
    }

    let scanning = env.second();
    let (ask, asked) = mpsc::channel();
    let (finish, finished) = mpsc::channel::<()>();
    let root = env.root.path();
    let report = thread::scope(|scope| {
        let scanner = scope.spawn(move || {
            scan(root, &scanning, &mut |p| {
                // As slow as a disk that is not local: a lock held while the
                // files are read would last more than a second.
                thread::sleep(Duration::from_millis(2));
                if p.done % (FILES / CALLS) == 0 {
                    // Fails if the assertions below did.
                    let _ = ask.send(());
                }
                if p.done == FILES {
                    // All the calls are made before the scan ends.
                    let _ = finished.recv();
                }
                Continue(())
            })
            .unwrap()
        });
        // Dropped on failure too, so that the scan can end.
        let finish = finish;
        let mut calls = 0;
        for hash in hashes.iter().step_by((FILES / CALLS) as usize) {
            asked.recv().unwrap();
            let start = Instant::now();
            env.ix.set_flag(hash, true).unwrap();
            let flagging = start.elapsed();
            let start = Instant::now();
            env.ix.query(&Filter::default(), 100, 0).unwrap();
            let querying = start.elapsed();
            // A lock held until the end of the scan would take nearly 4 s.
            let limit = Duration::from_secs(3);
            assert!(flagging < limit, "set_flag: {flagging:?}");
            assert!(querying < limit, "query: {querying:?}");
            calls += 1;
        }
        assert_eq!(calls, CALLS);
        drop(finish);
        scanner.join().unwrap()
    });
    assert_eq!((report.added, report.errors.len()), (FILES, 0));
    assert_eq!(env.count(), FILES);
    assert_eq!(env.flagged(), CALLS);
}

#[test]
fn scansione_interrotta_non_lascia_doppioni() {
    const FILES: u64 = 600;
    let env = Env::new();
    for i in 0..FILES {
        env.write(&format!("{i:04}.xml"), &ordinaria_numbered(&i.to_string()));
    }
    env.scan();
    // Enough changes that some are written before the scan stops.
    for i in 0..FILES {
        let number = format!("{i}/BIS");
        env.write(&format!("{i:04}.xml"), &ordinaria_numbered(&number));
    }

    // Stopped as if the program had been closed: nothing runs afterwards.
    let reader = env.second();
    let stopped = catch_unwind(AssertUnwindSafe(|| {
        scan(env.root.path(), &env.ix, &mut |p| {
            if p.done % 50 == 0 {
                assert_eq!(reader.count(&Filter::default()).unwrap(), FILES);
            }
            if p.done == FILES {
                resume_unwind(Box::new("stopped"));
            }
            Continue(())
        })
    }));
    let reason = stopped.unwrap_err();
    assert_eq!(reason.downcast_ref(), Some(&"stopped"));

    assert!(env.text("/bis") > 0, "nothing was written");
    assert!(env.text("/bis") < FILES, "everything was written");
    let rows = reader.query(&Filter::default(), 1_000, 0).unwrap();
    let mut paths: Vec<_> = rows.iter().map(|row| &row.path).collect();
    paths.sort();
    paths.dedup();
    assert_eq!((rows.len() as u64, paths.len() as u64), (FILES, FILES));

    // Stopped by the caller, then completed.
    let r = scan(env.root.path(), &env.ix, &mut |_| Break(())).unwrap();
    assert!(r.interrupted);
    assert_eq!(env.count(), FILES);
    env.scan();
    assert_eq!((env.count(), env.text("/bis")), (FILES, FILES));
}

#[test]
fn flag_sopravvive() {
    let env = Env::new();
    env.add("fattura.xml", "ordinaria.xml");
    env.scan();
    let hashes = env.column("SELECT content_hash FROM invoices");
    env.ix.set_flag(&hashes[0], true).unwrap();
    env.ix.set_flag(&hashes[0], true).unwrap();
    assert_eq!(env.flagged(), 1);

    env.remove("fattura.xml");
    env.scan();
    assert_eq!(env.count(), 0);
    env.add("fattura.xml", "ordinaria.xml");
    env.scan();
    assert_eq!(env.flagged(), 1);

    env.ix.set_flag(&hashes[0], false).unwrap();
    assert_eq!(env.flagged(), 0);
}

#[test]
fn pec() {
    let env = Env::new();
    env.add("PEC/casella/x.xml", "ordinaria.xml");
    env.add("altro/lotto.xml", "lotto.xml");
    env.scan();
    assert_eq!(
        env.column("SELECT path FROM files ORDER BY path"),
        ["PEC/casella/x.xml", "altro/lotto.xml"]
    );
    let from_pec = "SELECT number FROM invoices WHERE from_pec ORDER BY number";
    assert_eq!(env.column(from_pec), ["42/A"]);
}

#[test]
fn pec_con_piu_copie() {
    let env = Env::new();
    let from_pec = "SELECT number FROM invoices WHERE from_pec";
    env.add("PEC/casella/x.xml", "ordinaria.xml");
    env.add("z.xml", "ordinaria.xml");
    env.scan();
    assert_eq!(env.column(from_pec), ["42/A"]);

    env.remove("PEC/casella/x.xml");
    env.scan();
    assert!(env.column(from_pec).is_empty());
}

#[test]
fn contenuti_scambiati_tra_due_file() {
    let env = Env::new();
    env.add("PEC/casella/x.xml", "ordinaria.xml");
    env.add("z.xml", "lotto.xml");
    env.scan();
    env.add("PEC/casella/x.xml", "lotto.xml");
    env.add("z.xml", "ordinaria.xml");
    assert_eq!(env.scan().updated, 2);
    assert_eq!(env.count(), 4);
    let other = env.column("SELECT number FROM invoices WHERE NOT from_pec");
    assert_eq!(other, ["42/A"]);
}

#[test]
fn copia_modificata_una_resta() {
    let env = Env::new();
    env.add("PEC/casella/x.xml", "ordinaria.xml");
    env.add("z.xml", "ordinaria.xml");
    env.scan();
    env.write("PEC/casella/x.xml", &ordinaria_numbered("999"));
    env.scan();
    let from_pec = "SELECT number || ' ' || from_pec FROM invoices ORDER BY number";
    assert_eq!(env.column(from_pec), ["42/A 0", "999 1"]);
}

#[test]
fn colonne() {
    let env = Env::new();
    env.add("a.xml.p7m", "ordinaria.xml.p7m");
    env.scan();
    let row = "SELECT format || '|' || doc_type || '|' || number || '|' || date || '|' || year
         || '|' || month || '|' || supplier_name || '|' || supplier_id || '|' || customer_name
         || '|' || customer_id || '|' || causale || '|' || attachment_count || '|' || signed
         || '|' || timestamped || '|' || from_pec FROM invoices";
    assert_eq!(
        env.column(row),
        [
            "ordinaria|TD01|42/A|2026-03-15|2026|3|ALFA SRL|IT01234567890|ROSSI MARIO\
             |RSSMRA80A01H501U|Prima Seconda|1|1|0|0"
        ]
    );
    assert_eq!(env.column("SELECT container FROM files"), ["p7m"]);
    let hash = env.column("SELECT content_hash FROM files");
    assert_eq!(hash[0].len(), 64);
}

#[test]
fn filtri_di_conteggio() {
    let env = Env::new();
    env.add("ordinaria.xml", "ordinaria.xml");
    env.add("lotto.xml", "lotto.xml");
    env.scan();
    let with = |change: fn(&mut Filter)| {
        let mut filter = Filter::default();
        change(&mut filter);
        env.matching(filter)
    };
    assert_eq!(with(|f| f.year = Some(2026)), 4);
    assert_eq!(with(|f| f.year = Some(2025)), 0);
    assert_eq!(with(|f| f.month = Some(5)), 3);
    assert_eq!(with(|f| f.supplier_id = Some("IT01234567890".into())), 4);
    assert_eq!(with(|f| f.supplier_id = Some("IT0".into())), 0);
    assert_eq!(with(|f| f.customer_id = Some("RSSMRA80A01H501U".into())), 4);
    assert_eq!(with(|f| f.customer_id = Some("X".into())), 0);
    assert_eq!(with(|f| f.flagged = Some(false)), 4);
    assert_eq!(with(|f| f.flagged = Some(true)), 0);
    assert_eq!(env.text("Alfa 42"), 1);
    assert_eq!(env.text("alfa rssmra80"), 4);
    assert_eq!(env.text("alfa assente"), 0);
    assert_eq!(env.text("%"), 0);
    assert_eq!(env.text("  "), 4);
}

#[test]
fn cartella_mancante_non_svuota_indice() {
    let env = Env::new();
    env.add("fattura.xml", "ordinaria.xml");
    env.scan();
    let missing = env.path("assente");
    assert!(scan(&missing, &env.ix, &mut |_| Continue(())).is_err());
    assert_eq!(env.count(), 1);
}

#[test]
fn file_sparito_durante_la_scansione() {
    let env = Env::new();
    env.add("a.xml", "ordinaria.xml");
    env.add("b.xml", "lotto.xml");
    let b = env.path("b.xml");
    let r = scan(env.root.path(), &env.ix, &mut |p| {
        if p.done == 1 {
            fs::remove_file(&b).unwrap();
        }
        Continue(())
    })
    .unwrap();
    // It is simply gone: there is nothing wrong to tell.
    assert_eq!((r.added, r.removed, r.errors), (1, 0, vec![]));
    assert_eq!(env.ix.errors().unwrap(), []);
    assert_eq!(env.scan().removed, 0);
    assert_eq!(env.count(), 1);
}

/// Like the previous one, for a file that was in the index already.
#[test]
fn file_noto_sparito_durante_la_scansione() {
    let env = Env::new();
    env.add("a.xml", "ordinaria.xml");
    env.add("b.xml", "lotto.xml");
    env.scan();
    env.write("a.xml", &ordinaria_numbered("1/A"));
    env.write("b.xml", &ordinaria_numbered("2/B"));
    let b = env.path("b.xml");
    let r = scan(env.root.path(), &env.ix, &mut |p| {
        if p.done == 1 {
            fs::remove_file(&b).unwrap();
        }
        Continue(())
    })
    .unwrap();
    assert_eq!((r.updated, r.removed, r.errors), (1, 1, vec![]));
    assert_eq!(env.ix.errors().unwrap(), []);
    assert_eq!(env.count(), 1);
}

/// A file that is not there when it is read, and is back when it is written.
#[test]
fn file_sparito_e_ricomparso_durante_la_scansione() {
    let env = Env::new();
    env.add("a.xml", "ordinaria.xml");
    env.add("b.xml", "lotto.xml");
    let b = env.path("b.xml");
    let r = scan(env.root.path(), &env.ix, &mut |p| {
        match p.done {
            1 => fs::remove_file(&b).unwrap(),
            _ => fs::write(&b, fx("lotto.xml")).unwrap(),
        }
        Continue(())
    })
    .unwrap();
    assert_eq!((r.added, r.errors), (1, vec![]));
    assert_eq!(env.ix.errors().unwrap(), []);
    // The next scan finds it.
    assert_eq!(env.scan().added, 1);
    assert_eq!(env.count(), 4);
}

/// An unplugged drive makes its files look removed: that is still told.
#[test]
fn cartella_sparita_durante_la_scansione() {
    let env = Env::new();
    env.add("a.xml", "ordinaria.xml");
    env.add("b.xml", "lotto.xml");
    let root = env.root.path();
    let r = scan(root, &env.ix, &mut |p| {
        if p.done == 1 {
            fs::remove_dir_all(root).unwrap();
        }
        Continue(())
    })
    .unwrap();
    assert_eq!(r.errors.len(), 1);
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

#[cfg(unix)]
#[test]
fn illeggibile() {
    let env = Env::new();
    env.add("a.xml", "ordinaria.xml");
    env.add("b.xml", "lotto.xml");
    set_mode(&env.path("a.xml"), 0o000);
    let r = env.scan();
    assert_eq!(r.added, 1);
    assert_eq!(
        r.errors,
        [(
            PathBuf::from("a.xml"),
            "Impossibile leggere il file.".into()
        )]
    );
    assert_eq!(env.count(), 3);

    // Permissions do not change size or time: the file must be read again.
    set_mode(&env.path("a.xml"), 0o644);
    let r = env.scan();
    assert_eq!((r.updated, r.unchanged, r.errors.len()), (1, 1, 0));
    assert_eq!(env.count(), 4);
}

#[cfg(unix)]
#[test]
fn sottocartella_illeggibile_resta_indicizzata() {
    let env = Env::new();
    env.add("chiusa/a.xml", "ordinaria.xml");
    env.scan();
    set_mode(&env.path("chiusa"), 0o000);
    let r = env.scan();
    set_mode(&env.path("chiusa"), 0o755);
    assert_eq!(r.removed, 0);
    assert_eq!(
        r.errors,
        [(
            PathBuf::from("chiusa"),
            "Impossibile leggere il file.".into()
        )]
    );
    assert_eq!(env.count(), 1);
}

#[cfg(target_os = "linux")]
#[test]
fn nome_non_utf8() {
    use std::os::unix::ffi::OsStrExt;
    let env = Env::new();
    let name = std::ffi::OsStr::from_bytes(b"\xFF.xml");
    fs::write(env.root.path().join(name), fx("ordinaria.xml")).unwrap();
    let r = env.scan();
    assert_eq!((r.added, r.errors.len()), (0, 1));
    assert_eq!(env.count(), 0);
}

/// 1 MB that used to take 10 GB of memory and of index.
#[test]
fn file_ostile_non_blocca_la_cartella() {
    let env = Env::new();
    env.add("a.xml", "ordinaria.xml");
    env.add("z.xml", "lotto.xml");
    let hostile = format!(
        "<FatturaElettronica><FatturaElettronicaHeader><CedentePrestatore><DatiAnagrafici>\
         <Anagrafica><Denominazione>{}</Denominazione></Anagrafica></DatiAnagrafici>\
         </CedentePrestatore></FatturaElettronicaHeader>{}</FatturaElettronica>",
        "A".repeat(500_000),
        "<FatturaElettronicaBody/>".repeat(20_000)
    );
    env.write("ostile.xml", hostile.as_bytes());

    let r = env.scan();
    assert_eq!(r.added, 2);
    let message = "il file contiene più di 10.000 fatture".to_owned();
    assert_eq!(r.errors, [(PathBuf::from("ostile.xml"), message)]);
    assert_eq!(env.count(), 4);

    let r = env.scan();
    assert_eq!((r.unchanged, r.errors.len()), (3, 0));
    assert_eq!(env.count(), 4);
}

#[test]
fn nome_lungo_troncato_e_ancora_trovato() {
    let env = Env::new();
    let name = format!("PRIMA SECONDA {}", "x".repeat(4_986));
    let xml = String::from_utf8(fx("ordinaria.xml")).unwrap();
    env.write("a.xml", xml.replace("ALFA SRL", &name).as_bytes());
    assert_eq!(env.scan().added, 1);

    let stored = &env.column("SELECT supplier_name FROM invoices")[0];
    assert_eq!(stored.chars().count(), 300);
    assert!(stored.ends_with("x…"));
    assert_eq!(env.text("seconda prima"), 1);
}

#[test]
fn elenco_degli_errori() {
    let env = Env::new();
    env.add("z/rotto.xml", "rotto.xml");
    env.add("a.xml", "rotto.xml");
    env.add("buono.xml", "ordinaria.xml");
    env.add("ricevuta.xml", "metadati_MT.xml");
    assert!(env.ix.errors().unwrap().is_empty());
    let r = env.scan();
    let errors = env.ix.errors().unwrap();
    let paths: Vec<_> = errors.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(paths, ["a.xml", "z/rotto.xml"]);
    assert_eq!(errors[0].1, r.errors[0].1);
    assert!(errors[0].1.starts_with("fattura non leggibile: "));

    // Not read again, but not forgotten.
    assert!(env.scan().errors.is_empty());
    assert_eq!(env.ix.errors().unwrap(), errors);

    env.add("a.xml", "ordinaria.xml");
    env.scan();
    assert_eq!(env.ix.errors().unwrap(), errors[1..]);
    env.remove("z/rotto.xml");
    env.scan();
    assert!(env.ix.errors().unwrap().is_empty());
}

#[test]
fn firmati_che_non_sono_fatture() {
    let env = Env::new();
    env.add("contratto.pdf.p7m", "contratto.pdf.p7m");
    env.add("ricevuta.xml", "metadati_MT.xml");
    let whole = fx("ordinaria.xml.p7m");
    env.write("troncata.xml.p7m", &whole[..whole.len() / 2]);
    // Not XML and not signed either: possibly an invoice ruined on the disk.
    env.write("azzerata.xml", &[0; 100]);

    let r = env.scan();
    assert_eq!((r.added, r.skipped_not_invoice, r.errors.len()), (0, 2, 2));
    let errors = env.ix.errors().unwrap();
    let paths: Vec<_> = errors.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(paths, ["azzerata.xml", "troncata.xml.p7m"]);
    assert!(errors[1].1.contains("danneggiato"));
}

/// Changes the content signed in `ordinaria.xml.p7m`, whose length stays the
/// same.
fn altered(change: impl FnOnce(&mut [u8])) -> Vec<u8> {
    let (xml, mut p7m) = (fx("ordinaria.xml"), fx("ordinaria.xml.p7m"));
    let at = p7m.windows(xml.len()).position(|w| w == xml).unwrap();
    change(&mut p7m[at..at + xml.len()]);
    p7m
}

#[test]
fn fatture_firmate_danneggiate_sono_errori() {
    let env = Env::new();
    env.write("byte.xml.p7m", &altered(|xml| xml[0] = b'X'));
    env.write("inizio.xml.p7m", &altered(|xml| xml[..512].fill(0)));
    env.write("tutto.xml.p7m", &altered(|xml| xml.fill(0)));
    let junk = [b"X", &fx("ordinaria.xml")[..]].concat();
    env.write("davanti.xml.p7m", &signed(Some(&junk)));
    let mut inner = fx("ordinaria.xml.p7m");
    inner[0] = 0;
    env.write("in.p7m", &signed(Some(&inner)));

    let r = env.scan();
    assert_eq!((r.skipped_not_invoice, r.errors.len()), (0, 5));
    let errors = env.ix.errors().unwrap();
    let paths: Vec<_> = errors.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "byte.xml.p7m",
            "davanti.xml.p7m",
            "in.p7m",
            "inizio.xml.p7m",
            "tutto.xml.p7m"
        ]
    );
}

#[test]
fn altri_documenti_firmati() {
    let env = Env::new();
    env.add("x.pdf.p7m", "contratto.pdf.p7m");
    env.add("x.p7m", "contratto.pdf.p7m");
    env.write("a.xml.p7m", &signed(Some(&fx("metadati_MT.xml"))));
    env.write("b.xml.tsd", &timestamped(&fx("metadati_MT.xml")));
    // An invoice by its name.
    env.add("x.xml.p7m", "contratto.pdf.p7m");

    let r = env.scan();
    assert_eq!((r.skipped_not_invoice, r.errors.len()), (4, 1));
    let errors = env.ix.errors().unwrap();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].0, "x.xml.p7m");
}

/// Six long party fields, written once in the file, for each of 10,000 bodies.
fn repeated_header() -> Vec<u8> {
    let long = "𝄞".repeat(1_000);
    let party = format!(
        "<DatiAnagrafici><IdFiscaleIVA><IdCodice>{long}</IdCodice></IdFiscaleIVA>\
         <CodiceFiscale>{long}</CodiceFiscale><Anagrafica><Denominazione>{long}\
         </Denominazione></Anagrafica></DatiAnagrafici>"
    );
    format!(
        "<FatturaElettronica><FatturaElettronicaHeader>\
         <CedentePrestatore>{party}</CedentePrestatore>\
         <CessionarioCommittente>{party}</CessionarioCommittente>\
         </FatturaElettronicaHeader>{}</FatturaElettronica>",
        "<FatturaElettronicaBody/>".repeat(10_000)
    )
    .into_bytes()
}

#[test]
fn intestazione_ripetuta_non_gonfia_l_indice() {
    let env = Env::new();
    env.add("a.xml", "ordinaria.xml");
    env.add("z.xml", "lotto.xml");
    let hostile = repeated_header();
    for i in 0..5 {
        // Different contents, or they would be one.
        let bytes = [&hostile[..], &b" ".repeat(i)].concat();
        env.write(&format!("ostile{i}.xml"), &bytes);
    }
    for unchanged in [0, 7] {
        let r = env.scan();
        assert_eq!(r.unchanged, unchanged);
        assert_eq!(env.count(), 4);
        let errors = env.ix.errors().unwrap();
        assert_eq!(errors.len(), 5);
        for (_, message) in errors {
            let expected = "Il file contiene troppo testo da indicizzare: il massimo è 8 MB.";
            assert_eq!(message, expected);
        }
        let size: u64 = fs::read_dir(env.db.path())
            .unwrap()
            .map(|entry| entry.unwrap().metadata().unwrap().len())
            .sum();
        assert!(size < 2 << 20, "{size}");
    }
}

/// A file that becomes too large for the index leaves nothing behind.
#[test]
fn fattura_sostituita_da_un_file_ostile() {
    let env = Env::new();
    env.add("a.xml", "ordinaria.xml");
    env.scan();
    env.write("a.xml", &repeated_header());
    assert_eq!(env.scan().errors.len(), 1);
    assert_eq!(env.count(), 0);
}

#[test]
fn lotto_legittimo_molto_grande() {
    let xml = String::from_utf8(fx("ordinaria.xml")).unwrap();
    let start = xml.find("<FatturaElettronicaBody>").unwrap();
    let end = xml.find("</p:FatturaElettronica>").unwrap();
    let env = Env::new();
    let lot = [&xml[..start], &xml[start..end].repeat(10_000), &xml[end..]].concat();
    env.write("lotto.xml", lot.as_bytes());
    let r = env.scan();
    assert_eq!((r.added, r.errors), (1, vec![]));
    assert_eq!(env.count(), 10_000);
}

#[test]
fn troppi_elementi_xml() {
    let env = Env::new();
    env.add("a.xml", "ordinaria.xml");
    let elements = "<a/>".repeat(4_000_000);
    env.write("ostile.xml", format!("<x>{elements}</x>").as_bytes());
    assert_eq!(env.scan().added, 1);
    assert_eq!(
        env.ix.errors().unwrap(),
        [(
            "ostile.xml".to_owned(),
            "il file contiene più di 4.000.000 di elementi XML".to_owned()
        )]
    );
}

#[test]
fn le_cartelle_del_cestino_non_si_leggono() {
    let env = Env::new();
    // What the system keeps in the trash of a drive, or of the user.
    for trashed in [
        ".Trash-1000/files/a.xml",
        ".Trash/1000/files/b.xml",
        ".Trashes/501/c.xml",
        "$RECYCLE.BIN/S-1-5-21/$R1.xml",
        "altro/$Recycle.Bin/S-1-5-21/$R2.xml",
        "sub/.Trash-0/files/d.xml",
        // The one of the user, in the home folder.
        ".local/share/Trash/files/e.xml",
    ] {
        env.write(trashed, &ordinaria_numbered(trashed));
    }
    env.write(".local/share/Trash/info/e.xml.trashinfo", b"[Trash Info]");
    env.scan();
    assert_eq!(env.count(), 0);
}

#[test]
fn le_cartelle_che_solo_somigliano_al_cestino_si_leggono() {
    let env = Env::new();
    let kept = [
        ".Trash-/a.xml",
        ".Trash-12a/a.xml",
        ".Trash vecchio/a.xml",
        ".Trashed/a.xml",
        ".trash/a.xml",
        "Trash/a.xml",
        // Only one of the two folders that make a trash, or a file for one.
        "solo-files/Trash/files/a.xml",
        "solo-info/Trash/info/a.xml",
        "con-un-file/Trash/files/a.xml",
        "altro-nome/trash/files/a.xml",
        "altro-nome/trash/info/a.xml",
        "$RECYCLE.BIN-copia/a.xml",
    ];
    for path in kept {
        env.write(path, &ordinaria_numbered(path));
    }
    env.write("con-un-file/Trash/info", b"non una cartella");
    env.scan();
    assert_eq!(env.count(), kept.len() as u64);
}

#[test]
fn i_file_dimenticati_tolgono_la_fattura_solo_con_lultima_copia() {
    let env = Env::new();
    env.add("a.xml", "ordinaria.xml");
    env.add("PEC/a.xml", "ordinaria.xml");
    env.add("lotto.xml", "lotto.xml");
    env.scan();
    let hash: String = Sha256::digest(fx("ordinaria.xml"))
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    env.ix.set_flag(&hash, true).unwrap();
    let from_pec = |env: &Env| env.ix.get(&hash, 0).unwrap().unwrap().from_pec;
    assert!(from_pec(&env));

    env.ix.forget(&hash, &["PEC/a.xml".into()]).unwrap();
    assert_eq!(env.ix.paths(&hash).unwrap(), [PathBuf::from("a.xml")]);
    assert!(!from_pec(&env));
    // A path that now holds something else is not touched.
    env.ix.forget(&hash, &["lotto.xml".into()]).unwrap();
    assert_eq!(env.count(), 4);

    env.ix.forget(&hash, &["a.xml".into()]).unwrap();
    assert_eq!((env.count(), env.flagged()), (3, 0));
    // The flag is of the content: it is still there if the file comes back.
    env.scan();
    assert_eq!(env.flagged(), 1);
}

/// A message with these files attached.
fn eml_with(files: &[(&str, &[u8])]) -> Vec<u8> {
    let parts: Vec<_> = files
        .iter()
        .map(|(name, bytes)| eml::attachment(name, bytes))
        .collect();
    eml::message("", "b", &parts).into_bytes()
}

/// One file with two invoices.
fn lot_of_two() -> Vec<u8> {
    let xml = String::from_utf8(ordinaria_numbered("L/1")).unwrap();
    let start = xml.find("<FatturaElettronicaBody>").unwrap();
    let end = xml.find("</p:FatturaElettronica>").unwrap();
    [&xml[..end], &xml[start..end], &xml[end..]]
        .concat()
        .into_bytes()
}

#[test]
fn messaggi() {
    let env = Env::new();
    let (one, two) = (ordinaria_numbered("1"), lot_of_two());
    env.write("a.eml", &eml_with(&[("uno.xml", &one), ("due.xml", &two)]));
    let signed = fx("ordinaria.xml.p7m");
    env.write("b.MSG", &outlook::msg(&[outlook::file("tre.p7m", &signed)]));
    let r = env.scan();
    assert_eq!((r.added, r.skipped_not_invoice, r.errors), (2, 0, vec![]));
    assert_eq!(env.count(), 4);
    let mut rows: Vec<_> = env
        .ix
        .query(&Filter::default(), 10, 0)
        .unwrap()
        .into_iter()
        .map(|row| {
            let path = row.path.to_str().unwrap().to_owned();
            (path, row.member_name.unwrap(), row.signed, row.from_pec)
        })
        .collect();
    rows.sort();
    let row = |path: &str, name: &str, signed| (path.to_owned(), name.to_owned(), signed, false);
    assert_eq!(
        rows,
        [
            row("a.eml", "due.xml", false),
            row("a.eml", "due.xml", false),
            row("a.eml", "uno.xml", false),
            row("b.MSG", "tre.p7m", true),
        ]
    );
    assert_eq!(
        env.column(
            "SELECT path || ' ' || (member = '') || ' ' || container || ' ' || status
             || ' ' || (size IS NULL) FROM files ORDER BY path, member_name"
        ),
        [
            "a.eml 1 eml ok 0",
            "a.eml 0 xml ok 1",
            "a.eml 0 xml ok 1",
            "b.MSG 1 msg ok 0",
            "b.MSG 0 p7m ok 1",
        ]
    );

    let r = env.scan();
    assert_eq!((r.unchanged, r.added, r.updated, r.removed), (2, 0, 0, 0));
    assert_eq!(env.count(), 4);

    env.remove("a.eml");
    assert_eq!(env.scan().removed, 1);
    assert_eq!(env.count(), 1);
    assert_eq!(env.column("SELECT path FROM files").len(), 2);
}

#[test]
fn stessa_fattura_tre_strade() {
    let env = Env::new();
    let xml = fx("ordinaria.xml");
    let hash = content_hash(&xml);
    env.write("x.xml", &xml);
    env.write("m.eml", &eml_with(&[("x.xml", &xml)]));
    env.write("PEC/c/x.xml", &xml);
    env.scan();
    let row = || env.ix.get(&hash, 0).unwrap();
    let copies = || {
        let copies = env.ix.copies(&hash).unwrap().into_iter();
        copies
            .map(|copy| (copy.path.to_str().unwrap().to_owned(), copy.member_name))
            .collect::<Vec<_>>()
    };
    let file = |path: &str| (path.to_owned(), None);
    let attached = ("m.eml".to_owned(), Some("x.xml".to_owned()));
    assert_eq!(env.count(), 1);
    assert!(row().unwrap().from_pec);
    // The files first, whatever the alphabetical order.
    assert_eq!(
        copies(),
        [file("PEC/c/x.xml"), file("x.xml"), attached.clone()]
    );
    assert_eq!(
        env.ix.paths(&hash).unwrap(),
        ["PEC/c/x.xml", "x.xml", "m.eml"].map(PathBuf::from)
    );

    env.remove("PEC/c/x.xml");
    env.scan();
    let now = row().unwrap();
    assert_eq!((now.from_pec, now.member_name), (false, None));
    assert_eq!(now.path, Path::new("x.xml"));

    env.remove("x.xml");
    env.scan();
    assert_eq!(copies(), [attached]);
    let now = row().unwrap();
    assert_eq!(now.path, Path::new("m.eml"));
    assert_eq!(now.member_name.as_deref(), Some("x.xml"));
    assert!(env.ix.contains(&hash).unwrap());

    env.remove("m.eml");
    env.scan();
    assert_eq!((row(), env.count()), (None, 0));
    assert!(!env.ix.contains(&hash).unwrap());
}

/// A PEC envelope around a message with this file.
fn envelope(name: &str, bytes: &[u8]) -> Vec<u8> {
    let inner = eml::message("", "i", &[eml::attachment(name, bytes)]);
    let parts = [
        eml::attachment("daticert.xml", b"<postacert/>"),
        eml::attached_message("postacert.eml", &inner),
    ];
    eml::message("X-Trasporto: posta-certificata\r\n", "o", &parts).into_bytes()
}

#[test]
fn busta_pec_su_disco() {
    let env = Env::new();
    let (xml, other) = (fx("ordinaria.xml"), ordinaria_numbered("2"));
    env.write("busta.eml", &envelope("x.xml", &xml));
    env.write("PEC/c/semplice.eml", &eml_with(&[("y.xml", &other)]));
    env.write("copia.xml", &xml);
    env.scan();
    let from_pec = |bytes: &[u8]| {
        env.ix
            .get(&content_hash(bytes), 0)
            .unwrap()
            .unwrap()
            .from_pec
    };
    assert_eq!(env.count(), 2);
    assert!(from_pec(&xml) && from_pec(&other));

    // The same file, not from an envelope any more.
    env.write("busta.eml", &eml_with(&[("x.xml", &xml)]));
    assert_eq!(env.scan().updated, 1);
    assert!(!from_pec(&xml));
}

#[test]
fn allegati_che_non_sono_fatture() {
    let env = Env::new();
    let contract = fx("contratto.pdf.p7m");
    env.write(
        "a.eml",
        &eml_with(&[
            ("daticert.xml", b"<postacert/>"),
            ("x_MT_001.xml", &fx("metadati_MT.xml")),
            ("contratto.pdf.p7m", &contract),
            ("note.pdf", b"%PDF"),
        ]),
    );
    env.write("testo.eml", b"From: a@example.com\r\n\r\nciao\r\n");
    let r = env.scan();
    assert_eq!((r.added, r.skipped_not_invoice, r.errors), (0, 2, vec![]));
    assert!(env.ix.errors().unwrap().is_empty());
    assert_eq!(env.column("SELECT status FROM files"), ["not_invoice"; 2]);
    assert_eq!(env.scan().unchanged, 2);
}

#[test]
fn allegato_rotto() {
    let env = Env::new();
    let whole = fx("ordinaria.xml.p7m");
    let broken = &whole[..whole.len() / 2];
    env.write(
        "a.eml",
        &eml_with(&[
            ("IT01234567890_00002.xml.p7m", broken),
            ("buona.xml", &fx("ordinaria.xml")),
        ]),
    );
    let reason = "Il file firmato o marcato temporalmente è danneggiato o non leggibile.";
    let message = format!("Allegato «IT01234567890_00002.xml.p7m»: {reason}");
    let r = env.scan();
    assert_eq!(
        (r.added, r.errors),
        (0, vec![("a.eml".into(), message.clone())])
    );
    assert_eq!(env.count(), 1);
    assert_eq!(env.ix.errors().unwrap(), [("a.eml".into(), message)]);
    // Known: not read again.
    assert_eq!(env.scan().unchanged, 1);

    // Several: the first is named, the others are counted.
    let shorter = &whole[..whole.len() / 3];
    env.write(
        "a.eml",
        &eml_with(&[
            ("IT01234567890_1.xml.p7m", broken),
            ("IT01234567890_2.xml.p7m", shorter),
            ("IT01234567890_3.xml", &fx("rotto.xml")),
        ]),
    );
    env.scan();
    assert_eq!(
        env.ix.errors().unwrap()[0].1,
        format!("Allegato «IT01234567890_1.xml.p7m»: {reason} Altri allegati con errori: 2.")
    );
    assert_eq!(env.count(), 0);
}

/// Ordinary signed mail: only the name of an invoice makes an attached file that
/// cannot be read worth telling.
#[test]
fn allegati_illeggibili_che_non_sembrano_fatture() {
    let env = Env::new();
    let whole = fx("ordinaria.xml.p7m");
    let broken = &whole[..whole.len() / 2];
    let mail = signed(Some(b"Content-Type: text/plain\r\n\r\nciao"));
    env.write("firmato.eml", &eml_with(&[("smime.p7m", &mail)]));
    env.write(
        "altro.eml",
        &eml_with(&[
            ("note.xml", b"non XML"),
            ("cifrato.p7m", broken),
            ("daticert.xml", b"<postacert"),
        ]),
    );
    env.write(
        "misto.eml",
        &eml_with(&[("smime.p7m", &mail), ("f.xml", &fx("ordinaria.xml"))]),
    );
    let r = env.scan();
    assert_eq!((r.added, r.skipped_not_invoice, r.errors), (1, 2, vec![]));
    assert!(env.ix.errors().unwrap().is_empty());
    assert_eq!(env.count(), 1);
}

#[test]
fn messaggio_illeggibile() {
    let env = Env::new();
    env.write(
        "a.msg",
        &outlook::msg(&[outlook::file("x.xml", &fx("ordinaria.xml"))]),
    );
    env.scan();
    assert_eq!(env.count(), 1);
    env.write("a.msg", &fs::read(env.path("a.msg")).unwrap()[..600]);
    let message = "Il messaggio di posta è danneggiato o non leggibile.".to_owned();
    assert_eq!(env.scan().errors, [(PathBuf::from("a.msg"), message)]);
    assert_eq!(env.count(), 0);
    assert_eq!(env.column("SELECT path FROM files"), ["a.msg"]);
}

#[test]
fn messaggio_cambiato() {
    let env = Env::new();
    let (one, two, three) = (
        ordinaria_numbered("1"),
        ordinaria_numbered("2"),
        ordinaria_numbered("3"),
    );
    let all: [(&str, &[u8]); 3] = [("1.xml", &one), ("2.xml", &two), ("3.xml", &three)];
    env.write("a.eml", &eml_with(&all));
    env.scan();
    for bytes in [&one, &two] {
        env.ix.set_flag(&content_hash(bytes), true).unwrap();
    }
    env.write("a.eml", &eml_with(&[all[0], all[2]]));
    let r = env.scan();
    assert_eq!((r.updated, r.removed), (1, 0));
    assert_eq!((env.count(), env.flagged()), (2, 1));
    assert_eq!(env.ix.get(&content_hash(&two), 0).unwrap(), None);
    assert!(env.ix.get(&content_hash(&one), 0).unwrap().unwrap().flagged);
}

/// A message that holds more text than one file may put in the index.
#[test]
fn il_limite_sul_testo_vale_per_tutto_il_messaggio() {
    let env = Env::new();
    let xml = String::from_utf8(ordinaria_numbered("1")).unwrap();
    let start = xml.find("<FatturaElettronicaBody>").unwrap();
    let end = xml.find("</p:FatturaElettronica>").unwrap();
    let lot = [&xml[..start], &xml[start..end].repeat(10_000), &xml[end..]].concat();
    let names: Vec<_> = (0..5).map(|i| format!("{i}.xml")).collect();
    let lots: Vec<_> = (0..5).map(|i| lot.clone() + &" ".repeat(i)).collect();
    let files = names.iter().zip(&lots);
    let files: Vec<_> = files.map(|(n, l)| (n.as_str(), l.as_bytes())).collect();
    env.write("a.eml", &eml_with(&files));
    assert_eq!(env.scan().errors.len(), 1);
    assert!((10_000..50_000).contains(&env.count()), "{}", env.count());
    let error = &env.ix.errors().unwrap()[0].1;
    let expected = "Il messaggio contiene troppo testo da indicizzare: il massimo è 8 MB.";
    assert!(error.starts_with(expected), "{error}");
}

/// The bytes of an invoice under the name of a message are not a copy of it.
#[test]
fn fattura_con_il_nome_di_un_messaggio() {
    let env = Env::new();
    let xml = fx("ordinaria.xml");
    env.write("a.xml", &xml);
    env.write("b.eml", &xml);
    env.scan();
    let hash = content_hash(&xml);
    assert_eq!(env.ix.paths(&hash).unwrap(), [PathBuf::from("a.xml")]);
    env.remove("a.xml");
    env.scan();
    assert_eq!(env.count(), 0);
}

/// The same rule for who looks at a file without scanning it.
#[test]
fn is_invoice_as_the_scan_tells() {
    for (name, expected) in [
        ("ordinaria.xml", true),
        ("ordinaria.xml.p7m", true),
        ("lotto.xml", true),
        ("metadati_MT.xml", false),
        ("contratto.pdf.p7m", false),
        ("rotto.xml", false),
    ] {
        assert_eq!(
            invoice_core::is_invoice(name, &fx(name)),
            expected,
            "{name}"
        );
    }
}

#[test]
fn only_in() {
    let env = Env::new();
    let (one, two) = (ordinaria_numbered("1"), lot_of_two());
    env.write("a.eml", &eml_with(&[("uno.xml", &one), ("due.xml", &two)]));
    env.scan();
    let (hash1, hash2) = (content_hash(&one), content_hash(&two));
    let count = |paths: &[&str], except: &[&String]| {
        let paths: Vec<_> = paths.iter().map(PathBuf::from).collect();
        let except: Vec<_> = except.iter().map(|hash| (*hash).clone()).collect();
        env.ix.only_in(&paths, &except).unwrap()
    };
    assert_eq!(count(&["a.eml"], &[&hash1]), 2);
    assert_eq!(count(&["a.eml"], &[&hash2]), 1);
    assert_eq!(count(&["a.eml"], &[&hash1, &hash2]), 0);
    assert_eq!(count(&["assente.eml"], &[]), 0);
    let mut contents = env.ix.contents(Path::new("a.eml")).unwrap();
    let mut both = [hash1.clone(), hash2.clone()];
    contents.sort();
    both.sort();
    assert_eq!(contents, both);
    assert!(
        env.ix
            .contents(Path::new("assente.eml"))
            .unwrap()
            .is_empty()
    );

    env.write("altrove.eml", &eml_with(&[("due.xml", &two)]));
    env.scan();
    assert_eq!(count(&["a.eml"], &[&hash1]), 0);
    // Counted once, if all its copies are among the files.
    assert_eq!(count(&["a.eml", "altrove.eml", "a.eml"], &[&hash1]), 2);
}

/// Who removes a message takes away all that is in it.
#[test]
fn un_messaggio_dimenticato_porta_via_le_altre_fatture() {
    let env = Env::new();
    let (one, two) = (ordinaria_numbered("1"), ordinaria_numbered("2"));
    env.write("a.eml", &eml_with(&[("1.xml", &one), ("2.xml", &two)]));
    env.write("b.xml", &two);
    env.scan();
    // Not a file that holds this content.
    env.ix
        .forget(&content_hash(&one), &["b.xml".into()])
        .unwrap();
    assert_eq!(env.count(), 2);
    env.ix
        .forget(&content_hash(&one), &["a.eml".into()])
        .unwrap();
    assert_eq!(env.count(), 1);
    assert_eq!(env.column("SELECT path FROM files"), ["b.xml"]);
}

#[test]
fn contenuto_dentro_un_file() {
    let xml = fx("ordinaria.xml");
    let hash = content_hash(&xml);
    let found = find_content("a.xml", xml.clone(), &hash).unwrap();
    assert_eq!(
        (found.file_name.as_str(), found.inside_email),
        ("a.xml", false)
    );
    assert_eq!(found.bytes, xml);

    let mail = eml_with(&[("altro.xml", b"<a/>"), ("x.xml", &xml)]);
    let outlook = outlook::msg(&[outlook::file("x.xml", &xml)]);
    for (name, bytes) in [("m.EML", mail), ("m.msg", outlook)] {
        let found = find_content(name, bytes.clone(), &hash).unwrap();
        assert_eq!(
            (found.file_name.as_str(), found.inside_email),
            ("x.xml", true)
        );
        assert_eq!(found.bytes, xml);
        assert!(find_content(name, bytes, &content_hash(b"altro")).is_none());
    }
    assert!(find_content("a.xml", xml.clone(), &content_hash(b"altro")).is_none());
    assert!(find_content("a.msg", b"rotto".to_vec(), &hash).is_none());

    let files = invoice_files("a.xml", xml.clone()).unwrap();
    assert_eq!((files.len(), files[0].name.as_str()), (1, "a.xml"));
    let files = invoice_files("a.eml", eml_with(&[("x.xml", &xml)])).unwrap();
    assert_eq!((files.len(), files[0].name.as_str()), (1, "x.xml"));
    assert!(invoice_files("a.msg", b"rotto".to_vec()).is_err());
}
