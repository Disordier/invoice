# Fase 1 — Motore (`core`) e riga di comando: Implementation Plan

> **Stato: eseguito.** Questo piano è conservato com'era all'inizio dei lavori. Durante l'esecuzione alcune scelte sono
> cambiate: non c'è una vista ministeriale dedicata, il modulo delle firme è diviso in più file (`verify/`), i fogli di
> stile sono assemblati da frammenti (`xsl/*.xsl.inc`), ci sono i moduli `ber.rs`, `save.rs`, `location.rs` e il comando
> `scan`. Fanno fede il codice, il `README.md` e `docs/decisions/`.


> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Una libreria Rust e un comando `invoice` che indicizzano una cartella di fatture elettroniche, le elencano con filtri, le trasformano in HTML in tre viste, ne estraggono gli allegati e ne leggono le firme.

**Architecture:** Workspace Cargo con `crates/core` (libreria, tutta la logica e i test) e `crates/cli` (binario sottile). Lo stato vive in un indice SQLite; una fattura è identificata dall'hash SHA-256 del file. Nessun codice di interfaccia in questa fase.

**Tech Stack:** Rust 1.100 (edition 2024), `rusqlite` (feature `bundled`), `roxmltree`, `sha2`, `chrono`, `cms` + `x509-cert` + `rsa`/`p256` (RustCrypto), `zip`, `base64`, `clap`, `walkdir`, `thiserror`, `trash` (non usato in questa fase). Motore XSLT 1.0: deciso nel Task 6.

**Spec:** `docs/superpowers/specs/2026-12-23-visualizzatore-fatture-design.md`

**Piani successivi (non in questo documento):** Fase 2 app Tauri (spec §5 interfaccia, §7); Fase 3 email `.eml`/`.msg` e client PEC (§6); Fase 4 pacchetti, firma, aggiornamenti (§10.8). Ognuno si scrive quando la fase precedente è chiusa, perché dipende dalle interfacce reali prodotte qui.

## Global Constraints

- Codice scritto da zero: nessun riferimento a bytecode decompilato dell'originale; nessuna risorsa presa dal jar.
- La cartella `.files` non entra mai nel repository: è in `.gitignore` dal primo commit.
- Nessun collegamento al produttore dell'originale: nessun URL, nessun suo foglio di stile, nessuna interpretazione dei suoi codici proprietari.
- Fogli di stile propri in XSLT 1.0, senza estensioni, derivati solo dal tracciato pubblico FatturaPA.
- Licenza: doppia MIT / Apache-2.0; ogni dipendenza deve essere compatibile (niente GPL/AGPL).
- Deve compilare e passare i test su Windows, Linux e macOS.
- Formati riconosciuti: FatturaPA ordinaria v1.0, 1.1, 1.2.x e semplificata v1.0.
- Identità di una fattura = SHA-256 del contenuto del file su disco.
- Soglie con 50.000 fatture indicizzate: apertura indice + prima pagina < 2 s; filtro < 200 ms.
- Nessuna password o contenuto di fattura nei log.
- Testi rivolti all'utente in italiano; identificatori e commenti in inglese.

## Review Focus

1. **XML con prefissi e codifiche diverse** (`p:FatturaElettronica`, `ns2:`, nessun prefisso; BOM UTF-8; `encoding="windows-1252"`): la fattura deve essere letta comunque. → Task 2.
2. **XML che non è una fattura nella cartella** (file metadati SdI `_MT_`, ricevute, XML qualsiasi): saltato in silenzio, non contato tra gli errori. → Task 2, Task 4.
3. **`.p7m` codificato in base64 invece che DER, e `.p7m` firmato due volte (annidato)**: il contenuto si estrae comunque. → Task 3.
4. **File che sparisce, cambia o è illeggibile durante la scansione**: la scansione prosegue e lo riporta. → Task 4.
5. **Contenuto ostile**: XML con DTD/entità (XXE, espansione esponenziale) rifiutato senza leggere file né esaurire memoria; testo della fattura con `<script>` esce sempre con escape nell'HTML. → Task 2, Task 7.

---

## File Structure

```
Cargo.toml                      workspace
.gitignore  LICENSE-MIT  LICENSE-APACHE  README.md
.github/workflows/ci.yml        test su ubuntu, windows, macos
crates/core/
  src/lib.rs                    re-export pubblici
  src/model.rs                  tipi: InvoiceSummary, Party, DocFormat, Container
  src/doctype.rs                tabella TipoDocumento
  src/parse.rs                  XML → Vec<InvoiceSummary>; extract_body
  src/unwrap.rs                 p7m / tsd → XML
  src/index.rs                  schema SQLite, upsert, query, facets, flag
  src/scan.rs                   scansione incrementale della cartella
  src/render.rs                 XSLT: View, render
  src/attachments.rs            elenco ed estrazione allegati
  src/verify.rs                 firme CAdES, marche, rilevamento XAdES
  xsl/semplificata.xsl  xsl/completa.xsl  xsl/ministeriale.xsl
  tests/fixtures/               XML sintetici, p7m generati, golden HTML
  tests/*.rs                    un file di test per modulo
crates/cli/
  src/main.rs                   clap: list, render, verify, attachments
  tests/cli.rs
tools/gen-fixtures.sh           genera p7m di prova con openssl
tools/gen-load.rs (bin in core/examples/gen_load.rs)  50.000 fatture sintetiche
```

---

### Task 1: Workspace, repository, CI

**Files:**
- Create: `Cargo.toml`, `.gitignore`, `LICENSE-MIT`, `LICENSE-APACHE`, `README.md`, `.github/workflows/ci.yml`, `crates/core/Cargo.toml`, `crates/core/src/lib.rs`, `crates/cli/Cargo.toml`, `crates/cli/src/main.rs`

