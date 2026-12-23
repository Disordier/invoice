use invoice_core::{doc_type_codes, doc_type_label, doc_type_title};

/// The official table, transcribed in `docs/decisions/tipo-documento.md`.
const OFFICIAL: &[(&str, &str)] = &[
    ("TD01", "Fattura"),
    ("TD02", "Acconto/anticipo su fattura"),
    ("TD03", "Acconto/anticipo su parcella"),
    ("TD04", "Nota di credito"),
    ("TD05", "Nota di debito"),
    ("TD06", "Parcella"),
    ("TD07", "Fattura semplificata"),
    ("TD08", "Nota di credito semplificata"),
    ("TD09", "Nota di debito semplificata"),
    ("TD16", "Integrazione fattura reverse charge interno"),
    (
        "TD17",
        "Integrazione/autofattura per acquisto servizi dall'estero",
    ),
    ("TD18", "Integrazione per acquisto di beni intraunionali"),
    (
        "TD19",
        "Integrazione/autofattura per acquisto di beni da soggetti non residenti (art. 64, comma 2, e art. 72, comma 5, del D.Lgs. 10/2026)",
    ),
    (
        "TD20",
        "Autofattura per regolarizzazione e integrazione delle fatture (ex art. 31, c.11, TU Sanzioni tributarie amministrative e penali o art. 97, comma 5, del D.Lgs. 10/2026)",
    ),
    ("TD21", "Autofattura per splafonamento"),
    ("TD22", "Estrazione beni da Deposito IVA"),
    (
        "TD23",
        "Estrazione beni da Deposito IVA con versamento dell'IVA",
    ),
    (
        "TD24",
        "Fattura differita di cui all'art. 72, comma 4, lett. a), del D.Lgs. 10/2026",
    ),
    (
        "TD25",
        "Fattura differita di cui all'art. 72, comma 4, lett. b), del D.Lgs. 10/2026",
    ),
    (
        "TD26",
        "Cessione di beni ammortizzabili e passaggi interni (art. 63 del D.Lgs. 10/2026)",
    ),
    (
        "TD27",
        "Fattura per autoconsumo o per cessioni gratuite senza rivalsa",
    ),
    ("TD28", "Acquisti da San Marino con IVA (fattura cartacea)"),
    (
        "TD29",
        "Comunicazione per omessa o irregolare fatturazione (art. 31, comma 10, del TU Sanzioni tributarie amministrative e penali)",
    ),
];

#[test]
fn titles_leave_out_the_references_to_the_law() {
    let shortened = [
        (
            "TD19",
            "Integrazione/autofattura per acquisto di beni da soggetti non residenti",
        ),
        (
            "TD20",
            "Autofattura per regolarizzazione e integrazione delle fatture",
        ),
        ("TD24", "Fattura differita"),
        ("TD25", "Fattura differita"),
        ("TD26", "Cessione di beni ammortizzabili e passaggi interni"),
        ("TD29", "Comunicazione per omessa o irregolare fatturazione"),
    ];
    for &(code, label) in OFFICIAL {
        let title = shortened.iter().find(|&&(short, _)| short == code);
        let expected = title.map_or(label, |&(_, title)| title);
        assert_eq!(doc_type_title(code), Some(expected), "{code}");
    }
    assert_eq!(doc_type_title("TD99"), None);
}

#[test]
fn every_official_code_has_its_label() {
    for &(code, label) in OFFICIAL {
        assert_eq!(doc_type_label(code), Some(label), "{code}");
    }
}

#[test]
fn codes_are_exactly_the_official_ones() {
    let expected: Vec<&str> = OFFICIAL.iter().map(|&(code, _)| code).collect();
    assert_eq!(doc_type_codes(), expected);
    assert!(doc_type_codes().is_sorted());
    for code in doc_type_codes() {
        assert!(doc_type_label(code).is_some(), "{code}");
    }
}

#[test]
fn unknown_codes_have_no_label() {
    for code in ["TD10", "TD99", "", "td01"] {
        assert_eq!(doc_type_label(code), None, "{code:?}");
    }
}
