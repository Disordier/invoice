# Motore XSLT e foglio di stile ministeriale

Deciso il 2026-12-23. Riguarda `crates/core/src/render.rs`.

## Decisione

1. Il motore è **`oxslt` 0.1.3**, in puro Rust, bloccato alla versione esatta in `crates/core/Cargo.toml`.
2. Il foglio ministeriale **non è incluso** nel repository né nel programma: le condizioni del sito ne vietano la
   ridistribuzione. Non ha nemmeno una vista dedicata: chi lo vuole lo scarica e lo usa come foglio personalizzato
   (`View::Custom`, `--xsl`), al pari di qualunque altro foglio XSLT 1.0.

## Foglio ministeriale

Pagina: https://www.fatturapa.gov.it/it/norme-e-regole/documentazione-fattura-elettronica/formato-fatturapa/

File sotto `https://www.fatturapa.gov.it/export/documenti/fatturapa/v1.5/`, scaricati il 2026-12-23
(`Last-Modified` 24 novembre 2026) solo per le prove e poi cancellati:

| File | Per | SHA-256 |
|---|---|---|
| `Foglio_di_stile_fattura_ordinaria_ver1.2.4.xsl` | fatture ordinarie tra privati | `7b0ee0a88fddea01dcbd9b042c13fccf4f2d35c8980bdbfed80938914248b9f8` |
| `Foglio_di_stile_fatturaPA_v1.2.4.xsl` | fatture alla pubblica amministrazione | `802b6c9e5d37f2bc1b0b2b7dc5ca5f22363239cbba49604b36a439e565b402e3` |
| `Foglio_di_stile_VFSM10_v1.0.3.xsl` | fatture semplificate | `3108f40bd7b5ad195b295b88368bd9a2c726c217e13c2ea225d69a78a0291c6c` |

Condizioni d'uso (https://www.fatturapa.gov.it/it/copyright/index.html, letta il 2026-12-23):

> I contenuti delle pagine del sito non possono, né totalmente né in parte, essere copiati, riprodotti, trasferiti,
> caricati, pubblicati o distribuiti in qualsiasi modo senza il preventivo consenso scritto del Sistema di
> Interscambio, fatta salva la possibilità di immagazzinarli nel proprio computer o di stampare estratti delle pagine
> di questo sito unicamente per utilizzo personale.

I fogli non contengono una licenza propria. Per includerli serve il consenso scritto del Sistema di Interscambio.

Ogni foglio vale per un solo tipo di fattura: applicato a un tipo diverso produce una pagina quasi vuota, senza
errore. Chi chiama `render` deve scegliere il foglio secondo il formato della fattura.

Controllo del 2026-12-23 su copie riscaricate (stessi SHA-256): nessuno dei tre usa `disable-output-escaping`, e tutti
dichiarano una sola volta `<xsl:output method="html" />` (riga 6). I divieti descritti in "Limiti applicati ai fogli"
non li toccano. Non usano nemmeno `xsl:comment`, `xsl:processing-instruction`, `xsl:copy`, `xsl:copy-of` o `<script>`.

### Prove con il foglio ufficiale

Nessun test automatico lo usa. I test girano su un foglio sintetico, scritto da zero, con gli stessi costrutti.
Per provarlo a mano: `invoice render <fattura> --xsl <foglio ufficiale> -o pagina.html`.

## Scelta del motore

Requisito: eseguire i fogli ministeriali **senza modificarli**. Il piano prevedeva `xrust` e, in caso di fallimento,
libxslt. `xrust` è stato scartato; prima di passare a libxslt sono stati provati gli altri motori in puro Rust.

| Motore | Fogli ufficiali non modificati | Escape predefinito nell'HTML | Licenza | Librerie di sistema | Manutenzione (crates.io / GitHub) |
|---|---|---|---|---|---|
| **`oxslt` 0.1.3** | sì, 33 su 33 identici a libxslt byte per byte | testo e attributi, salvo i casi in "Limiti applicati ai fogli" | MIT o Apache-2.0 | nessuna | novembre 2026, un autore, 96 download |
| `xrust` 2.5.0 | **no**, non compila | non rilevante | Apache-2.0 | nessuna | dal 2021, attivo, 58.751 download |
| `jits-xslt-core` 1.0.0 | sì, testo identico, spazi diversi | testo e attributi | MIT o Apache-2.0 | nessuna | dicembre 2026, un autore, 15 download |
| `xmloom` 0.1.0 | sì, testo identico, spazi diversi | testo e attributi | MIT | nessuna | dicembre 2026, 26 download |
| `oxixml-xslt` 0.1.3 | sì, testo identico, spazi diversi | testo e attributi | Apache-2.0 | nessuna | da luglio 2026, 855 download |
| libxslt (crate `libxslt` 0.1.5) | sì (motore di riferimento, provato tramite `lxml`) | testo e attributi | MIT | **libxml2 e libxslt** | dal 2018, 23.492 download |

