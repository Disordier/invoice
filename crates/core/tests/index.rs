//! Which files `Index::open` accepts as an index, and which folder it is of.

use std::fs;
use std::ops::ControlFlow::Continue;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use invoice_core::{Filter, Index, IndexError, ScanReport, scan};
use rusqlite::Connection;
use tempfile::TempDir;

/// The tables of the indexes made before they had an application id.
const OLD_SCHEMA: &str = "
    CREATE TABLE files (
        path TEXT PRIMARY KEY, size INTEGER, mtime_ns INTEGER, content_hash TEXT,
        container TEXT, status TEXT, error TEXT);
    CREATE INDEX files_hash ON files (content_hash, path);
    CREATE TABLE invoices (
        content_hash TEXT, body_index INTEGER, body_count INTEGER, format TEXT,
        doc_type TEXT, number TEXT, date TEXT, year INTEGER, month INTEGER,
        supplier_name TEXT, supplier_id TEXT, supplier_vat_id TEXT, supplier_tax_code TEXT,
        customer_name TEXT, customer_id TEXT, customer_vat_id TEXT, customer_tax_code TEXT,
        causale TEXT, attachment_count INTEGER, has_xmldsig INTEGER NOT NULL,
        signed INTEGER, timestamped INTEGER, from_pec INTEGER, search TEXT,
        PRIMARY KEY (content_hash, body_index));
    CREATE TABLE flags (content_hash TEXT PRIMARY KEY);
    PRAGMA user_version = 2;";

struct Env {
    temp: TempDir,
    db: PathBuf,
}

impl Env {
    fn new() -> Env {
        let temp = tempfile::tempdir().unwrap();
        let db = temp.path().join("index.sqlite");
        Env { temp, db }
    }

    /// A folder with one invoice.
    fn folder(&self, name: &str, fixture: &str) -> PathBuf {
        let folder = self.temp.path().join(name);
        fs::create_dir(&folder).unwrap();
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        fs::copy(fixtures.join(fixture), folder.join("fattura.xml")).unwrap();
        folder
    }

    /// Makes the database with another program's hands.
    fn database(&self, sql: &str) {
        let connection = Connection::open(&self.db).unwrap();
        connection.execute_batch(sql).unwrap();
    }

    fn number(&self, sql: &str) -> i64 {
        let connection = Connection::open(&self.db).unwrap();
        connection.query_row(sql, [], |row| row.get(0)).unwrap()
    }

    /// Asserts that the file is refused and that nothing happens to it.
    fn assert_refused(&self) {
        let before = fs::read(&self.db).unwrap();
        for _ in 0..2 {
            let result = Index::open(&self.db);
            assert!(matches!(result, Err(IndexError::NotAnIndex)));
        }
        assert_eq!(fs::read(&self.db).unwrap(), before);
        let names = fs::read_dir(self.temp.path()).unwrap();
        let names: Vec<_> = names.map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["index.sqlite"], "files left behind");
    }
}

fn update(folder: &Path, index: &Index) -> Result<ScanReport, IndexError> {
    scan(folder, index, &mut |_| Continue(()))
}

#[test]
fn database_di_un_altro_programma() {
    let others = [
        "CREATE TABLE files (id INTEGER, name TEXT); INSERT INTO files VALUES (1, 'mio');",
        "CREATE TABLE clienti (nome TEXT); INSERT INTO clienti VALUES ('Rossi');",
        // Our user_version, by chance.
        "CREATE TABLE files (path TEXT); PRAGMA user_version = 4;",
        // In use by a program that says who it is.
        "CREATE TABLE files (path TEXT); PRAGMA application_id = 42;",
        "CREATE VIEW v AS SELECT 1;",
        "PRAGMA journal_mode = WAL; CREATE TABLE files (id INTEGER);",
    ];
    for sql in others {
        let env = Env::new();
        env.database(sql);
        env.assert_refused();
    }
}

#[test]
fn tabelle_quasi_uguali_alle_nostre() {
    let variants = [
        format!("{OLD_SCHEMA} CREATE TABLE altro (x);"),
        format!("{OLD_SCHEMA} DROP TABLE flags;"),
        format!("{OLD_SCHEMA} ALTER TABLE files ADD COLUMN note TEXT;"),
        format!("{OLD_SCHEMA} PRAGMA application_id = 42;"),
    ];
    for sql in variants {
        let env = Env::new();
        env.database(&sql);
        env.assert_refused();
    }
}

