# Fase 4 — Pacchetti e rilasci

Design di dettaglio del punto 8 di
`2026-12-23-visualizzatore-fatture-design.md` (§5.8, §9, §10, §11), che resta
il documento di riferimento per tutto il resto.

**Cambio rispetto allo spec generale (deciso dall'utente il 26/12/2026):**
niente aggiornamenti automatici. L'app non controlla le nuove versioni e non
installa nulla; si fanno solo i rilasci. Lo spec generale si corregge di
conseguenza (§5.8, §10 punto 8).

## 1. Scopo e motivo

Oggi l'app si prova solo compilandola. Chi non sviluppa non può installarla.
La fase 4 porta l'app a chi la usa: un file da scaricare e installare per
ciascun sistema, pubblicato su GitHub.

È anche la prima volta che il codice della fase 3 (messaggi, PEC, processo
separato per i fogli di stile) viene compilato ed eseguito su Windows e
macOS: ci si aspettano correzioni, e fanno parte della fase.

## 2. Obiettivi

1. Un rilascio si produce con un solo gesto (un'etichetta di versione) e
   contiene i pacchetti per i tre sistemi, la riga di comando e le somme di
   controllo.
2. Chi usa l'app sa che versione ha e arriva con un clic alla pagina dove
   trovare le versioni nuove.
3. Senza certificati di Apple e Microsoft i pacchetti escono lo stesso, e
   chi li scarica legge prima cosa lo aspetta all'apertura.
4. Quando i certificati arriveranno, basterà aggiungere dei segreti al
   repository, senza riprogettare.
5. La fase 3 risulta compilata, provata in automatico e provata a mano
   (lista del `README.md`) su Windows e macOS.

## 3. Fuori dallo scopo

- **Aggiornamenti automatici, in ogni forma:** nessun controllo delle nuove
  versioni, nessun avviso, nessuna installazione dall'app, nessuna chiave
  degli aggiornamenti. L'app continua a non contattare nessuno tranne i
  server PEC configurati dall'utente.
- Comprare o procurare i certificati di firma.
- Negozi di applicazioni (Microsoft Store, Mac App Store, Flathub, Snap) e
  gestori di pacchetti (winget, Homebrew, repository apt).
- **AppImage** *(deciso dall'utente il 27/12/2026)*: conterrebbe una copia di
  circa 200 file di librerie di sistema, per lo più LGPL, che le note di
  terze parti dichiarano non distribuite. Su Linux si pubblica solo il
  `.deb`; le distribuzioni non derivate da Debian per ora restano fuori.
- Pacchetti `.msi`, `.rpm`, Windows su ARM come build nativa, Linux su ARM.
- Associazione dei tipi di file (aprire una fattura con un doppio clic dal
  gestore dei file): è una funzione nuova, da decidere a parte.
- Raccolta di dati d'uso o segnalazioni automatiche di errore.
- I difetti minori rinviati dalla fase 3 (elenco nel `README.md` e nel
  registro di quella fase), salvo quelli che impediscono di impacchettare o
  che emergono dalle prove sui sistemi veri. Avranno un piano proprio
  *(decisione del progettista)*.

## 4. Da evitare a ogni costo

- Un'app che contatta la rete per conto proprio.
- Chiavi private, password o certificati nel repository, nei registri delle
  Action o nei pacchetti.
- Un rilascio visibile al pubblico prima che qualcuno l'abbia provato.
- Una pagina di rilascio che fa credere che i pacchetti siano firmati quando
  non lo sono.
- Un'installazione nuova sopra una vecchia che perde impostazioni, indice,
  caselle o password.

## 5. Vincoli

- Valgono tutti i vincoli del progetto: nessun riferimento al programma
  originale o al suo fornitore; fatture reali mai nel repository, nei
  registri, nei pacchetti; password PEC solo nel portachiavi.
- Sul computer di sviluppo il registro npm non è raggiungibile: la fase non
  aggiunge pacchetti npm.
- Le Action sono gratuite solo sulle macchine standard dei repository
  pubblici: nessuna macchina "larger" o a pagamento.
- Ogni dipendenza nuova entra in `THIRD-PARTY-NOTICES.md` con licenza
  compatibile (MIT/Apache-2.0 o equivalenti permissive).
- Nome dell'app "Fatture", identificativo `io.github.disordier.invoice`,
  licenza MIT OR Apache-2.0. Dal primo rilascio l'identificativo non si
  cambia più: è il nome con cui i sistemi riconoscono l'app (installazione
  sopra la versione precedente, permessi del portachiavi su macOS).
- Impostazioni e indice restano dove sono oggi: la cartella `invoice` nella
  cartella dati dell'utente (`crates/core/src/location.rs`), condivisa con
  la riga di comando; le password restano nel portachiavi sotto
  `invoice-pec`. Non si spostano *(decisione del progettista)*.
- Disinstallare non tocca mai dati, indice, password né i file scaricati
  dalla PEC. Il `README.md` dice dove sono e come toglierli a mano.

## 6. Strade considerate

**A. Impacchettatore di Tauri, rilasci su GitHub, aggiornamento a mano
(scelta).** Tauri produce già gli installer dei tre sistemi. Chi vuole la
versione nuova la scarica dalla pagina dei rilasci e la installa sopra la
vecchia. Nessuna chiave da custodire, nessun contatto di rete dall'app.

**B. Come A, più l'aggiornatore di Tauri.** L'app controlla, avvisa e
installa dopo un sì. Scartata dall'utente: comporta una chiave da custodire
per sempre e un'app che contatta GitHub a ogni avvio.

**C. Gestori di pacchetti dei sistemi.** Tre canali da mantenere, con tempi
di approvazione di terzi. Si potranno aggiungere dopo, sopra i rilasci di A.

## 7. Cosa si pubblica

Per ogni versione, un rilascio GitHub con:

| Sistema | File |
|---|---|
| Windows 10/11, x64 | installer `.exe` (NSIS), per utente, senza diritti di amministratore |
| macOS 11+, Intel e Apple Silicon | `.dmg` universale |
| Linux x64, Debian, Ubuntu e derivate | `.deb` |
| tutti | riga di comando `invoice`, un archivio per sistema (`.zip` su Windows, `.tar.gz` altrove) con le licenze |
| — | `SHA256SUMS.txt` di tutti i file |

Decisioni del progettista, tutte modificabili:

- **Windows: solo NSIS, niente `.msi`.** L'installer per utente non chiede
  l'amministratore. Il `.msi` serve a chi distribuisce in rete aziendale.
- **WebView2:** se manca (Windows 10 non aggiornato) l'installer lo scarica.
  Serve la rete durante l'installazione; il pacchetto resta piccolo.
- **macOS universale** invece di due file: chi scarica non deve sapere che
  processore ha.
- **Linux:** il `.deb` deve installarsi e partire su Ubuntu 22.04 e
  Debian 12 o più recenti, con le librerie del sistema; si costruisce sulla macchina Linux più vecchia disponibile.
- Ogni pacchetto contiene `LICENSE-MIT`, `LICENSE-APACHE` e
  `THIRD-PARTY-NOTICES.md` (già visibili dalla finestra "Informazioni").
- **Installare sopra:** su ogni sistema la versione nuova si installa sopra
  la vecchia senza disinstallare, e ritrova impostazioni, indice, caselle e
  password.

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
  2. costruisce i pacchetti;
  3. crea il rilascio **come bozza**, con i file della tabella e un testo
     che comincia dicendo se i pacchetti sono firmati oppure no e cosa fare
     all'apertura.
- **La bozza la pubblica una persona**, dopo aver installato e aperto i
  pacchetti.
- **Versioni di prova:** un'etichetta `vX.Y.Z-rc.N` produce un rilascio
  marcato "pre-release".
- **Prima versione pubblica:** `0.1.0`. Prima di lei, almeno una
  `0.1.0-rc.1` per le prove a mano del §11.
- **Verifiche a ogni invio:** ora che le Action sono gratuite, le verifiche
  tornano a partire a ogni invio su `main` e a ogni pull request, sui tre
  sistemi; resta l'avvio a mano *(decisione del progettista: è il modo più
  economico di sapere subito se qualcosa si rompe su Windows o macOS)*.

## 9. Nell'app

- La finestra "Informazioni" mostra già la versione. Si aggiunge una riga
  "Versioni e novità" che apre nel browser la pagina dei rilasci
  (`https://github.com/Disordier/invoice/releases`). È l'utente ad aprirla:
  l'app non la legge.
- Nessuna impostazione nuova, nessun comando di rete, nessuna dipendenza
  nuova per questo.
- La riga di comando: `invoice --version` dice la versione (se non lo fa
  già).

## 10. Firma del codice

Stato di partenza: nessun certificato.

- **Windows, senza firma:** SmartScreen mostra "PC protetto da Windows";
  si prosegue con "Ulteriori informazioni → Esegui comunque".
- **macOS, senza firma Apple:** l'app riceve una firma locale ("ad hoc"),
  necessaria perché parta su Apple Silicon. Al primo avvio macOS la blocca;
  si sblocca da Impostazioni di Sistema → Privacy e sicurezza → "Apri
  comunque". Dopo l'installazione di una versione nuova il portachiavi può
  richiedere di nuovo il permesso per le password PEC, perché senza
  un'identità Apple stabile l'app nuova non è riconosciuta come la stessa.
- **Linux:** nessuna firma di sistema; valgono le somme di controllo.

Il testo di ogni rilascio e il `README.md` riportano questi passi.

Predisposizione: la Action di rilascio legge i segreti di firma e
notarizzazione di Apple che Tauri già prevede; se ci sono firma e
notarizza, se mancano produce il pacchetto con firma locale. Il testo del
rilascio si adegua da solo. Per Windows la predisposizione si scrive quando
si saprà che tipo di certificato c'è (file, dispositivo, servizio in
cloud): i modi sono troppo diversi per prepararli alla cieca.

