# Fase 4 — Pacchetti, rilasci e aggiornamenti

Design di dettaglio del punto 8 di
`2026-12-23-visualizzatore-fatture-design.md` (§5.8, §9, §10, §11), che resta
il documento di riferimento per tutto il resto.

## 1. Scopo e motivo

Oggi l'app si prova solo compilandola. Chi non sviluppa non può installarla,
e chi la installasse non saprebbe mai che ne esiste una versione nuova. La
fase 4 porta l'app a chi la usa: un file da scaricare e installare per
ciascun sistema, pubblicato su GitHub, e un'app che si accorge da sola delle
nuove versioni e le installa dopo un sì.

È anche la prima volta che il codice della fase 3 (messaggi, PEC, processo
separato per i fogli di stile) viene compilato ed eseguito su Windows e
macOS: ci si aspettano correzioni, e fanno parte della fase.

## 2. Obiettivi

1. Un rilascio si produce con un solo gesto (un'etichetta di versione) e
   contiene i pacchetti per i tre sistemi, la riga di comando, le somme di
   controllo e il file che descrive l'aggiornamento.
2. L'app installata controlla le nuove versioni, lo dice, e su conferma
   scarica, verifica, installa e si riavvia.
3. Un aggiornamento manomesso o incompleto non viene mai installato.
4. Senza certificati di Apple e Microsoft i pacchetti escono lo stesso, e
   chi li scarica legge prima cosa lo aspetta all'apertura.
5. Quando i certificati arriveranno, basterà aggiungere dei segreti al
   repository, senza riprogettare.
6. La fase 3 risulta compilata, provata in automatico e provata a mano
   (lista del `README.md`) su Windows e macOS.

## 3. Fuori dallo scopo

- Comprare o procurare i certificati di firma.
- Negozi di applicazioni (Microsoft Store, Mac App Store, Flathub, Snap).
- Pacchetti `.msi`, `.rpm`, Windows su ARM come build nativa, Linux su ARM.
- Associazione dei tipi di file (aprire una fattura con un doppio clic dal
  gestore dei file): è una funzione nuova, da decidere a parte.
- Canali di aggiornamento (beta/stabile), aggiornamenti silenziosi, ritorno
  alla versione precedente.
- Raccolta di dati d'uso o segnalazioni automatiche di errore.
- I difetti minori rinviati dalla fase 3 (elenco nel `README.md` e nel
  registro di quella fase), salvo quelli che impediscono di impacchettare o
  che emergono dalle prove sui sistemi veri. Avranno un piano proprio
  *(decisione del progettista)*.

## 4. Da evitare a ogni costo

- Un'app che installa qualcosa senza che l'utente l'abbia chiesto in quel
  momento.
- Un aggiornamento accettato senza verifica della firma, o un'opzione per
  saltarla.
- Chiavi private, password o certificati nel repository, nei registri delle
  Action o nei pacchetti.
- Un rilascio che gli utenti ricevono come aggiornamento prima che qualcuno
  l'abbia provato.
- Un aggiornamento che parte mentre l'app sta scaricando dalla PEC,
  aggiornando l'elenco, stampando o esportando.
- Una pagina di rilascio che fa credere che i pacchetti siano firmati quando
  non lo sono.

## 5. Vincoli

- Valgono tutti i vincoli del progetto: nessun riferimento al programma
  originale o al suo fornitore; fatture reali mai nel repository, nei
  registri, nei pacchetti; password PEC solo nel portachiavi.
- Sul computer di sviluppo il registro npm non è raggiungibile: la fase non
  aggiunge pacchetti npm. Le librerie Rust nuove si possono aggiungere.
- Le Action sono gratuite solo sulle macchine standard dei repository
  pubblici: nessuna macchina "larger" o a pagamento.
- Ogni dipendenza nuova entra in `THIRD-PARTY-NOTICES.md` con licenza
  compatibile (MIT/Apache-2.0 o equivalenti permissive).
- Nome dell'app "Fatture", identificativo `io.github.disordier.invoice`,
  licenza MIT OR Apache-2.0. Dal primo rilascio l'identificativo non si
  cambia più: è il nome con cui i sistemi riconoscono l'app (installazione,
  aggiornamenti, permessi del portachiavi su macOS).
