//! Synthetic invoices for the load test, shared with `examples/gen_load.rs`.
//!
//! Everything is invented and depends only on the position of a file, so two
//! runs write the same folder. Not part of `common`: it is included by path.

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::Path;

pub const SUPPLIERS: usize = 200;
pub const CUSTOMERS: usize = 50;
/// Two words found together in the description of one topic only.
pub const TEXT_QUERY: &str = "manutenzione ascensore";

const SEED: u64 = 0x1234_5678_9ABC_DEF0;
const FIRST_YEAR: i32 = 2021;
const YEARS: usize = 5;
const FILES_PER_FOLDER: usize = 1000;
/// One file in this many is a batch.
const BATCH_EVERY: usize = 20;
const BATCH_BODIES: u64 = 3;

const SECTORS: [&str; 8] = [
    "Elettrica",
    "Idraulica",
    "Società Edile",
    "Cartoleria",
    "Caffè e Ristoro",
    "Trasporti",
    "Falegnameria",
    "Servizi Più",
];
const SURNAMES: [&str; 5] = ["Nicolò", "Agnès", "Müller", "D'Esempio", "Verità"];
/// The first one is what `TEXT_QUERY` finds; the others share one word or none.
const TOPICS: [&str; 8] = [
    "Manutenzione straordinaria dell'ascensore condominiale",
    "Manutenzione ordinaria dell'impianto di riscaldamento",
    "Noleggio mensile di un ascensore da cantiere",
    "Consulenza fiscale e contabile per l'attività",
    "Fornitura di cancelleria e materiale per ufficio",
    "Canone annuale di assistenza informatica",
    "Trasporto merci con consegna al piano",
    "Riparazione urgente della serranda elettrica",
];

/// What the folder written by `write` holds.
pub struct Expected {
    pub invoices: u64,
    pub text_matches: u64,
    /// Date, number and supplier name of the invoice listed first.
    pub newest: (String, String, String),
    by_supplier: [u64; SUPPLIERS],
    by_month: [[u64; 12]; YEARS],
}

impl Expected {
    pub fn year(&self, year: i32) -> u64 {
        self.by_month[(year - FIRST_YEAR) as usize].iter().sum()
    }

    pub fn month(&self, year: i32, month: u32) -> u64 {
        self.by_month[(year - FIRST_YEAR) as usize][month as usize - 1]
    }

    /// Identifier and number of invoices of the supplier with most of them.
    pub fn busiest_supplier(&self) -> (String, u64) {
        let (supplier, count) = self
            .by_supplier
            .iter()
            .enumerate()
            .max_by_key(|(_, count)| **count)
            .unwrap();
        (format!("IT{}", supplier_vat(supplier)), *count)
    }

    pub fn active_suppliers(&self) -> usize {
        self.by_supplier.iter().filter(|&&n| n > 0).count()
    }
}

/// Number of invoices in the file at this position.
pub fn bodies(file: usize) -> u64 {
    if file % BATCH_EVERY == BATCH_EVERY - 1 {
        BATCH_BODIES
    } else {
        1
    }
}

/// Where the file goes, `/` separated.
pub fn relative_path(file: usize) -> String {
    format!("{:03}/fattura_{file:06}.xml", file / FILES_PER_FOLDER)
}

/// Writes the files from 0 to `files`, in folders of a thousand.
pub fn write(root: &Path, files: usize) -> io::Result<Expected> {
    let mut expected = Expected {
        invoices: 0,
        text_matches: 0,
        newest: Default::default(),
        by_supplier: [0; SUPPLIERS],
        by_month: [[0; 12]; YEARS],
    };
    for file in 0..files {
        let invoice = write_file(root, file, 0)?;
        for body in &invoice.bodies {
            expected.invoices += 1;
            expected.by_supplier[invoice.supplier] += 1;
            expected.by_month[(body.year - FIRST_YEAR) as usize][body.month as usize - 1] += 1;
            expected.text_matches += u64::from(body.topic == 0);
            let date = body.date();
            let (newest_date, newest_number, _) = &expected.newest;
            if (&date, natural(&body.number)) > (newest_date, natural(newest_number)) {
                expected.newest = (date, body.number.clone(), supplier_name(invoice.supplier));
            }
        }
    }
    Ok(expected)
}

/// Sorts the numbers made here as the list does: each part is a text, ignoring
/// case, and the digits after it.
fn natural(number: &str) -> Vec<(String, u64)> {
    let mut parts = Vec::new();
    let mut rest = number;
    while !rest.is_empty() {
        let digits = rest.find(|c: char| c.is_ascii_digit());
        let (text, after) = rest.split_at(digits.unwrap_or(rest.len()));
        let end = after.find(|c: char| !c.is_ascii_digit());
        let (digits, after) = after.split_at(end.unwrap_or(after.len()));
        parts.push((text.to_lowercase(), digits.parse().unwrap_or(0)));
        rest = after;
    }
    parts
}

/// What one file holds.
pub struct Invoice {
    supplier: usize,
    customer: usize,
    bodies: Vec<Body>,
}

struct Body {
    number: String,
    year: i32,
    month: u32,
    day: u32,
    topic: usize,
}