**Interfaces:**
- Produces: crate `invoice-core` (lib), crate `invoice-cli` con binario `invoice`.

- [ ] **Step 1:** `git init -b main` nella radice del progetto.
- [ ] **Step 2:** Scrivere `.gitignore` con esattamente queste voci: `/target`, `/.files/`, `/.claude/`, `node_modules/`, `*.sqlite`, `*.sqlite-*`.
- [ ] **Step 3:** Verificare: `git status --porcelain --ignored | grep '.files'` → stampa `!! .files/`.
- [ ] **Step 4:** Creare il workspace (`resolver = "3"`, `edition = "2024"`, `license = "MIT OR Apache-2.0"` in `[workspace.package]`), i due crate, i testi standard delle due licenze, un README di tre righe (cos'è, stato "in sviluppo", licenza). `main.rs` stampa la versione con `clap` (`invoice --version`).
- [ ] **Step 5:** `ci.yml`: matrice `ubuntu-latest`, `windows-latest`, `macos-latest`; passi `cargo fmt --check`, `cargo clippy --workspace -- -D warnings`, `cargo test --workspace`.
- [ ] **Step 6:** Run: `cargo test --workspace && cargo run -p invoice-cli -- --version` → Expected: test ok, stampa `invoice 0.1.0`.
- [ ] **Step 7:** Commit: `git add -- Cargo.toml Cargo.lock .gitignore LICENSE-MIT LICENSE-APACHE README.md .github crates docs && git commit -m "scaffold workspace"`.

---

### Task 2: Lettura della fattura (`model`, `doctype`, `parse`)

**Files:**
- Create: `crates/core/src/model.rs`, `src/doctype.rs`, `src/parse.rs`, `tests/parse.rs`, `tests/fixtures/ordinaria.xml`, `semplificata.xml`, `lotto.xml`, `prefisso_ns2.xml`, `win1252.xml`, `metadati_MT.xml`, `xxe.xml`

**Interfaces:**
- Produces:

```rust
pub enum DocFormat { Ordinaria, Semplificata }
pub struct Party { pub name: String, pub vat_id: Option<String>, pub tax_code: Option<String> }
pub struct InvoiceSummary {
    pub body_index: u32,          // 0-based
    pub body_count: u32,          // >1 = lotto
    pub format: DocFormat,
    pub doc_type: String,         // "TD01"
    pub number: String,
    pub date: Option<chrono::NaiveDate>,
    pub supplier: Party,          // CedentePrestatore
    pub customer: Party,          // CessionarioCommittente
    pub causale: Option<String>,  // più Causale unite con " "
    pub attachment_count: u32,
    pub has_xmldsig: bool,        // contiene ds:Signature
}
pub enum ParseError { NotAnInvoice, Malformed(String), Forbidden(String) }
pub fn parse_summaries(xml: &[u8]) -> Result<Vec<InvoiceSummary>, ParseError>;
pub fn extract_body(xml: &[u8], body_index: u32) -> Result<Vec<u8>, ParseError>;
pub fn doc_type_label(code: &str) -> Option<&'static str>;
```

Regole fissate:
- Elemento radice riconosciuto per **nome locale** (`FatturaElettronica`, `FatturaElettronicaSemplificata`), qualunque prefisso o namespace. Radice diversa → `NotAnInvoice`.
- `Party.name` = `Denominazione`, altrimenti `"{Cognome} {Nome}"`. `vat_id` = `IdPaese`+`IdCodice` (es. `IT01234567890`). `tax_code` = `CodiceFiscale`.
- Data non valida o mancante → `date: None`, la fattura resta valida.
- Qualunque `<!DOCTYPE` → `Forbidden`.
- Decodifica: rispettare BOM e `encoding` della dichiarazione XML (UTF-8, ISO-8859-1, windows-1252) con `encoding_rs`.
- `extract_body` restituisce un documento con lo stesso header e il solo body richiesto, in UTF-8.
- `doc_type_label`: tutti i codici dell'ultima tabella ufficiale FatturaPA pubblicata (specifiche 1.5), trascritta in `docs/decisions/tipo-documento.md`; `doc_type_codes()` li elenca in ordine crescente.

- [ ] **Step 1:** Scrivere i fixture. `ordinaria.xml`: FatturaPA v1.2 (`FPR12`), cedente `IT01234567890` "ALFA SRL", cessionario CF `RSSMRA80A01H501U` Cognome "ROSSI" Nome "MARIO", `TD01`, numero `42/A`, data `2026-03-15`, due `Causale` ("Prima" e "Seconda"), 2 righe, 1 allegato `nota.txt` (base64 di `ciao`). `semplificata.xml`: `FSM10`, `TD07`, numero `7`, data `2026-04-01`. `lotto.xml`: 3 body numeri `1`,`2`,`3`. `prefisso_ns2.xml`: come ordinaria con prefisso `ns2:`. `win1252.xml`: dichiarazione `encoding="windows-1252"`, denominazione `SOCIETÀ È SRL` codificata in quel charset. `metadati_MT.xml`: radice `MetadatiInvioFile`. `xxe.xml`: ordinaria con `<!DOCTYPE x [<!ENTITY e SYSTEM "file:///etc/passwd">]>`.
- [ ] **Step 2:** Scrivere i test falliti in `tests/parse.rs`:

```rust
#[test] fn ordinaria() {
    let v = parse_summaries(&fx("ordinaria.xml")).unwrap();
    assert_eq!(v.len(), 1);
    let s = &v[0];
    assert_eq!((s.body_index, s.body_count), (0, 1));
    assert!(matches!(s.format, DocFormat::Ordinaria));
    assert_eq!(s.doc_type, "TD01");
    assert_eq!(s.number, "42/A");
    assert_eq!(s.date, NaiveDate::from_ymd_opt(2026, 3, 15));
    assert_eq!(s.supplier.name, "ALFA SRL");
    assert_eq!(s.supplier.vat_id.as_deref(), Some("IT01234567890"));
    assert_eq!(s.customer.name, "ROSSI MARIO");
    assert_eq!(s.customer.tax_code.as_deref(), Some("RSSMRA80A01H501U"));
    assert_eq!(s.causale.as_deref(), Some("Prima Seconda"));
    assert_eq!(s.attachment_count, 1);
    assert!(!s.has_xmldsig);
}
#[test] fn semplificata() { /* format Semplificata, TD07, "7", 2026-04-01 */ }
#[test] fn lotto() { /* len 3; numeri 1,2,3; body_count 3; body_index 0,1,2 */ }
#[test] fn prefisso() { /* prefisso_ns2.xml: stessi valori di ordinaria */ }
#[test] fn win1252() { assert_eq!(parse(..)[0].supplier.name, "SOCIETÀ È SRL"); }
#[test] fn bom() { /* ordinaria con EF BB BF davanti: ok */ }
#[test] fn non_fattura() { assert!(matches!(parse_summaries(&fx("metadati_MT.xml")), Err(ParseError::NotAnInvoice))); }
#[test] fn xxe() { assert!(matches!(parse_summaries(&fx("xxe.xml")), Err(ParseError::Forbidden(_)))); }
#[test] fn malformato() { assert!(matches!(parse_summaries(b"<FatturaElettronica><x>"), Err(ParseError::Malformed(_)))); }
#[test] fn data_invalida() { /* Data "2026-13-40": date None, len 1 */ }
#[test] fn extract() {
    let one = extract_body(&fx("lotto.xml"), 1).unwrap();
    let v = parse_summaries(&one).unwrap();
    assert_eq!((v.len(), v[0].number.as_str()), (1, "2"));
}
#[test] fn labels() {
    assert_eq!(doc_type_label("TD04"), Some("Nota di credito"));
    assert_eq!(doc_type_label("TD99"), None);
}
```

- [ ] **Step 3:** Run `cargo test -p invoice-core --test parse` → FAIL (simboli non definiti).
- [ ] **Step 4:** Implementare `model.rs`, `doctype.rs`, `parse.rs` con `roxmltree` (opzione `allow_dtd: false`) ed `encoding_rs`.
- [ ] **Step 5:** Run lo stesso comando → PASS.
- [ ] **Step 6:** Commit `add FatturaPA parser`.

---

### Task 3: Estrazione da `.p7m` e `.tsd` (`unwrap`)

**Files:**
- Create: `crates/core/src/unwrap.rs`, `tests/unwrap.rs`, `tools/gen-fixtures.sh`, fixture generati `ordinaria.xml.p7m`, `ordinaria_b64.xml.p7m`, `ordinaria_doppia.xml.p7m.p7m`, `ordinaria.xml.p7m.tsd`

**Interfaces:**
- Produces:

```rust
pub enum Container { Xml, P7m, Tsd }
pub struct Unwrapped { pub xml: Vec<u8>, pub container: Container, pub signed: bool, pub timestamped: bool }
pub enum UnwrapError { Unsupported(String), Malformed(String) }
pub fn unwrap_file(file_name: &str, bytes: &[u8]) -> Result<Unwrapped, UnwrapError>;
```

Regole: il tipo si decide dal **contenuto**, non dall'estensione (l'estensione serve solo se il contenuto è ambiguo). DER che inizia con `0x30` → CMS; testo base64 (con o senza righe `-----BEGIN`) → decodifica e riprova. CMS `SignedData` → `encapContentInfo`; se il contenuto è a sua volta CMS, si scende (massimo 5 livelli). `.tsd` = CMS `TimeStampedData` (RFC 5544): si prende `content` e si prosegue. Il risultato finale deve iniziare, dopo BOM e spazi, con `<`; altrimenti `Unsupported`.