- Impostazioni e indice restano dove sono oggi: la cartella `invoice` nella
  cartella dati dell'utente (`crates/core/src/location.rs`), condivisa con
  la riga di comando; le password restano nel portachiavi sotto
  `invoice-pec`. Non si spostano *(decisione del progettista: spostarle non
  porta nulla all'utente)*.
- Disinstallare non tocca mai dati, indice, password né i file scaricati
  dalla PEC. Il `README.md` dice dove sono e come toglierli a mano.

## 6. Strade considerate

**A. Impacchettatore e aggiornatore di Tauri, rilasci su GitHub (scelta).**
Tauri produce già gli installer dei tre sistemi e ha un aggiornatore che
verifica ogni pacchetto con una chiave nostra, gratuita e indipendente dai
certificati di Apple e Microsoft. Il file che descrive l'ultima versione sta
tra i file del rilascio su GitHub: non serve un server. Costo: su Linux si
aggiorna da solo solo il formato AppImage.

**B. Solo avviso, nessuna installazione automatica.** L'app chiede a GitHub
qual è l'ultimo rilascio e apre la pagina di scaricamento. È più semplice e
non richiede chiavi, ma l'utente deve reinstallare a mano ogni volta e la
verifica del pacchetto resta affidata a lui. Si usa questa strada solo dove
A non arriva (pacchetto `.deb`).

**C. Gestori di pacchetti dei sistemi (winget, Homebrew, repository apt).**
Aggiornano bene, ma sono tre canali da mantenere, con tempi di approvazione
di terzi, e l'utente tipico di quest'app non li usa. Si potranno aggiungere
dopo, sopra i rilasci di A.

Scelta: **A**, con B come ripiego sul `.deb`. L'utente ha approvato la
proposta in questa forma il 25/12/2026.

## 7. Cosa si pubblica

Per ogni versione, un rilascio GitHub con:

| Sistema | File | Si aggiorna da solo |
|---|---|---|
| Windows 10/11, x64 | installer `.exe` (NSIS), per utente, senza diritti di amministratore | sì |
| macOS 11+, Intel e Apple Silicon | `.dmg` universale | sì |
| Linux x64 | AppImage | sì |
| Linux x64 | `.deb` | no: avvisa e apre la pagina del rilascio |
| tutti | riga di comando `invoice`, un archivio per sistema (`.zip` su Windows, `.tar.gz` altrove) con le licenze | no |
| — | `SHA256SUMS.txt` di tutti i file | — |
| — | `latest.json` e le firme, per l'aggiornatore | — |

Decisioni del progettista, tutte modificabili:

- **Windows: solo NSIS, niente `.msi`.** L'installer per utente non chiede
  l'amministratore e l'aggiornamento parte senza richieste di elevazione.
  Il `.msi` serve a chi distribuisce in rete aziendale: non è il nostro caso.
- **WebView2:** se manca (Windows 10 non aggiornato) l'installer lo scarica.
  Serve la rete durante l'installazione; il pacchetto resta piccolo.
- **macOS universale** invece di due file: chi scarica non deve sapere che
  processore ha.
- **Linux:** l'AppImage deve partire su Ubuntu 22.04 e Debian 12 o più
  recenti; si costruisce sulla macchina Linux più vecchia disponibile.
- Ogni pacchetto contiene `LICENSE-MIT`, `LICENSE-APACHE` e
  `THIRD-PARTY-NOTICES.md` (già visibili dalla finestra "Informazioni").

## 8. Versioni e rilasci

- **Una sola fonte per il numero di versione:** `version` in `Cargo.toml`
  del workspace. L'app, la riga di comando e i pacchetti lo prendono da lì.
- **Un rilascio nasce da un'etichetta `vX.Y.Z`** uguale a quel numero. Se
  non coincidono, la Action si ferma prima di costruire. Vale alla lettera
  anche per le versioni di prova: per l'etichetta `v0.1.0-rc.1` il numero in
  `Cargo.toml` è `0.1.0-rc.1`, con un commit che lo cambia.
- **La Action di rilascio**, sulle tre macchine standard:
  1. rifà tutte le verifiche (formattazione, analisi statica, prove di
     motore, riga di comando, app e interfaccia, note di terze parti);
  2. costruisce i pacchetti e li firma con la chiave degli aggiornamenti;
  3. crea il rilascio **come bozza**, con i file della tabella e un testo
     che comincia dicendo se i pacchetti sono firmati oppure no e cosa fare
     all'apertura.
- **La bozza la pubblica una persona**, dopo aver installato e aperto i
  pacchetti. Finché è bozza, nessuna app installata la vede.
- **Versioni di prova:** un'etichetta `vX.Y.Z-rc.N` produce un rilascio
  marcato "pre-release". L'aggiornatore guarda solo l'ultimo rilascio
  stabile, quindi le versioni di prova non arrivano a nessuno.
- **Prima versione pubblica:** `0.1.0`. Prima di lei, almeno una
  `0.1.0-rc.1` per le prove a mano del §11.
- **Verifiche a ogni invio:** ora che le Action sono gratuite, le verifiche
  tornano a partire a ogni invio su `main` e a ogni pull request, sui tre
  sistemi; resta l'avvio a mano *(decisione del progettista: è il modo più
  economico di sapere subito se qualcosa si rompe su Windows o macOS)*.

