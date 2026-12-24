use std::fs;
use std::ops::ControlFlow::Continue;
use std::path::{Path, PathBuf};

use invoice_core::{Facet, Filter, Index, Row, parse_summaries, scan};
use tempfile::TempDir;

const ALFA: &str = "IT01234567890";
const BETA: &str = "IT09876543210";
const ROSSI: &str = "RSSMRA80A01H501U";
const GAMMA: &str = "IT11111111111";

fn party(id: &str) -> String {
    let (name, identifier) = match id {
        ALFA => ("ALFA SRL", vat(ALFA)),
        BETA => ("Beta SpA", vat(BETA)),
        GAMMA => ("Gamma SNC", vat(GAMMA)),
        _ => (
            "ROSSI MARIO",
            format!("<CodiceFiscale>{ROSSI}</CodiceFiscale>"),
        ),
    };
    format!(
        "<DatiAnagrafici>{identifier}<Anagrafica><Denominazione>{name}</Denominazione>\
         </Anagrafica></DatiAnagrafici>"
    )
}

fn vat(id: &str) -> String {
    let (country, code) = id.split_at(2);
    format!("<IdFiscaleIVA><IdPaese>{country}</IdPaese><IdCodice>{code}</IdCodice></IdFiscaleIVA>")
}

/// A minimal invoice; an empty `date` leaves it out.
fn invoice(supplier: &str, customer: &str, number: &str, date: &str) -> String {
    let date = match date {
        "" => String::new(),
        date => format!("<Data>{date}</Data>"),
    };
    format!(
        "<FatturaElettronica versione=\"FPR12\"><FatturaElettronicaHeader>\
         <CedentePrestatore>{}</CedentePrestatore>\
         <CessionarioCommittente>{}</CessionarioCommittente>\
         </FatturaElettronicaHeader><FatturaElettronicaBody><DatiGenerali>\
         <DatiGeneraliDocumento><TipoDocumento>TD01</TipoDocumento>{date}\
         <Numero>{number}</Numero></DatiGeneraliDocumento></DatiGenerali>\
         </FatturaElettronicaBody></FatturaElettronica>",
        party(supplier),
        party(customer),
    )
}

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

    /// Six invoices over two years (one undated), two suppliers and two
    /// customers; `42/A` has a second copy.
    fn dataset() -> Env {
        let env = Env::new();
        for (path, supplier, customer, number, date) in [
            ("b/42.xml", ALFA, ROSSI, "42/A", "2026-03-15"),
            ("43.xml", ALFA, GAMMA, "43/A", "2026-03-15"),
            ("7.xml", BETA, ROSSI, "7", "2026-05-02"),
            ("100.xml", ALFA, ROSSI, "100", "2025-12-01"),
            ("2.xml", BETA, GAMMA, "2", "2025-03-10"),
            ("senza.xml", BETA, ROSSI, "SENZA", ""),
        ] {
            env.write(path, invoice(supplier, customer, number, date).as_bytes());
        }
        let copy = invoice(ALFA, ROSSI, "42/A", "2026-03-15");
        env.write("a/copia.xml", copy.as_bytes());
        env.scan();
        env
    }

    fn write(&self, relative: &str, bytes: &[u8]) {
        let path = self.root.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn scan(&self) {
        scan(self.root.path(), &self.ix, &mut |_| Continue(())).unwrap();
    }

    fn db(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.db.path().join("index.sqlite")).unwrap()
    }

    fn rows(&self, f: &Filter) -> Vec<Row> {
        self.ix.query(f, 100, 0).unwrap()
    }

    /// The invoice numbers selected, checking that `count` agrees.
    fn numbers(&self, f: Filter) -> Vec<String> {
        let numbers = numbers(&self.rows(&f));
        assert_eq!(self.ix.count(&f).unwrap(), numbers.len() as u64);
        numbers
    }

    fn row(&self, number: &str) -> Row {
        let rows = self.rows(&Filter::default());
        rows.into_iter()
            .find(|row| row.summary.number == number)
            .unwrap()
    }

    fn flag(&self, number: &str) {
        let hash = self.row(number).content_hash;
        self.ix.set_flag(&hash, true).unwrap();
    }
}

fn numbers(rows: &[Row]) -> Vec<String> {
    rows.iter().map(|row| row.summary.number.clone()).collect()
}

fn text(words: &str) -> Filter {
    Filter {
        text: Some(words.into()),
        ..Filter::default()
    }
}

fn year(year: i32) -> Filter {
    Filter {
        year: Some(year),
        ..Filter::default()
    }
}

fn supplier(id: &str) -> Filter {
    Filter {
        supplier_id: Some(id.into()),
        ..Filter::default()
    }
}