- [ ] **Step 1:** `tools/gen-fixtures.sh`: con `openssl req -x509 -newkey rsa:2048 -nodes -subj "/CN=Test Firmatario/O=Test/C=IT"` crea chiave e certificato di prova; `openssl cms -sign -binary -nodetach -outform DER` produce `ordinaria.xml.p7m`; `base64` di quello → `ordinaria_b64.xml.p7m`; firma del p7m → `ordinaria_doppia.xml.p7m.p7m`. Il `.tsd` si costruisce in un test helper Rust (`tests/common/tsd.rs`) con il crate `der`: `ContentInfo{ id-ct-timestampedData 1.2.840.113549.1.9.16.1.31, TimeStampedData{version 1, content OCTET STRING(p7m), temporalEvidence vuota} }`. I fixture generati si committano; lo script resta per rigenerarli.
- [ ] **Step 2:** Test falliti:

```rust
#[test] fn xml_semplice() { let u = unwrap_file("a.xml", &fx("ordinaria.xml")).unwrap();
    assert!(matches!(u.container, Container::Xml)); assert!(!u.signed && !u.timestamped); }
#[test] fn p7m_der() { let u = unwrap_file("a.xml.p7m", &fx("ordinaria.xml.p7m")).unwrap();
    assert!(u.signed); assert_eq!(u.xml, fx("ordinaria.xml")); }
#[test] fn p7m_base64() { /* ordinaria_b64: xml uguale, signed */ }
#[test] fn p7m_doppio() { /* ordinaria_doppia: xml uguale */ }
#[test] fn tsd() { /* container Tsd, signed && timestamped, xml uguale */ }
#[test] fn estensione_sbagliata() { /* p7m DER passato come "a.xml": signed, xml uguale */ }
#[test] fn spazzatura() { assert!(unwrap_file("a.p7m", b"\x30\x03\x02\x01").is_err()); }
#[test] fn non_xml_dentro() { /* p7m che contiene un PDF: Err(Unsupported) */ }
```

