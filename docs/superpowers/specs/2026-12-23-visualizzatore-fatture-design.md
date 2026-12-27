# Visualizzatore di fatture elettroniche in Rust — design

Data: 2026-12-23 · Stato: approvato; completate la fase 1 (motore e riga di comando), la fase 2 (app desktop) e
la fase 3 (email da disco e client PEC). Le prove automatiche passano su Linux, Windows e macOS;
restano da fare quelle a mano, con un server PEC e i portachiavi veri. La fase 4 (pacchetti e rilasci) è in corso.
Aggiornato il 2026-12-23 con le decisioni prese durante la fase 1, il 2026-12-24 con quelle della fase 3 e il
2026-12-26 e il 2026-12-27 con quelle della fase 4 (niente aggiornamenti automatici; su Linux solo il `.deb`).

## 1. Intento

Costruire un'app desktop che sostituisca il visualizzatore Java in uso, in
tutte le azioni che l'utente può compiere, e che in più scarichi da sola le
fatture dalle caselle PEC. Motivo: non dipendere più dall'app Java e togliere
il passaggio manuale "apri la PEC, salva l'allegato, apri il visualizzatore".

Tutte le fatture arrivano dallo SdI sulla PEC. L'app è distribuita anche a
terzi, con sorgenti e pacchetti pubblici su GitHub. Volume atteso: decine di
migliaia di fatture, sia nella cartella di lavoro sia nello storico PEC.

## 2. Obiettivi, non-obiettivi, anti-obiettivi

**Obiettivi**

- Ogni azione disponibile nell'originale è disponibile qui (elenco al §5),
  tranne quelle escluse sotto.
- Client PEC integrato che scarica le fatture in automatico (§6).
- Distribuzione pubblica su Windows, Linux e macOS tramite GitHub.
- Fluida con decine di migliaia di fatture.
- Fogli di stile propri, con le due viste "Semplificata" e "Completa".
- Motore usabile anche da riga di comando.

**Non-obiettivi** (esclusi d'accordo con l'utente)

- Feed di notizie RSS.
- Tutorial animato.
- Schermata delle condizioni d'uso dell'originale.
- Qualunque collegamento al produttore dell'originale: nessuno scaricamento dai suoi
  server, nessun suo foglio di stile, nessun indicatore del suo
  "standard", nessuna interpretazione dei suoi codici proprietari.
- Servizio in background ad app chiusa.
- Invio di fatture o di PEC; qualunque scrittura sulla casella.

**Anti-obiettivi**

- Non deve essere una traduzione del codice dell'originale (vedi §3).
- Non deve mai modificare la casella PEC (niente cancellazioni, spostamenti,
  flag di lettura).
- Non deve mai eliminare file senza conferma esplicita.

## 3. Vincoli

**Licenza dell'originale.** La licenza dell'originale vieta di decompilare,
tradurre, adattare il software e di riprodurne i contenuti. Quindi:

- il codice si scrive da zero, partendo dal comportamento osservabile e dalle
  specifiche pubbliche FatturaPA (Agenzia delle Entrate / SdI);
- nessun bytecode decompilato come riferimento;
- nome, logo, icone, font e testi propri: nessuna risorsa grafica o testuale
  presa dal jar;
- i fogli di stile "Semplificata" e "Completa" si scrivono da zero a partire
  dal tracciato pubblico FatturaPA, senza derivarli dal foglio dell'originale;