/// `path` followed by the suffix of one of SQLite's side files.
fn side(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// What a program killed while it was writing leaves: the database and the side
/// file, copied while it is still working.
fn killed(target: &Path, sql: &str, suffix: &str) {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("vivo.sqlite");
    let live = Connection::open(&source).unwrap();
    live.execute_batch(sql).unwrap();
    fs::copy(&source, target).unwrap();
    fs::copy(side(&source, suffix), side(target, suffix)).unwrap();
}

const WITH_LOG: &str = "PRAGMA journal_mode = WAL; CREATE TABLE files (id INTEGER);";

/// A transaction too large for the memory allowed, so that part of it is
/// already in the database.
const WITH_JOURNAL: &str = "
    PRAGMA cache_size = 1;
    CREATE TABLE files (id INTEGER, note BLOB);
    WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 200)
        INSERT INTO files SELECT i, zeroblob(1000) FROM n;
    BEGIN;
    UPDATE files SET note = randomblob(1000);";

/// Asserts that `db` is refused and that it and its side file stay as they are.
fn assert_unfinished(db: &Path, real: &Path, suffix: &str) {
    let read = || {
        (
            fs::read(real).unwrap(),
            fs::read(side(real, suffix)).unwrap(),
        )
    };
    let before = read();
    for _ in 0..2 {
        assert!(matches!(Index::open(db), Err(IndexError::InUse)));
    }
    assert!(read() == before);
}

#[test]
fn database_altrui_lasciato_a_meta() {
    for (sql, suffix) in [(WITH_LOG, "-wal"), (WITH_JOURNAL, "-journal")] {
        let env = Env::new();
        killed(&env.db, sql, suffix);
        assert_unfinished(&env.db, &env.db, suffix);
    }
}

#[cfg(unix)]
#[test]
fn database_altrui_lasciato_a_meta_dietro_un_collegamento() {
    for (sql, suffix) in [(WITH_LOG, "-wal"), (WITH_JOURNAL, "-journal")] {
        let env = Env::new();
        fs::create_dir(env.temp.path().join("altrove")).unwrap();
        let real = env.temp.path().join("altrove/vero.sqlite");
        killed(&real, sql, suffix);
        std::os::unix::fs::symlink(&real, &env.db).unwrap();
        assert_unfinished(&env.db, &real, suffix);
    }
}

/// The copies above do hold changes that opening them would touch.
#[test]
fn i_file_lasciati_a_meta_cambierebbero_se_aperti() {
    for (sql, suffix) in [(WITH_LOG, "-wal"), (WITH_JOURNAL, "-journal")] {
        let env = Env::new();
        killed(&env.db, sql, suffix);
        let before = fs::read(&env.db).unwrap();
        env.number("SELECT count(*) FROM files");
        assert!(fs::read(&env.db).unwrap() != before, "{suffix}");
        assert!(!side(&env.db, suffix).exists());
    }
}

#[test]
fn indice_nostro_lasciato_a_meta() {
    let env = Env::new();
    let folder = env.folder("a", "ordinaria.xml");
    let source = env.temp.path().join("vivo.sqlite");
    let live = Index::open(&source).unwrap();
    update(&folder, &live).unwrap();
    fs::copy(&source, &env.db).unwrap();
    fs::copy(side(&source, "-wal"), side(&env.db, "-wal")).unwrap();
    let index = Index::open(&env.db).unwrap();
    assert_eq!(index.count(&Filter::default()).unwrap(), 1);
}

/// While an index just adopted is open, others must recognise it.
#[test]
fn indice_adottato_aperto_due_volte() {
    let env = Env::new();
    env.database(&format!("PRAGMA journal_mode = WAL; {OLD_SCHEMA}"));
    let _first = Index::open(&env.db).unwrap();
    assert!(Index::open(&env.db).is_ok());
}

#[test]
fn file_che_non_e_un_database() {
    for content in ["note\n".to_owned(), "appunti di lavoro\n".repeat(1000)] {
        let env = Env::new();
        fs::write(&env.db, content).unwrap();
        env.assert_refused();
    }
    assert_eq!(
        IndexError::NotAnIndex.to_string(),
        "il file indicato non è un indice delle fatture"
    );
}

#[test]
fn file_vuoto_diventa_un_indice() {
    let env = Env::new();
    fs::write(&env.db, b"").unwrap();
    let index = Index::open(&env.db).unwrap();
    assert_eq!(index.count(&Filter::default()).unwrap(), 0);
}

#[test]
fn indice_di_questa_versione_si_riapre() {
    let env = Env::new();
    let folder = env.folder("a", "ordinaria.xml");
    let index = Index::open(&env.db).unwrap();
    update(&folder, &index).unwrap();
    drop(index);
    let index = Index::open(&env.db).unwrap();
    assert_eq!(index.count(&Filter::default()).unwrap(), 1);
    assert_eq!(update(&folder, &index).unwrap().unchanged, 1);
    assert_ne!(env.number("PRAGMA application_id"), 0);
}