- [ ] **Step 3:** Run `cargo test -p invoice-core --test unwrap` → FAIL.
- [ ] **Step 4:** Implementare `unwrap.rs` con i crate `cms`, `der`, `base64`.
- [ ] **Step 5:** Run → PASS. **Step 6:** Commit `add p7m/tsd unwrapping`.

---

### Task 4: Indice SQLite e scansione incrementale (`index`, `scan`)

**Files:**
- Create: `crates/core/src/index.rs`, `src/scan.rs`, `tests/scan.rs`

**Interfaces:**
- Consumes: `parse_summaries`, `unwrap_file`.
- Produces:

```rust
pub struct Index { /* rusqlite::Connection */ }
impl Index {
    pub fn open(db_path: &Path) -> Result<Index, IndexError>;   // crea lo schema; WAL
    pub fn set_flag(&self, content_hash: &str, flagged: bool) -> Result<(), IndexError>;
}
pub struct ScanProgress { pub done: u64, pub total: u64 }
pub struct ScanReport { pub added: u64, pub updated: u64, pub removed: u64, pub unchanged: u64,
    pub skipped_not_invoice: u64, pub errors: Vec<(PathBuf, String)>, pub interrupted: bool }
pub fn scan(root: &Path, index: &Index,
    on_progress: &mut dyn FnMut(ScanProgress) -> std::ops::ControlFlow<()>) -> Result<ScanReport, IndexError>;
```

Schema (tre tabelle):
- `files(path TEXT PRIMARY KEY, size INTEGER, mtime_ns INTEGER, content_hash TEXT, container TEXT, status TEXT, error TEXT)` — `status` ∈ `ok`, `not_invoice`, `error`.
- `invoices(content_hash TEXT, body_index INTEGER, body_count INTEGER, format TEXT, doc_type TEXT, number TEXT, date TEXT, year INTEGER, month INTEGER, supplier_name TEXT, supplier_id TEXT, customer_name TEXT, customer_id TEXT, causale TEXT, attachment_count INTEGER, signed INTEGER, timestamped INTEGER, from_pec INTEGER, search TEXT, PRIMARY KEY(content_hash, body_index))` con indici su `(year, month)`, `supplier_id`, `customer_id`.
- `flags(content_hash TEXT PRIMARY KEY)`.

Regole: scansione ricorsiva con `walkdir`, estensioni (case-insensitive) `.xml`, `.p7m`, `.tsd`. Un file con stesso `path`+`size`+`mtime_ns` è `unchanged` e non viene riletto. `supplier_id`/`customer_id` = `vat_id`, altrimenti `tax_code`, altrimenti nome in minuscolo. `search` = minuscolo di numero, nomi, identificativi, causale. `from_pec` = il percorso relativo inizia con `PEC/`. Righe di `invoices` senza più alcun file con quell'hash vengono rimosse; `flags` no. Scritture in transazioni da 500 file; `ControlFlow::Break` chiude la transazione corrente e ritorna `interrupted: true` (la scansione successiva riprende da dove era). `NotAnInvoice` → `skipped_not_invoice`, non in `errors`. Errori di I/O su un file → in `errors`, si prosegue.

- [ ] **Step 1:** Test falliti in `tests/scan.rs` (cartella temporanea con `tempfile`):

```rust
#[test] fn prima_scansione() { // ordinaria.xml, lotto.xml, ordinaria.xml.p7m, metadati_MT.xml, rotto.xml
    let r = scan(dir, &ix, &mut |_| Continue(())).unwrap();
    assert_eq!((r.added, r.skipped_not_invoice, r.errors.len()), (3, 1, 1));
    assert_eq!(ix.count(&Filter::default()).unwrap(), 5); } // 1 + 3 + 1: p7m ha hash diverso dall'xml
#[test] fn seconda_scansione_non_rilegge() { /* r2.unchanged == 5 file, added == 0 */ }
#[test] fn copia_identica_non_duplica() { /* stesso file in due sottocartelle: count resta invariato */ }
#[test] fn file_rimosso() { /* cancello lotto.xml: removed == 1, count scende di 3 */ }
#[test] fn copia_rimossa_una_resta() { /* due copie, ne cancello una: count invariato */ }
#[test] fn file_modificato() { /* riscrivo con numero diverso: updated == 1, query mostra il nuovo numero */ }
#[test] fn interruzione() { /* Break al primo progresso: interrupted; scansione successiva completa a 5 */ }
#[test] fn flag_sopravvive() { /* set_flag, rimuovo e rimetto il file: ancora flagged */ }
#[test] fn pec() { /* file in PEC/casella/x.xml: from_pec true */ }
#[cfg(unix)] #[test] fn illeggibile() { /* chmod 000: finisce in errors, gli altri indicizzati */ }
```

- [ ] **Step 2:** Run `cargo test -p invoice-core --test scan` → FAIL.
- [ ] **Step 3:** Implementare `index.rs` (schema, upsert, pulizia orfani, `set_flag`) e `scan.rs`. `count`/`Filter` arrivano dal Task 5: per far compilare questo test, implementare qui `Filter::default()` e `Index::count` nella forma definitiva del Task 5.
- [ ] **Step 4:** Run → PASS. **Step 5:** Commit `add index and incremental scan`.