## 9. Aggiornamenti nell'app

### 9.1 Comportamento

- **Quando controlla:** una volta per avvio, dopo che la finestra è
  comparsa, se l'impostazione "Controlla gli aggiornamenti all'avvio" è
  attiva (lo è in partenza); e quando l'utente preme "Controlla ora" nella
  finestra "Informazioni". Mai a intervalli.
- **Cosa contatta:** solo i server di GitHub (`github.com` e i domini da
  cui GitHub fa scaricare i file dei rilasci), per leggere `latest.json` e
  poi il pacchetto. Non invia nulla dell'utente. Usa il proxy di sistema.
  `README.md` e l'impostazione dicono "GitHub", con l'elenco dei domini nel
  `README.md` per chi sta dietro un filtro.
- **Se c'è una versione più nuova:** un avviso non bloccante con il numero
  di versione, un collegamento alle note del rilascio e due azioni:
  "Installa e riavvia" e "Più tardi". "Più tardi" vale fino al prossimo
  avvio. Mai una versione più vecchia o uguale.
- **Installazione:** scarica mostrando l'avanzamento, verifica la firma,
  installa, riavvia l'app. Si può annullare finché scarica.
- **Mentre scarica, l'app si usa normalmente.** Lo scaricamento
  dell'aggiornamento non blocca nulla.
- **Non installa se l'app è occupata.** "Occupata" significa: scaricamento
  PEC, aggiornamento dell'elenco, stampa, esportazione, eliminazione o
  importazione di un foglio di stile in corso. Il controllo si fa nel
  momento in cui si deve installare, non quando si preme il pulsante:
  - app libera a scaricamento finito: installa e riavvia subito;
  - app occupata: l'avviso diventa «Aggiornamento pronto» con "Riavvia e
    installa", disattivato finché l'app è occupata e con il motivo; lo
    preme l'utente, non parte da solo.
- **Durante l'installazione** (pochi secondi) una finestra modale impedisce
  di avviare altro, e lo scaricamento PEC a intervalli non parte.
- **Dove non può installare** (pacchetto `.deb`, o cartella dell'app non
  scrivibile): l'avviso offre "Apri la pagina del rilascio" al posto di
  "Installa e riavvia".
- **Errori:**
  - controllo all'avvio fallito (rete assente, GitHub irraggiungibile):
    silenzio;
  - controllo chiesto dall'utente fallito: «Non è stato possibile
    controllare gli aggiornamenti.» con il motivo in parole semplici;
  - nessuna novità, su richiesta: «L'app è aggiornata.»;
  - firma non valida: «L'aggiornamento scaricato non è autentico e non è
    stato installato.»; il file viene scartato;
  - scaricamento interrotto: «Scaricamento dell'aggiornamento non
    riuscito.» con "Riprova".
- **Ripristino delle impostazioni:** riporta il controllo all'avvio ad
  attivo.

### 9.2 Come è fatto

- La logica sta nel motore dell'app (Rust), dietro due o tre comandi propri
  (controlla, installa, annulla) e un evento di avanzamento, come per PEC e
  scansione. L'interfaccia non parla con l'aggiornatore di Tauri e non si
  aggiungono pacchetti npm.
- Il modulo `backend` resta libero da Tauri: l'aggiornatore vero sta dietro
  un'interfaccia sostituibile, come già il portachiavi (`Secrets`), così le
  prove usano un aggiornatore finto e mai la rete.
- Nei binari distribuiti non esiste modo di cambiare l'indirizzo da cui si
  leggono gli aggiornamenti né di spegnere la verifica: né variabili
  d'ambiente né opzioni.
- Nuova impostazione `check_updates` (sì/no, in partenza sì) nello `Store`.
- La riga di comando non si aggiorna da sola e non contatta nessuno.

### 9.3 La chiave degli aggiornamenti

- Una coppia di chiavi creata una volta sola. La parte pubblica sta nella
  configurazione dell'app; la parte privata e la sua password stanno solo
  nei segreti del repository GitHub e in una copia custodita dall'utente
  (gestore di password).
