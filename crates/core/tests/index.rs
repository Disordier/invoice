//! Which files `Index::open` accepts as an index, and which folder it is of.

use std::fs;
use std::ops::ControlFlow::Continue;
use std::path::{Path, PathBuf};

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

/// Pending changes of a program that was killed are not written for it.
#[test]
fn database_altrui_con_un_registro_in_sospeso() {
    let env = Env::new();
    let source = env.temp.path().join("vivo.sqlite");
    let live = Connection::open(&source).unwrap();
    live.execute_batch("PRAGMA journal_mode = WAL; CREATE TABLE files (id INTEGER);")
        .unwrap();
    // Copied while open: the table is only in the log.
    let wal = |path: &Path| PathBuf::from(format!("{}-wal", path.display()));
    fs::copy(&source, &env.db).unwrap();
    fs::copy(wal(&source), wal(&env.db)).unwrap();
    let read = || (fs::read(&env.db).unwrap(), fs::read(wal(&env.db)).unwrap());
    let before = read();
    assert!(matches!(Index::open(&env.db), Err(IndexError::NotAnIndex)));
    assert!(read() == before);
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
    assert!(matches!(error, IndexError::OtherFolder));
    assert_eq!(
        error.to_string(),
        "l'indice appartiene a un'altra cartella di lavoro"
    );
    assert_eq!(index.count(&Filter::default()).unwrap(), 1);
    drop(index);

    // Also after a rebuild, and however the path is written.
    env.database("PRAGMA user_version = 1;");
    let index = Index::open(&env.db).unwrap();
    assert!(matches!(update(&two, &index), Err(IndexError::OtherFolder)));
    assert_eq!(update(&two.join("../uno"), &index).unwrap().added, 1);
}

/// Processes started together must all find a complete index.
#[test]
fn aperture_contemporanee() {
    for _ in 0..20 {
        let env = Env::new();
        std::thread::scope(|scope| {
            let open = || Index::open(&env.db).map(|_| ());
            let threads: Vec<_> = (0..4).map(|_| scope.spawn(open)).collect();
            for thread in threads {
                thread.join().unwrap().unwrap();
            }
        });
    }
}
