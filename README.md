invoice: motore, riga di comando e app desktop per visualizzare fatture elettroniche FatturaPA.\
Stato: in sviluppo.\
Licenza: MIT (`LICENSE-MIT`) oppure Apache-2.0 (`LICENSE-APACHE`), a scelta.

## Installare

I pacchetti si scaricano dalla [pagina dei rilasci](https://github.com/Disordier/invoice/releases). Se la pagina è vuota, non è ancora uscita nessuna versione: l'app si [compila dai sorgenti](#avvio). Nei nomi dei file qui sotto, `<versione>` è il numero della versione, per esempio `0.1.0`.

Oggi i pacchetti **non sono firmati** con un certificato di Microsoft o di Apple: Windows e macOS, alla prima apertura, li bloccano. Il testo di ogni rilascio dice se quella versione è firmata.

**Windows 10 e 11 (64 bit, x64).** Scaricate `Fatture_<versione>_windows_x64-setup.exe` e apritelo. SmartScreen (il controllo di Windows sui programmi scaricati) mostra «PC protetto da Windows»: fate clic su «Ulteriori informazioni», poi su «Esegui comunque». L'app si installa solo per il vostro utente e non chiede la password di amministratore. Se manca WebView2 (il componente di Microsoft che disegna la finestra), il programma di installazione lo scarica: in quel caso serve la rete.

**macOS 11 o successivo (Intel e Apple Silicon).** Scaricate `Fatture_<versione>_macos_universal.dmg`, apritelo, trascinate Fatture in Applicazioni e apritela: macOS la blocca. Andate in Impostazioni di Sistema → Privacy e sicurezza, più in basso fate clic su «Apri comunque» e confermate.

**Linux (64 bit, x64), con Ubuntu 22.04, Debian 12 o versioni più recenti** (da controllare a mano). Ci sono due pacchetti: basta uno.

- Debian e Ubuntu: scaricate `Fatture_<versione>_linux_x64.deb` e, dalla cartella in cui si trova, eseguite `sudo apt install ./Fatture_<versione>_linux_x64.deb`. Poi trovate Fatture nel menu delle applicazioni.
- Senza installazione: scaricate `Fatture_<versione>_linux_x64.AppImage`, rendetela eseguibile con `chmod +x Fatture_<versione>_linux_x64.AppImage` e avviatela. Se non parte, installate il pacchetto `fuse3` oppure avviatela dal terminale aggiungendo `--appimage-extract-and-run`.

**Riga di comando.** È un programma a parte, per chi usa il terminale; l'app non ne ha bisogno. Scaricate `invoice_<versione>_windows_x64.zip`, `invoice_<versione>_macos_universal.tar.gz` oppure `invoice_<versione>_linux_x64.tar.gz` ed estraetelo: dentro ci sono `invoice` (`invoice.exe` su Windows) e le licenze. Non c'è niente da installare. Su macOS la riga di comando non è firmata con un certificato di Apple: se macOS la blocca, aprite il Terminale nella cartella in cui l'avete estratta ed eseguite `xattr -d com.apple.quarantine invoice`.

## Verificare lo scaricamento

Ogni rilascio ha il file `SHA256SUMS.txt`, con le somme di controllo: un numero calcolato dal contenuto di ciascun file. Se il vostro coincide, il file è arrivato intero e uguale a quello pubblicato. Scaricate `SHA256SUMS.txt` nella stessa cartella dei file e, da lì:

- **Windows** (PowerShell): `Get-FileHash .\Fatture_<versione>_windows_x64-setup.exe`, e confrontate il risultato con la riga del file in `SHA256SUMS.txt` (maiuscole e minuscole non contano);
- **macOS**: `shasum -a 256 --ignore-missing -c SHA256SUMS.txt`;
- **Linux**: `sha256sum --ignore-missing -c SHA256SUMS.txt`.

Su macOS e Linux accanto al nome del file deve comparire `OK`.

## Passare a una versione nuova

L'app **non controlla mai da sola** se è uscita una versione nuova e non si aggiorna da sola. Per saperlo, nella finestra «Informazioni» (in alto a destra, dove c'è anche il numero della versione che avete) fate clic su «Versioni e novità»: si apre nel browser la pagina dei rilasci.

