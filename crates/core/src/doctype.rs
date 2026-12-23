//! `TipoDocumento` table, worded as in the official FatturaPA tabular layouts
//! (specifications version 1.5, ordinary and simplified invoice).
//! Sources are recorded in `docs/decisions/tipo-documento.md`.

/// Every known code with its Italian description, ascending by code.
const TABLE: &[(&str, &str)] = &[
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

const CODES: [&str; TABLE.len()] = {
    let mut codes = [""; TABLE.len()];
    let mut i = 0;
    while i < TABLE.len() {
        codes[i] = TABLE[i].0;
        i += 1;
    }
    codes
};

/// Italian description of a document type code, if the code is known.
pub fn doc_type_label(code: &str) -> Option<&'static str> {
    TABLE
        .iter()
        .find(|&&(known, _)| known == code)
        .map(|&(_, label)| label)
}

/// The description as the views title a document: without the references to
/// the law, which change from one version of the layout to the next.
pub fn doc_type_title(code: &str) -> Option<&'static str> {
    let label = doc_type_label(code)?;
    let cut = [" di cui all'", " (art.", " (ex art."]
        .iter()
        .find_map(|reference| label.find(reference));
    Some(&label[..cut.unwrap_or(label.len())])
}

/// Every known document type code, ascending.
pub fn doc_type_codes() -> &'static [&'static str] {
    &CODES
}