- **Se la chiave privata si perde, le app già installate non possono più
  aggiornarsi da sole**: andrebbero reinstallate a mano con una chiave
  nuova. Per questo la copia dell'utente è obbligatoria e la creazione
  avviene sul suo computer, con lui presente.
- Se la chiave viene sottratta, chi la possiede e riesce anche a pubblicare
  nel repository può distribuire un aggiornamento malevolo: l'accesso al
  repository resta la prima difesa (autenticazione a due fattori
  sull'account GitHub).

## 10. Firma del codice

Stato di partenza: nessun certificato.

- **Windows, senza firma:** SmartScreen mostra "PC protetto da Windows";
  si prosegue con "Ulteriori informazioni → Esegui comunque".
- **macOS, senza firma Apple:** l'app riceve una firma locale ("ad hoc"),
  necessaria perché parta su Apple Silicon. Al primo avvio macOS la blocca;
  si sblocca da Impostazioni di Sistema → Privacy e sicurezza → "Apri
  comunque". A ogni aggiornamento il portachiavi può richiedere di nuovo il
  permesso per le password PEC, perché senza un'identità Apple stabile
  l'app nuova non è riconosciuta come la stessa.
- **Linux:** nessuna firma di sistema; valgono le somme di controllo.

Il testo di ogni rilascio e il `README.md` riportano questi passi.

Predisposizione: la Action di rilascio legge i segreti di firma e
notarizzazione di Apple che Tauri già prevede; se ci sono firma e
notarizza, se mancano produce il pacchetto con firma locale. Il testo del
rilascio si adegua da solo. Per Windows la predisposizione si scrive quando
si saprà che tipo di certificato c'è (file, dispositivo, servizio in
cloud): i modi sono troppo diversi per prepararli alla cieca.

## 11. Prove

- **Automatiche:** logica degli aggiornamenti contro l'aggiornatore finto
  (novità, nessuna novità, versione più vecchia, errore di rete, firma non
  valida, annullamento, app occupata, dove non può installare);
  interfaccia con il motore finto; impostazione e ripristino.
- **La Action di rilascio non si può provare in locale:** la sua prova è la
  versione `0.1.0-rc.1`.
- **A mano, sui tre sistemi, sulla `rc`:**
  1. installazione e primo avvio seguendo solo le istruzioni del rilascio;
  2. la lista "Cosa non è stato provato" del `README.md` (PEC vera,
     portachiavi, cestino, `.msg` di Outlook, processo separato dei fogli
     di stile, nessuna finestra di console né seconda icona nel Dock);
  3. disinstallazione: impostazioni, indice e password restano o vanno via
     come dice il `README.md`.
- **Aggiornamento da capo a fondo:** si pubblica `0.1.0`, la si installa
  sui tre sistemi, si pubblica `0.1.1` e si verifica che ciascuna la veda,
  la installi e riparta con impostazioni, indice e caselle intatti; sul
  `.deb`, che apra la pagina. Non essendoci ancora utenti, un `0.1.1` di
  sola prova non costa nulla.
- Le prove a mano le fa l'utente (servono i suoi computer, la sua PEC);
  l'esito e i difetti trovati tornano nel piano come correzioni.

## 12. Documentazione

- `README.md`: come installare su ciascun sistema, cosa aspettarsi dai
  pacchetti non firmati, come verificare le somme di controllo, come
  funzionano gli aggiornamenti e come spegnerli, dove stanno i dati e come
  disinstallare.
- `docs/decisions/pacchetti-e-rilasci.md`: formati e architetture scelti,
  custodia della chiave, come fare un rilascio passo per passo, come
  aggiungere i certificati.
- Lo spec generale si aggiorna dove questo documento lo precisa (§5.8, §9,
  §11).

## 13. Lasciato a chi costruisce

- Nomi esatti delle chiavi di configurazione di Tauri e versioni delle
  macchine delle Action, da verificare sulla documentazione corrente.
- Se usare l'azione ufficiale di Tauri per i rilasci o comandi scritti a
  mano, purché il risultato sia quello del §7 e del §8.
- Forma dell'interfaccia sostituibile dell'aggiornatore e nomi dei comandi.
- Aspetto dell'avviso di aggiornamento, entro daisyUI e i componenti di
  avviso esistenti.
- Metadati dei pacchetti (descrizione breve, categoria, editore), in
  italiano, coerenti con il `README.md`.
- Come dedurre che l'app non può installare da sola (per esempio assenza
  dell'ambiente AppImage su Linux).
