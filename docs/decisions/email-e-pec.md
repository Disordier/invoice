# Email e PEC

## Lettura dei messaggi

Deciso il 2026-12-24. Riguarda `crates/core/src/email.rs`.

### Libreria

**`mail-parser` 1.0.6** (Apache-2.0 o MIT, di Stalwart Labs), senza funzionalità facoltative.

| Libreria | Licenza | Ultimo rilascio | Scaricamenti (totali / recenti) | Annidamento e limiti |
|---|---|---|---|---|
| **`mail-parser` 1.0.6** | Apache-2.0 o MIT | 15 dicembre 2026 | 9,5 / 5,7 milioni | senza ricorsione; limiti configurabili su profondità, parti e intestazioni |
| `mailparse` 0.19.0 | 0BSD | 21 novembre 2026 | 19,1 / 4,9 milioni | ricorsiva, con un limite fisso di profondità (100) |

Entrambi i repository sono attivi (ultimo invio a dicembre 2026), con un problema aperto ciascuno il giorno della
scelta.

**Perché `mail-parser`.**

- Dice quando un limite è stato raggiunto (`PartFlags::LIMIT_REACHED`): il programma dà un errore invece di perdere
  allegati in silenzio. Ha anche un limite sul numero di parti.
- La lunghezza di un allegato si conosce prima di decodificarlo, così il tetto di 200 MB si controlla prima di usare
  la memoria.
- Decodifica i nomi RFC 2047 e RFC 2231 e legge la posta rovinata al meglio, senza errori.
- Poche dipendenze, in puro Rust, nessuna libreria di sistema: `encodify`, `hashify`, `memchr`, `simdutf8`.

**Da sapere.** La serie 1.0 è recente (ottobre 2026, sette rilasci in due mesi) e richiede Rust 1.98. È usata solo in
`email.rs`.

Senza la funzionalità `full_encoding` i nomi scritti in codifiche a più byte diverse da UTF-8 (cinesi, giapponesi) non
sono convertiti; per le fatture italiane non serve.

### Che cosa si estrae

- Candidati: le parti con un nome di file che finisce per `.xml`, `.p7m` o `.tsd`, in `Content-Disposition` o in
  `Content-Type; name=`. Se siano fatture lo decide chi chiama.
- I messaggi allegati (`message/rfc822`, `message/global` o nome `.eml`) si aprono, anche se codificati.
- Si apre come `.msg` (vedi sotto) un allegato con nome `.msg` il cui contenuto è un file composto.
- Provengono dalla PEC i file dentro un messaggio allegato di nome `postacert.eml`, quando il messaggio che lo allega ha
  l'intestazione `X-Trasporto`.
- Gli stessi byte compaiono una volta sola.

### Limiti

| Limite | Valore | Errore |
|---|---|---|
| Messaggi uno dentro l'altro, il primo compreso | 5 | `TooDeep` |
| Parti MIME, compresi i contenitori e i messaggi allegati | 1.000 | `TooManyParts` |
| Somma di ciò che si decodifica | 200 MB | `TooLarge` |
| Contenitori annidati in un messaggio (limite della libreria) | 64 | `TooDeep` |
| Intestazioni oltre i limiti della libreria (1 MiB per blocco; in tutto il messaggio 65.536 campi, 262.144 valori) | - | `Malformed` |

Oltre i limiti sulle intestazioni la libreria salta i campi e lo segnala (`PartFlags::HEADER_LIMIT`): un allegato
nominato in uno di quei campi andrebbe perso in silenzio, quindi è un errore.

La dimensione del file è limitata a 100 MB da `read_invoice_file`, con cui va letto il messaggio.

## File .msg

Deciso il 2026-12-24. Riguarda `crates/core/src/msg.rs`.

Un `.msg` di Outlook è un file composto (Compound File Binary) con dentro le proprietà del messaggio (MS-OXMSG).

### Libreria

**`cfb` 0.17.0** (MIT, di M. D. Steele), l'ultima stabile. Legge il contenitore; gli allegati li legge `msg.rs`. Non si
usa una libreria che interpreti tutto il messaggio: servono solo nomi e dati degli allegati, e il resto sarebbe codice
in più esposto a file ostili.