Nessuna licenza GPL, AGPL, LGPL o MPL nelle dipendenze di `oxslt`: `quick-xml` (MIT), `encoding_rs`
((Apache-2.0 o MIT) e BSD-3-Clause), `memchr` (Unlicense o MIT), più le loro minori, già presenti nel progetto.

**Confronto con libxslt.** Riferimento: libxslt 1.1.43 / libxml2 2.14.6, dal pacchetto Python `lxml`. Tre fogli
ufficiali per undici XML: i sei esempi pubblicati su fatturapa.gov.it, quattro fixture del progetto e una con testo
ostile. In più, un foglio di prova con chiavi, ordinamento, numerazione, raggruppamento, `format-number`, ricorsione:
lì `oxslt` differisce solo per l'arrotondamento di `-1234567.895` a due decimali (`,90`, contro `,89` di libxslt; il
valore binario è di poco oltre la metà, quindi `,90` è corretto).

**Perché non `xrust`.** Rifiuta `position( )`, con lo spazio tra le parentesi: è XPath valido ed è nel foglio
ministeriale. Inoltre il valore predefinito di un `xsl:param` non vede i parametri precedenti dello stesso template,
e manca il serializzatore HTML (scrive `<div/>`, che nei browser è un elemento non chiuso).

**Perché `oxslt` tra quelli che funzionano.**

- Riproduce libxslt byte per byte: il comportamento atteso è documentato e verificabile, e passare a libxslt in futuro
  non cambierebbe le pagine.
- Permette di negare ogni accesso ai file (`ResourceLoader::none()`), non scrive file se non richiesto, non ha codice
  di rete, e ha limiti di profondità, stack e tempo. `jits-xslt-core` è altrettanto chiuso ma non ha un limite di
  tempo; `oxixml-xslt` rifiuta `format-number` su un testo non numerico, che in XSLT 1.0 dà `NaN`.
- Nessun codice `unsafe` (`forbid(unsafe_code)`), nessun `build.rs`.

**Perché non libxslt.** Il crate `libxslt` si appoggia a librerie di sistema. Qui non sono installabili, quindi non è
stato compilato. Per un eseguibile autonomo sui tre sistemi andrebbero inclusi e compilati i sorgenti C di libxml2 e
libxslt. Resta l'alternativa se `oxslt` venisse abbandonato.

## Rischi

- **`oxslt` è giovane**: poche settimane di vita, un solo autore, dichiarato "early" dal suo README. Mitigazioni:
  versione esatta, motore usato solo in `render.rs`, comportamento uguale a libxslt. Prima di aggiornarlo, rieseguire
  i test e riprovare a mano i fogli ufficiali.
- **Note di licenza**: `oxslt` riprende parti di libxml2, libxslt e libexslt (MIT). I pacchetti distribuiti devono
  riportare il suo `THIRD-PARTY-NOTICES.md`.
- **Memoria**: il tempo è limitato a 20 secondi, la memoria no. Un foglio personalizzato ostile può consumarne molta.

## Limiti applicati ai fogli

Valgono per tutti i fogli: inclusi nel programma, ministeriali e personalizzati.

- Nessuna lettura di file (`document()`, `xsl:include`, `xsl:import`, DTD esterne), nessuna scrittura, nessuna rete. Un
  foglio personalizzato deve quindi stare in un solo file.
- Output sempre HTML in UTF-8. Senza `xsl:output`, o senza il suo `method`, il risultato è comunque HTML. Un metodo
  diverso (`text`, `xml`, altri) è rifiutato.
- `disable-output-escaping` con un valore diverso da `no` è rifiutato ovunque compaia, anche in template mai usati.

I rifiuti avvengono alla compilazione, sia in `validate_stylesheet` sia in `render`, con un messaggio fisso in italiano.

### Che cosa è garantito sull'escape

**Garantito:** il testo della fattura scritto con `xsl:value-of` nel contenuto di un normale elemento HTML, o nel valore
di un attributo, non può aprire elementi né uscire dall'attributo.

**Non garantito:** l'HTML prodotto può contenere script se il foglio mette dati della fattura in uno di questi punti.
Il mittente della fattura controlla quei dati. Provati con `oxslt` 0.1.3 e accettati da `render`:
`xsl:processing-instruction`, `xsl:comment`, `<script>`, `xsl:copy-of`, `href`. Gli altri seguono dalle stesse regole.

