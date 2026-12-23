invoice: motore e riga di comando per visualizzare fatture elettroniche FatturaPA.\
Stato: in sviluppo.\
Licenza: MIT (`LICENSE-MIT`) oppure Apache-2.0 (`LICENSE-APACHE`), a scelta.

## Riga di comando

Per compilare: `cargo build --release`; il programma è `target/release/invoice`.

```
invoice scan <cartella> [--db <file>] [--rebind]
invoice list <cartella> [--db <file>] [--year N] [--month N] [--supplier ID] [--customer ID]
                        [--flagged|--unflagged] [--text "…"] [--limit N] [--offset N] [--json] [--errors]
invoice render <file> [--view semplificata|completa|ministeriale] [--xsl <file>] [--body N] [-o <out.html>] [--force]
invoice verify <file> [--json] [--strict]
invoice attachments <file> [--body N] [--extract <cartella>] [--json]
```

`invoice <comando> --help` descrive le opzioni. I file possono essere `.xml`, `.p7m` o `.tsd`.

- `scan` aggiorna l'indice della cartella (sottocartelle comprese).
  Se la cartella è stata spostata o rinominata, `--rebind` associa alla nuova posizione l'indice indicato con `--db`, conservando i contrassegni.
- `list` fa la stessa scansione, scrive il riepilogo su stderr e le fatture su stdout, dalla più recente, al massimo 100 (`--limit`).
  Ogni riga riporta data, tipo, numero, cedente, cessionario, segni e file; i segni sono `[F]` firmata, `[M]` marcata, `[P]` da PEC, `[L n/m]` lotto, `[*]` contrassegnata.
  Su stderr c'è anche il totale dei file saltati per errori; con `--errors` sono elencati tutti, con percorso e motivo, anche se letti da una scansione precedente. Restano nell'elenco finché non vengono corretti o tolti dalla cartella. Le cartelle e i nomi di file non accessibili in quella scansione sono elencati a parte.
  Se `--limit` taglia il risultato, stderr dice quante righe sono mostrate su quante corrispondono.
- `--supplier` e `--customer` vogliono la partita IVA con il paese (es. `IT01234567890`), in mancanza il codice fiscale, in mancanza il nome in minuscolo.
- L'indice, se non si usa `--db`, sta nella cartella dei dati dell'utente (`invoice/index-….sqlite`), uno per cartella di lavoro. Anche un indice indicato con `--db` vale per una sola cartella, la prima; un file che non è un indice viene rifiutato e non modificato. Su Windows è la cartella locale (non roaming); su Linux e macOS la cartella `invoice`, se viene creata, è leggibile dal solo utente.
- `render` scrive l'HTML nel file di `-o`, che non viene sovrascritto senza `--force` e non può essere il file di ingresso, oppure su stdout se è rediretto; su un terminale si rifiuta (codice 2). Di un lotto mostra una fattura alla volta (`--body`, a partire da 1).
  L'HTML va aperto in un visualizzatore che non esegua script, perché i fogli di stile personalizzati non vengono controllati.
- `attachments --extract` crea la cartella se manca e non sovrascrive mai: un nome già usato diventa `nome (2).ext`.

### Vista ministeriale

Il foglio di stile ufficiale non è incluso, perché le sue condizioni d'uso non ne permettono la ridistribuzione.
Va scaricato dal sito dell'Agenzia delle Entrate e indicato a ogni esecuzione:

```
invoice render fattura.xml --view ministeriale --xsl <foglio ufficiale>.xsl -o fattura.html
```

`--xsl` senza `--view` usa un foglio di stile personalizzato.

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
| 3 | `verify --strict`: almeno una firma non è `valida` (un file senza firme dà 0) |
| 70 | errore interno imprevisto |
