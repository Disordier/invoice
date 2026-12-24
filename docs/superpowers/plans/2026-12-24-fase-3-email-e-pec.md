# Fase 3 — Email da disco e client PEC: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** L'app legge le fatture allegate ai messaggi `.eml` e `.msg` della cartella di lavoro, e scarica da sola dalle caselle PEC (IMAP, sola lettura) le fatture consegnate dallo SdI.

**Architecture:** Tutto il lavoro nuovo sta in `invoice-core`: un modulo `email` che da un messaggio tira fuori i file di fattura, e un modulo `pec` con caselle, client IMAP di sola lettura e scaricamento. Una fattura dentro un messaggio ha per identità l'impronta del file allegato, non del messaggio: così la stessa fattura salvata a mano, allegata a un `.eml` e scaricata dalla PEC compare una volta sola. L'indice impara che un file su disco può contenere più contenuti. `cli` e `app` restano sottili.

**Tech Stack:** quello delle fasi 1 e 2, più quattro librerie da scegliere nei task che le introducono (criteri nei Global Constraints): lettura MIME (candidata `mail-parser`), file composti per `.msg` (candidata `cfb`), IMAP (candidate `imap`, `imap-next`), TLS (`rustls` con le radici del sistema, `rustls-platform-verifier`), portachiavi (`keyring`, ultima versione stabile).

**Spec:** `docs/superpowers/specs/2026-12-23-visualizzatore-fatture-design.md` (§5.1 per `.eml`/`.msg`, §5.2 identità, §5.8 caselle PEC, §6, §8, §9).

