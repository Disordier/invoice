use std::fs;
use std::path::{Path, PathBuf};

use invoice_core::{Index, IndexError, RenderError, Store, StoreError, View, render};
use tempfile::TempDir;

/// A stylesheet that writes `text`.
fn sheet(text: &str) -> String {
    format!(
        r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"><xsl:template match="/"><p>{text}</p></xsl:template></xsl:stylesheet>"#
    )
}

/// A store in a folder of its own.
fn new_store() -> (TempDir, PathBuf, Store) {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("app.sqlite");
    let store = Store::open(&path).unwrap();
    (dir, path, store)
}

fn names(store: &Store) -> Vec<String> {
    let stylesheets = store.stylesheets().unwrap();
    stylesheets.into_iter().map(|s| s.name).collect()
}

/// Every file of the folder with its content.
fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .map(|path| (path.clone(), fs::read(path).unwrap()))
        .collect();
    files.sort();
    files
}

#[test]
fn impostazioni_dopo_la_riapertura() {
    let (_dir, path, store) = new_store();
    assert_eq!(store.path(), path);
    assert_eq!(store.get("zoom").unwrap(), None);
    assert!(store.all().unwrap().is_empty());

    store.set("zoom", "100").unwrap();
    store.set("zoom", "150").unwrap();
    store.set("folder", "C:\\Fatture \"2026\"").unwrap();
    drop(store);

    let store = Store::open(&path).unwrap();
    assert_eq!(store.get("zoom").unwrap().as_deref(), Some("150"));
    let all: Vec<_> = store.all().unwrap().into_iter().collect();
    let expected = [("folder", "C:\\Fatture \"2026\""), ("zoom", "150")];
    assert_eq!(all, expected.map(|(k, v)| (k.to_owned(), v.to_owned())));
}

#[test]
fn reset_lascia_i_fogli() {
    let (_dir, path, store) = new_store();
    store.set("theme", "dark").unwrap();
    let added = store.add_stylesheet("mio", sheet("x").as_bytes()).unwrap();

    store.reset(|_| Default::default()).unwrap();
    assert!(store.all().unwrap().is_empty());
    assert_eq!(store.stylesheets().unwrap(), [added]);
    drop(store);
    assert!(Store::open(&path).unwrap().all().unwrap().is_empty());
}

#[test]
fn foglio_salvato_e_tolto() {
    let (_dir, path, store) = new_store();
    let added = store
        .add_stylesheet("mio.xsl", sheet("foglio mio").as_bytes())
        .unwrap();
    assert_eq!(added.name, "mio");
    drop(store);

    let store = Store::open(&path).unwrap();
    let text = store.stylesheet(added.id).unwrap().unwrap();
    let invoice = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ordinaria.xml");
    let html = render(&fs::read(invoice).unwrap(), None, &View::Custom(text)).unwrap();
    assert!(html.contains("<p>foglio mio</p>"), "{html}");

    store.remove_stylesheet(added.id).unwrap();
    assert_eq!(store.stylesheet(added.id).unwrap(), None);
    assert!(names(&store).is_empty());
    // Already gone.
    store.remove_stylesheet(added.id).unwrap();
    // A setting that still names the removed one must not select another.
    let next = store
        .add_stylesheet("altro", sheet("y").as_bytes())
        .unwrap();
    assert_ne!(next.id, added.id);
}

#[test]
fn foglio_rifiutato_non_viene_scritto() {
    let (_dir, _path, store) = new_store();

    for wrong in [&b"<not-xsl/>"[..], b"<<<", b"", b"<a>\xff</a>"] {
        let error = store.add_stylesheet("no", wrong).unwrap_err();
        assert!(
            matches!(error, StoreError::Invalid(RenderError::Stylesheet(_))),
            "{error:?}"
        );
        assert!(error.to_string().starts_with("foglio di stile non valido"));
    }

    // Valid apart from its size: the limit is 1 MB, included.
    let limit = 1024 * 1024;
    let sized = |length: usize| {
        let mut xsl = sheet("x").into_bytes();
        xsl.resize(length, b' ');
        xsl
    };
    let error = store.add_stylesheet("no", &sized(limit + 1)).unwrap_err();
    assert!(matches!(error, StoreError::TooLarge), "{error:?}");
    assert_eq!(error.to_string(), "il foglio di stile supera 1 MB");
    assert!(names(&store).is_empty());

    store.add_stylesheet("si", &sized(limit)).unwrap();
}

#[test]
fn nomi_ripuliti_e_distinti() {
    let (_dir, _path, store) = new_store();
    let mut number = 0;
    let mut add = |name: &str| {
        number += 1;
        let xsl = sheet(&format!("foglio {number}"));
        store.add_stylesheet(name, xsl.as_bytes()).unwrap().name
    };

    assert_eq!(add("nome.xsl"), "nome");
    assert_eq!(add("nome.XSLT"), "nome (2)");
    // Told apart by more than the case of the letters.
    assert_eq!(add("Nome"), "Nome (3)");
    assert_eq!(add("../a:b\u{202e}\n\"c\".xsl"), "abc");
    assert_eq!(add("fattura.v2.xsl"), "fattura.v2");
    assert_eq!(add(""), "foglio");
    assert_eq!(add("///"), "foglio (2)");
    assert_eq!(add("\u{200b}\u{feff}.xsl"), "foglio (3)");
    assert_eq!(
        names(&store),
        [
            "abc",
            "fattura.v2",
            "foglio",
            "foglio (2)",
            "foglio (3)",
            "nome",
            "nome (2)",
            "Nome (3)"
        ]
    );
}

