//! Reads FatturaPA XML. Elements are matched by local name, so any namespace
//! prefix is accepted.

use std::sync::Arc;

use chrono::NaiveDate;
use roxmltree::{Document, Node, ParsingOptions};

use crate::model::{DocFormat, InvoiceSummary, Party};
use crate::text::decode;

const XMLDSIG_NS: &str = "http://www.w3.org/2000/09/xmldsig#";
pub(crate) const BODY: &str = "FatturaElettronicaBody";

const MAX_BODIES: usize = 10_000;
/// Bounds the memory taken by the tree of a document, many times its size
/// when it is made of tiny elements.
const MAX_NODES: u32 = 4_000_000;

/// Longest texts of a summary, in characters.
const MAX_NAME: usize = 300;
/// VAT number, with the country, and tax code.
const MAX_PARTY_CODE: usize = 40;
const MAX_DOC_TYPE: usize = 10;
const MAX_NUMBER: usize = 40;
const MAX_CAUSALE: usize = 1_000;

/// Why a file could not be read as an invoice.
#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    /// Well-formed XML that is something else, e.g. an SdI receipt.
    #[error("il file non è una fattura elettronica")]
    NotAnInvoice,
    #[error("fattura non leggibile: {0}")]
    Malformed(String),
    #[error("il file contiene più di 10.000 fatture")]
    TooManyInvoices,
    #[error("il file contiene più di 4.000.000 di elementi XML")]
    TooManyElements,
    /// Content refused for safety reasons.
    #[error("contenuto non ammesso: {0}")]
    Forbidden(String),
}

/// Summarizes every invoice body found in the file.
pub fn parse_summaries(xml: &[u8]) -> Result<Vec<InvoiceSummary>, ParseError> {
    let text = decode(xml)?;
    let doc = parse_document(&text)?;
    let format = format_of(&doc)?;
    let root = doc.root_element();

    let header = child(root, "FatturaElettronicaHeader");
    let party_at = |name| Arc::new(party(header.and_then(|h| child(h, name))));
    let supplier = party_at("CedentePrestatore");
    let customer = party_at("CessionarioCommittente");
    let has_xmldsig = root
        .descendants()
        .any(|n| n.has_tag_name((XMLDSIG_NS, "Signature")));

    let bodies: Vec<_> = children(root, BODY).take(MAX_BODIES + 1).collect();
    if bodies.len() > MAX_BODIES {
        return Err(ParseError::TooManyInvoices);
    }
    if bodies.is_empty() {
        return Err(ParseError::Malformed(format!("manca {BODY}")));
    }
    let body_count = bodies.len() as u32;

    Ok(bodies
        .into_iter()
        .zip(0..)
        .map(|(body, body_index)| {
            let general =
                child(body, "DatiGenerali").and_then(|n| child(n, "DatiGeneraliDocumento"));
            let field = |name| text_of(general.and_then(|g| child(g, name)));
            let short = |name, max| field(name).map(|text| shortened(text, max));
            let causale: Vec<String> = general
                .into_iter()
                .flat_map(|g| children(g, "Causale"))
                .filter_map(|n| text_of(Some(n)))
                .collect();

            InvoiceSummary {
                body_index,
                body_count,
                format,
                doc_type: short("TipoDocumento", MAX_DOC_TYPE).unwrap_or_default(),
                number: short("Numero", MAX_NUMBER).unwrap_or_default(),
                date: field("Data").and_then(|d| parse_date(&d)),
                supplier: Arc::clone(&supplier),
                customer: Arc::clone(&customer),
                causale: (!causale.is_empty()).then(|| shortened(causale.join(" "), MAX_CAUSALE)),
                attachment_count: children(body, "Allegati").count() as u32,
                has_xmldsig,
            }
        })
        .collect())
}

/// Returns the document, re-encoded as UTF-8, keeping only the requested body.
pub fn extract_body(xml: &[u8], body_index: u32) -> Result<Vec<u8>, ParseError> {
    let text = decode(xml)?;
    let doc = parse_document(&text)?;
    format_of(&doc)?;

    let bodies: Vec<_> = children(doc.root_element(), BODY).collect();
    if body_index as usize >= bodies.len() {
        return Err(ParseError::Malformed(format!(
            "corpo {body_index} inesistente"
        )));
    }

    let mut kept = String::with_capacity(text.len());
    let mut copied = 0;
    for (i, body) in bodies.iter().enumerate() {
        if i != body_index as usize {
            kept.push_str(&text[copied..body.range().start]);
            copied = body.range().end;
        }
    }
    kept.push_str(&text[copied..]);

    Ok(with_utf8_declaration(&kept))
}

/// Returns the whole invoice re-encoded as UTF-8.
pub(crate) fn to_utf8(xml: &[u8]) -> Result<Vec<u8>, ParseError> {
    let text = decode(xml)?;
    format_of(&parse_document(&text)?)?;
    Ok(with_utf8_declaration(&text))
}