- In puro Rust, nessuna libreria di sistema; dipende da `fnv`, `uuid` e `web-time`.
- Si difende dai file costruiti apposta: catene di settori circolari o ripetute, lunghezze dichiarate false.
- Sa anche scrivere: le prove costruiscono da sé i `.msg`, senza file binari presi da Outlook.

**Manutenzione**, controllata il 2026-12-24 su crates.io e GitHub: la 0.17.0 è del 5 dicembre 2026, dopo la 0.16.0
(ottobre) e la 0.15.0 (settembre); ultimo invio al repository il 20 dicembre 2026, non archiviato. Sette voci aperte:
tre segnalazioni (una sulla scrittura di file malformati, del dicembre 2026; due richieste vecchie, di esempi e di
supporto asincrono) e quattro richieste di modifica. Nessuna riguarda errori nella lettura. Circa 111 milioni di
scaricamenti, 46 recenti.

**Due versioni.** Nell'applicazione c'è già `cfb` 0.14.0, tirata da `infer` (dipendenza di Tauri): ora si compilano
entrambe ed entrambe fanno parte dell'app, con un po' di tempo di compilazione e di dimensione in più e due voci nelle
licenze di terze parti. Non si toccano tra loro. Il programma a riga di comando ha solo la 0.17.0. Restare sulla 0.14.0
per averne una sola vorrebbe dire rinunciare a tre rilasci della libreria che legge file ostili.

### Che cosa si estrae

- Allegati: i contenitori `__attach_version1.0_#NNNNNNNN`; i dati in `__substg1.0_37010102`.
- Nome: quello lungo (`3707`), poi quello corto (`3704`); in UTF-16 (`001F`), poi a 8 bit (`001E`). La tabella codici
  delle stringhe a 8 bit non è indicata: UTF-8 se lo è, altrimenti Windows-1252.
- Un messaggio incorporato (contenitore `__substg1.0_3701000D`) si legge come `.msg` annidato.
- Un allegato con nome `.eml` si legge come `.eml`. Se il nome è `postacert.eml`, i file che contiene provengono dalla
  PEC (qui non si guarda l'intestazione `X-Trasporto`).
- `email_files` sceglie tra `.msg` ed `.eml` dai primi otto byte (`D0 CF 11 E0 A1 B1 1A E1`), non dal nome.
- Un messaggio di Outlook salvato come file e allegato (a un `.msg` o a un `.eml`) si apre: nome che finisce per
  `.msg` e contenuto che comincia con quegli otto byte. Uno che non si riesce ad aprire non nasconde il resto.

### Limiti

Sono quelli dei messaggi `.eml`, contati su tutto l'annidamento: livelli (5, tra `.msg` e `.eml`), parti (1.000: ogni
allegato di un `.msg` e ogni parte MIME di un `.eml` che contiene), ciò che si decodifica (200 MB). In più:

| Limite | Valore | Errore |
|---|---|---|
| Flusso di un nome di allegato | 64 KiB | `Malformed` |
| Flusso dichiarato più lungo del file, o di quanto il file contiene | - | `Malformed` |

## Portachiavi

Deciso il 2026-12-24. Riguarda `crates/core/src/pec/secrets.rs`.

### Libreria

**`keyring` 4.2.0** (MIT o Apache-2.0, di open-source-cooperative), l'ultima stabile, con la funzionalità predefinita
`v1`. La 5.0.0-alpha.1, uscita il giorno della scelta, è un'anteprima e non si usa. È un involucro sottile: il codice
che parla con il sistema sta in `keyring-core` e in una libreria per sistema.

| Sistema | Portachiavi | Libreria usata |
|---|---|---|
| Linux | Secret Service (GNOME Keyring, KWallet) | `zbus-secret-service-keyring-store` 1.0.1, con `secret-service` 5.2.0 e `zbus` |
| Windows | Gestione credenziali | `windows-native-keyring-store` 1.1.0 |
| macOS | Accesso Portachiavi | `apple-native-keyring-store` 1.0.3 |

**Nessuna libreria di sistema in più su Linux.** `zbus` è il protocollo D-Bus scritto in Rust e la sessione con il
servizio è cifrata con le librerie RustCrypto (`crypto-rust`): niente `libdbus` né OpenSSL. La libreria in C
(`dbus-secret-service-keyring-store`) è tra le funzionalità facoltative, che non si accendono.