fn customer(id: &str) -> Filter {
    Filter {
        customer_id: Some(id.into()),
        ..Filter::default()
    }
}

fn facet(id: &str, label: &str, count: u64) -> Facet {
    Facet {
        id: id.into(),
        label: label.into(),
        count,
    }
}

#[test]
fn ordinamento() {
    let env = Env::dataset();
    assert_eq!(
        env.numbers(Filter::default()),
        ["7", "43/A", "42/A", "100", "2", "SENZA"]
    );
}

#[test]
fn numeri_in_ordine_naturale() {
    let env = Env::new();
    let add = |numbers: &[&str]| {
        for number in numbers {
            let path = format!("{}.xml", number.replace(['/', ' '], "-"));
            env.write(&path, invoice(ALFA, ROSSI, number, "2026-01-01").as_bytes());
        }
        env.scan();
    };
    add(&["9", "10", "FT 2", "FT 10", "A/100", "A/20"]);
    assert_eq!(
        env.numbers(Filter::default()),
        ["FT 10", "FT 2", "A/100", "A/20", "10", "9"]
    );

    // Ignoring case and leading zeros.
    add(&["ft 3", "a/0050"]);
    assert_eq!(
        env.numbers(Filter::default()),
        [
            "FT 10", "ft 3", "FT 2", "A/100", "a/0050", "A/20", "10", "9"
        ]
    );
}

#[test]
fn filtri() {
    let env = Env::dataset();
    assert_eq!(env.numbers(year(2026)), ["7", "43/A", "42/A"]);
    assert_eq!(env.numbers(year(2025)), ["100", "2"]);
    assert!(env.numbers(year(2024)).is_empty());
    let march = Filter {
        month: Some(3),
        ..Filter::default()
    };
    assert_eq!(env.numbers(march), ["43/A", "42/A", "2"]);
    assert_eq!(env.numbers(supplier(ALFA)), ["43/A", "42/A", "100"]);
    assert_eq!(env.numbers(customer(GAMMA)), ["43/A", "2"]);

    let march_2026 = Filter {
        month: Some(3),
        ..year(2026)
    };
    assert_eq!(env.numbers(march_2026), ["43/A", "42/A"]);
    let both = Filter {
        customer_id: Some(ROSSI.into()),
        ..supplier(ALFA)
    };
    assert_eq!(env.numbers(both), ["42/A", "100"]);
    let all = Filter {
        year: Some(2026),
        month: Some(3),
        supplier_id: Some(ALFA.into()),
        customer_id: Some(ROSSI.into()),
        flagged: Some(false),
        text: Some("alfa".into()),
    };
    assert_eq!(env.numbers(all), ["42/A"]);
}

#[test]
fn ricerca_testuale() {
    let env = Env::dataset();
    assert_eq!(env.numbers(text("alfa 42")), ["42/A"]);
    assert_eq!(env.numbers(text("  ALFA   gamma ")), ["43/A"]);
    assert!(env.numbers(text("alfa assente")).is_empty());
}

#[test]
fn caratteri_jolly_presi_alla_lettera() {
    let env = Env::dataset();
    assert!(env.numbers(text("%")).is_empty());
    assert!(env.numbers(text("_")).is_empty());
    env.write(
        "j.xml",
        invoice(ALFA, ROSSI, "5%_X", "2024-01-01").as_bytes(),
    );
    env.scan();
    assert_eq!(env.numbers(text("%")), ["5%_X"]);
    assert_eq!(env.numbers(text("5%_x")), ["5%_X"]);
    assert!(env.numbers(text("4_/A")).is_empty());
}

#[test]
fn contrassegnate() {
    let env = Env::dataset();
    env.flag("7");
    env.flag("100");
    let flagged = |value| Filter {
        flagged: Some(value),
        ..Filter::default()
    };
    assert_eq!(env.numbers(flagged(true)), ["7", "100"]);
    assert_eq!(env.numbers(flagged(false)), ["43/A", "42/A", "2", "SENZA"]);
    assert_eq!(
        env.numbers(Filter {
            flagged: Some(true),
            ..year(2025)
        }),
        ["100"]
    );
    assert!(env.row("7").flagged);
    assert!(!env.row("2").flagged);
}

#[test]
fn paginazione() {
    let env = Env::dataset();
    let page = |limit, offset| numbers(&env.ix.query(&Filter::default(), limit, offset).unwrap());
    assert_eq!(page(2, 0), ["7", "43/A"]);
    assert_eq!(page(2, 2), ["42/A", "100"]);
    assert_eq!(page(2, 4), ["2", "SENZA"]);
    assert!(page(2, 6).is_empty());
    assert!(page(0, 0).is_empty());
}