**Fuori da questo piano:** pacchetti di installazione, firma del codice, aggiornamenti automatici (fase 4); nome e numero di pagina nella stampa su Linux (limite noto della fase 2, resta tale); archivi `.zip` allegati ai messaggi; STARTTLS sulla porta 143; configurazione delle caselle da riga di comando (si fa dall'app).

## Global Constraints

- Valgono i vincoli delle fasi 1 e 2: codice scritto da zero; nessun collegamento al produttore dell'originale né menzione del suo nome o del nome del suo programma, nel repository e nei messaggi di commit; licenza `MIT OR Apache-2.0` e dipendenze compatibili (niente GPL/AGPL, vale anche per npm); testi per l'utente in italiano, identificatori e commenti in inglese; l'HTML di una fattura solo nell'`iframe` isolato; CSP invariata (la rete la usa solo il lato Rust); nessuna eliminazione senza conferma, file solo nel cestino.
- **Casella in sola lettura.** I soli comandi IMAP che il programma può inviare sono `CAPABILITY`, `LOGIN`, `EXAMINE`, `UID SEARCH`, `UID FETCH` con sole voci `UID`, `RFC822.SIZE` e `BODY.PEEK[…]`, `NOOP`, `LOGOUT`. Mai `SELECT`, `STORE`, `COPY`, `MOVE`, `APPEND`, `EXPUNGE`, `DELETE`, `CREATE`, `RENAME`, `SUBSCRIBE`, né `FETCH` di `BODY[…]`/`RFC822` senza `PEEK`.
- **Password.** Solo nel portachiavi del sistema. Mai nell'archivio delle impostazioni, nell'indice, nei log, nei messaggi di errore, nei DTO verso l'interfaccia (che riceve solo `hasPassword`), negli argomenti della riga di comando. I tipi che la contengono non derivano `Debug` con il valore.
- **TLS.** Solo TLS implicito, certificato verificato con le radici del sistema; nessuna opzione per accettare certificati non validi.
- **Log.** Di una casella nel log va solo l'identificativo numerico; mai utente, server, oggetto o mittente dei messaggi, nomi di allegati, contenuto.
- **Limiti di lettura di un messaggio:** file al più 100 MB (`read_invoice_file`); profondità dei messaggi annidati al più 5; al più 1.000 parti per messaggio; somma degli allegati decodificati al più 200 MB. Oltre: errore per l'utente, mai memoria o tempo senza limite.
- **Scrittura dei file scaricati:** solo sotto `<cartella di lavoro>/PEC/<nome casella>/`, con `write_new_file` (non sovrascrive mai) e nomi passati per `safe_file_name`.
- **Scelta delle librerie.** Ogni libreria nuova: licenza compatibile, compila sui tre sistemi senza librerie di sistema in più (su Linux il portachiavi usa un backend in puro Rust, non `libdbus`), manutenzione verificata (ultimo rilascio, problemi aperti). La scelta e il motivo si scrivono in `docs/decisions/email-e-pec.md`; versione stabile se esiste, altrimenti bloccata alla versione esatta con il motivo. Dopo ogni dipendenza nuova: `python3 tools/third-party-notices.py` e `--check` verde.
- **GitHub Actions.** I minuti sono quasi finiti: la CI parte solo a mano e nessun task la avvia. Ogni task si verifica in locale (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, e in `crates/app/ui` `npm run check`, `npm test`, `npm run build`). Il codice specifico di Windows e macOS si scrive con cura e si segnala nel rapporto come non provato.
- Ogni task si sviluppa su un ramo proprio, `fase-3/NN-nome`, creato dal ramo `fase-3-email-e-pec`; nessun push senza richiesta. I file temporanei si cancellano alla fine, a meno che servano a un task successivo. Si aggiungono a git solo file indicati per percorso (mai `git add -A`).
- Le fatture reali in `.fatture/` e qualunque casella vera non entrano nel repository, nei test, nei log né negli screenshot. I test usano solo messaggi sintetici e un server IMAP finto in locale.

## Review Focus

1. **Messaggio ostile o rotto** (messaggi annidati a decine di livelli, migliaia di parti, base64 enorme o troncato, nomi di allegato con `/`, `\`, `..`, caratteri di controllo o bidirezionali, intestazioni con codifiche sbagliate): tempo e memoria entro i limiti, nomi ripuliti, nessun file scritto fuori da `PEC/<casella>/`. → Task 1, 2, 7.
2. **Server IMAP che si comporta male** (cade a metà messaggio, non risponde più, cambia `UIDVALIDITY`, risponde a `UID SEARCH n:*` con un UID già visto, annuncia un letterale più grande di quello che manda): si esce entro i tempi massimi, si riprende dal punto giusto, nessun file doppio, l'interfaccia resta usabile. → Task 7, 9.
3. **La stessa fattura per tre strade** (salvata a mano, dentro un `.eml`, scaricata dalla PEC): una riga sola; l'eliminazione dice quanti file sposta e quante altre fatture se ne vanno con i messaggi. → Task 3, 5, 7.
4. **Portachiavi assente o bloccato, password sbagliata o cambiata** (Linux senza servizio dei segreti, portachiavi chiuso): messaggio per quella casella, le altre proseguono, nessuna password in log, errori o archivio. → Task 6, 9, 10.
5. **Scaricamento mentre succede altro** (scansione in corso, cambio della cartella di lavoro, chiusura dell'app, secondo clic su "Scarica"): i file vanno nella cartella con cui lo scaricamento è partito, il progresso non avanza oltre i messaggi davvero salvati, un solo scaricamento alla volta. → Task 7, 9.

---

## File Structure

```
.github/workflows/ci.yml           già solo a mano; nessuna modifica
docs/decisions/email-e-pec.md      librerie scelte, regole di riconoscimento (nuovo)
crates/core/src/email.rs           file di fattura da .eml (nuovo)
crates/core/src/msg.rs             file di fattura da .msg (nuovo)
crates/core/src/content.rs         dal file su disco al contenuto con una data impronta (nuovo)
crates/core/src/index.rs           tabella files con i membri; copie; provenienza PEC
crates/core/src/scan.rs            estensioni eml e msg; un file, più contenuti
crates/core/src/render.rs          tetto alla memoria della trasformazione (Task 11)
crates/core/src/store.rs           caselle e progresso dello scaricamento
crates/core/src/pec/mod.rs         tipi pubblici, scaricamento (nuovo)
crates/core/src/pec/imap.rs        client IMAP di sola lettura (nuovo)
crates/core/src/pec/sdi.rs         riconoscimento della busta e dei file SdI (nuovo)
crates/core/src/pec/secrets.rs     portachiavi (nuovo)
crates/core/tests/{email,msg,pec}.rs, tests/common/imap_server.rs
crates/cli/src/pec.rs              pec list, pec fetch (nuovo)
crates/cli/src/document.rs         i file di fattura di un messaggio
crates/app/src/backend/pec.rs      caselle, scaricamento, timer (nuovo)
crates/app/src/backend/{library,files,dto,settings}.rs, commands.rs
crates/app/ui/src/lib/state.svelte.ts   diviso: state/, senza cambi di comportamento
crates/app/ui/src/lib/{types,api,mock}.ts
crates/app/ui/src/components/PecButton.svelte, MailboxesPanel.svelte, MailboxForm.svelte (nuovi)
```

## Contratto tra motore e interfaccia (aggiunte)

Chi lo cambia aggiorna `dto.rs`, `types.ts` e `mock.ts` insieme.

```ts
// Row: in più
type Row = { /* … */ insideEmail?: string };          // nome del messaggio che contiene il file, se è in un messaggio
// FileCount e Confirmation: in più
type FileCount = { /* … */ emails: number; alsoGone: number };   // messaggi tra i file; altre fatture che spariscono con loro
type Confirmation = { files: number; invoices: number };         // invoices comprende alsoGone

type Mailbox = { id: number; name: string; host: string; port: number; user: string;
                 folder: string; active: boolean; hasPassword: boolean };
type MailboxInput = { id?: number; name: string; host: string; port: number; user: string;
                      folder: string; active: boolean; password?: string };   // password assente: resta quella che c'è
type PecProgress = { mailboxId: number; done: number; total: number };
type PecResult = { mailboxId: number; name: string; saved: number; alreadyThere: number;
                   skipped: number; interrupted: boolean; problem?: string };
type PecState = { fetching: boolean; lastResults: PecResult[] };
```

| Comando | Argomenti | Risultato |
|---|---|---|
| `mailboxes` | – | `Mailbox[]` |
| `save_mailbox` | `mailbox: MailboxInput` | `Mailbox`; nome unico (`casella_doppia`), campi validati (`casella_non_valida`) |
| `delete_mailbox` | `id` | `void`; toglie casella, progresso e password; i file scaricati restano |
| `test_mailbox` | `mailbox: MailboxInput` | `{ messages: number }` della cartella IMAP, oppure `AppError` (`pec_connessione`, `pec_certificato`, `pec_accesso`, `pec_cartella`, `pec_portachiavi`) |
| `pec_state` | – | `PecState` |
| `fetch_pec` | `mailboxId?` | `void`; non fa nulla se uno scaricamento è in corso; senza argomento tutte le caselle attive |
| `cancel_fetch` | – | `void` |
| `refetch_all` | `mailboxId` | `void`; azzera il progresso della casella per la cartella di lavoro e avvia lo scaricamento |

Eventi: `pec-progress` (`PecProgress`, al più 10 al secondo), `pec-finished` (`PecResult[]`). Impostazione nuova: `pec_interval`, minuti tra due scaricamenti automatici, intero `0` (mai) oppure `1..=1440`, predefinito `15`.

---

### Task 1: File di fattura da un `.eml` (`core`)

**Files:** Create `crates/core/src/email.rs`, `crates/core/tests/email.rs`, `crates/core/tests/fixtures/email/*.eml` (sintetici, generati da `tools/gen-fixtures.sh`), `docs/decisions/email-e-pec.md`; Modify `lib.rs`, `Cargo.toml`.

**Interfaces — Produces:**

```rust
/// Un file allegato che può essere una fattura: nome ripulito con `safe_file_name` e contenuto decodificato.
pub struct EmailFile { pub name: String, pub bytes: Vec<u8>, /// Trovato dentro una busta PEC (`postacert.eml`).
                       pub from_pec: bool }
pub enum EmailError { Malformed, TooDeep, TooManyParts, TooLarge }   // Display in italiano, senza contenuto del messaggio
/// Tutti i candidati di un messaggio RFC 5322, anche dentro i messaggi allegati, nell'ordine in cui compaiono.
pub fn eml_files(bytes: &[u8]) -> Result<Vec<EmailFile>, EmailError>;
pub(crate) fn is_candidate_name(name: &str) -> bool;   // finisce per .xml, .p7m o .tsd, senza distinguere le maiuscole
```

Candidato: una parte con nome di file (da `Content-Disposition` o da `Content-Type; name=`, anche codificato RFC 2047/2231) per cui `is_candidate_name` è vero. I messaggi allegati (`message/rfc822`, oppure parte con nome `.eml`) si aprono in profondità; `from_pec` è vero per ciò che sta in un messaggio allegato di nome `postacert.eml` il cui messaggio esterno ha l'intestazione `X-Trasporto`. Due candidati con gli stessi byte si restituiscono una volta. Questa funzione non decide se un candidato è una fattura: lo fa chi la chiama, con `unwrap_file` e `parse_summaries`.

- [ ] **Step 1: scegliere la libreria MIME** con i criteri dei Global Constraints e scriverlo in `docs/decisions/email-e-pec.md` (sezione "Lettura dei messaggi").
- [ ] **Step 2: prove che falliscono** (`tests/email.rs`):
  - `allegato_semplice`: un messaggio con `IT01234567890_00001.xml` in base64 → un `EmailFile` con quei byte esatti e `from_pec` falso.
  - `busta_pec`: messaggio esterno con `X-Trasporto: posta-certificata`, `daticert.xml`, `smime.p7s` e `postacert.eml` che allega `IT01234567890_00002.xml.p7m` e `IT01234567890_00002_MT_001.xml` → due file, entrambi `from_pec`; `daticert.xml` c'è anch'esso tra i candidati con `from_pec` falso (lo scarterà chi chiama); `smime.p7s` no.
  - `quoted_printable_e_nomi_codificati`: nome `=?UTF-8?B?…?=` e `filename*=UTF-8''…` → nome decodificato; corpo quoted-printable → byte esatti.
  - `nomi_ostili`: `../../a.xml`, `C:\x\b.xml`, `a\u{202E}lmx.xml`, nome di 300 caratteri → nomi senza separatori né caratteri di controllo o bidirezionali, al più la lunghezza di `safe_file_name`.
  - `limiti`: 6 messaggi uno dentro l'altro → `TooDeep`; 1.001 parti → `TooManyParts`; allegati per oltre il limite (limite abbassato nel test) → `TooLarge`; ciascuno in meno di 2 s.
  - `rotto`: file vuoto, solo intestazioni, base64 troncato, confine multipart mai chiuso, byte casuali (200 casi generati con seme fisso) → `Ok` con ciò che si legge oppure `Malformed`, mai panico.
  - `stessi_byte_una_volta`: lo stesso allegato due volte → un solo `EmailFile`.
- [ ] **Step 3:** eseguirle, devono fallire. **Step 4:** implementare. **Step 5:** verifiche locali dei Global Constraints verdi, avvisi di terze parti rigenerati. **Step 6:** commit.

### Task 2: File di fattura da un `.msg` (`core`)

**Files:** Create `crates/core/src/msg.rs`, `crates/core/tests/msg.rs`, fixture `.msg` sintetiche costruite dal test stesso con la libreria dei file composti (nessun file binario preso da Outlook); Modify `lib.rs`, `Cargo.toml`, `docs/decisions/email-e-pec.md`.

**Interfaces — Consumes:** `EmailFile`, `EmailError`, `eml_files`, `is_candidate_name`. **Produces:**

```rust
/// Come `eml_files`, per un messaggio di Outlook (file composto, MS-OXMSG).
pub fn msg_files(bytes: &[u8]) -> Result<Vec<EmailFile>, EmailError>;
/// Sceglie tra i due dal contenuto: il file composto comincia con D0 CF 11 E0 A1 B1 1A E1.
pub fn email_files(bytes: &[u8]) -> Result<Vec<EmailFile>, EmailError>;
```

Allegati: contenitori `__attach_version1.0_#NNNNNNNN`; nome da `__substg1.0_3707001F` (lungo) o `3704001F`, anche nelle varianti a 8 bit `…001E`; dati da `__substg1.0_37010102`. Un allegato che è un messaggio incorporato (contenitore `__substg1.0_3701000D`) si apre come `.msg` annidato; un allegato di nome `.eml` (per esempio `postacert.eml`) si passa a `eml_files`, con `from_pec` vero se il nome è `postacert.eml`. Stessi limiti del Task 1.

- [ ] **Step 1:** scegliere la libreria dei file composti; decisione scritta (sezione "File .msg"): si legge solo ciò che serve, senza una libreria che interpreti tutto il messaggio, a meno che sia chiaramente mantenuta.
- [ ] **Step 2: prove che falliscono:** `allegato_semplice`; `nome_lungo_e_nome_corto`; `messaggio_incorporato` (un `.msg` dentro un `.msg`); `postacert_in_msg` (allegato `postacert.eml` con fattura → `from_pec`); `limiti` (profondità 6, 1.001 allegati); `rotto` (file composto troncato, flusso dichiarato più lungo del file, 200 mutazioni con seme fisso → mai panico); `email_files_sceglie` (stesso risultato di `eml_files`/`msg_files` secondo i primi byte).
- [ ] **Step 3–6:** come nel Task 1.

### Task 3: Indice e scansione con i messaggi (`core`, `cli`)

**Files:** Create `crates/core/src/content.rs`; Modify `index.rs`, `scan.rs`, `model.rs`, `lib.rs`, `crates/cli/src/{document,listing,render,verify,attachments}.rs`; Test `crates/core/tests/{scan,index,query}.rs`, `crates/cli/tests/cli.rs`.

**Decisioni fissate:**
- Tabella `files`: chiave `(path, member)`. `member = ''` è il file su disco (con `size`, `mtime_ns`, `status`, `container` che ora ammette `eml` e `msg`); per un messaggio c'è in più una riga per ogni allegato che è una fattura, con `member` = impronta SHA-256 dell'allegato, `content_hash` uguale, `container` dell'allegato, colonna nuova `member_name` (nome dell'allegato) e colonna nuova `pec INTEGER` (dentro una busta PEC). Il cambio di schema ricostruisce l'indice come già avviene per gli altri; i contrassegni restano.
- Un messaggio senza fatture è `not_invoice`. Un allegato candidato che non è una fattura (`daticert.xml`, i metadati `_MT_`, un XML qualunque) si ignora in silenzio. Un allegato che è una busta firmata illeggibile è un errore del messaggio: `status = error` sulla riga del file, con messaggio `Allegato «<nome>»: <motivo>`; le altre fatture dello stesso messaggio si indicizzano lo stesso.
- Una fattura è "da PEC" se una sua copia sta sotto `PEC/` oppure in una riga con `pec = 1`.
- Riga di comando: dato un messaggio, `list` lo elenca come ogni altro file; `render`, `verify`, `attachments` lavorano sulle fatture del messaggio numerate di seguito da 1 attraverso tutti gli allegati (`--fattura N`, già esistente).

**Interfaces — Produces:**

```rust
pub enum Container { Xml, P7m, Tsd, Eml, Msg }
/// Dove sta una copia di un contenuto.
pub struct Copy { pub path: PathBuf, /// Nome dell'allegato, se la copia è dentro un messaggio.
                  pub member_name: Option<String> }
impl Index {
    pub fn copies(&self, content_hash: &str) -> Result<Vec<Copy>, IndexError>;   // file veri prima dei messaggi, poi per percorso
    pub fn paths(&self, content_hash: &str) -> Result<Vec<PathBuf>, IndexError>; // resta: i percorsi di `copies`, senza doppi
    /// Quante fatture di altri contenuti stanno solo in questi file (messaggi con più fatture).
    pub fn only_in(&self, paths: &[PathBuf], except: &[String]) -> Result<u64, IndexError>;
    pub fn contains(&self, content_hash: &str) -> Result<bool, IndexError>;
}
/// Il contenuto con quell'impronta dentro un file letto da disco: il file stesso, oppure un suo allegato.
pub struct Found { pub file_name: String, pub bytes: Vec<u8>, pub inside_email: bool }
pub fn find_content(file_name: &str, bytes: Vec<u8>, content_hash: &str) -> Option<Found>;
/// I file di fattura di un file qualunque: sé stesso, o gli allegati se è un messaggio.
pub fn invoice_files(file_name: &str, bytes: Vec<u8>) -> Result<Vec<EmailFile>, EmailError>;
```

`Row.path` resta il percorso del file su disco della prima copia; `Row` guadagna `member_name: Option<String>`.

- [ ] **Step 1: prove che falliscono:**
  - `scan`: una cartella con `a.eml` (due fatture allegate, una delle quali è un lotto di due) e `b.msg` (una) → 4 righe; `added` conta 2 file; una seconda scansione non rilegge nulla (`unchanged` 2).
  - `stessa_fattura_tre_strade`: `x.xml`, lo stesso file allegato a `m.eml` e una copia in `PEC/c/x.xml` → una riga, `from_pec` vero, `copies` ne dà tre con `x.xml` per primo; tolto `PEC/c/x.xml` e riscandito, `from_pec` falso; tolto anche `x.xml`, la riga resta con `path = m.eml` e `member_name = x.xml`; tolto `m.eml`, sparisce.
  - `busta_pec_su_disco`: un `.eml` busta PEC fuori da `PEC/` → `from_pec` vero.
  - `allegati_che_non_sono_fatture`: messaggio con solo `daticert.xml` e un PDF → `skipped_not_invoice` 1, nessun errore.
  - `allegato_rotto`: messaggio con una fattura buona e un `.p7m` troncato → una riga, e `Index::errors()` riporta il messaggio con `Allegato «…»`.
  - `messaggio_cambiato`: riscritto `a.eml` con un allegato in meno → la sua riga sparisce, le altre restano con i contrassegni.
  - `only_in`: per `a.eml` con due contenuti, `only_in([a.eml], [hash1])` è il numero di fatture di `hash2`; 0 se `hash2` ha una copia altrove.
  - `find_content`: file semplice con l'impronta giusta → sé stesso; messaggio → l'allegato; impronta assente → `None`.
  - `cli`: `list` su una cartella con un messaggio mostra `a.eml › IT…xml`; `render a.eml --fattura 3` rende la terza fattura del messaggio; `--fattura 9` dà l'errore esistente con il conteggio giusto.
  - `carico` (`tests/load.rs`, ignorata): 5.000 messaggi da una fattura si indicizzano; soglie del §5.1 invariate.
- [ ] **Step 2:** eseguirle, devono fallire. **Step 3:** implementare. **Step 4:** verifiche locali verdi, comprese tutte le prove esistenti di `scan`, `index`, `query`. **Step 5:** commit.

### Task 4: Dividere lo stato dell'interfaccia

**Files:** Create `crates/app/ui/src/lib/state/{library,filters,list,selection,actions,settings}.svelte.ts`; Modify `state.svelte.ts` (resta la classe `AppState` che compone le parti e ne riespone i membri con gli stessi nomi).

Nessun cambio di comportamento e nessun cambio ai componenti né alle prove: `AppState` conserva la stessa interfaccia pubblica. Nessun file sopra le 300 righe.

- [ ] **Step 1:** dividere. **Step 2:** `npm run check` senza errori; `npm test`: le stesse 221 prove, tutte verdi, senza averne toccata una. **Step 3:** commit.

### Task 5: Le fatture dei messaggi nell'app

**Files:** Modify `crates/app/src/backend/{library,files,dto,document,print}.rs`; UI `types.ts`, `mock.ts`, `FileName.svelte`, `ConfirmDialog.svelte`/dove sta il testo della conferma, `Indicators.svelte`, `LegendDialog.svelte`; Test `crates/app/tests/{library,files,document}.rs`, `components/*.test.ts`.

**Interfaces — Consumes:** `Index::copies`, `Index::only_in`, `find_content` (Task 3). **Produces:** `Source { path, file_name, bytes, inside_email: Option<String> }` dove `file_name` e `bytes` sono quelli del file di fattura (dell'allegato, se in un messaggio) e `inside_email` è il nome del messaggio; `Row.insideEmail`; `FileCount.emails`, `FileCount.alsoGone`.

Regole: anteprima, firme, allegati, esportazioni e stampa lavorano sul file di fattura, da qualunque copia venga. "Apri la cartella del file" mostra il file su disco (il messaggio). Eliminare una fattura che sta in un messaggio sposta nel cestino il messaggio intero; la conferma lo dice: `«N file, di cui M messaggi email. Con i messaggi vanno nel cestino anche altre K fatture che contengono.»` (la seconda frase solo se `K > 0`). `Confirmation.invoices` comprende `K`: se cambia tra la domanda e la conferma vale la regola esistente `conferma_superata`.

- [ ] **Step 1: prove che falliscono:** `sorgente_da_messaggio` (anteprima e firme di una fattura che esiste solo in `a.eml`, uguali a quelle del file sciolto); `preferisce_il_file_sciolto`; `messaggio_cambiato_dopo_la_scansione` (allegato non più presente → `file_assente`, app usabile); `conta_i_messaggi` (`count_files` con `emails` e `alsoGone` giusti); `elimina_il_messaggio` (nel cestino va `a.eml`, spariscono tutte le sue fatture, `removed` le elenca); `conferma_superata_se_il_messaggio_cambia`. UI: il nome mostrato è `IT…xml (in a.eml)`; il testo della conferma nei tre casi (nessun messaggio, messaggi senza altre fatture, messaggi con altre fatture); la legenda ha la voce per il messaggio.
- [ ] **Step 2–3:** fallire, implementare. **Step 4:** verifiche locali; `VITE_MOCK=1` con qualche fattura finta dentro messaggi, uno screenshot dell'elenco e uno della conferma, guardati. **Step 5:** commit.

### Task 6: Caselle, progresso e portachiavi (`core`)

**Files:** Create `crates/core/src/pec/{mod,secrets}.rs`, `crates/core/tests/pec_store.rs`; Modify `store.rs`, `lib.rs`, `Cargo.toml`, `docs/decisions/email-e-pec.md`.

**Interfaces — Produces:**

```rust
pub struct Mailbox { pub id: i64, pub name: String, pub host: String, pub port: u16, pub user: String,
                     pub folder: String, pub active: bool }
pub struct NewMailbox { pub name: String, pub host: String, pub port: u16, pub user: String,
                        pub folder: String, pub active: bool }
impl Store {
    pub fn mailboxes(&self) -> Result<Vec<Mailbox>, StoreError>;                       // per nome
    pub fn add_mailbox(&self, new: &NewMailbox) -> Result<Mailbox, StoreError>;
    pub fn update_mailbox(&self, mailbox: &Mailbox) -> Result<(), StoreError>;
    pub fn remove_mailbox(&self, id: i64) -> Result<(), StoreError>;                   // con il suo progresso
    /// Ultimo UID elaborato di una casella per una cartella di lavoro, se la validità è ancora quella.
    pub fn pec_progress(&self, mailbox: i64, work_folder: &Path) -> Result<Option<Progress>, StoreError>;
    pub fn set_pec_progress(&self, mailbox: i64, work_folder: &Path, progress: Progress) -> Result<(), StoreError>;
    pub fn clear_pec_progress(&self, mailbox: i64, work_folder: &Path) -> Result<(), StoreError>;
}
pub struct Progress { pub uid_validity: u32, pub last_uid: u32 }
// StoreError: + DuplicateMailbox(String), InvalidMailbox(&'static str /* messaggio italiano */), NoSuchMailbox

pub struct Password(String);                         // Debug stampa "Password(…)"; azzerata al drop
pub trait Secrets: Send + Sync {
    fn get(&self, mailbox: i64) -> Result<Option<Password>, SecretError>;
    fn set(&self, mailbox: i64, password: &Password) -> Result<(), SecretError>;
    fn delete(&self, mailbox: i64) -> Result<(), SecretError>;
}
pub enum SecretError { Unavailable, Refused }       // Display in italiano
pub fn system_secrets() -> Box<dyn Secrets>;        // portachiavi del sistema, servizio "invoice-pec", voce "casella-<id>"
pub struct MemorySecrets;                            // per le prove, pubblico dietro `#[doc(hidden)]`
```

Validazione: nome non vuoto, al più 60 caratteri, unico senza distinguere le maiuscole, uguale a sé stesso dopo `safe_file_name` (diventa una cartella); `host` non vuoto, senza spazi né `/`; `port` diverso da 0 (predefinita nell'interfaccia: 993); `user` e `folder` non vuoti (predefinita `INBOX`). La cartella di lavoro nel progresso è il percorso canonico. Cambiare `host`, `user` o `folder` di una casella ne azzera il progresso.

- [ ] **Step 1:** scegliere la libreria del portachiavi (stabile, backend in puro Rust su Linux); decisione scritta.
- [ ] **Step 2: prove che falliscono:** caselle che sopravvivono alla riapertura; nomi doppi e campi non validi rifiutati senza scrivere; `remove_mailbox` toglie il progresso; progresso separato per cartella di lavoro; cambio di `folder` azzera il progresso, cambio di `name` no; `reset` delle impostazioni non tocca le caselle; `format!("{:?}", Password)` non contiene il valore; un archivio della fase 2 si apre e guadagna le tabelle; `MemorySecrets` va e torna. Il portachiavi vero non si prova in automatico: una prova `#[ignore]` che scrive, legge e cancella la voce di una casella finta, da lanciare a mano.
- [ ] **Step 3–5:** fallire, implementare, verifiche locali, commit.

### Task 7: Client IMAP di sola lettura e scaricamento (`core`)

**Files:** Create `crates/core/src/pec/{imap,sdi}.rs`, `crates/core/tests/pec.rs`, `crates/core/tests/common/imap_server.rs`; Modify `pec/mod.rs`, `lib.rs`, `Cargo.toml`, `docs/decisions/email-e-pec.md`.

**Interfaces — Consumes:** `eml_files`, `Store`, `Secrets`, `Index::contains`, `content_hash`, `unwrap_file`, `parse_summaries`, `write_new_file`, `safe_file_name`. **Produces:**

```rust
pub enum PecError { Connection, Certificate, Login, Folder, Keychain(SecretError), Protocol, Store(StoreError),
                    Io(io::Error) }                  // Display in italiano, senza server, utente né risposta del server
pub struct FetchReport { pub saved: u64, pub already_there: u64, pub skipped: u64, pub interrupted: bool }
pub struct FetchProgress { pub done: u64, pub total: u64 }
/// Quanti messaggi ha la cartella: entra, apre in sola lettura, esce.
pub fn test_connection(mailbox: &Mailbox, password: &Password) -> Result<u32, PecError>;
/// Scarica nella cartella di lavoro le fatture dei messaggi non ancora elaborati.
pub fn fetch(mailbox: &Mailbox, password: &Password, work_folder: &Path, index: &Index, store: &Store,
             stop: &dyn Fn() -> bool, on_progress: &mut dyn FnMut(FetchProgress)) -> Result<FetchReport, PecError>;
```

**Regole (da riportare in `docs/decisions/email-e-pec.md`, sezione "Riconoscimento"):**
- Connessione: TLS implicito, tempo massimo 20 s per collegarsi e 60 s per ogni lettura; un letterale annunciato oltre 100 MB non si legge (il messaggio conta in `skipped`).
- Sequenza: `LOGIN`, `EXAMINE <cartella>`; se `UIDVALIDITY` è diversa da quella del progresso si riparte da 0; `UID SEARCH UID <ultimo+1>:*`, scartando gli UID non maggiori dell'ultimo; UID in ordine crescente, a blocchi di 50.
- Per ogni blocco, prima `UID FETCH <blocco> (UID RFC822.SIZE BODY.PEEK[HEADER.FIELDS (X-Trasporto)])`: si scarica per intero (`BODY.PEEK[]`) solo un messaggio con `X-Trasporto: posta-certificata` e non oltre 100 MB. Gli altri (ricevute, avvisi, messaggi non PEC) si saltano senza contarli.
- Dentro la busta: i file di `eml_files` con `from_pec` vero. È una fattura da salvare il file il cui nome ha la forma SdI `^[A-Za-z]{2}[A-Za-z0-9]{2,28}_[A-Za-z0-9]{1,5}\.(xml|xml\.p7m)$` (maiuscole indifferenti nell'estensione) e che `unwrap_file` + `parse_summaries` leggono come fattura. Il file di metadati è quello con lo stesso prefisso seguito da `_MT_<1–3 caratteri>.xml`: si salva accanto alla fattura. Un messaggio senza file di fattura (ricevute e notifiche SdI) non salva nulla. Una busta con un nome SdI che non si legge come fattura conta in `skipped`.
- Niente doppioni: se `index.contains(impronta)` oppure l'impronta è già stata salvata in questa esecuzione, il file non si scrive (`already_there`); altrimenti `write_new_file` in `PEC/<nome casella>/` (`saved`). I metadati si scrivono solo insieme alla loro fattura.
- Il progresso si salva dopo ogni messaggio elaborato fino in fondo, mai prima che i suoi file siano su disco. `stop` si chiede prima di ogni messaggio; un'interruzione o una caduta della connessione lasciano il progresso all'ultimo messaggio completato (`interrupted` vero, oppure `PecError::Connection`).
- Il client IMAP è generico sul flusso (`Read + Write`): la strada pubblica usa sempre TLS, le prove usano TCP in chiaro su `127.0.0.1` attraverso un costruttore `pub(crate)`/`#[doc(hidden)]`.

- [ ] **Step 1:** scegliere libreria IMAP e TLS; decisione scritta. Se nessuna libreria IMAP stabile soddisfa i criteri, il client si scrive a mano sopra un codec: i comandi ammessi sono sette.
- [ ] **Step 2: server finto** (`tests/common/imap_server.rs`): un thread su una porta libera che serve una cartella di messaggi sintetici, registra ogni riga ricevuta e si può programmare per cadere dopo N risposte, tacere, cambiare `UIDVALIDITY`, mentire sulla lunghezza di un letterale.
- [ ] **Step 3: prove che falliscono** (`tests/pec.rs`):
  - `scarica_le_fatture_sdi`: cartella con 3 buste di consegna (una con `.xml.p7m`), 2 ricevute di consegna (`X-Ricevuta`), una notifica SdI senza fattura, un messaggio non PEC → `saved` 3, tre fatture e tre `_MT_` sotto `PEC/Casella/`, nient'altro.
  - `sola_lettura`: l'elenco dei comandi ricevuti dal server contiene solo quelli ammessi dai Global Constraints, e ogni `FETCH` di un corpo ha `PEEK`.
  - `non_riscarica`: una seconda `fetch` non chiede nessun corpo; con 2 messaggi nuovi scarica solo quelli.
  - `gia_presente_altrove`: la stessa fattura già indicizzata fuori da `PEC/` → `already_there` 1, nessun file.
  - `eliminata_non_torna`: fattura scaricata, file tolto, indice aggiornato → una nuova `fetch` non la riscrive; dopo `clear_pec_progress` sì.
  - `uidvalidity_cambiata`: riparte da capo e non crea doppioni.
  - `search_con_uid_vecchio`: `UID SEARCH` che restituisce l'ultimo UID già visto → nessun lavoro.
  - `caduta_a_meta`: il server cade al 4º di 10 messaggi → `PecError::Connection`, progresso a 3, e la `fetch` successiva completa senza doppioni.
  - `interruzione`: `stop` vero dopo 2 messaggi → `interrupted`, progresso a 2.
  - `server_muto`: nessuna risposta → errore entro il tempo massimo (abbassato a 1 s nel test).
  - `letterale_bugiardo` e `messaggio_enorme` (dimensione dichiarata oltre il limite abbassato): `skipped`, nessun blocco, i messaggi successivi si scaricano.
  - `accesso_rifiutato` → `Login`; `cartella_inesistente` → `Folder`; nessuno dei due messaggi contiene utente, server o testo del server.
  - `nomi_ostili`: allegato `../../IT01234567890_00009.xml` → salvato come `PEC/Casella/IT01234567890_00009.xml` oppure saltato, mai fuori dalla cartella.
  - `certificato_non_fidato`: server TLS con certificato autofirmato generato nel test → `Certificate`.
  - `cartella_di_lavoro_diversa`: stessa casella, altra cartella di lavoro → scarica di nuovo tutto lì.
- [ ] **Step 4–6:** fallire, implementare, verifiche locali, commit.

### Task 8: Riga di comando `pec`

**Files:** Create `crates/cli/src/pec.rs`; Modify `args.rs`, `main.rs`, `README.md`; Test `crates/cli/tests/cli.rs`.

Comandi: `invoice pec list` (nome, attiva sì/no, ultima posizione per la cartella data; mai server né utente se non con `--dettagli`) e `invoice pec fetch <cartella> [--casella NOME] [--riscarica-tutto]`. `fetch` legge le caselle dall'archivio dell'app e le password dal portachiavi, scarica, poi esegue la scansione della cartella; stampa per casella `N nuove, M già presenti, K saltate` oppure il messaggio di errore; codice di uscita 0 se tutte riuscite, 1 se almeno una è fallita. `--riscarica-tutto` chiede conferma sul terminale (`--si` per saltarla). Le password non si passano mai come argomento.

- [ ] **Step 1: prove che falliscono** (con il server finto e `MemorySecrets` attraverso un punto di ingresso di prova): elenco; scaricamento di una casella per nome; casella sconosciuta → errore con i nomi disponibili; una casella fallita e una riuscita → entrambe riportate, uscita 1; `--riscarica-tutto` senza `--si` e senza terminale → rifiutato.
- [ ] **Step 2–4:** fallire, implementare, verifiche locali, commit.

### Task 9: Caselle e scaricamento nel backend dell'app

**Files:** Create `crates/app/src/backend/pec.rs`, `crates/app/tests/pec.rs`; Modify `backend/{mod,dto,settings,error}.rs`, `commands.rs`, `lib.rs`.

**Interfaces — Consumes:** Task 6 e 7. **Produces:** i comandi e gli eventi della tabella del contratto; `Backend::with_secrets(store, Box<dyn Secrets>)` per le prove; `Event::PecProgress`, `Event::PecFinished`.

Regole: uno scaricamento alla volta, su un thread proprio; le caselle attive una dopo l'altra, l'errore di una non ferma le altre. Lo scaricamento usa la cartella di lavoro e l'indice della sessione con cui è partito: se la cartella cambia, si ferma (`interrupted`). Se almeno un file è stato salvato, alla fine parte la scansione esistente (`start_scan`). Avvio automatico: una volta all'apertura della cartella di lavoro all'avvio dell'app, poi ogni `pec_interval` minuti contati dalla fine dell'ultimo scaricamento; con `0` solo all'avvio e a mano. Alla chiusura dell'app lo scaricamento in corso riceve `stop` e si aspetta al più 5 s. `save_mailbox` con `password` la scrive nel portachiavi prima di salvare la casella; se il portachiavi rifiuta, la casella non si salva (`pec_portachiavi`). `test_mailbox` usa la password data oppure, se assente, quella del portachiavi. Il ripristino delle impostazioni toglie anche caselle, progresso e password, e la conferma esistente lo dice.

- [ ] **Step 1: prove che falliscono** (server finto del Task 7 esposto da `invoice-core` dietro `#[doc(hidden)]` o copiato in `tests/common`): `salva_e_rilegge` (il DTO non ha mai la password; `hasPassword` vero); `password_nel_portachiavi_non_nell_archivio` (il file dell'archivio e il log non contengono la stringa); `scarica_e_scandisce` (dopo `fetch_pec`: `PecFinished` con `saved` 3, poi `ScanFinished`, e `list_invoices` dà le tre righe con `fromPec`); `una_casella_fallisce` (le altre scaricano; `problem` solo sulla prima); `uno_alla_volta` (due `fetch_pec` → uno scaricamento); `annulla` (entro 2 s `interrupted`); `cambio_cartella_durante_lo_scaricamento` (nessun file nella cartella nuova); `portachiavi_assente` (`problem` con il messaggio del portachiavi, nessun panico); `intervallo` (con il tempo simulato: `15` → riparte dopo 15 minuti dalla fine, `0` → mai); `avanzamento_non_inonda`; `refetch_all` azzera solo quella casella per quella cartella; `ripristino` toglie caselle e password.
- [ ] **Step 2–4:** fallire, implementare, verifiche locali, commit.

### Task 10: PEC nell'interfaccia

**Files:** Create `components/{PecButton,MailboxesPanel,MailboxForm}.svelte` e le loro prove, `lib/state/pec.svelte.ts`; Modify `Toolbar.svelte`, `SettingsDialog.svelte`, `LegendDialog.svelte`, `types.ts`, `api.ts`, `mock.ts`, `README.md`.

- Barra: pulsante "Scarica dalla PEC" (assente se non ci sono caselle attive); durante lo scaricamento mostra l'avanzamento e diventa "Ferma". Alla fine un avviso che sparisce da solo: `«N nuove fatture scaricate»` (niente avviso se N è 0 e non ci sono problemi); i problemi restano visibili finché non si chiudono, uno per casella: `«<nome casella>: <messaggio>»`.
- Impostazioni, sezione "Caselle PEC": elenco (nome, attiva, pulsanti Modifica, Riscarica tutto, Rimuovi) e "Aggiungi casella". Modulo: nome, server, porta (993), utente, password (campo `type="password"`, `autocomplete="off"`, vuoto in modifica con la nota "lascia vuoto per non cambiarla"), cartella (INBOX), attiva; "Prova connessione" mostra `«Collegamento riuscito: N messaggi»` oppure il messaggio di errore. "Rimuovi" e "Riscarica tutto" chiedono conferma; quella di Rimuovi dice che i file scaricati restano. Sotto l'elenco: "Scarica ogni [15] minuti" con la voce "mai".
- La password non entra mai nello stato dell'app oltre il modulo aperto, e non in `localStorage`.

- [ ] **Step 1: prove che falliscono:** il pulsante c'è solo con caselle attive; clic → `fetchPec`; avanzamento e "Ferma" → `cancelFetch`; avviso con il conteggio; problema per casella; modulo: campi obbligatori, password non precompilata e non inviata se vuota in modifica, prova di connessione riuscita e fallita, conferme; intervallo salvato come `pec_interval`; il mock simula due caselle, una che fallisce.
- [ ] **Step 2–3:** fallire, implementare. **Step 4:** verifiche locali; `VITE_MOCK=1`, screenshot di barra durante lo scaricamento, avviso, pannello delle caselle e modulo, in chiaro e in scuro, guardati. **Step 5:** commit.

### Task 11: Tetto alla memoria della trasformazione (`core`)

Rimasto dalla fase 2 (M-1): un foglio importato che raddoppia una stringa a ogni passo porta l'app a oltre 6 GB in pochi secondi.

**Files:** Modify `crates/core/src/render.rs`, `docs/decisions/xslt-engine.md`; Test `crates/core/tests/render.rs`.

**Requisito:** `render` con `View::Custom` fallisce con `RenderError` (messaggio `«Il foglio di stile produce un documento troppo grande.»`) quando la trasformazione supera 256 MB di memoria o 64 MB di risultato, senza che il processo superi 1 GB di memoria residente. Le viste proprie non cambiano di un byte.

- [ ] **Step 1: prova che fallisce:** `foglio_che_raddoppia` (30 raddoppi di una stringa): errore entro 10 s; il picco di memoria residente del processo di prova, letto prima e dopo, resta sotto 1 GB (la prova gira solo dove la misura è disponibile, su Linux).
- [ ] **Step 2: scegliere come**, in quest'ordine, fermandosi al primo che passa la prova: (a) un limite offerto da `oxslt`; (b) un allocatore che conta, attivo solo sul thread della trasformazione dei fogli importati e che fa fallire la trasformazione in modo pulito; (c) la trasformazione dei fogli importati in un processo figlio con limite di memoria. Decisione e motivo in `docs/decisions/xslt-engine.md`. Se nessuna delle tre passa senza toccare le viste proprie, il task si chiude con la sola decisione scritta e lo stato `BLOCKED`.
- [ ] **Step 3–4:** verifiche locali (comprese le prove "golden"), commit.

### Task 12: Documenti e chiusura

**Files:** Modify `README.md`, `docs/superpowers/specs/2026-12-23-visualizzatore-fatture-design.md`, `THIRD-PARTY-NOTICES.md`, `crates/app/src/backend/settings.rs` (testi), `LegendDialog.svelte` se serve.

- [ ] **Step 1:** README: messaggi `.eml`/`.msg`, caselle PEC (cosa scarica, dove, sola lettura, dove sta la password, come riscaricare), riga di comando `pec`, limiti noti (niente STARTTLS, niente `.zip`, portachiavi su Linux senza servizio dei segreti, parti provate solo su Linux).
- [ ] **Step 2:** spec: stato della fase 3, decisioni prese (identità dell'allegato, eliminazione dei messaggi, riconoscimento con `X-Trasporto`, progresso per UID più alto), e le tre attribuzioni mancanti della fase 2 negli avvisi di terze parti (`alloc-stdlib`, riga SPDX di `tao`, riga "derived from" di `hashlink`).
- [ ] **Step 3:** prova di carico a mano, con i tempi nel rapporto: cartella sintetica con 50.000 fatture di cui 5.000 dentro messaggi; scaricamento di 2.000 buste dal server finto.
- [ ] **Step 4:** tutte le verifiche locali verdi; commit. La CI sui tre sistemi si lancia a mano solo se l'utente lo chiede.

---

## Scostamenti in esecuzione (2026-12-24)

Dove questa sezione e i task sopra non coincidono, vale questa sezione, che descrive il codice com'è.

**Riga di comando.** L'opzione per scegliere la fattura di un messaggio è `--body N`, quella che c'era già, non `--fattura N`. `verify` l'ha guadagnata: senza, controlla tutti i file di fattura del messaggio. `pec fetch` accetta anche `--db`, `pec list` anche una cartella facoltativa e `--dettagli`, e la scansione avviene prima e dopo lo scaricamento.

**Contratto tra motore e interfaccia.**

- `Confirmation` ha anche `alsoGone`: `{ files, invoices, alsoGone }`, così la somma non può nascondere un cambiamento.
- Codici di errore aggiunti: `casella_assente`, `elenco_superato` (il messaggio è cambiato dopo l'ultimo aggiornamento dell'elenco), `pec_non_disponibile`, `pec_cartella_di_lavoro` (`PEC` o la cartella della casella non sono cartelle vere), `pec_in_corso`, `pec`.
- `delete_mailbox` e `reset_settings` restituiscono `{ warning? }`: senza portachiavi la casella si toglie lo stesso e l'avviso dice che la password può esservi rimasta; se il portachiavi rifiuta, di quella casella non si toglie nulla.
- `render_invoice` porta un numero crescente, così un'anteprima superata si abbandona.

**Caselle e scaricamento.**

- La password salvata è legata a server, porta e utente: se cambiano, `save_mailbox` e `test_mailbox` la chiedono di nuovo.
- Ogni scaricamento comincia aggiornando l'elenco (aspetta la scansione in corso o ne avvia una); se non riesce, non scarica nulla.
- Durante uno scaricamento una casella non si può modificare, rimuovere o riscaricare.
- Un messaggio rifiutato si richiede una volta con una nuova connessione, poi conta tra i saltati; dopo cinque di fila non consegnati lo scaricamento si ferma con «non disponibile» e il progresso resta prima del primo dei cinque.

**Client IMAP.** Scritto a mano (`pec/imap.rs` e `pec/response.rs`), senza libreria: `imap` 3 e `imap-codec` erano in alpha, le librerie esaminate offrono anche i comandi vietati, e `imap-proto`, la prima scelta, andava in panico o esauriva lo stack con risposte ostili. Manda solo `LOGIN`, `EXAMINE`, `UID SEARCH`, `UID FETCH` e `LOGOUT`: né `CAPABILITY` né `NOOP`, pur ammessi dai vincoli. Dettagli in `docs/decisions/email-e-pec.md`.

**Tetto alla memoria (Task 11).** Scelta la strada (c): un foglio importato si applica in un processo figlio, l'eseguibile stesso riavviato. Il limite non è un contatore ma un blocco di memoria di dimensione fissa (`region.rs`, con `dlmalloc`) da cui escono tutte le allocazioni del figlio: 256 MiB più 8 volte la fattura fino a 400 MiB, più 64 MiB di stack; pagina al più 64 MB, 20 secondi. L'importazione si controlla allo stesso modo. Un processo in più costa circa 2 ms (`invoice`) e 22 ms (`invoice-app`) per pagina; al più due insieme. Gli errori sono «Il foglio di stile produce un documento troppo grande.» e «Il foglio di stile impiega troppo tempo.». Misure e limiti in `docs/decisions/xslt-engine.md`.

**Interfaccia.** Corretto, con un commit a parte, un difetto che c'era già: il tema «Chiaro» scelto a mano mostrava i colori predefiniti di daisyUI invece di quelli dell'app (`themes: false` in `app.css`).

