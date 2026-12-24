invoice: motore, riga di comando e app desktop per visualizzare fatture elettroniche FatturaPA.\
Stato: in sviluppo.\
Licenza: MIT (`LICENSE-MIT`) oppure Apache-2.0 (`LICENSE-APACHE`), a scelta.

## Riga di comando

Per compilare: `cargo build --release`; il programma è `target/release/invoice`.

```
invoice scan <cartella> [--db <file>] [--rebind]
invoice list <cartella> [--db <file>] [--year N] [--month N] [--supplier ID] [--customer ID]
                        [--flagged|--unflagged] [--text "…"] [--limit N] [--offset N] [--json] [--errors]
invoice render <file> [--view semplificata|completa | --xsl <file>] [--body N] [-o <out.html>] [--force]
invoice verify <file> [--body N] [--json] [--strict]
invoice attachments <file> [--body N] [--extract <cartella>] [--json]
invoice pec list [<cartella>] [--dettagli]
invoice pec fetch <cartella> [--db <file>] [--casella NOME] [--riscarica-tutto [--si]]
```

`invoice <comando> --help` descrive le opzioni. I file possono essere `.xml`, `.p7m` o `.tsd`, oppure messaggi `.eml` o `.msg` che ne hanno in allegato: `list` li mostra come `messaggio.eml › allegato.xml`, e `--body N` di `render`, `verify` e `attachments` conta le fatture attraverso tutto il messaggio. In `list --json`, invece, `body` è la posizione nel singolo file: quello di `path` oppure, se c'è `member`, l'allegato con quel nome.

- `scan` aggiorna l'indice della cartella (sottocartelle comprese).
  Se la cartella è stata spostata o rinominata, `--rebind` associa alla nuova posizione l'indice indicato con `--db`, conservando i contrassegni.
- `list` fa la stessa scansione, scrive il riepilogo su stderr e le fatture su stdout, dalla più recente, al massimo 100 (`--limit`).
  Ogni riga riporta data, tipo, numero, cedente, cessionario, segni e file; i segni sono `[F]` firmata, `[M]` marcata, `[P]` da PEC, `[L n/m]` lotto, `[*]` contrassegnata.
  Su stderr c'è anche il totale dei file saltati per errori; con `--errors` sono elencati tutti, con percorso e motivo, anche se letti da una scansione precedente. Restano nell'elenco finché non vengono corretti o tolti dalla cartella. Le cartelle e i nomi di file non accessibili in quella scansione sono elencati a parte.
  Se `--limit` taglia il risultato, stderr dice quante righe sono mostrate su quante corrispondono.
- `--supplier` e `--customer` vogliono la partita IVA con il paese (es. `IT01234567890`), in mancanza il codice fiscale, in mancanza il nome in minuscolo.
- L'indice, se non si usa `--db`, sta nella cartella dei dati dell'utente (`invoice/index-….sqlite`), uno per cartella di lavoro. Anche un indice indicato con `--db` vale per una sola cartella, la prima; un file che non è un indice viene rifiutato e non modificato. Su Windows è la cartella locale (non roaming); su Linux e macOS la cartella `invoice`, se viene creata, è leggibile dal solo utente.
- `render` scrive l'HTML nel file di `-o`, che non viene sovrascritto senza `--force` e non può essere il file di ingresso, oppure su stdout se è rediretto; su un terminale si rifiuta (codice 2). Di un lotto mostra una fattura alla volta (`--body`, a partire da 1).
  Con `--xsl` la pagina viene ripulita: vedi [Foglio di stile proprio](#foglio-di-stile-proprio).
- `verify` su un messaggio controlla tutti i suoi file di fattura, uno per blocco (con `--json`, una lista con il nome in `member`); con `--body N` solo quello che contiene la fattura N. Gli allegati `.xml`, `.p7m` o `.tsd` illeggibili sono segnalati su stderr e, con `--strict`, danno il codice 3, anche se non sono fatture (es. `smime.p7m`).
- `attachments --extract` crea la cartella se manca e non sovrascrive mai: un nome già usato diventa `nome (2).ext`.

### Caselle PEC

`pec` usa le caselle configurate nell'app: **non si configurano da riga di comando**, e le password restano nel portachiavi del sistema (non si passano mai come argomento). Le caselle vengono solo lette, con connessione TLS e certificato verificato.

- `pec list` elenca le caselle con il nome e se sono attive; con la cartella di lavoro anche l'ultima posizione scaricata (il numero dell'ultimo messaggio esaminato). Server, porta, utente e cartella IMAP compaiono solo con `--dettagli`.
- `pec fetch` scarica in `<cartella>/PEC/<nome casella>/` le fatture dei messaggi nuovi di tutte le caselle attive, o della sola `--casella NOME` (anche se non attiva), poi aggiorna l'indice. Per ogni casella scrive `N nuove, M già presenti, K saltate`, oppure l'errore su stderr senza fermare le altre; il codice di uscita è 1 se almeno una non è riuscita.
- `--riscarica-tutto` rilegge tutti i messaggi delle caselle scelte: le fatture che la cartella ha già non vengono duplicate. Chiede conferma sul terminale; `--si` la salta, ed è obbligatorio senza un terminale.
- Ctrl-C interrompe subito: lo scaricamento successivo riprende dai messaggi non ancora esaminati.