#[test]
fn anni_e_mesi() {
    let env = Env::dataset();
    assert_eq!(env.ix.years().unwrap(), [2026, 2025]);
    assert_eq!(env.ix.months(2026).unwrap(), [3, 5]);
    assert_eq!(env.ix.months(2025).unwrap(), [3, 12]);
    assert!(env.ix.months(2024).unwrap().is_empty());
    for year in [2026, 2025, 2024] {
        let of_year = Filter {
            year: Some(year),
            ..Filter::default()
        };
        let counts = env.ix.month_counts(&of_year).unwrap();
        let months: Vec<u32> = counts.iter().map(|&(month, _)| month).collect();
        assert_eq!(months, env.ix.months(year).unwrap());
        for (month, count) in counts {
            let filter = Filter {
                year: Some(year),
                month: Some(month),
                ..Filter::default()
            };
            assert_eq!(count, env.ix.count(&filter).unwrap());
        }
    }

    assert_eq!(env.ix.years_of(&Filter::default()).unwrap(), [2026, 2025]);
    // The counts follow the other filters, and not the month chosen.
    for supplier in env.ix.suppliers(&Filter::default(), None).unwrap() {
        let of_supplier = Filter {
            supplier_id: Some(supplier.id.clone()),
            ..Filter::default()
        };
        let period = Filter {
            year: Some(1999),
            month: Some(7),
            ..of_supplier.clone()
        };
        let years = env.ix.years_of(&period).unwrap();
        assert!(!years.is_empty());
        for year in [2026, 2025, 2024] {
            let filter = Filter {
                year: Some(year),
                ..of_supplier.clone()
            };
            assert_eq!(years.contains(&year), env.ix.count(&filter).unwrap() > 0);
        }
        let chosen = Filter {
            year: Some(2026),
            month: Some(3),
            supplier_id: Some(supplier.id),
            ..Filter::default()
        };
        let counts = env.ix.month_counts(&chosen).unwrap();
        let whole_year = Filter {
            month: None,
            ..chosen.clone()
        };
        let total: u64 = counts.iter().map(|&(_, count)| count).sum();
        assert_eq!(total, env.ix.count(&whole_year).unwrap());
        for (month, count) in counts {
            let filter = Filter {
                month: Some(month),
                ..chosen.clone()
            };
            assert_eq!(count, env.ix.count(&filter).unwrap());
        }
    }
}

#[test]
fn cedenti() {
    let env = Env::dataset();
    let suppliers = |f: &Filter, search| env.ix.suppliers(f, search).unwrap();
    let all = Filter::default();
    let both = [facet(ALFA, "ALFA SRL", 3), facet(BETA, "Beta SpA", 3)];
    assert_eq!(suppliers(&all, None), both);
    // Its own selection does not narrow the list.
    assert_eq!(suppliers(&supplier(ALFA), None), both);
    assert_eq!(suppliers(&all, Some("alf")), [facet(ALFA, "ALFA SRL", 3)]);
    assert_eq!(
        suppliers(&all, Some("BETA s")),
        [facet(BETA, "Beta SpA", 3)]
    );
    assert_eq!(suppliers(&all, Some("0987")), [facet(BETA, "Beta SpA", 3)]);
    assert!(suppliers(&all, Some("assente")).is_empty());
    assert_eq!(suppliers(&all, Some("  ")), both);
    // Every other field applies.
    assert_eq!(
        suppliers(&year(2025), None),
        [facet(ALFA, "ALFA SRL", 1), facet(BETA, "Beta SpA", 1)]
    );
    assert_eq!(
        suppliers(&customer(GAMMA), None),
        [facet(ALFA, "ALFA SRL", 1), facet(BETA, "Beta SpA", 1)]
    );
    assert_eq!(
        suppliers(&text("alfa 42"), None),
        [facet(ALFA, "ALFA SRL", 1)]
    );
}

#[test]
fn cessionari() {
    let env = Env::dataset();
    let customers = |f: &Filter, search| env.ix.customers(f, search).unwrap();
    let all = Filter::default();
    let both = [facet(GAMMA, "Gamma SNC", 2), facet(ROSSI, "ROSSI MARIO", 4)];
    assert_eq!(customers(&all, None), both);
    assert_eq!(customers(&customer(GAMMA), None), both);
    assert_eq!(
        customers(&all, Some("ros")),
        [facet(ROSSI, "ROSSI MARIO", 4)]
    );
    assert_eq!(
        customers(&supplier(BETA), None),
        [facet(GAMMA, "Gamma SNC", 1), facet(ROSSI, "ROSSI MARIO", 2)]
    );
}