#[test]
fn indice_precedente_adottato_con_i_contrassegni() {
    let env = Env::new();
    let folder = env.folder("a", "ordinaria.xml");
    env.database(OLD_SCHEMA);
    // The flag of the invoice, whose hash a scan elsewhere tells.
    let hash = {
        let index = Index::open(&env.temp.path().join("altro.sqlite")).unwrap();
        update(&folder, &index).unwrap();
        index.query(&Filter::default(), 1, 0).unwrap()[0]
            .content_hash
            .clone()
    };
    env.database(&format!("INSERT INTO flags VALUES ('{hash}');"));
    assert_eq!(env.number("PRAGMA application_id"), 0);

    let index = Index::open(&env.db).unwrap();
    assert_ne!(env.number("PRAGMA application_id"), 0);
    assert_eq!(update(&folder, &index).unwrap().added, 1);
    assert!(index.query(&Filter::default(), 1, 0).unwrap()[0].flagged);
    drop(index);
    assert!(Index::open(&env.db).is_ok());
}

#[test]
fn un_indice_vale_per_una_sola_cartella() {
    let env = Env::new();
    let (one, two) = (
        env.folder("uno", "ordinaria.xml"),
        env.folder("due", "lotto.xml"),
    );
    let index = Index::open(&env.db).unwrap();
    update(&one, &index).unwrap();

    let error = update(&two, &index).unwrap_err();
    let IndexError::OtherFolder { folder } = &error else {
        panic!("{error:?}");
    };
    assert!(folder.ends_with("uno"), "{folder}");
    assert_eq!(
        error.to_string(),
        "l'indice appartiene a un'altra cartella di lavoro"
    );
    assert_eq!(index.count(&Filter::default()).unwrap(), 1);
    drop(index);

    // Also after a rebuild, and however the path is written.
    env.database("PRAGMA user_version = 1;");
    let index = Index::open(&env.db).unwrap();
    assert!(matches!(
        update(&two, &index),
        Err(IndexError::OtherFolder { .. })
    ));
    assert_eq!(update(&two.join("../uno"), &index).unwrap().added, 1);
}

#[test]
fn cartella_spostata_e_riassociata() {
    let env = Env::new();
    let old = env.folder("vecchia", "ordinaria.xml");
    let index = Index::open(&env.db).unwrap();
    update(&old, &index).unwrap();
    let hash = index.query(&Filter::default(), 1, 0).unwrap()[0]
        .content_hash
        .clone();
    index.set_flag(&hash, true).unwrap();
    let new = env.temp.path().join("nuova");
    fs::rename(&old, &new).unwrap();

    assert!(matches!(
        update(&new, &index),
        Err(IndexError::OtherFolder { .. })
    ));
    // A mistyped folder changes nothing.
    assert!(matches!(index.rebind(&old), Err(IndexError::Folder(_))));
    index.rebind(&new).unwrap();
    assert_eq!(update(&new, &index).unwrap().unchanged, 1);
    assert!(index.query(&Filter::default(), 1, 0).unwrap()[0].flagged);

    // From now on it belongs to the new one only.
    fs::create_dir(&old).unwrap();
    assert!(matches!(
        update(&old, &index),
        Err(IndexError::OtherFolder { .. })
    ));
}

const DATABASE: &str = "INVOICE_TEST_DATABASE";

/// Processes started together must all find a complete index.
#[test]
fn aperture_contemporanee() {
    for _ in 0..20 {
        let env = Env::new();
        let mut processes = Vec::new();
        for _ in 0..6 {
            // This same program, running only the function below.
            let process = Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", "apertura_di_un_solo_processo"])
                .env(DATABASE, &env.db)
                .stdout(Stdio::null())
                .spawn();
            processes.push(process.unwrap());
        }
        for mut process in processes {
            assert!(process.wait().unwrap().success());
        }
    }
}

#[test]
#[ignore = "run by aperture_contemporanee"]
fn apertura_di_un_solo_processo() {
    if let Some(db) = std::env::var_os(DATABASE) {
        Index::open(Path::new(&db)).unwrap();
    }
}

/// Opening an index again must not take away the locks of the first.
#[cfg(target_os = "linux")]
#[test]
fn seconda_apertura_nello_stesso_processo() {
    use std::os::unix::fs::MetadataExt;
    let env = Env::new();
    let first = Index::open(&env.db).unwrap();
    first.count(&Filter::default()).unwrap();
    let inode = format!(":{} ", fs::metadata(&env.db).unwrap().ino());
    // Other tests change the list while it is read, which can hide a line: it is
    // read again before concluding that the lock is not there, or still there.
    let assert_locked = |expected: bool| {
        let locked = || {
            let all = fs::read_to_string("/proc/locks").unwrap();
            all.lines().any(|lock| lock.contains(&inode))
        };
        assert!((0..100).any(|_| locked() == expected), "{expected}");
    };
    assert_locked(true);
    let second = Index::open(&env.db).unwrap();
    assert_locked(true);
    drop(second);
    assert_locked(true);
    drop(first);
    assert_locked(false);
}