| Costrutto nel foglio | Perché non basta l'escape |
|---|---|
| `xsl:processing-instruction` | il contenuto è scritto così com'è; un `>` la chiude |
| `xsl:comment` | un testo che inizia con `>` chiude subito il commento nei browser |
| dati dentro `<script>` o `<style>` | l'HTML non prevede escape in questi elementi |
| `xsl:copy-of`, `xsl:copy` sui nodi della fattura | un elemento `<script>` nel file viene copiato come elemento |
| dati in `href`, `src` e simili | un indirizzo `javascript:` resta valido |
| dati in attributi come `onclick` o `style` | il valore è interpretato come codice o CSS |

Le ultime due righe e i dati in `<script>` dipendono da HTML, non dal motore. Nessuno dei tre fogli ufficiali controllati contiene
questi costrutti, ma un foglio personalizzato può. Per questo `render` ripulisce il risultato (sotto), e l'HTML va comunque mostrato
**solo in un riquadro isolato (sandbox) con gli script disattivati**, come già richiede il §7 della specifica, qualunque sia il foglio.

### Pulizia del risultato di un foglio personalizzato

Riquadro isolato e CSP non bastano: `<link rel="prerender">` e `<link rel="preconnect">` fanno partire una richiesta comunque,
e l'indirizzo può contenere dati della fattura. Per `View::Custom` il risultato passa quindi per `crates/core/src/sanitize.rs`:

- `html5ever` (MIT o Apache-2.0), un vero parser HTML, legge la pagina; se ne riscrivono solo elementi e attributi di un
  elenco ammesso;
- spariscono **con il loro contenuto** solo `script`, `title`, `template`, `noscript`, `iframe`, `frame`, `frameset`,
  `object`, `embed`, `applet`, `audio`, `video`, `source`, `track`, `canvas`, `input`, `select`, `option`, `textarea` e
  tutto ciò che sta in un vero `<svg>` o `<math>`;
- di ogni altro elemento, anche sconosciuto, va via solo il tag: una fattura non deve mai mostrare meno testo di quello
  scritto dal foglio di stile. Al posto dei blocchi (`form`, `dialog`, `menu`, `hgroup`, `search`, `dir`, `listing`, `xmp`,
  `plaintext`, `noframes`, `noembed`) resta un `<div>`, altrimenti due importi vicini si leggerebbero come uno;
- `href` resta solo se è un'ancora della pagina, `src` solo per immagini `data:` PNG, JPEG, GIF o BMP;
- la pagina comincia con una CSP che nega gli indirizzi richiesti dal CSS, che non viene modificato;
- se non resta testo, `render` dà errore.

Il parser impiega un tempo che cresce con il quadrato della profondità, e poche righe di foglio possono produrre una pagina
enorme. Perciò legge 64 byte alla volta e fra un passo e l'altro si controllano i limiti: 16 MiB letti e altrettanti scritti,
512 livelli, 2^20 nodi, 2^20 attributi (64 per elemento, 16 MiB in tutto) e la scadenza di 20 secondi, comune a
trasformazione e pulizia. Gli attributi si contano tutti, anche quelli scartati: il parser li copia ogni volta che riapre un
elemento di formattazione rimasto aperto. Oltre i limiti, `render` dà errore.
La pagina più grande vista di una fattura vera sta sotto i 200 kB e i 30 livelli.

Il crate `ammonia`, usato all'inizio, è stato tolto: elimina con il testo ogni elemento HTML che ha il nome di uno SVG o
MathML (`<text>`, `<line>`, `<list>`, `<min>`…), non si può configurare diversamente né interrompere. Con lui escono dal
motore anche `cssparser` e `dtoa-short` (MPL-2.0), che restano nell'applicazione attraverso Tauri.

`<html>`, `<head>` e `<body>` si perdono con i loro attributi, e così gli SVG; le ancore restano ma nell'anteprima non
funzionano. Il testo dentro un elemento che per HTML non contiene nulla (`param`, `area`, `col`, `basefont`, `isindex`) si
perde prima: il motore ne scrive solo il tag di apertura.

Le viste Semplificata e Completa non passano di qui: sono scritte da noi e non mettono dati in quei punti.

## Verifica sui tre sistemi

Provato **solo su Linux x86_64**. **Windows e macOS non sono verificati**: il repository non ha ancora un remoto e la CI
non è mai stata eseguita. Al primo push controllare, su `windows-latest` e `macos-latest`:

1. che `cargo test --workspace` compili `oxslt` senza installare nulla (`ci.yml` non è stato modificato);
2. `ricorsione_infinita`: il thread ha 256 MiB di stack e il motore deve fermarsi con un errore, non far cadere il
   processo;
3. `foglio_non_legge_file` e `foglio_non_scrive_file`, che usano percorsi del sistema;
4. a mano, `invoice render --xsl` con il foglio ufficiale.