## 11. Prove

- **Automatiche:** la riga "Versioni e novità" (apre l'indirizzo giusto, e
  solo quello); la versione mostrata coincide con quella del workspace.
- **La Action di rilascio non si può provare in locale:** la sua prova è la
  versione `0.1.0-rc.1`.
- **A mano, sui tre sistemi, sulla `rc`:**
  1. installazione e primo avvio seguendo solo le istruzioni del rilascio
     (su Linux il `.deb`, su Ubuntu 22.04 e su Debian 12);
  2. la lista "Cosa non è stato provato" del `README.md` (PEC vera,
     portachiavi, cestino, `.msg` di Outlook, processo separato dei fogli
     di stile, nessuna finestra di console né seconda icona nel Dock);
  3. installazione di una seconda `rc` sopra la prima: impostazioni,
     indice, caselle e password intatti;
  4. disinstallazione: dati, indice e password restano; si tolgono a mano
     come dice il `README.md`.
- Le prove a mano le fa l'utente (servono i suoi computer, la sua PEC);
  l'esito e i difetti trovati tornano nel piano come correzioni.

## 12. Documentazione

- `README.md`: come installare su ciascun sistema, cosa aspettarsi dai
  pacchetti non firmati, come verificare le somme di controllo, come
  passare a una versione nuova (scaricarla e installarla sopra), dove
  stanno i dati e come disinstallare.
- `docs/decisions/pacchetti-e-rilasci.md`: formati e architetture scelti,
  perché non ci sono aggiornamenti automatici, come fare un rilascio passo
  per passo, come aggiungere i certificati.
- Lo spec generale si aggiorna dove questo documento lo cambia (§5.8, §9,
  §10, §11).

## 13. Lasciato a chi costruisce

- Nomi esatti delle chiavi di configurazione di Tauri e versioni delle
  macchine delle Action, da verificare sulla documentazione corrente.
- Se usare l'azione ufficiale di Tauri per i rilasci o comandi scritti a
  mano, purché il risultato sia quello del §7 e del §8.
- Metadati dei pacchetti (descrizione breve, categoria, editore), in
  italiano, coerenti con il `README.md`.