pub(crate) fn with_utf8_declaration(text: &str) -> Vec<u8> {
    let content = match text.strip_prefix("<?xml ") {
        Some(rest) => rest.split_once("?>").map_or(text, |(_, after)| after),
        None => text,
    };
    format!(r#"<?xml version="1.0" encoding="UTF-8"?>{content}"#).into_bytes()
}

/// Parses with DTDs refused, which rules out entity expansion and XXE, and with
/// a limit on the size of the tree.
pub(crate) fn parse_document(text: &str) -> Result<Document<'_>, ParseError> {
    parse_with_limit(text, MAX_NODES)
}

fn parse_with_limit(text: &str, nodes_limit: u32) -> Result<Document<'_>, ParseError> {
    let options = ParsingOptions {
        allow_dtd: false,
        nodes_limit,
        ..ParsingOptions::default()
    };
    Document::parse_with_options(text, options).map_err(|error| match error {
        roxmltree::Error::DtdDetected => {
            ParseError::Forbidden("dichiarazione DOCTYPE presente".into())
        }
        roxmltree::Error::NodesLimitReached => ParseError::TooManyElements,
        // The library's own message is in English and quotes names from the file.
        other => {
            let at = other.pos();
            ParseError::Malformed(format!(
                "XML non valido alla riga {}, colonna {}",
                at.row, at.col
            ))
        }
    })
}

pub(crate) fn format_of(doc: &Document) -> Result<DocFormat, ParseError> {
    match doc.root_element().tag_name().name() {
        "FatturaElettronica" => Ok(DocFormat::Ordinaria),
        "FatturaElettronicaSemplificata" => Ok(DocFormat::Semplificata),
        _ => Err(ParseError::NotAnInvoice),
    }
}

/// Reads a `CedentePrestatore` or `CessionarioCommittente` of either layout.
fn party(node: Option<Node>) -> Party {
    // Ordinary invoices group the data under `DatiAnagrafici`; simplified ones
    // keep the supplier's flat and split the customer's in two groups. Looking
    // only at these places skips the names of representatives.
    let ids = node.map(|n| {
        child(n, "DatiAnagrafici")
            .or_else(|| child(n, "IdentificativiFiscali"))
            .unwrap_or(n)
    });
    let names = ids
        .and_then(|i| child(i, "Anagrafica"))
        .or_else(|| node.and_then(|n| child(n, "AltriDatiIdentificativi")))
        .or(node);

    let name_part = |name| text_of(names.and_then(|n| child(n, name)));
    let name = name_part("Denominazione").unwrap_or_else(|| {
        let parts = [name_part("Cognome"), name_part("Nome")];
        parts.into_iter().flatten().collect::<Vec<_>>().join(" ")
    });

    let vat = ids.and_then(|i| child(i, "IdFiscaleIVA"));
    let vat_part = |name| text_of(vat.and_then(|v| child(v, name)));

    let vat_id = vat_part("IdCodice").map(|code| vat_part("IdPaese").unwrap_or_default() + &code);
    let tax_code = text_of(ids.and_then(|i| child(i, "CodiceFiscale")));

    Party {
        name: shortened(name, MAX_NAME),
        vat_id: vat_id.map(|id| shortened(id, MAX_PARTY_CODE)),
        tax_code: tax_code.map(|code| shortened(code, MAX_PARTY_CODE)),
    }
}

/// `text` itself if it has at most `max` characters, otherwise its beginning
/// and an ellipsis, `max` characters in all.
fn shortened(text: String, max: usize) -> String {
    if text.chars().nth(max).is_none() {
        return text;
    }
    // A new string: truncating would keep the memory of the whole.
    text.chars().take(max - 1).chain(['…']).collect()
}

/// Accepts an `xs:date`, which may carry a time zone.
fn parse_date(value: &str) -> Option<NaiveDate> {
    let (date, zone) = NaiveDate::parse_and_remainder(value, "%Y-%m-%d").ok()?;
    (zone.is_empty() || zone == "Z" || zone.starts_with(['+', '-'])).then_some(date)
}

pub(crate) fn children<'a, 'input: 'a>(
    node: Node<'a, 'input>,
    name: &'static str,
) -> impl Iterator<Item = Node<'a, 'input>> {
    node.children()
        .filter(move |c| c.is_element() && c.tag_name().name() == name)
}

pub(crate) fn child<'a, 'input: 'a>(
    node: Node<'a, 'input>,
    name: &'static str,
) -> Option<Node<'a, 'input>> {
    children(node, name).next()
}

/// Trimmed text of an element; `None` when the element is missing or empty.
pub(crate) fn text_of(node: Option<Node>) -> Option<String> {
    let text: String = node?
        .children()
        .filter_map(|c| c.text().filter(|_| c.is_text()))
        .collect();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tree_has_a_maximum_size() {
        assert_eq!(MAX_NODES, 4_000_000);
        // The root of the tree counts, as do the texts.
        let xml = "<a><b/>testo<c/></a>";
        assert!(parse_with_limit(xml, 5).is_ok());
        assert!(matches!(
            parse_with_limit(xml, 4),
            Err(ParseError::TooManyElements)
        ));
    }
}