Scaricate il file nuovo e installatelo **sopra** la versione che avete, senza disinstallarla: impostazioni, contrassegni, caselle PEC e password restano. L'AppImage si sostituisce con il file nuovo. Su macOS, dopo una versione nuova, il sistema può chiedere di nuovo il permesso di leggere dal portachiavi le password delle caselle PEC.

## Dove stanno i dati e come disinstallare

I dati stanno fuori dal programma, in una cartella di nome `invoice` che app e riga di comando condividono:

| Sistema | Cartella | Come aprirla |
|---|---|---|
| Windows | `%LOCALAPPDATA%\invoice` | incollate il percorso nella barra dell'indirizzo di Esplora file |
| macOS | `~/Library/Application Support/invoice` | nel Finder, menu «Vai» → «Vai alla cartella…» |
| Linux | `~/.local/share/invoice` (se è impostata la variabile `XDG_DATA_HOME`, `$XDG_DATA_HOME/invoice`) | è in una cartella nascosta: nel gestore dei file, di solito Ctrl+H la mostra |

Dentro ci sono le impostazioni, le caselle PEC (senza password) e i fogli di stile importati (`app.sqlite`), gli indici delle cartelle di lavoro con i contrassegni (`index-….sqlite`) e il registro dell'app (`invoice.log` e `invoice.log.1`). Accanto possono esserci file con lo stesso nome che finiscono in `-wal` e `-shm`: fanno parte dei primi. Un indice che avete messo altrove con `--db` resta dove l'avete messo.

Altre tre cose stanno fuori da questa cartella:

- **Le password delle caselle PEC** sono nel portachiavi del sistema, sotto il nome `invoice-pec`, una voce per casella (`casella-1`, `casella-2`, …).
- **Le fatture scaricate dalla PEC** sono nella cartella `PEC/` dentro la vostra cartella di lavoro. Sono file vostri, come le altre fatture.
- **I dati della finestra dell'app** (per esempio il tema scelto) stanno in una cartella di nome `io.github.disordier.invoice`: su Windows in `%LOCALAPPDATA%`, su Linux in `~/.local/share` (o in `$XDG_DATA_HOME`). Su macOS li gestisce il sistema, in cartelle sotto `~/Library`: quali siano di preciso è ancora da controllare sulla prima versione di prova.

### Disinstallare

Nessuna disinstallazione è ancora stata provata: quanto segue è quello che ci aspettiamo, da controllare sulla prima versione di prova.

1. Se volete togliere anche le password, fatelo **prima**, dall'app: «Rimuovi» su ogni casella PEC.
2. Togliete il programma:
   - **Windows:** Impostazioni → App, scegliete Fatture e «Disinstalla». La finestra di disinstallazione può offrire la casella «Cancella i dati dell'applicazione»: dovrebbe riguardare la cartella `io.github.disordier.invoice`, non la cartella `invoice`.
   - **macOS:** trascinate Fatture da Applicazioni nel Cestino.
   - **Linux, `.deb`:** `sudo apt remove fatture`.
   - **Linux, AppImage:** eliminate il file.
   - **Riga di comando:** eliminate la cartella che avete estratto.

La disinstallazione non dovrebbe toccare la cartella `invoice`, le password nel portachiavi e le fatture: così, se reinstallate, ritrovate tutto. Per togliere anche quelli, a mano:

- eliminate la cartella `invoice` della tabella qui sopra (la usa anche la riga di comando) e la cartella `io.github.disordier.invoice` (su macOS i nomi e i posti dei dati della finestra sono ancora da controllare sulla prima versione di prova);
- se non avete rimosso le caselle prima, cancellate le voci dal portachiavi. Su Windows: Gestione credenziali → Credenziali Windows, voci `casella-1.invoice-pec` e simili. Su macOS: Accesso Portachiavi, cercate `invoice-pec`. Su Linux: nel programma delle password (per esempio «Password e chiavi»), voci `keyring:casella-1@invoice-pec` e simili;
- la cartella `PEC/` eliminatela solo se non vi servono più quelle fatture.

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

### Messaggi `.eml` e `.msg`

Le fatture allegate a un messaggio salvato nella cartella di lavoro compaiono nell'elenco come le altre, anche quando il messaggio è una busta PEC (con dentro `postacert.eml`) o ne allega altri. Il messaggio non viene modificato né spacchettato sul disco.

- Una fattura è identificata dal contenuto del suo file: salvata a mano, allegata a un messaggio e scaricata dalla PEC compare **una volta sola**.
- Di un messaggio si leggono gli allegati `.xml`, `.p7m` e `.tsd`; ricevute, notifiche e altri documenti si ignorano. Un allegato che ha il nome di una fattura dello SdI (`IT…_….xml`) e non si riesce a leggere è segnalato tra i file con errori; con un altro nome è ignorato.
- Eliminare una fattura allegata a un messaggio sposta nel cestino **il messaggio intero**: se contiene altre fatture, di cui non c'è un'altra copia, se ne vanno anche quelle. La conferma dice quanti file sono messaggi e quante altre fatture spariscono con loro.
- Limiti: file di al più 100 MB, 5 messaggi uno dentro l'altro, 1.000 parti, 200 MB di allegati decodificati, 8 MB di testo da indicizzare. Gli archivi `.zip` allegati non si aprono.

### Caselle PEC

`pec` usa le caselle configurate nell'app: **non si configurano da riga di comando**, e le password restano nel portachiavi del sistema (non si passano mai come argomento). Le caselle vengono solo lette, con connessione TLS e certificato verificato.

- `pec list` elenca le caselle con il nome e se sono attive; con la cartella di lavoro anche l'ultima posizione scaricata (il numero dell'ultimo messaggio esaminato). Server, porta, utente e cartella IMAP compaiono solo con `--dettagli`.
- `pec fetch` aggiorna l'indice, scarica in `<cartella>/PEC/<nome casella>/` le fatture dei messaggi nuovi di tutte le caselle attive, o della sola `--casella NOME` (anche se non attiva), poi aggiorna di nuovo l'indice. Per ogni casella scrive `N nuove, M già presenti, K saltate`, oppure l'errore su stderr senza fermare le altre; il codice di uscita è 1 se almeno una non è riuscita.
- `--riscarica-tutto` rilegge tutti i messaggi delle caselle scelte: le fatture che la cartella ha già non vengono duplicate. Chiede conferma sul terminale; `--si` la salta, ed è obbligatorio senza un terminale.
- Ctrl-C interrompe subito: lo scaricamento successivo riprende dai messaggi non ancora esaminati.

### Foglio di stile proprio

Le viste incluse sono due: Semplificata (predefinita) e Completa.
Al loro posto si può usare un qualunque foglio di stile XSLT 1.0, per esempio quello pubblicato dall'Agenzia delle Entrate, che non è incluso nel programma:

```
invoice render fattura.xml --xsl <foglio>.xsl -o fattura.html
```