fn flags_of(db: &Path) -> Vec<String> {
    let connection = Connection::open(db).unwrap();
    let mut statement = connection
        .prepare("SELECT content_hash FROM flags ORDER BY content_hash")
        .unwrap();
    let flags = statement.query_map([], |row| row.get(0)).unwrap();
    flags.collect::<Result<_, _>>().unwrap()
}

#[test]
fn contrassegni_importati_da_un_altro_indice() {
    let env = Env::new();
    let source_path = env.temp.path().join("altro.sqlite");
    let source = Index::open(&source_path).unwrap();
    let index = Index::open(&env.db).unwrap();
    for hash in ["a", "b"] {
        source.set_flag(hash, true).unwrap();
    }
    for hash in ["b", "c"] {
        index.set_flag(hash, true).unwrap();
    }
    // The source is open, and its flags are still in its log.
    assert!(fs::metadata(side(&source_path, "-wal")).unwrap().len() > 0);
    assert_eq!(index.import_flags(&source_path).unwrap(), 1);
    assert_eq!(index.import_flags(&source_path).unwrap(), 0);
    assert_eq!(index.import_flags(&env.db).unwrap(), 0);
    assert_eq!(flags_of(&env.db), ["a", "b", "c"]);
    assert_eq!(flags_of(&source_path), ["a", "b"]);
    // Both can still be written to.
    source.set_flag("d", true).unwrap();
    drop(source);
    assert_eq!(index.import_flags(&source_path).unwrap(), 1);
}

#[test]
fn contrassegni_importati_da_indici_di_altre_versioni() {
    let env = Env::new();
    env.database(OLD_SCHEMA);
    env.database("INSERT INTO flags VALUES ('a');");
    let index = Index::open(&env.temp.path().join("nuovo.sqlite")).unwrap();
    assert_eq!(index.import_flags(&env.db).unwrap(), 1);
    // Only read: it was not adopted.
    assert_eq!(env.number("PRAGMA application_id"), 0);

    drop(Index::open(&env.db).unwrap());
    env.database("PRAGMA user_version = 99; DROP TABLE invoices; INSERT INTO flags VALUES ('b');");
    assert_eq!(index.import_flags(&env.db).unwrap(), 1);
    assert_eq!(env.number("PRAGMA user_version"), 99);

    env.database("DROP TABLE flags;");
    let result = index.import_flags(&env.db);
    assert!(matches!(result, Err(IndexError::NotAnIndex)));
}

#[test]
fn contrassegni_non_importati_da_altri_file() {
    let elsewhere = tempfile::tempdir().unwrap();
    let index = Index::open(&elsewhere.path().join("index.sqlite")).unwrap();
    let refused = |path: &Path| {
        let result = index.import_flags(path);
        assert!(matches!(result, Err(IndexError::NotAnIndex)), "{result:?}");
    };
    let flags = "CREATE TABLE flags (content_hash TEXT); INSERT INTO flags VALUES ('x');";
    for sql in [
        flags.to_owned(),
        format!("{flags} PRAGMA application_id = 42;"),
        format!("PRAGMA journal_mode = WAL; {flags}"),
    ] {
        let env = Env::new();
        env.database(&sql);
        let before = fs::read(&env.db).unwrap();
        refused(&env.db);
        assert!(fs::read(&env.db).unwrap() == before);
        assert_eq!(fs::read_dir(env.temp.path()).unwrap().count(), 1);
    }

    let env = Env::new();
    refused(&env.db);
    assert!(!env.db.exists());
    fs::write(&env.db, "appunti di lavoro\n".repeat(1000)).unwrap();
    refused(&env.db);

    // One of ours, open, but not an index.
    let store_path = env.temp.path().join("app.sqlite");
    let _store = invoice_core::Store::open(&store_path).unwrap();
    refused(&store_path);

    // Left half done by a program that was killed.
    let env = Env::new();
    killed(&env.db, WITH_LOG, "-wal");
    let before = fs::read(&env.db).unwrap();
    let result = index.import_flags(&env.db);
    assert!(matches!(result, Err(IndexError::InUse)));
    assert!(fs::read(&env.db).unwrap() == before);
    assert!(flags_of(&elsewhere.path().join("index.sqlite")).is_empty());
}