---

### Task 5: Interrogazioni e filtri (`index`)

**Files:**
- Modify: `crates/core/src/index.rs` · Test: `tests/query.rs`

**Interfaces:**
- Produces:

```rust
#[derive(Default)] pub struct Filter { pub year: Option<i32>, pub month: Option<u32>,
    pub supplier_id: Option<String>, pub customer_id: Option<String>,
    pub flagged: Option<bool>, pub text: Option<String> }
pub struct Row { pub content_hash: String, pub path: PathBuf, /* una delle copie, la prima in ordine alfabetico */
    pub summary: InvoiceSummary, pub signed: bool, pub timestamped: bool, pub from_pec: bool, pub flagged: bool }
pub struct Facet { pub id: String, pub label: String, pub count: u64 }
impl Index {
    pub fn count(&self, f: &Filter) -> Result<u64, IndexError>;
    pub fn query(&self, f: &Filter, limit: u32, offset: u32) -> Result<Vec<Row>, IndexError>;
    pub fn years(&self) -> Result<Vec<i32>, IndexError>;                  // decrescente
    pub fn months(&self, year: i32) -> Result<Vec<u32>, IndexError>;
    pub fn suppliers(&self, f: &Filter, search: Option<&str>) -> Result<Vec<Facet>, IndexError>;
    pub fn customers(&self, f: &Filter, search: Option<&str>) -> Result<Vec<Facet>, IndexError>;
    pub fn get(&self, content_hash: &str, body_index: u32) -> Result<Option<Row>, IndexError>;
    pub fn paths(&self, content_hash: &str) -> Result<Vec<PathBuf>, IndexError>;  // tutte le copie
}
```

Regole: ordinamento `date DESC, number DESC`, fatture senza data in fondo. `text` = sottostringa case-insensitive su `search`, tutte le parole devono comparire. `suppliers` applica il filtro tranne `supplier_id` (idem `customers`), ordinati per `label`.

- [ ] **Step 1:** Test falliti: dataset di 6 fatture sintetiche su 2 anni, 2 cedenti, 2 cessionari. Asserzioni: `count` per ogni campo del filtro e per combinazioni; ordinamento; `text: "alfa 42"` trova solo la `42/A`; `flagged: Some(true)` dopo `set_flag`; paginazione (`limit 2, offset 2` = terza e quarta); `years() == [2026, 2025]`; `suppliers` con `search: Some("alf")` → 1 voce con `count` corretto; `paths` restituisce 2 percorsi per una fattura copiata.
- [ ] **Step 2:** Run → FAIL. **Step 3:** Implementare. **Step 4:** Run → PASS. **Step 5:** Commit `add index queries`.

---

### Task 6: Motore XSLT e vista Ministeriale (`render`)

**Files:**
- Create: `crates/core/src/render.rs`, `crates/core/xsl/ministeriale.xsl`, `tests/render.rs`, `docs/decisions/xslt-engine.md`

**Interfaces:**
- Consumes: `extract_body`.
- Produces:

```rust
pub enum View { Semplificata, Completa, Ministeriale, Custom(PathBuf) }
pub enum RenderError { Stylesheet(String), Transform(String), Parse(ParseError) }
pub fn render(xml: &[u8], body_index: Option<u32>, view: &View) -> Result<String, RenderError>;
pub fn validate_stylesheet(xsl: &[u8]) -> Result<(), RenderError>;
```

`body_index: Some(i)` applica `extract_body` prima di trasformare. I fogli inclusi sono compilati nel binario con `include_bytes!`.

- [ ] **Step 1:** Scaricare il foglio di stile ministeriale per fatture ordinarie dal sito dell'Agenzia delle Entrate (pagina "Documentazione FatturaPA" su `fatturapa.gov.it`), salvarlo come `xsl/ministeriale.xsl` e annotare in `docs/decisions/xslt-engine.md` URL, data di scaricamento e condizioni d'uso della pagina. Se le condizioni non ne permettono la ridistribuzione: non committarlo, fermarsi e segnalarlo (spec §3).
- [ ] **Step 2:** Scelta del motore, con questa regola: provare per primo un motore XSLT 1.0 in puro Rust (`xrust`); è accettato solo se i test dello Step 3 passano tutti. Altrimenti usare libxslt tramite i crate `libxml` + `libxslt`, con build statica (`vcpkg` su Windows, Homebrew su macOS, pacchetti `-dev` su Linux) aggiunta a `ci.yml`. Scrivere l'esito e il motivo in `docs/decisions/xslt-engine.md`.
- [ ] **Step 3:** Test falliti:

```rust
#[test] fn ministeriale_ordinaria() { let h = render(&fx("ordinaria.xml"), None, &View::Ministeriale).unwrap();
    assert!(h.contains("ALFA SRL")); assert!(h.contains("42/A")); assert!(h.to_lowercase().contains("<html")); }
#[test] fn ministeriale_lotto_un_body() { let h = render(&fx("lotto.xml"), Some(2), &View::Ministeriale).unwrap();
    /* contiene il numero "3" del terzo body e non l'importo distintivo del primo */ }
#[test] fn custom() { /* foglio minimo che stampa <p id="n"><xsl:value-of select="//Numero"/></p> → contiene 42/A */ }
#[test] fn foglio_invalido() { assert!(validate_stylesheet(b"<not-xsl/>").is_err()); assert!(validate_stylesheet(b"<<<").is_err()); }
#[test] fn foglio_non_legge_file() { /* foglio con document('/etc/passwd'): render Err oppure output senza "root:" */ }
#[test] fn xml_non_fattura() { assert!(matches!(render(&fx("metadati_MT.xml"), None, &View::Ministeriale), Err(RenderError::Parse(_)))); }
```