### Foglio di stile proprio

Le viste incluse sono due: Semplificata (predefinita) e Completa.
Al loro posto si può usare un qualunque foglio di stile XSLT 1.0, per esempio quello pubblicato dall'Agenzia delle Entrate, che non è incluso nel programma:

```
invoice render fattura.xml --xsl <foglio>.xsl -o fattura.html
```

La pagina prodotta da un foglio proprio viene ripulita prima di essere mostrata o salvata, perché un foglio scritto da altri potrebbe eseguire script o spedire in rete i dati della fattura appena la si apre. Restano testo, titoli, tabelle, elenchi, stili CSS e immagini incorporate (`data:` PNG, JPEG, GIF, BMP). Vengono tolti con quello che contengono solo `script`, `title`, `template`, `noscript`, `iframe`, `frame`, `frameset`, `object`, `embed`, `applet`, `audio`, `video`, `source`, `track`, `canvas`, `input`, `select`, `option`, `textarea`, gli SVG e le formule MathML. Di ogni altro elemento non previsto va via il tag ma resta il testo; al posto di moduli e altri blocchi resta un `<div>`, così i testi vicini non si toccano. Si perdono anche `<link>`, `<meta>`, `<base>`, gli eventi come `onclick`, gli attributi di `<body>` (colori, classi, stile), i collegamenti ad altri indirizzi e le immagini esterne; i collegamenti a un punto della stessa pagina restano, ma nell'anteprima dell'applicazione non funzionano. Se dopo la pulizia non resta testo, o se la pagina supera i limiti (16 MiB, 512 elementi uno dentro l'altro, 64 attributi per elemento, circa un milione di elementi e testi e altrettanti attributi), il comando dà errore. Trasformazione e pulizia hanno una scadenza comune di 20 secondi, controllata a intervalli: passata quella, il comando dà errore. Lo dà anche se il foglio occupa più di 256 MB di memoria, oltre a quella per la fattura, o produce più di 64 MB: per questo viene applicato in un processo separato, che è lo stesso programma riavviato. Gli stessi limiti valgono quando l'applicazione importa un foglio.

### Firme

`verify` controlla l'integrità delle firme CAdES; le firme XAdES sono elencate ma non verificate, e le marche temporali sono riportate senza verifica.

Nota: "valida" indica solo che il documento non è stato modificato dopo la firma. La catena di certificati, la revoca e la scadenza non vengono verificate.

Nota: il nome del firmatario è quello dichiarato nel certificato e non è stato verificato.

### Codici di uscita

| Codice | Significato |
|--------|-------------|
| 0 | operazione riuscita (per `verify`: il file è stato letto, qualunque sia l'esito) |
| 1 | errore durante l'esecuzione |
| 2 | comando o argomenti errati |
| 3 | `verify --strict`: almeno una firma non è `valida` (un file senza firme dà 0), o un allegato del messaggio non è leggibile |
| 70 | errore interno imprevisto |

## App desktop

L'app (`crates/app`, Tauri 2 con interfaccia Svelte) apre una cartella di fatture, le elenca con filtri e ricerca, le mostra nelle viste Semplificata, Completa o con un foglio di stile importato, ne mostra firme e allegati, le stampa, esporta, contrassegna ed elimina (nel cestino). Non ci sono ancora pacchetti di installazione: si compila dai sorgenti.

### Avvio

Servono Rust (stabile, edizione 2024), Node 26 e, su Linux, le librerie di sistema:

```
sudo apt install -y pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev librsvg2-dev libayatana-appindicator3-dev libxdo-dev libssl-dev
```

Tutto il resto si esegue da `crates/app/ui`, dopo un primo `npm ci`:

| Comando | Cosa fa |
|---------|---------|
| `npm run tauri -- dev` | avvia l'app, che si aggiorna a ogni modifica |
| `npm run tauri -- build` | compila `target/release/invoice-app`, che contiene l'interfaccia |
| `npm run check`, `npm test` | controlla e prova l'interfaccia |
| `VITE_MOCK=1 npm run dev` | mostra l'interfaccia nel browser, con fatture inventate e senza motore |

`cargo build`, `clippy` e `test` con `-p invoice-app` o `--workspace` richiedono che l'interfaccia sia già compilata (`npm run build`); senza queste opzioni riguardano solo motore e riga di comando.
Con `VITE_MOCK=1`, `npm run build` scrive in `ui/dist-mock`, che non finisce mai nell'app; per vederla: `VITE_MOCK=1 npx vite preview`.
Aggiungendo `?folderProblem=<messaggio>` all'indirizzo si prova la cartella di lavoro non leggibile; la fattura finta `ROTTA/2026` prova un file non leggibile. Delle due caselle PEC finte la seconda dà sempre un errore; `?mailboxes=none` parte senza caselle, `?pec=stuck` ferma lo scaricamento a metà.

Al primo avvio l'app chiede la cartella delle fatture, sottocartelle comprese; la volta dopo la riapre da sola.

### Impostazioni

Dal pulsante in alto a sinistra (nella schermata iniziale, senza una cartella, in alto a destra): cartella di lavoro, tema (chiaro, scuro, come il sistema), caselle PEC, fogli di stile importati e ripristino delle impostazioni predefinite. In alto a destra la legenda delle icone dell'elenco e le informazioni (versione, licenza, percorso del registro).

- **Caselle PEC**: di ognuna si indicano nome, server IMAP, porta (993), utente, password e cartella (INBOX); «Prova connessione» controlla che funzioni. Le caselle vengono solo lette, con connessione TLS e certificato verificato. La password sta solo nel portachiavi del sistema: non si può rivedere, e va inserita di nuovo se cambiano server, porta o utente.
  - Con almeno una casella attiva, in alto compare «Scarica dalla PEC»; l'app scarica anche da sola, all'avvio e ogni 15 minuti (l'intervallo si cambia, o si sceglie «mai»). Ogni scaricamento comincia aggiornando l'elenco. I file vanno in `PEC/<nome casella>/` dentro la cartella di lavoro.
  - «Riscarica tutto» rilegge tutti i messaggi della casella, senza duplicare le fatture che la cartella ha già. «Rimuovi» toglie la casella e la sua password; i file scaricati restano. Durante uno scaricamento le caselle non si possono modificare, riscaricare o rimuovere.
- Un foglio di stile importato (`.xsl` o `.xslt`, al più 1 MB) viene copiato nei dati dell'app: il file di origine non serve più. La sua pagina viene ripulita come descritto in [Foglio di stile proprio](#foglio-di-stile-proprio). Lo stesso contenuto non si importa due volte; due fogli con lo stesso nome diventano `nome` e `nome (2)`.
- Il ripristino fa dimenticare la cartella di lavoro e le preferenze (vista, zoom, tema, larghezza dei riquadri, intervallo tra gli scaricamenti), e rimuove le caselle PEC con le loro password: i file scaricati restano. La posizione dell'ultima cartella resta memorizzata solo fino all'apertura di un'altra, per portare con sé i contrassegni se è stata spostata. Restano i fogli importati, l'indice e i contrassegni; i file delle fatture non vengono toccati.

### Limiti noti

- Delle firme si controlla solo che il file non sia stato modificato dopo la firma: catena di certificati, revoca e scadenza non sono verificate.
- L'app è provata in modo automatico (motore e interfaccia con un motore finto). Su Windows e macOS la finestra non è stata provata a mano: cestino, «Mostra nella cartella», finestre di scelta dei file e stampa vanno verificati.
- Se l'app non si avvia e la si è lanciata dal desktop di Linux o dal Finder di macOS, il motivo si vede solo lanciandola da un terminale.
- Lo scaricamento dalle caselle PEC è provato con un server finto: caselle vere e portachiavi dei tre sistemi vanno verificati.
- Non ci sono ancora i pacchetti di installazione e gli aggiornamenti automatici.
- I limiti della stampa sono [qui sotto](#stampa).

### Stampa

Si stampa la fattura aperta, o fino a 200 fatture selezionate nell'ordine dell'elenco, nella vista scelta: ognuna comincia da una pagina nuova, con in basso il nome del file e il numero di pagina, che riparte da 1 a ogni fattura. Stampante, copie e orientamento si scelgono nella finestra del sistema. Una stampa troppo grande, o che richiede più di un minuto di preparazione, viene rifiutata: basta selezionare meno fatture.

#### Limiti della stampa

- Il piè di pagina non dice il totale delle pagine della fattura: senza eseguire codice nella pagina non si può calcolare per ogni singola fattura.
- **Su Linux non c'è il piè di pagina**: il motore delle pagine (WebKitGTK 2.52) non disegna né il nome del file né il numero. Inoltre non ripete l'intestazione delle tabelle nelle pagine successive. Una fattura il cui foglio di stile nasconde tutto non produce alcuna pagina.
- Con alcuni fogli di stile importati (un riquadro ad altezza fissa, o in linea, con dentro un elemento flottante più alto), le pagine in più in cui il contenuto trabocca escono senza piè di pagina. Le altre fatture non ne risentono.
- Piè di pagina, salti pagina e isolamento fra le fatture sono verificati stampando in PDF documenti di prova con Chrome 159, lo stesso motore di Windows ma non la finestra dell'app, e con WebKitGTK 2.52. **Windows e macOS non sono stati provati**: lì la finestra «Stampa» resta aperta finché non la si chiude, perché il sistema non dice quando ha finito; su macOS anche il piè di pagina può mancare.
- Su Linux, finché la finestra di stampa del sistema è aperta, l'app non risponde ad altri comandi.
- Con un foglio di stile importato la stampa può differire dall'anteprima: sono ignorate le proprietà `position` e `page` e le regole `@`, tranne `@media` e `@supports` (quindi niente `@font-face` né `@page`); `rem` si riferisce alla dimensione predefinita.