impl Body {
    fn date(&self) -> String {
        format!("{}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// Writes one file; another `revision` gives it different content.
pub fn write_file(root: &Path, file: usize, revision: u32) -> io::Result<Invoice> {
    let invoice = invoice(file);
    let path = root.join(relative_path(file));
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(path, xml(&invoice, revision))?;
    Ok(invoice)
}

fn invoice(file: usize) -> Invoice {
    let mut random = Random(SEED ^ file as u64);
    let supplier = random.below(SUPPLIERS);
    let customer = random.below(CUSTOMERS);
    let bodies = (0..bodies(file))
        .map(|body| {
            let year = FIRST_YEAR + random.below(YEARS) as i32;
            // Unique in the whole folder, which makes the list order certain.
            let sequence = file as u64 * BATCH_BODIES + body;
            let number = match sequence % 5 {
                0 => format!("{year}/{sequence:06}"),
                1 => format!("FPR {sequence}/{}", year % 100),
                2 => format!("{sequence}"),
                3 => format!("{sequence}/A"),
                _ => format!("FT-{year}-{sequence:05}"),
            };
            Body {
                number,
                year,
                month: 1 + random.below(12) as u32,
                day: 1 + random.below(28) as u32,
                topic: random.below(TOPICS.len()),
            }
        })
        .collect();
    Invoice {
        supplier,
        customer,
        bodies,
    }
}

/// SplitMix64.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) % limit as u64) as usize
    }
}

fn supplier_name(supplier: usize) -> String {
    let sector = SECTORS[supplier % SECTORS.len()];
    format!("{sector} Fittizia {supplier:03} S.r.l.")
}

/// Numbers that follow an obviously synthetic pattern.
fn supplier_vat(supplier: usize) -> String {
    format!("99000000{supplier:03}")
}

fn party(vat: &str, name: &str, town: &str) -> String {
    format!(
        "<DatiAnagrafici><IdFiscaleIVA><IdPaese>IT</IdPaese><IdCodice>{vat}</IdCodice>\
         </IdFiscaleIVA><Anagrafica><Denominazione>{name}</Denominazione></Anagrafica>\
         </DatiAnagrafici><Sede><Indirizzo>VIA DI PROVA 1</Indirizzo><CAP>00000</CAP>\
         <Comune>{town}</Comune><Provincia>RM</Provincia><Nazione>IT</Nazione></Sede>"
    )
}

fn xml(invoice: &Invoice, revision: u32) -> String {
    let supplier_vat = supplier_vat(invoice.supplier);
    let customer = invoice.customer;
    let supplier = party(
        &supplier_vat,
        &supplier_name(invoice.supplier),
        "BORGO FINTO",
    );
    let customer = party(
        &format!("88000000{customer:03}"),
        &format!(
            "Committente {} Immaginario {customer:02}",
            SURNAMES[customer % SURNAMES.len()]
        ),
        "VILLA INVENTATA",
    );

    let mut xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<p:FatturaElettronica versione="FPR12" xmlns:p="http://ivaservizi.agenziaentrate.gov.it/docs/xsd/fatture/v1.2">
<FatturaElettronicaHeader><DatiTrasmissione><IdTrasmittente><IdPaese>IT</IdPaese><IdCodice>{supplier_vat}</IdCodice></IdTrasmittente><ProgressivoInvio>00001</ProgressivoInvio><FormatoTrasmissione>FPR12</FormatoTrasmissione><CodiceDestinatario>0000000</CodiceDestinatario></DatiTrasmissione>
<CedentePrestatore>{supplier}</CedentePrestatore>
<CessionarioCommittente>{customer}</CessionarioCommittente></FatturaElettronicaHeader>
"#
    );
    let note = if revision == 0 {
        String::new()
    } else {
        format!(" (rettifica {revision})")
    };
    for body in &invoice.bodies {
        let topic = TOPICS[body.topic];
        writeln!(
            xml,
            "<FatturaElettronicaBody><DatiGenerali><DatiGeneraliDocumento>\
             <TipoDocumento>TD01</TipoDocumento><Divisa>EUR</Divisa><Data>{}</Data>\
             <Numero>{}</Numero><ImportoTotaleDocumento>122.00</ImportoTotaleDocumento>\
             <Causale>{topic}{note}</Causale></DatiGeneraliDocumento></DatiGenerali>\
             <DatiBeniServizi><DettaglioLinee><NumeroLinea>1</NumeroLinea>\
             <Descrizione>{topic}</Descrizione><Quantita>1.00</Quantita>\
             <PrezzoUnitario>100.00</PrezzoUnitario><PrezzoTotale>100.00</PrezzoTotale>\
             <AliquotaIVA>22.00</AliquotaIVA></DettaglioLinee><DatiRiepilogo>\
             <AliquotaIVA>22.00</AliquotaIVA><ImponibileImporto>100.00</ImponibileImporto>\
             <Imposta>22.00</Imposta></DatiRiepilogo></DatiBeniServizi>\
             </FatturaElettronicaBody>",
            body.date(),
            body.number,
        )
        .unwrap();
    }
    xml.push_str("</p:FatturaElettronica>\n");
    xml
}