- [ ] **Step 4:** Run `cargo test -p invoice-core --test render` → FAIL. **Step 5:** Implementare `render.rs` (per ora `Semplificata`/`Completa` restituiscono `Err(Stylesheet("non disponibile"))`); accesso a rete e file dal foglio disattivato. **Step 6:** Run → PASS su Linux; aprire una PR/branch e verificare CI verde sui tre sistemi. **Step 7:** Commit `add XSLT rendering and ministerial view`.

---

### Task 7: Fogli di stile Semplificata e Completa

**Files:**
- Create: `crates/core/xsl/semplificata.xsl`, `xsl/completa.xsl`, `xsl/_comune.xsl` (se il motore scelto supporta `xsl:import` da memoria; altrimenti i modelli comuni si duplicano), `tests/fixtures/completa_tutti_i_campi.xml`, `tests/fixtures/ostile.xml`, `tests/golden/*.html`, `tests/views.rs`
- Modify: `crates/core/src/render.rs`

**Interfaces:**
- Consumes: `render`. · Produces: `View::Semplificata` e `View::Completa` funzionanti.

Contenuto (spec §5.3, copiato):
- **Semplificata:** cedente e cessionario (denominazione, identificativi fiscali, sede); tipo documento, numero, data, causale; righe (descrizione, quantità, unità di misura, prezzo unitario, sconti, aliquota, importo); riepilogo IVA per aliquota/natura; totale documento; pagamento (modalità, scadenze, importi, IBAN); riferimenti a DDT e ordini; bollo, ritenuta e cassa previdenziale se presenti.
- **Completa:** tutto il precedente più ogni altro campo valorizzato: dati di trasmissione, rappresentante fiscale, terzo intermediario, REA e albo, contatti, contratti, convenzioni, ricezione, fatture collegate, SAL, trasporto, veicoli, codici articolo, periodi, `AltriDatiGestionali` (tipo dato, testo, numero, data, così come sono), dettagli bancari completi, elenco allegati (nome e formato).

Regole fissate: XSLT 1.0, `match` per nome locale così da coprire tutti i namespace/versioni; ordinaria e semplificata nello stesso foglio; nessuno script, nessuna risorsa esterna, CSS in `<style>` nel documento; `@page { size: A4; margin: 12mm }` e `thead` ripetuto in stampa; importi con due decimali e virgola (`format-number` con `xsl:decimal-format` italiano), date `gg/mm/aaaa`; codici (`TipoDocumento`, `ModalitaPagamento`, `Natura`, `RegimeFiscale`, `CondizioniPagamento`) mostrati come `CODICE – descrizione` secondo le tabelle delle specifiche FatturaPA v1.2.2; un blocco assente non lascia titoli vuoti; `class` semantiche sui blocchi (`cedente`, `cessionario`, `righe`, `riepilogo-iva`, `pagamento`, `altri-dati`) per i test.

- [ ] **Step 1:** Fixture `completa_tutti_i_campi.xml`: ordinaria con valorizzato almeno un elemento per ogni blocco dell'elenco "Completa" (valori riconoscibili, es. `CodiceCUP` = `CUP-TEST-1`, `AltriDatiGestionali/TipoDato` = `PROVA`, `IBAN` = `IT60X0542811101000000123456`, `ModalitaPagamento` = `MP05`, riga con `Quantita` `2.00`, `PrezzoUnitario` `10.50`, `PrezzoTotale` `21.00`). `ostile.xml`: descrizione riga `<script>alert(1)</script>` (come testo con escape XML) e denominazione `A & B <b>`.
- [ ] **Step 2:** Test falliti in `tests/views.rs`:

```rust
#[test] fn semplificata_essenziale() { let h = r("completa_tutti_i_campi.xml", View::Semplificata);
    for s in ["ALFA SRL", "42/A", "15/03/2026", "TD01", "21,00", "10,50", "MP05", "IT60X0542811101000000123456"] { assert!(h.contains(s), "{s}"); }
    for s in ["CUP-TEST-1"] { assert!(h.contains(s)); }          // riferimento ordine
    for s in ["PROVA", "ProgressivoInvio"] { assert!(!h.contains(s), "{s}"); } }  // solo in Completa
#[test] fn completa_ha_tutto() { /* contiene tutto ciò che la semplificata contiene + "PROVA" + progressivo invio + REA + nome allegato */ }
#[test] fn fattura_semplificata_formato() { /* semplificata.xml con entrambe le viste: numero "7", "01/04/2026", TD07 */ }
#[test] fn blocchi_assenti() { /* ordinaria.xml (senza pagamento): nessun elemento class="pagamento" */ }
#[test] fn escape() { for v in [View::Semplificata, View::Completa, View::Ministeriale] { let h = r("ostile.xml", v);
    assert!(!h.contains("<script>alert(1)</script>")); assert!(h.contains("&lt;script&gt;")); } }
#[test] fn niente_risorse_esterne() { /* nessun "http://" né "https://" in src=/href=, nessun <script */ }
#[test] fn golden() { /* confronto con tests/golden/{fixture}.{vista}.html; UPDATE_GOLDEN=1 li rigenera */ }
```

- [ ] **Step 3:** Run `cargo test -p invoice-core --test views` → FAIL. **Step 4:** Scrivere i due fogli e collegarli in `render.rs`. **Step 5:** Run → PASS; generare i golden con `UPDATE_GOLDEN=1` e rileggerli a occhio. **Step 6:** Commit `add Semplificata and Completa stylesheets`.