#[test]
fn riga_e_copie() {
    let env = Env::dataset();
    let row = env.row("42/A");
    assert_eq!(row.path, Path::new("a/copia.xml"));
    let xml = invoice(ALFA, ROSSI, "42/A", "2026-03-15");
    assert_eq!(row.summary, parse_summaries(xml.as_bytes()).unwrap()[0]);
    assert_eq!(
        (row.signed, row.timestamped, row.from_pec, row.flagged),
        (false, false, false, false)
    );
    assert_eq!(
        env.ix.paths(&row.content_hash).unwrap(),
        [PathBuf::from("a/copia.xml"), PathBuf::from("b/42.xml")]
    );
    assert_eq!(env.ix.get(&row.content_hash, 0).unwrap(), Some(row.clone()));
    assert_eq!(env.ix.get(&row.content_hash, 1).unwrap(), None);
    assert_eq!(env.ix.get("assente", 0).unwrap(), None);
    assert!(env.ix.paths("assente").unwrap().is_empty());
}

#[test]
fn riga_con_tutti_i_dati() {
    let env = Env::new();
    for name in ["lotto.xml", "ordinaria.xml.p7m", "semplificata.xml"] {
        env.write(&format!("PEC/casella/{name}"), &fx(name));
    }
    let signed = invoice(ALFA, ROSSI, "F", "2026-01-01").replace(
        "</FatturaElettronica>",
        "<ds:Signature xmlns:ds=\"http://www.w3.org/2000/09/xmldsig#\"/></FatturaElettronica>",
    );
    env.write("firmata.xml", signed.as_bytes());
    env.scan();

    let summaries = |xml: &[u8]| parse_summaries(xml).unwrap();
    let rows = env.rows(&Filter::default());
    assert_eq!(rows.len(), 6);
    let at = |path: &str| -> Vec<&Row> {
        let mut found: Vec<_> = rows.iter().filter(|r| r.path == Path::new(path)).collect();
        found.sort_by_key(|r| r.summary.body_index);
        found
    };

    let batch = at("PEC/casella/lotto.xml");
    let expected = summaries(&fx("lotto.xml"));
    assert_eq!(batch.len(), 3);
    for (row, summary) in batch.iter().zip(&expected) {
        assert_eq!(&row.summary, summary);
        assert!(row.from_pec && !row.signed);
    }
    let hash = &batch[0].content_hash;
    assert_eq!(env.ix.get(hash, 2).unwrap().as_ref(), Some(batch[2]));

    let p7m = at("PEC/casella/ordinaria.xml.p7m")[0];
    assert_eq!(p7m.summary, summaries(&fx("ordinaria.xml"))[0]);
    assert!(p7m.signed && !p7m.timestamped);

    let simple = at("PEC/casella/semplificata.xml")[0];
    assert_eq!(simple.summary, summaries(&fx("semplificata.xml"))[0]);

    let xmldsig = at("firmata.xml")[0];
    assert_eq!(xmldsig.summary, summaries(signed.as_bytes())[0]);
    assert!(xmldsig.summary.has_xmldsig && xmldsig.signed && !xmldsig.from_pec);
}

/// A scan never leaves such an invoice, but the list must survive one.
#[test]
fn riga_senza_file_non_e_un_errore() {
    let env = Env::dataset();
    env.db().execute("DELETE FROM files", []).unwrap();
    let rows = env.rows(&Filter::default());
    assert_eq!(rows.len(), 6);
    assert_eq!(rows[0].path, Path::new(""));
}

#[test]
fn indice_vuoto() {
    let env = Env::new();
    assert!(env.rows(&Filter::default()).is_empty());
    assert!(env.ix.years().unwrap().is_empty());
    assert!(
        env.ix
            .suppliers(&Filter::default(), None)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn versione_diversa_ricrea_indice_e_conserva_i_contrassegni() {
    let env = Env::dataset();
    env.flag("7");
    let version = |db: &rusqlite::Connection| -> i64 {
        db.query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap()
    };
    let size = |db: &rusqlite::Connection, table: &str| -> i64 {
        let sql = format!("SELECT count(*) FROM {table}");
        db.query_row(&sql, [], |r| r.get(0)).unwrap()
    };
    let db = env.db();
    let current = version(&db);
    let path = env.db.path().join("index.sqlite");

    // The same version keeps everything.
    Index::open(&path).unwrap();
    assert_eq!(size(&db, "invoices"), 6);

    // The version before files that used to be refused were accepted.
    assert!(current > 2);
    db.pragma_update(None, "user_version", 2).unwrap();
    let ix = Index::open(&path).unwrap();
    assert_eq!(size(&db, "files"), 0);
    assert_eq!(size(&db, "invoices"), 0);
    assert_eq!(size(&db, "flags"), 1);
    assert_eq!(version(&db), current);
    drop(ix);

    env.scan();
    assert!(env.row("7").flagged);
}
