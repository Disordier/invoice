mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::thread;
use std::time::Instant;

use invoice_app::backend::{Filter, InvoiceId, ViewRef};
use serde_json::json;

use common::{App, Lab, PATIENCE, code, index_path};

/// A stylesheet that writes `text` and the number of the invoice.
fn sheet(text: &str) -> String {
    format!(
        r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
        <xsl:template match="/"><p>{text} <xsl:value-of select="//Numero"/></p></xsl:template>
        </xsl:stylesheet>"#
    )
}

/// Writes a file beside the working folder and imports it.
fn import(lab: &Lab, app: &App, name: &str, content: &[u8]) -> Result<i64, &'static str> {
    let path = lab.temp.path().join(name);
    fs::write(&path, content).unwrap();
    let sheet = app.backend.import_stylesheet(path.to_str().unwrap());
    sheet.map(|sheet| sheet.id).map_err(|error| error.code)
}

fn opened(lab: &Lab) -> App {
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    app
}

fn ordinary(app: &App) -> InvoiceId {
    app.row("ordinaria.xml").id
}

#[test]
fn le_impostazioni_si_ritrovano_senza_quelle_interne() {
    let lab = Lab::with_fixtures();
    let app = lab.app();
    assert_eq!(app.backend.get_settings().unwrap(), BTreeMap::new());
    app.open(&lab.root());
    app.wait_finished();
    lab.store().set("index:/x", "y").unwrap();
    import(&lab, &app, "a.xsl", sheet("a").as_bytes()).unwrap();

    let values = [
        ("columns", "[264,440,566.5]"),
        ("parties", "35"),
        ("pec_interval", "60"),
        ("theme", "dark"),
        ("view", r#"{"kind":"custom","id":1}"#),
        ("zoom", "150"),
    ];
    for (key, value) in values {
        app.backend.set_setting(key, value).unwrap();
    }
    app.close();

    let settings = lab.app().backend.get_settings().unwrap();
    let expected = values.map(|(key, value)| (key.to_owned(), value.to_owned()));
    assert_eq!(settings, BTreeMap::from(expected));
}

#[test]
fn valori_ammessi() {
    let lab = Lab::empty();
    let app = lab.app();
    let set = |key: &str, value: &str| app.backend.set_setting(key, value);
    for (key, value) in [
        ("zoom", "50"),
        ("zoom", "300"),
        ("pec_interval", "0"),
        ("pec_interval", "1"),
        ("pec_interval", "1440"),
        ("theme", "light"),
        ("theme", "system"),
        ("view", r#"{"kind":"semplificata"}"#),
        ("view", r#"{"kind":"completa"}"#),
    ] {
        set(key, value).unwrap();
    }
    // Only what is known of a view is kept.
    let more = format!(
        r#" {{ "id": 7, "altro": "{}", "kind": "custom" }} "#,
        "x".repeat(50)
    );
    set("view", &more).unwrap();
    let stored = lab.store().get("view").unwrap().unwrap();
    assert_eq!(stored, r#"{"kind":"custom","id":7}"#);
    let long = format!(r#"{{"kind":"completa","altro":"{}"}}"#, "x".repeat(5000));
    assert_eq!(code(set("view", &long)), "impostazione");

    let before = json!(app.backend.get_settings().unwrap());
    for (key, value) in [
        ("zoom", "49"),
        ("zoom", "301"),
        ("zoom", "100%"),
        ("zoom", &format!("{}100", "0".repeat(200))),
        ("zoom", ""),
        ("parties", "9"),
        ("parties", "91"),
        ("parties", "0.5"),
        ("pec_interval", "1441"),
        ("pec_interval", "-1"),
        ("pec_interval", "1.5"),
        ("pec_interval", ""),
        ("theme", "blu"),
        ("view", "completa"),
        ("view", r#"{"kind":"altra"}"#),
        ("view", r#"{"kind":"custom"}"#),
        ("columns", "[1,2]"),
        ("columns", "[1,2,3,4]"),
        ("columns", "[1,0,3]"),
        ("columns", "[1,-2,3]"),
        ("columns", r#"[1,"2",3]"#),
        ("columns", &format!("[1,2,3{}]", " ".repeat(200))),
        ("folder", "/"),
        ("index", "/x"),
        ("index:/x", "y"),
        ("altro", "1"),
        ("", ""),
    ] {
        assert_eq!(code(set(key, value)), "impostazione", "{key} {value}");
    }
    assert_eq!(json!(app.backend.get_settings().unwrap()), before);
}

#[test]
fn un_foglio_importato_dal_file_si_usa_subito() {
    let lab = Lab::with_fixtures();
    let app = opened(&lab);
    let path = lab.temp.path().join("Il mio.xsl");
    fs::write(&path, sheet("MIO")).unwrap();

    let added = app
        .backend
        .import_stylesheet(path.to_str().unwrap())
        .unwrap();
    assert_eq!(added.name, "Il mio");
    // The file is not needed any more.
    fs::remove_file(&path).unwrap();
    assert_eq!(
        json!(app.backend.stylesheets().unwrap()),
        json!([{ "id": added.id, "name": "Il mio" }])
    );
    let view = ViewRef::Custom { id: added.id };
    let html = app.backend.render_invoice(&ordinary(&app), &view).unwrap();
    assert!(html.contains("<p>MIO 42/A</p>"), "{html}");
}

#[test]
fn i_fogli_rifiutati_dicono_perche() {
    let lab = Lab::empty();
    let app = lab.app();
    let failure = |path: &Path| {
        let result = app.backend.import_stylesheet(path.to_str().unwrap());
        result.unwrap_err()
    };
    let file = |name: &str, content: &[u8]| {
        let path = lab.temp.path().join(name);
        fs::write(&path, content).unwrap();
        path
    };

    let error = failure(&file("no.xsl", b"<a>\n<b></a>"));
    assert_eq!(error.code, "foglio_non_valido");
    assert_eq!(
        error.message,
        "Foglio di stile non valido: XML non valido alla riga 2."
    );

    // Nothing that the file refers to is read.
    file("accanto.xsl", sheet("x").as_bytes());
    let including = sheet("x").replace(
        "<xsl:template",
        r#"<xsl:include href="accanto.xsl"/><xsl:template"#,
    );
    let error = failure(&file("include.xsl", including.as_bytes()));
    assert_eq!(error.code, "foglio_non_valido");

    let mut large = sheet("x").into_bytes();
    large.resize(1024 * 1024 + 1, b' ');
    let error = failure(&file("grande.xsl", &large));
    assert_eq!(error.code, "foglio_troppo_grande");
    assert_eq!(error.message, "Il foglio di stile supera 1 MB.");

    // Not a file to read: a folder, and on Unix what never ends.
    let error = failure(lab.temp.path());
    assert_eq!(error.code, "foglio_non_valido");
    #[cfg(unix)]
    assert_eq!(failure(Path::new("/dev/zero")).code, "foglio_non_valido");
    assert_eq!(failure(&lab.temp.path().join("manca.xsl")).code, "file");

    assert_eq!(json!(app.backend.stylesheets().unwrap()), json!([]));
}

#[test]
fn lo_stesso_foglio_non_si_importa_due_volte() {
    let lab = Lab::empty();
    let app = lab.app();
    import(&lab, &app, "a.xsl", sheet("x").as_bytes()).unwrap();
    assert_eq!(
        import(&lab, &app, "b.xsl", sheet("x").as_bytes()),
        Err("foglio_gia_importato")
    );
    assert_eq!(app.backend.stylesheets().unwrap().len(), 1);
}

#[test]
fn rimuovere_il_foglio_in_uso_riporta_alla_vista_semplificata() {
    let lab = Lab::empty();
    let app = lab.app();
    let used = import(&lab, &app, "a.xsl", sheet("a").as_bytes()).unwrap();
    let other = import(&lab, &app, "b.xsl", sheet("b").as_bytes()).unwrap();
    let view = format!(r#"{{"kind":"custom","id":{used}}}"#);
    app.backend.set_setting("view", &view).unwrap();
    let stored = || lab.store().get("view").unwrap().unwrap();

    app.backend.remove_stylesheet(other).unwrap();
    assert_eq!(stored(), view);
    app.backend.remove_stylesheet(used).unwrap();
    assert_eq!(stored(), r#"{"kind":"semplificata"}"#);
    assert_eq!(json!(app.backend.stylesheets().unwrap()), json!([]));
    // Already gone.
    app.backend.remove_stylesheet(used).unwrap();
}

#[test]
fn una_vista_con_un_foglio_che_non_c_e_piu_vale_semplificata() {
    let lab = Lab::empty();
    let app = lab.app();
    lab.store()
        .set("view", r#"{"kind":"custom","id":99}"#)
        .unwrap();
    let settings = app.backend.get_settings().unwrap();
    assert_eq!(settings["view"], r#"{"kind":"semplificata"}"#);
}

#[test]
fn il_ripristino_lascia_fogli_indice_e_contrassegni() {
    let lab = Lab::with_fixtures();
    let app = opened(&lab);
    let hash = ordinary(&app).hash;
    app.backend.set_flag(&hash, true).unwrap();
    assert_eq!(app.next(), invoice_app::backend::Event::LibraryChanged);
    import(&lab, &app, "a.xsl", sheet("a").as_bytes()).unwrap();
    for (key, value) in [
        ("theme", "dark"),
        ("zoom", "150"),
        ("columns", "[200,300,400]"),
        ("view", r#"{"kind":"completa"}"#),
    ] {
        app.backend.set_setting(key, value).unwrap();
    }

    app.backend.reset_settings().unwrap();
    assert_eq!(app.backend.get_settings().unwrap(), BTreeMap::new());
    let state = app.backend.library_state();
    assert_eq!(json!(state), json!({ "scanning": false }));
    assert_eq!(
        code(app.backend.list_invoices(Filter::default(), 0, 10)),
        "nessuna_cartella"
    );
    assert_eq!(app.backend.stylesheets().unwrap().len(), 1);
    app.close();

    // Nor does the next run open the folder again.
    let app = lab.app();
    assert_eq!(
        json!(app.backend.library_state()),
        json!({ "scanning": false })
    );
    app.open(&lab.root());
    assert_eq!(app.wait_finished().unchanged, 6);
    assert_eq!(app.flagged(), 1);
}

#[test]
fn il_ripristino_ferma_la_scansione() {
    let lab = Lab::with_many(2000);
    let mut app = lab.gated();
    app.open(&lab.root());
    app.wait_progress();
    let gate = app.gate.take().unwrap();
    let store = lab.store();
    thread::scope(|scope| {
        let reset = scope.spawn(|| app.backend.reset_settings());
        // The scan waits for the gate, and the reset for the scan. The settings
        // are gone just before it asks the scan to stop.
        let deadline = Instant::now() + PATIENCE;
        while store.get("folder").unwrap().is_some() {
            assert!(Instant::now() < deadline, "no reset");
            thread::yield_now();
        }
        drop(gate);
        reset.join().unwrap().unwrap();
    });
    assert!(app.wait_finished().interrupted);
    assert_eq!(
        json!(app.backend.library_state()),
        json!({ "scanning": false })
    );
    assert_eq!(app.backend.get_settings().unwrap(), BTreeMap::new());
}

/// A folder moved and then forgotten still gives its flags to where it is now.
#[test]
fn il_ripristino_non_perde_i_contrassegni_di_una_cartella_spostata() {
    let lab = Lab::with_fixtures();
    let app = opened(&lab);
    let hash = ordinary(&app).hash;
    app.backend.set_flag(&hash, true).unwrap();
    app.close();
    let moved = lab.temp.path().join("spostata");
    fs::rename(lab.root(), &moved).unwrap();

    let app = lab.app();
    assert!(app.backend.library_state().folder_problem.is_some());
    app.backend.reset_settings().unwrap();
    // Twice does no harm.
    app.backend.reset_settings().unwrap();
    app.open(&moved);
    app.wait_finished();
    assert_eq!(app.flagged(), 1);
}

#[test]
fn il_ripristino_non_perde_i_contrassegni_ancora_da_importare() {
    let lab = Lab::with_fixtures();
    let data = lab.temp.path().join("dati");
    let app = opened(&lab);
    let hash = ordinary(&app).hash;
    app.backend.set_flag(&hash, true).unwrap();
    app.close();

    // The old index cannot be read when the folder is opened at its new place.
    let index = index_path(&data, &lab.root()).unwrap();
    let aside = data.join("da parte");
    fs::rename(&index, &aside).unwrap();
    fs::write(&index, "not a database").unwrap();
    let moved = lab.temp.path().join("spostata");
    fs::rename(lab.root(), &moved).unwrap();
    let app = lab.app();
    app.open(&moved);
    app.wait_finished();
    assert_eq!(app.flagged(), 0);

    app.backend.reset_settings().unwrap();
    app.close();
    fs::rename(&aside, &index).unwrap();
    let app = lab.app();
    app.open(&moved);
    app.wait_finished();
    assert_eq!(app.flagged(), 1);
}

/// The path of a forgotten folder is of use only until another one is opened.
#[test]
fn la_cartella_dimenticata_non_resta_dopo_l_apertura_di_un_altra() {
    let lab = Lab::with_fixtures();
    let app = opened(&lab);
    app.backend.reset_settings().unwrap();
    let kept = || lab.store().get("index:forgotten").unwrap();
    assert_eq!(kept().as_deref(), lab.root().to_str());

    let other = lab.temp.path().join("altra");
    fs::create_dir(&other).unwrap();
    // Not by one that cannot be opened.
    assert!(app.backend.open_folder("/no/such").is_err());
    assert!(kept().is_some());
    app.open(&other);
    assert_eq!(kept(), None);
}