---

### Task 8: Allegati (`attachments`)

**Files:**
- Create: `crates/core/src/attachments.rs`, `tests/attachments.rs`, fixture `allegati.xml`

**Interfaces:**
- Produces:

```rust
pub struct AttachmentInfo { pub index: u32, pub name: String, pub format: Option<String>, pub compression: Option<String>, pub size: u64 }
pub struct Attachment { pub file_name: String, pub bytes: Vec<u8> }
pub enum AttachmentError { NotFound, Decode(String), Parse(ParseError) }
pub fn list_attachments(xml: &[u8], body_index: u32) -> Result<Vec<AttachmentInfo>, AttachmentError>;
pub fn read_attachment(xml: &[u8], body_index: u32, index: u32) -> Result<Attachment, AttachmentError>;
pub fn safe_file_name(name: &str, format: Option<&str>, index: u32) -> String;
```

Regole: `AlgoritmoCompressione` = `ZIP` (case-insensitive) → si apre lo zip e si restituisce il primo file; zip con più file → si restituisce lo zip stesso con estensione `.zip`; limite di decompressione 200 MB (`Decode` oltre). `safe_file_name`: toglie separatori di percorso, `..`, caratteri di controllo e `<>:"|?*`; nome vuoto → `allegato_{index}`; aggiunge `.{format}` in minuscolo se il nome non ha estensione.

- [ ] **Step 1:** Fixture `allegati.xml` con tre allegati: `nota.txt` (testo `ciao`), `doc` con `FormatoAttachment` `PDF` (bytes `%PDF-1.4`), `dati.txt` compresso ZIP (contenuto `zippato`), più uno con nome `../../evil.sh`.
- [ ] **Step 2:** Test falliti: `list` → 4 voci con nomi, formati e `size` attesi; `read` 0 → `ciao`; 1 → `file_name == "doc.pdf"`; 2 → bytes `zippato`; 3 → `file_name == "evil.sh"`; indice 9 → `NotFound`; base64 rotto → `Decode`; `safe_file_name("", None, 2) == "allegato_2"`; `safe_file_name("a/b\\c:d", None, 0) == "abcd"`.
- [ ] **Step 3:** Run → FAIL. **Step 4:** Implementare. **Step 5:** Run → PASS. **Step 6:** Commit `add attachments`.

---

### Task 9: Firme e marche (`verify`)

**Files:**
- Create: `crates/core/src/verify.rs`, `tests/verify.rs`, fixture `ordinaria_manomessa.xml.p7m`, `ordinaria_xades.xml`

**Interfaces:**
- Produces:

```rust
pub enum SignatureKind { Cades, Xades }
pub enum Integrity { Valid, Invalid, NotVerified(String) }
pub struct SignatureInfo { pub kind: SignatureKind, pub subject: String, pub issuer: String,
    pub signing_time: Option<chrono::DateTime<chrono::Utc>>, pub integrity: Integrity }
pub struct TimestampInfo { pub time: chrono::DateTime<chrono::Utc>, pub policy_oid: String, pub tsa: Option<String> }
pub struct SignatureReport { pub signatures: Vec<SignatureInfo>, pub timestamps: Vec<TimestampInfo> }
pub fn verify(file_name: &str, bytes: &[u8]) -> Result<SignatureReport, UnwrapError>;
```