**Che cosa costa.** `zbus` è asincrono e porta il suo piccolo esecutore (`async-io`, `async-executor` e simili, non
`tokio`); il programma lo usa con chiamate che bloccano. Nell'applicazione c'era già, per Tauri; nel programma a riga di
comando è nuovo. In tutto venti crate nuovi in `Cargo.lock`, tutti MIT o Apache-2.0 (`zbus` solo MIT); `keyring` con
le sue dipendenze, da zero, si compila in circa 12 secondi (18 ottimizzato) su 16 processori.

Si aggiunge `zeroize` (Apache-2.0 o MIT, di RustCrypto, già tra le dipendenze indirette) per cancellare le password
dalla memoria: una sovrascrittura scritta a mano può essere tolta dal compilatore.

**Manutenzione**, controllata il 2026-12-24 su crates.io e GitHub.

| Repository | Versione usata | Ultimo invio | Voci aperte |
|---|---|---|---|
| `keyring-rs` | 4.2.0, 29 agosto 2026 | 24 dicembre 2026 | 3 |
| `keyring-core` | 1.1.0, 20 novembre 2026 | 20 novembre 2026 | 3 |
| `zbus-secret-service-keyring-store` | 1.0.1, 15 agosto 2026 (la 2.0.0 è del 23 dicembre) | 23 dicembre 2026 | 3 |
| `secret-service-rs` | 5.2.0, 29 agosto 2026 | 22 dicembre 2026 | 6 |
| `apple-native-keyring-store` | 1.0.3, 22 novembre 2026 | 24 dicembre 2026 | 3 |
| `windows-native-keyring-store` | 1.1.0, 24 maggio 2026 | 24 dicembre 2026 | 18, quasi tutte su Windows Hello, che non si usa |

Nessuno è archiviato. `keyring` ha circa 4,8 milioni di scaricamenti per la sola 4.2.0.

**Da sapere (Linux).** Il portachiavi si cerca al primo uso: se il servizio dei segreti non c'è, resta «non
disponibile» fino al riavvio del programma (richiesta di modifica 389 di `keyring-rs`). Se il servizio viene riavviato
mentre il programma è aperto, la sessione va persa allo stesso modo (segnalazione 48 di
`zbus-secret-service-keyring-store`).

### Uso

Servizio `invoice-pec`, una voce `casella-<numero>` per casella. I numeri delle caselle non si riusano: una casella
nuova non eredita la password di una tolta. Degli errori del sistema non si tiene il testo, solo se il portachiavi manca
(`Unavailable`) o ha rifiutato (`Refused`).

Il portachiavi vero non si prova in automatico. A mano, in una sessione che ne ha uno:
`cargo test -p invoice-core --test pec_store -- --ignored`.

## Client IMAP

Deciso il 2026-12-24. Riguarda `crates/core/src/pec/imap.rs` (comandi) e `response.rs` (risposte).

**Scritto a mano, senza libreria.** I comandi che servono sono cinque (`LOGIN`, `EXAMINE`, `UID SEARCH`, `UID FETCH`,
`LOGOUT`) e il client non ha modo di mandarne altri: la sola lettura si controlla leggendo un file.

| Libreria | Versione, data | Perché no |
|---|---|---|
| `imap` | 2.4.1 stabile; 3.0.0-alpha.15, 8 febbraio 2025 | la 3 è ferma in alpha da quasi due anni; ha tutti i comandi, anche quelli vietati |
| `async-imap` | 0.12.0, 30 settembre 2026 | asincrona: servirebbe un esecutore; ha tutti i comandi |
| `imap-next` con `imap-codec` | 0.3.4, 18 febbraio 2026; codec 2.0.0-alpha.10 | si appoggia a un codec in alpha |
| `imap-proto` (solo codec) | 0.17.0, 28 settembre 2026 | un server può far cadere il programma, vedi sotto |

La prima scelta era il client a mano sopra `imap-proto`, stabile e molto usato. Provato con risposte ostili:

