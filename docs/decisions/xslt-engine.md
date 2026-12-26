# Motore XSLT e foglio di stile ministeriale

Deciso il 2026-12-23. Riguarda `crates/core/src/render.rs`. Il tetto alla memoria, del 2026-12-24, è in
`crates/core/src/renderer.rs` e `crates/core/src/region.rs`.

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
- **Memoria**: il motore non ha un limite. Per i fogli personalizzati lo mette il programma: vedi "Tetto alla memoria".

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

## Tetto alla memoria di un foglio personalizzato

Un foglio che raddoppia un testo a ogni passo arriva a oltre 6 GB in 5 secondi, ben prima della scadenza. Uno di 800 kB con
14.000 `xsl:attribute-set` che ne usano un altro di 300 attributi arriva a 2,4 GB già alla compilazione, prima che un modello
venga eseguito. Per `View::Custom` e all'importazione valgono quindi:

- **256 MiB di memoria, più una quota per la fattura** (sotto), per tutto ciò che si fa: richiesta, fattura, compilazione,
  trasformazione, pagina; e **64 MiB di pagina**. Oltre: «Il foglio di stile produce un documento troppo grande.» La pulizia
  ha poi i suoi limiti, più bassi;
- **20 secondi**, compilazione compresa. Oltre: «Il foglio di stile impiega troppo tempo.»

**Scelta: il foglio si applica in un processo figlio, che è lo stesso eseguibile riavviato.** Alternative, nell'ordine in cui
sono state provate:

| Strada | Esito |
|---|---|
| (a) limiti di `oxslt` 0.1.3 | **non basta.** `Limits` ha lavoro, tempo, profondità, variabili e stack, ma né memoria né dimensione del risultato. `max_work` conta i byte solo di `concat()`: con 4.194.304 unità (256 MiB) ferma il raddoppio con `concat($s, $s)`, ma quello con due `xsl:value-of` in una variabile, 31 volte, finisce senza errore a 6,3 GB. Inoltre la stessa unità conta i nodi visitati, quindi fermerebbe anche fogli onesti su fatture grandi |
| (b) allocatore che conta, sul thread della trasformazione | **non si può fare in modo pulito.** Un allocatore può solo restituire nullo, e la libreria standard interrompe il processo (provato: `memory allocation of … bytes failed`, SIGABRT), oppure uscire con un panic, che la documentazione di `GlobalAlloc` dichiara comportamento indefinito, anche se in una prova sembra funzionare. Il motore non offre un punto in cui controllare tra un passo e l'altro |
| (c) processo figlio | **scelta.** Un processo può sempre finire, e il sistema ne riprende la memoria |

Come funziona:

- `main` di `invoice` e di `invoice-app` chiama per prima cosa `start_renderer_if_asked`. Con il solo argomento
  `--invoice-renderer` l'eseguibile legge la richiesta dallo standard input, scrive la pagina non ancora pulita o l'errore
  sullo standard output e finisce, senza aprire finestre, registro o archivio. Non c'è un secondo programma da distribuire o
  da trovare, e nessun dato passa dagli argomenti o dal disco.
- L'importazione usa lo stesso processo con una richiesta di sola verifica: il foglio non viene mai compilato nell'app.
- Il limite non usa `setrlimit` né i Job Object di Windows, diversi su ogni sistema. Il figlio, letta la dimensione della
  richiesta, prende dal sistema **un solo blocco di memoria di dimensione fissa**, e da lì in poi `CappedAllocator`,
  l'allocatore globale dei due eseguibili, soddisfa ogni richiesta dentro il blocco. Quella che non ci sta non viene servita:
  il thread resta fermo e un altro thread chiude il processo entro 5 ms. Un figlio senza `CappedAllocator` si rifiuta di
  lavorare. Negli altri processi l'allocatore legge un numero che resta zero e passa la richiesta al sistema.
- Il figlio finisce da sé 1 secondo dopo la scadenza, anche se il motore è fermo in un'operazione che non la controlla, e
  quando si chiude il suo standard input, cioè appena finisce chi lo ha avviato. Finisce di colpo (`_exit`, su Windows
  `TerminateProcess`), senza il codice di uscita delle librerie: quello può chiedere memoria, e su Windows, dove gli altri
  thread a quel punto non ci sono più, aspetterebbe per sempre se uno di loro la stava usando.
- Chi lo ha avviato non si fida: legge al più 64 MiB, dopo altri 2 secondi lo chiude, e lo chiude comunque a risposta ricevuta.
  Se il figlio cade, `render` dà «errore interno del motore XSLT» e il programma prosegue.
- Lavorano al più 2 figli alla volta per processo. Gli altri aspettano il turno, al più 20 secondi: poi «Il foglio di stile
  impiega troppo tempo.» La scadenza del lavoro parte quando comincia il turno.
- `render_unless` rinuncia quando chi ha chiesto la pagina non la vuole più, sia in attesa sia al lavoro. L'app lo usa per
  l'anteprima: una richiesta nuova fa rinunciare alla precedente. Le richieste le numera l'interfaccia, perché i comandi non
  arrivano ai thread nell'ordine in cui sono stati chiamati. Stampa ed esportazione non rinunciano.