La pagina prodotta da un foglio proprio viene ripulita prima di essere mostrata o salvata, perché un foglio scritto da altri potrebbe eseguire script o spedire in rete i dati della fattura appena la si apre. Restano testo, titoli, tabelle, elenchi, stili CSS e immagini incorporate (`data:` PNG, JPEG, GIF, BMP). Vengono tolti con quello che contengono solo `script`, `title`, `template`, `noscript`, `iframe`, `frame`, `frameset`, `object`, `embed`, `applet`, `audio`, `video`, `source`, `track`, `canvas`, `input`, `select`, `option`, `textarea`, gli SVG e le formule MathML. Di ogni altro elemento non previsto va via il tag ma resta il testo; al posto di moduli e altri blocchi resta un `<div>`, così i testi vicini non si toccano. Si perdono anche `<link>`, `<meta>`, `<base>`, gli eventi come `onclick`, gli attributi di `<body>` (colori, classi, stile), i collegamenti ad altri indirizzi e le immagini esterne; i collegamenti a un punto della stessa pagina restano, ma nell'anteprima dell'applicazione non funzionano. Se dopo la pulizia non resta testo, o se la pagina supera i limiti (16 MiB, 512 elementi uno dentro l'altro, 64 attributi per elemento, circa un milione di elementi e testi e altrettanti attributi), il comando dà errore. Trasformazione e pulizia hanno una scadenza comune di 20 secondi, controllata a intervalli.

Un foglio proprio viene applicato in un processo separato, che è lo stesso programma riavviato, dentro un blocco di memoria di dimensione fissa: 256 MiB, più una quota che cresce con la fattura (8 volte la sua dimensione, al più 400 MiB). Se non gli basta, o se produce più di 64 MB, il comando dà «Il foglio di stile produce un documento troppo grande.»; passato il tempo, «Il foglio di stile impiega troppo tempo.». Gli stessi limiti valgono quando l'applicazione importa un foglio, che così viene rifiutato. Per ogni fattura mostrata o stampata il processo in più costa qualche centesimo di secondo. L'applicazione ne tiene al lavoro al più due (una terza richiesta aspetta, al più 20 secondi) e, cambiando fattura, abbandona l'anteprima superata. Un file con milioni di elementi vuoti può essere rifiutato anche con un foglio ben fatto. Le viste incluse non hanno questi limiti di memoria.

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

L'app (`crates/app`, Tauri 2 con interfaccia Svelte) apre una cartella di fatture, le elenca con filtri e ricerca, le mostra nelle viste Semplificata, Completa o con un foglio di stile importato, ne mostra firme e allegati, le stampa, esporta, contrassegna ed elimina (nel cestino). Per installarla vedi [Installare](#installare); qui sotto c'è come compilarla dai sorgenti.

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

- **Caselle PEC**: vedi [Caselle PEC nell'app](#caselle-pec-nellapp).
- Un foglio di stile importato (`.xsl` o `.xslt`, al più 1 MB) viene copiato nei dati dell'app: il file di origine non serve più. La sua pagina viene ripulita come descritto in [Foglio di stile proprio](#foglio-di-stile-proprio). Lo stesso contenuto non si importa due volte; due fogli con lo stesso nome diventano `nome` e `nome (2)`.
- Il ripristino fa dimenticare la cartella di lavoro e le preferenze (vista, zoom, tema, larghezza dei riquadri, intervallo tra gli scaricamenti), e rimuove le caselle PEC con le loro password: i file scaricati restano. La posizione dell'ultima cartella resta memorizzata solo fino all'apertura di un'altra, per portare con sé i contrassegni se è stata spostata. Restano i fogli importati, l'indice e i contrassegni; i file delle fatture non vengono toccati.

### Caselle PEC nell'app

Di ogni casella si indicano nome, server IMAP, porta (993), utente, password e cartella (INBOX); «Prova connessione» controlla che funzioni. Il nome è anche quello della cartella dei file scaricati.

**Cosa scarica.** Solo le buste di posta certificata (intestazione `X-Trasporto: posta-certificata`) che consegnano una fattura: dentro `postacert.eml`, il file con il nome dello SdI (`.xml` o `.xml.p7m`) e il suo file di metadati (`_MT_`). Ricevute, notifiche dello SdI e posta ordinaria si saltano. Il primo scaricamento percorre tutta la cartella IMAP; i successivi solo i messaggi nuovi. Una fattura che la cartella di lavoro ha già, ovunque sia, non viene salvata di nuovo.

**Dove.** In `PEC/<nome casella>/` dentro la cartella di lavoro. Nessun file viene sovrascritto. `PEC` e la cartella della casella devono essere cartelle vere, non collegamenti.

**Quando.** Con «Scarica dalla PEC», che compare in alto se c'è almeno una casella attiva; all'avvio; e poi ogni 15 minuti (l'intervallo si cambia, o si sceglie «mai»). Tutto questo **solo mentre l'app è aperta**: non c'è un servizio in background. Ogni scaricamento comincia aggiornando l'elenco; se l'aggiornamento non riesce, non scarica nulla. Si può fermare, e riprende da dove era arrivato.

**La casella non viene mai modificata.** Gli unici comandi IMAP che il programma sa mandare sono `LOGIN`, `EXAMINE` (apertura in sola lettura), `UID SEARCH`, `UID FETCH` con `BODY.PEEK` e `LOGOUT`: nessun messaggio viene spostato, eliminato o segnato come letto. La connessione è solo TLS, con certificato verificato; non c'è un'opzione per accettarne uno non valido.

**La password** sta solo nel portachiavi del sistema: Gestione credenziali su Windows, Accesso Portachiavi su macOS, Secret Service (GNOME Keyring, KWallet) su Linux. Non si può rivedere. È legata a server, porta e utente: se uno cambia va inserita di nuovo. **Su Linux senza un servizio Secret Service le caselle non possono conservare la password** (non si salvano); se il servizio viene avviato, o riavviato, mentre l'app è aperta, va riavviata l'app.

**Riscarica tutto** dimentica fino a dove era arrivata la casella, per la cartella di lavoro aperta, e rilegge tutti i messaggi. Le fatture che la cartella ha già non vengono duplicate; quelle eliminate possono tornare. Si riparte dal primo messaggio anche cambiando server, utente o cartella IMAP della casella, e in una cartella di lavoro in cui non si è mai scaricato.

**Se un messaggio non si legge.** Se il server lo rifiuta, si riprova una volta con una nuova connessione; poi il messaggio conta tra i saltati e si va avanti (un nuovo tentativo si fa con «Riscarica tutto»). Contano tra i saltati anche le buste oltre 100 MB o rovinate. Quanti sono lo dicono l'app, con un avviso per ogni casella che resta finché non lo si chiude o non si avvia «Riscarica tutto» e somma quelli degli scaricamenti successivi, e `invoice pec fetch`, con «saltate» nel riepilogo. Se il server non consegna cinque messaggi senza che nel frattempo arrivi nemmeno una busta PEC (la posta ordinaria, le ricevute e le buste rovinate o troppo grandi non azzerano il conto), la casella risulta «non disponibile in questo momento» e lo scaricamento successivo riparte dal primo di quei cinque. Un errore di una casella non ferma le altre.

Limite noto: se uno scaricamento termina con un errore dopo aver già passato oltre una busta rovinata o troppo grande, si vede solo l'errore e quella busta non viene contata tra i saltati; «Riscarica tutto» la riprova.

«Rimuovi» toglie la casella e la sua password; i file scaricati restano. Se il portachiavi non è disponibile la casella si toglie lo stesso, con l'avviso che la password può esservi rimasta. Durante uno scaricamento le caselle non si possono modificare, riscaricare o rimuovere.

### Limiti noti

- Delle firme si controlla solo che il file non sia stato modificato dopo la firma: catena di certificati, revoca e scadenza non sono verificate.
- Se l'app non si avvia e la si è lanciata dal desktop di Linux o dal Finder di macOS, il motivo si vede solo lanciandola da un terminale.
- Caselle PEC: solo IMAP su TLS (porta 993 o altra con TLS immediato); **STARTTLS sulla porta 143 non c'è**. Si configurano solo dall'app.
- Gli archivi `.zip` allegati ai messaggi non si aprono.
- Un messaggio che non arriva entro 10 minuti ferma la sua casella a ogni scaricamento. Alcuni server rispondono a una password sbagliata come se fossero momentaneamente fuori servizio: l'errore allora è «non disponibile».
- Non lanciare `invoice pec fetch` mentre l'app sta scaricando la stessa casella.
- Su Linux le password delle caselle richiedono un servizio Secret Service.
- Non ci sono aggiornamenti automatici: vedi [Passare a una versione nuova](#passare-a-una-versione-nuova).
- I limiti della stampa sono [qui sotto](#stampa).

### Cosa non è stato provato

Le prove automatiche (motore, riga di comando, app e interfaccia, compresi messaggi `.eml` e `.msg`, caselle PEC e limite di memoria per i fogli importati) sono state eseguite su Linux, Windows e macOS, e si ripetono a ogni modifica. **Solo su Linux** si misura la memoria dei processi figli, si contano i processi figli e si controlla che finiscano con chi li ha avviati; altrove si controlla solo il risultato. Sempre solo su Linux si fanno le prove di carico. Alcune prove su collegamenti e permessi dei file non si fanno su Windows. Tutte le prove usano dati inventati, un server IMAP finto, un portachiavi e un cestino finti, e l'interfaccia con un motore finto. Non sono stati provati:

- la finestra dell'app su Windows e macOS, a mano: cestino, «Mostra nella cartella», finestre di scelta dei file e stampa;
- messaggi e caselle PEC a mano, nell'app vera, su **Windows e macOS**;
- un server PEC vero;
- i portachiavi veri dei tre sistemi;
- il cestino di sistema con i messaggi;
- un `.msg` salvato da un Outlook vero (le prove se li costruiscono);
- le nuove schermate in una finestra vera dell'app, e con un lettore di schermo.

Da controllare a mano, su ciascun sistema salvo dove indicato:

- [ ] compilare e avviare l'app e `invoice` su Windows e macOS;
- [ ] aprire una cartella con un `.eml` e un `.msg` salvati da Outlook, con fatture in allegato; aprirle, «Mostra nella cartella», eliminarne una e ritrovare il messaggio nel cestino;
- [ ] aggiungere una casella PEC vera, «Prova connessione», scaricare; controllare sul sito del gestore che nessun messaggio risulti letto o spostato;
- [ ] password nel portachiavi: chiudere e riaprire l'app e scaricare di nuovo; portachiavi bloccato; casella rimossa (la voce `invoice-pec` sparisce); su Linux, senza Secret Service. In una sessione con un portachiavi: `cargo test -p invoice-core --test pec_store -- --ignored`;
- [ ] password sbagliata, rete staccata a metà, «Ferma», chiusura dell'app durante uno scaricamento;
- [ ] con un foglio importato, una fattura normale si vede, senza finestre di console (Windows) né una seconda icona nel Dock o perdita del primo piano (macOS, anche con l'app scaricata da internet);
- [ ] un foglio che raddoppia un testo dà «troppo grande», e il processo figlio resta sotto 1 GB (Gestione attività, Monitoraggio Attività);
- [ ] una fattura con un allegato di circa 90 MB si vede con un foglio importato;
- [ ] solo Windows: con un foglio importato, una pagina di decine di MB arriva intera; importare un foglio buono e uno sbagliato; un foglio che non finisce mai dà «impiega troppo tempo»; nel Visualizzatore eventi non compare nessun arresto anomalo del processo figlio;
- [ ] con un foglio che non finisce mai, cambiare in fretta fattura: al più due processi figli, e i vecchi spariscono;
- [ ] chiudere l'app (anche da Gestione attività) durante una trasformazione lenta, una decina di volte: entro circa 22 secondi non resta nessun processo con `--invoice-renderer`;
- [ ] solo Windows: con un file di paging piccolo e fisso, due anteprime o stampe insieme; al peggio compare un errore in italiano;
- [ ] solo macOS: esportare in HTML su una condivisione di rete;
- [ ] cestino, «Mostra nella cartella», finestre di scelta dei file e stampa (vedi sotto).

#### Pacchetti

L'installer per Windows e il file `.dmg` per macOS sono stati solo costruiti: **nessuno li ha mai aperti**. Da controllare a mano sulla prima versione di prova (`rc`), sui tre sistemi:

- [ ] installare e avviare l'app seguendo solo il testo del rilascio, con ogni pacchetto (installer di Windows, `.dmg`, `.deb`, AppImage), e controllare le somme con i comandi indicati;
- [ ] con l'app installata, rifare le voci dell'elenco qui sopra;
- [ ] con ogni pacchetto, un foglio di stile importato funziona (il processo separato parte anche dall'app installata);
- [ ] installare una seconda `rc` sopra la prima: impostazioni, indice, contrassegni, caselle e password intatti;
- [ ] Linux: installare la versione finale sopra una `rc` con il `.deb`. Il sistema considera `0.1.0` più vecchia di `0.1.0-rc.1`: vedere cosa chiede `apt`;
- [ ] disinstallare: la cartella `invoice`, le password e `PEC/` restano; poi si tolgono come dice [Disinstallare](#disinstallare);
- [ ] Windows: cosa toglie la disinstallazione, con e senza «Cancella i dati dell'applicazione»;
- [ ] macOS: cosa resta sotto `~/Library` dopo aver messo l'app nel Cestino, e dove sono i dati della finestra;
- [ ] il pulsante «Versioni e novità» apre il browser con ogni pacchetto, soprattutto con l'AppImage;
- [ ] l'AppImage parte con un doppio clic su Ubuntu 22.04 o Debian 12 appena installati;
- [ ] macOS: il comando `xattr -d com.apple.quarantine invoice` sblocca davvero la riga di comando scaricata.

### Stampa

Si stampa la fattura aperta, o fino a 200 fatture selezionate nell'ordine dell'elenco, nella vista scelta: ognuna comincia da una pagina nuova, con in basso il nome del file e il numero di pagina, che riparte da 1 a ogni fattura. Stampante, copie e orientamento si scelgono nella finestra del sistema. Una stampa troppo grande, o che richiede più di un minuto di preparazione, viene rifiutata: basta selezionare meno fatture.

#### Limiti della stampa

- Il piè di pagina non dice il totale delle pagine della fattura: senza eseguire codice nella pagina non si può calcolare per ogni singola fattura.
- **Su Linux non c'è il piè di pagina**: il motore delle pagine (WebKitGTK 2.52) non disegna né il nome del file né il numero. Inoltre non ripete l'intestazione delle tabelle nelle pagine successive. Una fattura il cui foglio di stile nasconde tutto non produce alcuna pagina.
- Con alcuni fogli di stile importati (un riquadro ad altezza fissa, o in linea, con dentro un elemento flottante più alto), le pagine in più in cui il contenuto trabocca escono senza piè di pagina. Le altre fatture non ne risentono.
- Piè di pagina, salti pagina e isolamento fra le fatture sono verificati stampando in PDF documenti di prova con Chrome 159, lo stesso motore di Windows ma non la finestra dell'app, e con WebKitGTK 2.52. **Windows e macOS non sono stati provati**: lì la finestra «Stampa» resta aperta finché non la si chiude, perché il sistema non dice quando ha finito; su macOS anche il piè di pagina può mancare.
- Su Linux, finché la finestra di stampa del sistema è aperta, l'app non risponde ad altri comandi.
- Con un foglio di stile importato la stampa può differire dall'anteprima: sono ignorate le proprietà `position` e `page` e le regole `@`, tranne `@media` e `@supports` (quindi niente `@font-face` né `@page`); `rem` si riferisce alla dimensione predefinita.
