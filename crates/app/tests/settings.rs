mod common;

use std::collections::BTreeMap;

use serde_json::json;

use common::{Lab, code};

#[test]
fn le_impostazioni_si_ritrovano_senza_quelle_interne() {
    let lab = Lab::with_fixtures();
    let app = lab.app();
    assert_eq!(app.backend.get_settings().unwrap(), BTreeMap::new());
    app.open(&lab.root());
    app.wait_finished();
    lab.store().set("index:/x", "y").unwrap();

    let values = [
        ("columns", "[264,440,566.5]"),
        ("theme", "dark"),
        ("view", r#"{"kind":"custom","id":3}"#),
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
    let settings = app.backend.get_settings().unwrap();
    assert_eq!(settings["view"], r#"{"kind":"custom","id":7}"#);
    let long = format!(r#"{{"kind":"completa","altro":"{}"}}"#, "x".repeat(5000));
    assert_eq!(code(set("view", &long)), "impostazione");

    let before = json!(app.backend.get_settings().unwrap());
    for (key, value) in [
        ("zoom", "49"),
        ("zoom", "301"),
        ("zoom", "100%"),
        ("zoom", &format!("{}100", "0".repeat(200))),
        ("zoom", ""),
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