- `* OK [ALERT]è …`, con una lettera accentata subito dopo la parentesi, manda in panico il codec (`rfc3501/mod.rs`,
  riga 1182), e il messaggio di panico contiene il testo del server;
- un `FETCH` non richiesto con un `BODYSTRUCTURE` di parentesi aperte esaurisce lo stack e chiude il programma.

Le risposte che servono sono poche (stato, `EXISTS`, `SEARCH`, `FETCH`): `response.rs` le legge senza ricorsione e salta
il resto.

### Come si comporta

- Tempi: 20 s per collegarsi, ricerca del nome e TLS compresi; 60 s per ogni lettura. Un comando dura al più cinque
  volte tanto, più 60 s ogni 64 KB ricevuti, e mai più di 10 minuti: anche un server che manda un byte alla volta viene
  lasciato, con un errore di connessione. Chi interrompe non aspetta: lo si chiede ogni secondo anche mentre arriva un
  messaggio (non durante il collegamento, al più 20 s).
- Memoria: 16 MB di risposte per comando; per un messaggio 100 MB più 1 MB. Un letterale oltre il limite non si legge.
- Utente, password e cartella vanno tra virgolette se sono in ASCII stampabile senza `"` e `\`, altrimenti come
  letterale. Un carattere NUL non si può mandare: accesso rifiutato. Il nome della cartella si scrive come si legge, e
  viaggia nell'UTF-7 modificato di RFC 3501.
- `UID SEARCH UID n:*` restituisce sempre l'ultimo messaggio, anche se viene prima di `n`: gli UID già visti si scartano.
- Le risposte non richieste sono ammesse in ogni momento. Una risposta che non si capisce è un errore, tranne che per
  il corpo di un messaggio: allora il messaggio si salta e ci si ricollega.
- Un letterale più lungo di quanto il server manda si riconosce quando l'attesa finisce e l'ultima riga ricevuta è la
  conclusione del comando: il messaggio si salta. Senza quella riga è una caduta della connessione, e il messaggio si
  riprende la volta dopo.
- Se il server rifiuta (`NO` o `BAD`) un messaggio, si riprova una volta con una nuova connessione, controllando che
  `UIDVALIDITY` sia la stessa; al secondo rifiuto il messaggio conta tra i saltati e si va avanti, altrimenti
  bloccherebbe per sempre tutti i seguenti. Se è rifiutata la domanda su un blocco, la si ripete messaggio per
  messaggio. Con «Riscarica tutto» i messaggi saltati si chiedono di nuovo. Al quinto messaggio perso per colpa del
  server (rifiutato, non dato o illeggibile) senza che ne sia arrivato uno in mezzo, il guasto è del server: lo
  scaricamento si ferma con «non disponibile in questo momento» e il progresso resta prima del primo dei cinque. Così
  non si salta tutta la casella e non si rifà l'accesso migliaia di volte. I messaggi che non sono buste, le buste
  troppo grandi e quelle rovinate non contano e non azzerano il conto. Una connessione caduta o un'attesa scaduta
  fermano invece lo scaricamento, che riprende da quel messaggio.
- Un `OK` senza il messaggio chiesto, o senza dire di quale messaggio parla, conta tra i saltati. Può essere un messaggio
  tolto nel frattempo, ma l'utente lo deve sapere.
- Un `NO` a `LOGIN` vuol dire password sbagliata, salvo i codici `UNAVAILABLE`, `ALERT`, `INUSE`, `LIMIT` e `SERVERBUG`:
  con quelli, o se il server chiude con `BYE` senza rispondere, è «non disponibile in questo momento».

Il client in chiaro serve alle prove, con un server finto (`crates/core/tests/common/imap_server.rs`, da includere per
percorso anche negli altri crate). Sta in `pec::testing`, dietro la funzionalità `testing` di `invoice-core`, da accendere
solo in `[dev-dependencies]`: nei programmi distribuiti non c'è.

## TLS

Deciso il 2026-12-24. Riguarda `crates/core/src/pec/connection.rs`.

**`rustls` 0.23.49** (Apache-2.0, ISC o MIT; 11 dicembre 2026) con **`rustls-platform-verifier` 0.7.1** (MIT o
Apache-2.0; 24 settembre 2026), le ultime stabili. Repository attivi a dicembre 2026, non archiviati (93 e 41 voci
aperte).

| Sistema | Chi verifica il certificato | Radici |
|---|---|---|
| Linux | `rustls-webpki` | quelle del sistema (`/etc/ssl` e simili), con `rustls-native-certs` |
| Windows | il sistema (CryptoAPI) | archivio dei certificati di Windows |
| macOS | il sistema (Security.framework) | Portachiavi |

- Non c'è un'opzione per accettare un certificato non valido, né per collegarsi senza TLS.
- TLS 1.2 e 1.3. Un server che offre solo versioni o cifrari più vecchi non si raggiunge (errore di connessione).
- Crittografia: `aws-lc-rs` 1.20.0, quella predefinita di `rustls`. `ring` è stata scartata perché `rustls` la segna come
  superata dalla 0.23.48. Nessuna libreria di sistema. Per compilarla serve un compilatore C, come già per SQLite; su
  Windows x86-64 si usano gli oggetti NASM già pronti (funzionalità `prebuilt-nasm`, accesa da `rustls`), su Windows ARM
  serve `clang-cl`. **Su Windows e macOS non è stata ancora compilata**: prima di un rilascio va fatta una compilazione
  sui tre sistemi.
- Per le prove, `rcgen` 0.14.12 (MIT o Apache-2.0) crea i certificati; è solo una dipendenza di sviluppo.

**Log.** `rustls-platform-verifier` scrive con la libreria `log` gli errori di verifica, e il testo può contenere il
nome del server (succede su Windows). Oggi nessuno raccoglie quei messaggi. Chi aggiungerà un raccoglitore basato su
`log` deve escludere `rustls_platform_verifier`. La funzionalità `logging` di `rustls` è spenta.

## Riconoscimento

Deciso il 2026-12-24. Riguarda `crates/core/src/pec/mod.rs` e `sdi.rs`.

1. Si apre la cartella con `EXAMINE`. Se `UIDVALIDITY` non è quella del progresso si riparte da capo. Si cercano gli UID
   dopo l'ultimo elaborato e si procede in ordine crescente, a blocchi di 50.
2. Di ogni blocco si chiedono dimensione e intestazione `X-Trasporto`. Si scarica solo un messaggio con
   `X-Trasporto: posta-certificata` e non oltre 100 MB. Ricevute, avvisi e posta ordinaria si saltano senza contarli;
   una busta troppo grande conta tra i saltati.
3. Nella busta contano i file che vengono da `postacert.eml`. È una fattura il file che ha il nome nella forma dello SdI,
   `^[A-Za-z]{2}[A-Za-z0-9]{2,28}_[A-Za-z0-9]{1,5}\.(xml|xml\.p7m)$` (estensione maiuscola o minuscola), e che si legge
   come fattura. I suoi metadati sono il file con lo stesso prefisso seguito da `_MT_<1–3 caratteri>.xml`.
4. Una busta senza fatture (ricevute e notifiche dello SdI) non salva nulla. Una busta che non si legge, o con un nome da
   fattura che non si legge come tale, conta una volta tra i saltati; le altre fatture che contiene si salvano.
5. Una fattura già nell'indice, o già incontrata in questo scaricamento, non si riscrive. Lo stesso se il file è già in
   `PEC/<casella>/` ma non ancora nell'indice, come dopo un'interruzione del programma. I metadati si scrivono solo
   insieme alla loro fattura, subito prima.
6. Un file ha il suo nome solo quando è intero e sul disco: prima si chiama `.invoice-<numeri>.tmp`, che la scansione non
   legge. I resti di uno scaricamento caduto si tolgono all'inizio del successivo della stessa casella.
7. `PEC` e `PEC/<casella>` devono essere cartelle vere: con un collegamento (o una giunzione di Windows) i file
   finirebbero fuori dalla cartella di lavoro, dove la scansione non li vede. In quel caso è un errore e non si scarica.
8. Il progresso si salva dopo ogni busta, quando i file sono sul disco (`fsync`); per gli altri messaggi, a gruppi. Se
   intanto la casella è stata tolta o ha cambiato server, utente o cartella non si salva e lo scaricamento si interrompe.