- il foglio di stile ministeriale (pubblicato dall'Agenzia delle Entrate) non
  è incluso e non ha una vista dedicata: le condizioni del sito ne vietano la
  ridistribuzione. Chi lo vuole lo scarica e lo usa come foglio proprio
  (`docs/decisions/xslt-engine.md`);
- la cartella `.files` (installer originale e suo foglio di stile) non entra
  mai nel repository pubblico: va in `.gitignore` dal primo commit.

**Distribuzione pubblica.** Repository pubblico su GitHub. Licenza proposta:
doppia MIT / Apache-2.0 *(decisione del progettista, da confermare
dall'utente prima della prima pubblicazione)*. Tutte le dipendenze devono
avere licenze compatibili.

Il nome dell'app è provvisorio (`invoice`); va scelto prima della prima
distribuzione *(decisione del progettista: non blocca lo sviluppo)*.

**Fogli di stile.** I fogli ministeriali sono XSLT 1.x senza estensioni; i
nostri si scrivono in XSLT 1.0: basta un motore XSLT 1.0.

**Dati sensibili.** Le password PEC stanno nel portachiavi del sistema
operativo, mai in file di configurazione o nei log.

## 4. Approcci considerati

| | Descrizione | Esito |
|---|---|---|
| **A** | Tauri: motore Rust, interfaccia web in finestra nativa | **Scelto** |
| A1 | Come A, interfaccia in Rust/WASM (Leptos) | Scartato: nessun vantaggio per l'utente, compilazione più lenta, ecosistema più piccolo |
| A2 | Dioxus desktop | Scartato: strumenti di packaging più giovani |
| B | Interfaccia nativa Rust (Slint/egui/iced) + riquadro web per l'anteprima | Scartato: riquadro web fragile, stampa e anteprima PDF da costruire a mano |
| C | Server Rust locale + browser | Scartato: non è un'app desktop |

Motivo della scelta: l'app ruota attorno a un'anteprima HTML da mostrare,
ingrandire e stampare, e la finestra web di Tauri lo fa nativamente.

**Decisioni dell'utente:** strada A; interfaccia con daisyUI; macOS tra le
piattaforme; distribuzione pubblica su GitHub; fogli di stile riscritti e
distribuiti con l'app, nessun collegamento al produttore dell'originale; viste
Semplificata e Completa mantenute.
**Decisioni del progettista:** Svelte + TypeScript + Tailwind sotto daisyUI.

## 5. Funzioni (parità con l'originale)

### 5.1 Cartella di lavoro e caricamento

- L'utente sceglie una cartella di lavoro; l'app la ricorda.
- Scansione ricorsiva *(decisione del progettista)* dei file:
  `.xml`, `.xml.p7m`, `.tsd`, `.eml`, `.msg`.
- `.p7m`/`.tsd`: si estrae il contenuto firmato/marcato. `.eml`/`.msg`: si
  estraggono le fatture allegate, anche dentro la busta PEC (`postacert.eml`)
  e dentro messaggi allegati. Ricevute e altri documenti si ignorano; un
  allegato illeggibile è un errore solo se ha il nome di una fattura dello
  SdI. Limiti di un messaggio: file 100 MB, 5 messaggi uno dentro l'altro,
  1.000 parti, 200 MB decodificati, 8 MB di testo da indicizzare.
- Un file con più `FatturaElettronicaBody` è un lotto: ogni corpo è una voce
  dell'elenco, etichettata "Documento N del lotto".
- Formati riconosciuti: FatturaPA ordinaria (v1.0, 1.1, 1.2.x) e semplificata.
- **Indice permanente.** I dati di elenco di ogni fattura stanno in un
  indice su disco (SQLite). All'avvio e con "Aggiorna" l'app confronta la
  cartella con l'indice (percorso, dimensione, data di modifica) e legge solo
  i file nuovi o cambiati; toglie dall'indice quelli spariti. L'elenco è
  disponibile subito dall'indice mentre l'aggiornamento procede.
- Prima indicizzazione con barra di avanzamento, interrompibile e
  riprendibile. Al termine: numero di documenti non importati per errore, con
  elenco consultabile.
- Obiettivo: con 50.000 fatture indicizzate, avvio ed elenco utilizzabili in
  meno di 2 secondi, filtri con risposta sotto i 200 ms *(soglie: decisione
  del progettista)*.

### 5.2 Elenco e filtri

Per ogni fattura: numero, data, tipo documento (tutti i codici della tabella ufficiale pubblicata più recente, `docs/decisions/tipo-documento.md`, con descrizione),
cedente/prestatore (denominazione, P.IVA), cessionario/committente
(denominazione, P.IVA o CF), causale, numero di allegati, e indicatori:
firmata, marcata temporalmente, proveniente da PEC, parte di un lotto,
contrassegnata.

L'elenco è virtualizzato (si disegnano solo le righe visibili) e filtri e
ricerca sono interrogazioni sull'indice.

**Identità di una fattura.** Una fattura è identificata dall'impronta (hash)
del contenuto del file, non dal percorso. Se lo stesso file è presente più
volte nella cartella di lavoro (per esempio salvato a mano e poi scaricato
dalla PEC), l'elenco lo mostra una volta sola. Per una fattura allegata a un
messaggio l'impronta è quella del file allegato, non del messaggio. Il
contrassegno è legato all'identità; l'eliminazione rimuove tutte le copie, e
la conferma lo dice *(decisione del progettista)*.

Filtri combinabili: anno, mese, cedente/prestatore, cessionario/committente
(entrambi con ricerca testuale e voce "tutti"), contrassegnate / non
contrassegnate / tutte, ricerca testuale libera. Contatore delle fatture
visibili.

L'utente può contrassegnare/decontrassegnare una fattura; lo stato persiste
tra le sessioni.

Selezione multipla per stampa ed eliminazione.

### 5.3 Anteprima

- La fattura selezionata viene trasformata in HTML con il foglio di stile
  scelto e mostrata nel riquadro di anteprima.
- Selettore della vista, due voci sempre presenti: **Semplificata**
  (predefinita) e **Completa**; più gli eventuali fogli importati
  dall'utente (per esempio quello ministeriale).
- Zoom (cursore, ritorno al 100%), ricarica.
- Mostra il nome del file su disco.

**Le due viste proprie** (fogli di stile scritti da noi, inclusi nell'app):

- *Semplificata*: quello che serve per leggere, registrare e pagare la
  fattura. Cedente e cessionario (denominazione, identificativi fiscali,
  sede; per il cedente anche il regime fiscale), tipo documento, numero,
  data, causale; riferimenti a ordini, DDT e fatture collegate o rettificate;
  righe (codici articolo al posto del numero di riga, colonna assente se
  nessuna riga ne ha; descrizione, quantità, unità di misura, prezzo
  unitario, sconti, aliquota oppure codice della natura quando l'IVA è zero,
  importo); riepilogo IVA per aliquota/natura con riferimento normativo;
  ritenuta, bollo e cassa previdenziale in una tabella, una riga ciascuno;
  totale imponibile, totale imposta e totale documento; pagamento (modalità,
  scadenze, importi, IBAN, banca, BIC, beneficiario); elenco degli allegati.
- *Completa*: tutto quanto la Semplificata mostra, più ogni altro campo
  valorizzato del tracciato: dati di trasmissione, rappresentante fiscale,
  terzo intermediario, iscrizione REA e albo, contatti, contratti,
  convenzioni, ricezione, fatture collegate, SAL, trasporto, veicoli, codici
  articolo, periodi, `AltriDatiGestionali` (mostrati così come sono: tipo
  dato, testo, numero, data), dettagli bancari completi, elenco allegati.
- Entrambe gestiscono fattura ordinaria e semplificata, e sono impaginate
  per la stampa su A4 con il numero di pagina. Il nome della fattura in
  fondo a ogni pagina stampata lo aggiunge l'app (fase 2): scriverlo dal
  foglio di stile richiederebbe dati della fattura dentro il CSS.
- Gli importi non vengono mai arrotondati. Le sole somme calcolate sono i
  totali di imponibile e imposta e, se la fattura non lo dichiara, il totale,
  presentato come calcolato.
- L'elenco dei campi della Semplificata è stato rivisto dall'utente su
  fatture di prova; resta da rivedere su fatture reali.

### 5.4 Gestione dei fogli di stile

- I due fogli inclusi si aggiornano con gli aggiornamenti dell'app; nessuno
  scaricamento separato.
- Importa un file `.xsl` qualsiasi come vista aggiuntiva; un foglio non
  valido viene rifiutato con messaggio. Le viste importate si possono
  rimuovere.
- Un foglio importato si applica (e si controlla all'importazione) in un
  processo figlio, lo stesso programma riavviato, dentro un blocco di memoria
  fisso: 256 MiB più 8 volte la fattura fino a 400 MiB; pagina al più 64 MB,
  20 secondi (`docs/decisions/xslt-engine.md`).

### 5.5 Firme e marche temporali

Per `.p7m` (CAdES), XML con firma XAdES e `.tsd`, pannello "Dati di firma"
con, per ogni firma: firmatario (soggetto del certificato), emittente, data
di firma, esito (valida / non valida / non verificata). Per le marche: data
e policy, riportate senza verifica.

Nella fase 1 le firme XAdES sono elencate ma sempre "non verificata". Sono
"non verificata" anche le firme con algoritmi deboli (MD5, SHA-1, RSA sotto
2048 bit) o con più certificati candidati per lo stesso firmatario.

"Valida" significa: integrità crittografica della firma sul contenuto. La
verifica della catena fino a una CA fidata e della revoca è fuori ambito
nella prima versione e l'interfaccia lo dichiara *(decisione del
progettista)*.

### 5.6 Allegati

- Elenco degli allegati della fattura (nome, formato).
- Anteprima: PDF e immagini (jpg, png, bmp); per gli altri formati messaggio
  "anteprima non disponibile".
- Esporta uno o tutti gli allegati in una cartella scelta. Gestisce allegati
  compressi (`AlgoritmoCompressione` ZIP).

### 5.7 Azioni sui file

- Stampa della fattura visualizzata.
- Stampa delle fatture selezionate (più documenti in una volta), con scelta
  di stampante, copie e orientamento tramite la finestra di stampa di
  sistema.
- Esporta la fattura visualizzata in HTML.
- Apri la cartella del file nel file manager.
- Elimina i file delle fatture selezionate, con conferma che riporta il
  numero di file; i file vanno nel cestino di sistema *(decisione del
  progettista; l'originale eliminava definitivamente)*. Di una fattura
  allegata a un messaggio va nel cestino il messaggio intero; la conferma dice
  quanti file sono messaggi e quante altre fatture spariscono con loro. Un
  messaggio cambiato dopo l'ultimo aggiornamento dell'elenco non si sposta.

### 5.8 Impostazioni e contorno

- Cartella di lavoro, fogli di stile, caselle PEC.
- Nessuna impostazione proxy: nell'originale serviva solo a scaricare i fogli
  di stile, cosa che qui non esiste.
- Nessun controllo delle nuove versioni: la finestra "Informazioni" ha un
  collegamento alla pagina dei rilasci, che l'utente apre nel browser
  *(decisione dell'utente del 26/12/2026)*.
- Ripristino delle impostazioni predefinite, con conferma; rimuove anche le
  caselle PEC con le loro password, non i file scaricati.
- Legenda delle icone, finestra "Informazioni" (versione), uscita.
- File di log dell'applicazione.

## 6. Client PEC (nuovo)

- **Caselle:** una o più, IMAP su TLS, qualunque gestore. Per ogni casella:
  nome, server, porta, utente, cartella IMAP (predefinita INBOX), attiva
  sì/no. Pulsante "Prova connessione". Solo TLS immediato, certificato
  verificato con le radici del sistema; niente STARTTLS.
- **Password:** solo nel portachiavi del sistema, legata a server, porta e
  utente: se cambiano va inserita di nuovo. Senza portachiavi (Linux senza
  Secret Service) non si può salvare.
- **Quando:** all'avvio, con il pulsante "Scarica dalla PEC", e a intervallo
  configurabile mentre l'app è aperta (predefinito 15 minuti, disattivabile)
  *(valore predefinito: decisione del progettista)*. L'intervallo si conta
  dalla fine dell'ultimo scaricamento. Uno alla volta; ognuno comincia
  aggiornando l'elenco, e se non riesce non scarica nulla. Durante uno
  scaricamento le caselle non si modificano, rimuovono o riscaricano.
- **Cosa:** apre la busta PEC (`postacert.eml`) e riconosce i messaggi SdI di
  consegna fattura: file fattura (`.xml` o `.xml.p7m`, nome nel formato SdI
  `IT<codice>_<progressivo>`) più file di metadati (`_MT_`). Salva entrambi.
  Ricevute e notifiche SdI senza fattura vengono ignorate. Si scaricano per
  intero solo i messaggi con l'intestazione `X-Trasporto: posta-certificata`
  e non oltre 100 MB.
- **Dove:** nella cartella di lavoro, sottocartella `PEC/<nome casella>/`.
  Compaiono nell'elenco come le altre, con l'indicatore "da PEC".
- **Niente doppioni:** l'app ricorda fin dove è arrivata (per casella e per
  cartella di lavoro: UIDVALIDITY e l'UID più alto elaborato) e non
  riscarica. Se
  una fattura con lo stesso contenuto esiste già in qualunque punto della
  cartella di lavoro, non viene salvata di nuovo.
- **Riscaricare:** cambiando cartella di lavoro lo scaricamento riparte da
  zero per quella cartella. Una fattura scaricata e poi eliminata non torna
  da sola; l'azione "Riscarica tutto" (per casella, anche da riga di comando)
  azzera la memoria dei messaggi elaborati e riprende lo storico *(decisione
  del progettista)*.
- **Sola lettura:** la casella si apre in modalità di sola lettura (`EXAMINE`);
  nessun flag, nessuno spostamento, nessuna cancellazione. I soli comandi che
  il client sa mandare sono `LOGIN`, `EXAMINE`, `UID SEARCH`, `UID FETCH`
  (con `BODY.PEEK`) e `LOGOUT`.
- **Messaggi che non si leggono:** un messaggio rifiutato dal server si
  richiede una seconda volta con una nuova connessione, poi conta tra i
  saltati e si va avanti; dopo cinque di fila la casella risulta "non
  disponibile" e si riparte dal primo di quei cinque.
- **Esito:** notifica "N nuove fatture scaricate"; gli errori di connessione
  o autenticazione sono mostrati per casella senza bloccare le altre.
- Primo collegamento: scarica tutto lo storico della cartella IMAP, a
  blocchi, con avanzamento, interrompibile e riprendibile da dove era
  arrivato *(decisione del progettista)*.

## 7. Struttura

Un workspace Cargo con tre parti:

- **`core`** (libreria): lettura FatturaPA, estrazione da p7m/tsd/eml/msg,
  verifica firme, trasformazione XSLT, allegati, client PEC, archivio dello
  stato. Nessuna dipendenza dall'interfaccia. Qui stanno i test.
- **`cli`**: `scan`, `list`, `render`, `verify`, `attachments`, `pec list`,
  `pec fetch`. Sottile, chiama `core`.
- **`app`** (Tauri): comandi che espongono `core` all'interfaccia;
  interfaccia in Svelte + TypeScript + Tailwind + daisyUI.

Disposizione della finestra (tre colonne ridimensionabili):

```
┌──────────────────────────────────────────────────────────────────────┐
│ [☰ Impostazioni] [Cartella ▸ …/fatture] [↻] [⇩ PEC]      [Legenda][i]│
├──────────────┬────────────────────────┬──────────────────────────────┤
│ Anni  | Mesi │ [Tutte ▾] [Cerca…]  42 │ IT0123_00001.xml.p7m         │
│ Cedenti      │ ☐ 12/11 FT 104  ACME ✎★│ [Vista ▾][🖶][⇪][📁][Firma]   │
│ [Cerca…]     │ ☐ 10/11 NC 7    BETA 📎│ [Zoom ───●──]                │
│  • Tutti     │ ☐ 03/11 FT 98   ACME   │ ┌──────────────────────────┐ │
│  ACME srl    │ …                      │ │                          │ │
│ Cessionari   │                        │ │   anteprima fattura      │ │
│ [Cerca…]     │                        │ │                          │ │
│  • Tutti     │ [🖶 selezionate] [🗑]   │ └──────────────────────────┘ │
│  …           │                        │ Allegati (2): [▸][Esporta]   │
└──────────────┴────────────────────────┴──────────────────────────────┘
```

L'anteprima sta in un `iframe` isolato (sandbox, senza script) perché l'HTML
deriva da file ricevuti dall'esterno.

Stato persistente nella cartella dati dell'app, in SQLite: indice delle
fatture, impostazioni, fatture contrassegnate, messaggi PEC già elaborati,
fogli di stile importati.

## 8. Errori

- Un file illeggibile non interrompe il caricamento: viene contato e
  elencato.
- Fallimento della trasformazione XSLT: messaggio nel riquadro di anteprima
  con il motivo; l'app resta usabile. Vale anche per il superamento dei limiti
  di memoria e di tempo di un foglio importato.
- Errori PEC per casella, mai bloccanti per l'interfaccia.
- Nessuna operazione distruttiva senza conferma.

## 9. Verifica

- Test del `core` su un insieme di fatture di esempio (ordinaria,
  semplificata, lotto, firmata CAdES e XAdES), più messaggi PEC SdI
  sintetici. Nella fase 1 le fatture di prova sono sintetiche, scritte per i
  test e firmate con certificati di prova: resta da fare la prova su fatture
  reali.
- Client PEC provato contro un server IMAP locale di test.
- Test di confronto HTML ("golden") per le due viste.
- Test di carico: cartella sintetica da 50.000 fatture, misurando le soglie
  del §5.1; con la fase 3 anche messaggi e scaricamento dal server finto.
- Restano da provare a mano Windows e macOS, un server PEC vero, i
  portachiavi e il cestino veri, un `.msg` salvato da Outlook (elenco nel
  `README.md`).
- Build, test e pacchetti sui tre sistemi tramite GitHub Actions; i pacchetti
  si pubblicano come GitHub Releases.
- I pacchetti si provano a mano su una versione di prova (design della fase
  4, §11).

## 10. Ordine di costruzione

1. `core`: lettura fatture, lotti, p7m, indice → `cli list`.
2. XSLT, fogli di stile Semplificata e Completa, `cli render`; allegati.
3. Firme e marche.
4. App: cartella, elenco, filtri, anteprima, zoom.
5. Stampa, esportazione, eliminazione, contrassegni, fogli di stile
   importati.
6. Email `.eml`/`.msg` da disco.
7. Client PEC.
8. Pacchetti per Windows, Linux, macOS; firma del codice, se ci sono i
   certificati; pubblicazione su GitHub. Niente aggiornamenti automatici
   (`2026-12-25-fase-4-pacchetti-e-rilasci-design.md`).

## 11. Lasciato a chi costruisce

- Fase 3, scelte fatte (`docs/decisions/email-e-pec.md`): `mail-parser`,
  `cfb`, `keyring`, `rustls`; il client IMAP è scritto a mano, senza libreria,
  perché le librerie esaminate erano in alpha, offrivano anche i comandi che
  modificano la casella o, per il codec provato, un server poteva far cadere
  il programma.
- Scelta delle librerie Rust (XML, XSLT 1.0, CMS/CAdES, XAdES, IMAP, MIME,
  formato `.msg`, portachiavi), purché funzionino sui tre sistemi. Per
  l'XSLT è stato scelto `oxslt`, in puro Rust (motivi e rischi in
  `docs/decisions/xslt-engine.md`); libxslt resta l'alternativa.
- Schema dell'indice SQLite.
- Formati dei pacchetti e architetture per ciascun sistema: scelti nella fase
  4 (installer NSIS per Windows x64, `.dmg` universale per macOS, `.deb`
  per Linux x64), vedi
  `2026-12-25-fase-4-pacchetti-e-rilasci-design.md`.
- Client PEC: si riusano librerie Rust esistenti per IMAP e per il formato
  email (candidate per IMAP: async-imap, io-imap; da verificare lo stato di
  manutenzione). Non esiste un client PEC pronto in Rust. Progetti in altri
  linguaggi (gist di 3v1n0, pec_ruby, go-pec, moduli OCA per Odoo) si usano
  solo come riferimento per il comportamento, non come codice da copiare; in
  particolare nulla da progetti AGPL.
- Come realizzare la stampa multipla (documento unico concatenato o lavori
  separati).
- Anteprima PDF su Linux, dove la finestra web di sistema non la offre
  nativamente (es. pdf.js).
- Aspetto grafico di dettaglio entro daisyUI; tema chiaro e scuro.
- Firma del codice: macOS richiede un account Apple Developer, Windows un
  certificato di firma; entrambi li procura l'utente. Finché mancano, i
  pacchetti escono non firmati e la pagina di rilascio lo dice.