Regole: **CAdES** — per ogni `SignerInfo`: certificato del firmatario cercato tra quelli inclusi; `Valid` se il `messageDigest` firmato coincide con il digest del contenuto **e** la firma sugli attributi firmati verifica con la chiave pubblica del certificato (RSA PKCS#1 v1.5 e PSS con SHA-256/384/512; ECDSA P-256/P-384); algoritmo non supportato → `NotVerified("algoritmo non supportato: …")`. Firme annidate: una voce per livello, la più esterna per prima. `signing_time` dall'attributo firmato `signingTime`. **Marche** — da `temporalEvidence` del `.tsd` e dall'attributo non firmato `id-aa-signatureTimeStampToken`: `genTime` e `policy` del `TSTInfo`. **XAdES** — per ogni `ds:Signature`: soggetto ed emittente da `X509Certificate`, `signing_time` da `xades:SigningTime`, `integrity: NotVerified("verifica XAdES non disponibile in questa versione")`. La catena di fiducia e la revoca non si verificano (spec §5.5). File senza firme → report vuoto, non errore. `subject`/`issuer` in forma leggibile `CN=…, O=…, C=…`.

> Scostamento dalla spec §5.5, da segnalare all'utente: per XAdES la spec chiede valida/non valida; qui si riporta "non verificata" perché serve la canonicalizzazione XML (C14N), che si pianifica nella Fase 2 in base al motore XML scelto nel Task 6.

- [ ] **Step 1:** Estendere `tools/gen-fixtures.sh`: `ordinaria_manomessa.xml.p7m` = `ordinaria.xml.p7m` con un byte del contenuto XML alterato (stessa lunghezza). `ordinaria_xades.xml` = `ordinaria.xml` con un blocco `ds:Signature` costruito a mano che contiene il certificato di prova in `X509Certificate` e `xades:SigningTime` `2026-03-16T10:00:00Z` (firma non valida: basta per l'estrazione).
- [ ] **Step 2:** Test falliti:

```rust
#[test] fn cades_valida() { let r = verify("a.xml.p7m", &fx("ordinaria.xml.p7m")).unwrap();
    assert_eq!(r.signatures.len(), 1); let s = &r.signatures[0];
    assert!(matches!(s.kind, SignatureKind::Cades)); assert!(s.subject.contains("CN=Test Firmatario"));
    assert!(s.issuer.contains("CN=Test Firmatario")); assert!(matches!(s.integrity, Integrity::Valid)); assert!(s.signing_time.is_some()); }
#[test] fn cades_manomessa() { /* integrity Invalid */ }
#[test] fn cades_base64() { /* Valid */ }
#[test] fn doppia() { /* 2 firme, entrambe Valid */ }
#[test] fn xades() { /* 1 firma Xades, subject CN=Test Firmatario, signing_time 2026-03-16T10:00:00Z, NotVerified */ }
#[test] fn nessuna_firma() { let r = verify("a.xml", &fx("ordinaria.xml")).unwrap(); assert!(r.signatures.is_empty() && r.timestamps.is_empty()); }
#[test] fn tsd_senza_evidenze() { /* il tsd di prova: 1 firma (quella interna), timestamps vuoto, nessun panic */ }
```

- [ ] **Step 3:** Run → FAIL. **Step 4:** Implementare. **Step 5:** Run → PASS. **Step 6:** Commit `add signature inspection`.

---

### Task 10: Riga di comando

**Files:**
- Modify: `crates/cli/src/main.rs` · Create: `crates/cli/tests/cli.rs`

**Interfaces:**
- Consumes: tutto il `core`.
- Produces: comandi (stdout testo; `--json` per output JSON; codice d'uscita 0 ok, 1 errore, 2 uso errato):

```
invoice scan <cartella> [--db <file>]
invoice list <cartella> [--db <file>] [--year N] [--month N] [--supplier ID] [--customer ID]
                        [--flagged|--unflagged] [--text "…"] [--limit N=100] [--offset N=0] [--json]
invoice render <file> [--view semplificata|completa|ministeriale] [--xsl <file>] [--body N=1] [-o <out.html>]
invoice verify <file> [--json]
invoice attachments <file> [--body N=1] [--extract <cartella>] [--json]
```

Regole: `--db` predefinito `<cartella dati utente>/invoice/index.sqlite` (crate `directories`). `list` esegue prima una scansione incrementale e scrive il riepilogo su **stderr**. `--body` è 1-based per l'utente. `render` senza `-o` scrive su stdout. Riga di `list`: `data  tipo  numero  cedente  cessionario  [F][M][P][L n/m][*]` (firmata, marcata, PEC, lotto, contrassegnata). `verify` stampa per firma: tipo, soggetto, emittente, data, esito in italiano (`valida`, `NON valida`, `non verificata: …`) e in fondo la riga `Nota: la catena di certificati e la revoca non vengono verificate.` `attachments --extract` usa `safe_file_name` e non sovrascrive (aggiunge ` (2)`).

- [ ] **Step 1:** Test falliti con `assert_cmd` su una cartella temporanea con i fixture: `list` → codice 0, 5 righe, una contiene `42/A` e `ALFA SRL`; `list --text "42"` → 2 righe (xml e p7m) ; `list --json` → array JSON con campo `number`; `render ordinaria.xml --view semplificata` → stdout contiene `<html` e `42/A`; `render lotto.xml --body 3` → contiene il numero `3`; `render lotto.xml --body 9` → codice 1 e messaggio su stderr; `verify ordinaria.xml.p7m` → contiene `valida` e la riga `Nota:`; `attachments allegati.xml --extract <tmp>` → 4 file, `evil.sh` dentro `<tmp>` e non fuori; due estrazioni di fila → compaiono `nota (2).txt`; file inesistente → codice 1.
- [ ] **Step 2:** Run `cargo test -p invoice-cli` → FAIL. **Step 3:** Implementare. **Step 4:** Run → PASS. **Step 5:** Aggiornare il README con i comandi. **Step 6:** Commit `add CLI`.

---

### Task 11: Prova di carico a 50.000 fatture

**Files:**
- Create: `crates/core/examples/gen_load.rs`, `crates/core/tests/load.rs`

**Interfaces:**
- Consumes: `scan`, `Index`.

- [ ] **Step 1:** `gen_load <cartella> <n>`: scrive `n` fatture ordinarie sintetiche (numero progressivo, date distribuite su 5 anni, 200 cedenti, 50 cessionari, un file su 20 è un lotto da 3), in sottocartelle da 1.000 file.
- [ ] **Step 2:** Test `#[ignore]` in `tests/load.rs` (si lancia con `cargo test -p invoice-core --release --test load -- --ignored`): genera 50.000 file; prima scansione completa senza errori; poi asserisce: riapertura dell'indice + `query(&Filter::default(), 100, 0)` < 2 s; `count` e `query` con `year`, con `supplier_id`, con `text` di due parole: ciascuno < 200 ms; seconda scansione senza modifiche: `unchanged == 50_000`. Stampa i tempi misurati.
- [ ] **Step 3:** Run → se una soglia non passa, correggere indici/interrogazioni (non le soglie) e ripetere.
- [ ] **Step 4:** Aggiungere a `ci.yml` un job separato solo `ubuntu-latest` che esegue il test di carico.
- [ ] **Step 5:** Commit `add load test`.

---

## Chiusura della fase

- [ ] `cargo fmt --check && cargo clippy --workspace -- -D warnings && cargo test --workspace` verde sui tre sistemi in CI.
- [ ] Prova manuale su fatture reali dell'utente (fuori dal repository): `invoice list <cartella reale>`, tre `render` nelle tre viste aperti nel browser, un `verify` su un `.p7m` reale. Raccogliere dall'utente le correzioni al contenuto della vista Semplificata (spec §5.3).
- [ ] Scrivere il piano della Fase 2.