- Un programma che non chiama `start_renderer_if_asked` non può usare fogli importati: `render` e l'importazione danno
  errore. Solo con la feature `testing` di `invoice-core`, che nessun programma distribuito ha, il lavoro si fa nel processo
  del chiamante, con il tempo e la dimensione della pagina limitati ma non la memoria: serve alle prove, che non hanno un
  `main` proprio.
- Le viste proprie restano nel processo del chiamante, senza limite di memoria.

### Quanto può occupare il figlio

| Parte | Al più |
|---|---|
| blocco: 256 MiB, più 8 volte la fattura fino a 400 MiB | 656 MiB |
| stack del motore, per i fogli importati | 64 MiB |
| **totale** | **720 MiB (755 MB)** |
| avvio del processo: codice, librerie, stack dei thread che aspettano (misurato, non limitato) | 8 MB `invoice`, 42 MB `invoice-app` |

I 720 MiB valgono **per costruzione**: intestazioni, arrotondamenti e spazi vuoti tra i blocchi stanno dentro il blocco, quindi
un foglio che spreca memoria finisce prima, non occupa di più. Contare i byte richiesti, come nella prima versione, non
bastava: un testo di 8 byte ne occupa 32, e lo stack non era contato. Un foglio di 29 kB con una fattura di 56 MB arrivava a
1.185 MB. Contare i byte occupati non basta ancora, perché ogni allocatore di sistema tiene a modo suo la memoria libera tra
due blocchi in uso.

La quota della fattura non è riservata: il foglio può usare la parte che la fattura non occupa. Con una fattura normale è di
pochi kB, e il limite è quello di 256 MiB; il totale resta comunque quello della tabella.

Dentro il blocco lavora **`dlmalloc` 0.2.14** (MIT o Apache-2.0), l'allocatore che la libreria standard di Rust usa su
WebAssembly. Le sue dipendenze erano già nel progetto. Le sue parti per i singoli sistemi non si usano: la memoria gliela dà
il blocco. Scriverne uno nostro avrebbe voluto dire molto più codice `unsafe`.

Misure su Linux, eseguibili ottimizzati, memoria residente massima del figlio:

| Caso | Memoria | Esito |
|---|---|---|
| tre modi di raddoppiare un testo | 236–268 MB | troppo grande |
| 10.000 `xsl:attribute-set` con 200 kB di testo, 760 kB: uso e importazione | 266 MB | troppo grande |
| entità che diventa 800.000 elementi, 13 kB: uso e importazione | 224 MB | troppo grande |
| stack, testi brevi e testi lunghi insieme, fattura di 56 MB | 720 MB | troppo grande |
| allegato di 99 MB su una riga, copiato dal foglio | 296 MB | pagina |
| allegato di 95 MB in righe di 76 caratteri | 381 MB | pagina |
| fattura di 55 MB di sole righe | 447 MB | pagina |

Le fatture più grandi accettate restano quindi quelle ammesse alla lettura: 100 MB e 4.000.000 di elementi. Lo stack più
piccolo non toglie nulla ai fogli onesti: una ricorsione si ferma prima per il limite di profondità del motore (3.000), con
13 MB occupati in tutto.

Un processo in più costa circa 2 ms per `invoice` e 22 ms per `invoice-app` (che carica le librerie di WebKit), per ogni
fattura mostrata o stampata con un foglio importato.

Limiti che restano:

- un file di milioni di elementi vuoti in pochi MB può superare il blocco anche con un foglio onesto. Nessuna fattura vera è
  fatta così;
- due figli insieme possono occupare il doppio: il limite è di ciascun processo;
- su Windows il blocco si prenota per intero nella memoria virtuale, anche se ne viene occupata solo la parte usata;
- su Windows e macOS il riavvio dell'eseguibile è stato provato solo dalle prove automatiche, non da un pacchetto installato.

Le prove sono in `crates/core/tests/renderer.rs`, che ha un `main` proprio: così è un eseguibile che ospita il motore come gli
altri due, e nessun'altra prova altera la misura (`VmHWM` del processo e, letto ogni millisecondo, dei figli).

## Verifica sui tre sistemi

Le prove automatiche, comprese quelle del processo figlio con il limite di memoria, sono state eseguite il 26 dicembre 2026
su Linux e Windows x86-64 e su macOS ARM (`ubuntu-latest`, `windows-latest`, `macos-latest`) e la CI le ripete a ogni modifica.
**Solo su Linux** si misura la memoria dei figli, si contano quelli al lavoro insieme e si controlla che finiscano con chi li
ha avviati: altrove si controlla solo il risultato. Nelle prove il motore è compilato con le ottimizzazioni (`Cargo.toml`), perché senza è dieci volte più lento e su
una macchina lenta la scadenza arriva prima del limite di memoria. Le prove riguardano:

1. la compilazione di tutto, che su Windows e macOS non chiede di installare librerie;
2. `ricorsione_infinita`: il thread ha 256 MiB di stack e il motore si ferma con un errore, senza far cadere il processo;
3. `foglio_non_legge_file` e `foglio_non_scrive_file`, che usano percorsi del sistema;
4. `crates/core/tests/renderer.rs` e `crates/app/tests/renderer.rs`: l'eseguibile che riavvia sé stesso.

Restano da controllare a mano: su Windows che non compaia una console, su macOS che non compaia una seconda icona nel Dock;
`invoice render --xsl` con il foglio ufficiale.