#[test]
fn un_nome_lungo_viene_accorciato_anche_col_numero() {
    let (_dir, _path, store) = new_store();
    let long = format!("{}.xsl", "è".repeat(120));
    let add = |text: &str| {
        let xsl = sheet(text);
        store.add_stylesheet(&long, xsl.as_bytes()).unwrap().name
    };
    assert_eq!(add("a"), "è".repeat(80));
    assert_eq!(add("b"), format!("{} (2)", "è".repeat(76)));
}

#[test]
fn lo_stesso_contenuto_non_si_importa_due_volte() {
    let (_dir, _path, store) = new_store();
    let xsl = sheet("x");
    store.add_stylesheet("primo.xsl", xsl.as_bytes()).unwrap();

    // Also under another name, and in another encoding.
    let utf16: Vec<u8> = "\u{feff}"
        .encode_utf16()
        .chain(xsl.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    for bytes in [xsl.as_bytes(), &utf16] {
        let error = store.add_stylesheet("secondo.xsl", bytes).unwrap_err();
        assert_eq!(
            error.to_string(),
            "il foglio di stile è già importato con il nome «primo»"
        );
    }
    assert_eq!(names(&store), ["primo"]);
}

#[test]
fn una_impostazione_si_toglie_da_sola() {
    let (_dir, _path, store) = new_store();
    store.set("theme", "dark").unwrap();
    store.set("zoom", "150").unwrap();
    store.remove("theme").unwrap();
    store.remove("manca").unwrap();
    let all: Vec<_> = store.all().unwrap().into_keys().collect();
    assert_eq!(all, ["zoom"]);
}

#[test]
fn un_altro_database_non_viene_toccato() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("altro.sqlite");
    for sql in [
        "CREATE TABLE settings (key TEXT, value TEXT)",
        "PRAGMA application_id = 7",
    ] {
        fs::remove_file(&path).ok();
        let other = rusqlite::Connection::open(&path).unwrap();
        other.execute_batch(sql).unwrap();
        drop(other);
        let before = snapshot(dir.path());

        let error = Store::open(&path).err().unwrap();
        assert!(matches!(error, StoreError::NotAStore), "{error:?}");
        assert_eq!(
            error.to_string(),
            "il file indicato non è l'archivio delle impostazioni"
        );
        assert_eq!(snapshot(dir.path()), before, "{sql}");
    }

    let text = dir.path().join("note.txt");
    fs::write(&text, "appunti").unwrap();
    assert!(matches!(Store::open(&text), Err(StoreError::NotAStore)));
    assert_eq!(fs::read(&text).unwrap(), b"appunti");
}

#[test]
fn archivio_e_indice_non_si_scambiano() {
    let dir = TempDir::new().unwrap();
    let index_path = dir.path().join("index.sqlite");
    let store_path = dir.path().join("app.sqlite");

    // While they are open in this process, and afterwards.
    let index = Index::open(&index_path).unwrap();
    let store = Store::open(&store_path).unwrap();
    let refused = || {
        assert!(matches!(
            Store::open(&index_path),
            Err(StoreError::NotAStore)
        ));
        assert!(matches!(
            Index::open(&store_path),
            Err(IndexError::NotAnIndex)
        ));
    };
    refused();
    drop((index, store));
    refused();
    Index::open(&index_path).unwrap();
    Store::open(&store_path).unwrap();
}

#[test]
fn due_volte_lo_stesso_archivio() {
    fn send<T: Send>() {}
    send::<Store>();

    // With the write-ahead log of the first one beside the file.
    let (_dir, path, first) = new_store();
    first.set("zoom", "80").unwrap();
    let second = Store::open(&path).unwrap();
    assert_eq!(second.get("zoom").unwrap().as_deref(), Some("80"));
}

#[test]
fn le_impostazioni_si_riscrivono_tutte_o_nessuna() {
    let (_dir, path, store) = new_store();
    for (key, value) in [("theme", "dark"), ("zoom", "150"), ("index", "i")] {
        store.set(key, value).unwrap();
    }
    let before = store.all().unwrap();
    // A write that fails after the others.
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER no BEFORE INSERT ON settings WHEN NEW.key = 'zzz'
             BEGIN SELECT RAISE(ABORT, 'no'); END",
        )
        .unwrap();
    let change = |mut settings: std::collections::BTreeMap<String, String>| {
        settings.remove("theme");
        settings.insert("zzz".into(), "z".into());
        settings
    };
    assert!(store.reset(change).is_err());
    assert_eq!(store.all().unwrap(), before);
}

#[test]
fn i_nomi_non_nascondono_differenze() {
    let (_dir, _path, store) = new_store();
    let mut number = 0;
    let mut add = |name: &str| {
        number += 1;
        let xsl = sheet(&format!("foglio {number}"));
        store.add_stylesheet(name, xsl.as_bytes()).unwrap().name
    };
    // Every kind of space is a space.
    assert_eq!(add("Foglio\u{202f}uno.xsl"), "Foglio uno");
    assert_eq!(add("Foglio\u{3164}uno.xsl"), "Foglio uno (2)");
    assert_eq!(
        add("Foglio\u{2003}\u{205f}\u{3000}uno.xsl"),
        "Foglio uno (3)"
    );
    // What is not seen goes.
    assert_eq!(add("Fo\u{ad}glio\u{e0041}\u{e007f} due.xsl"), "Foglio due");
}
