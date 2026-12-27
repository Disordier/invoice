# Pacchetti e rilasci

Deciso il 2026-12-26 (fase 4). Il design completo è
`docs/superpowers/specs/2026-12-25-fase-4-pacchetti-e-rilasci-design.md`. Il lavoro vero lo fa
`.github/workflows/release.yml`; la configurazione dei pacchetti è in `crates/app/tauri.conf.json`.

## Formati e architetture

| Sistema | File | Perché |
|---|---|---|
| Windows 10 e 11, x64 | installer NSIS `.exe` | si installa per il solo utente, senza diritti di amministratore |
| macOS 11 o successivo | `.dmg` universale (Intel e Apple Silicon) | chi scarica non deve sapere che processore ha |
| Linux x64, Debian, Ubuntu e derivate | `.deb` | si installa con `apt`, che aggiunge le librerie che servono |
| tutti | riga di comando `invoice`, un archivio per sistema, con le licenze | serve a chi usa il terminale |
| tutti | `SHA256SUMS.txt` | per controllare i file scaricati |

- **Niente `.msi`:** serve a chi distribuisce in una rete aziendale.
- **WebView2** (il componente di Microsoft che disegna la finestra): se manca, l'installer lo scarica. Così il pacchetto
  resta piccolo, ma in quel caso durante l'installazione serve la rete.
- **Linux si costruisce su Ubuntu 22.04**, la macchina più vecchia disponibile: un pacchetto richiede almeno la libreria C
  del sistema su cui è stato costruito. Così il `.deb` va bene per Ubuntu 22.04, Debian 12 e versioni successive (da controllare a mano).
- **La riga di comando per Windows ha il runtime C dentro:** un Windows appena installato non lo ha.
- **Fuori:** negozi di applicazioni, gestori di pacchetti (winget, Homebrew, repository apt), `.rpm`, Windows e Linux su
  ARM. Si potranno aggiungere dopo.
- Nel menu e nella finestra l'app si chiama «Fatture»; il file eseguibile si chiama `invoice-app`.
- L'identificativo `io.github.disordier.invoice` non si cambia più dopo il primo rilascio: è il nome con cui i sistemi
  riconoscono l'app quando si installa sopra la versione precedente.

## Niente aggiornamenti automatici

L'app non controlla le nuove versioni, non avvisa e non installa nulla. La finestra «Informazioni» ha il pulsante
«Versioni e novità», che apre nel browser <https://github.com/Disordier/invoice/releases>. È una decisione dell'utente
del 26 dicembre 2026, per due motivi:

- non c'è nessuna chiave degli aggiornamenti da custodire per sempre;
- l'app non contatta nessuno per conto proprio: si collega solo ai server PEC che l'utente ha configurato.

Il prezzo: chi usa l'app deve guardare da sé se è uscita una versione nuova.

## Come fare un rilascio

Il numero della versione, per esempio `0.1.0-rc.1` (versione di prova) o `0.1.0`, va scritto uguale ovunque. L'etichetta
è lo stesso numero con una `v` davanti.

1. Cambiate il numero in `Cargo.toml`, alla riga `version` sotto `[workspace.package]`.
2. Scrivete lo stesso numero nella riga `invoice-core = { version = "…", path = "../core" }` di `crates/cli/Cargo.toml`
   e di `crates/app/Cargo.toml`. Per le versioni di prova è indispensabile: senza, `cargo` si ferma con un errore.
3. Aggiornate `Cargo.lock` con `cargo update --workspace`.
4. Rigenerate le note di terze parti: il loro controllo guarda anche `Cargo.toml` e `Cargo.lock`, e senza questo passo
   le verifiche falliscono. Nell'ordine:
   1. in `crates/app/ui`, `npm ci` (scarica le dipendenze dell'interfaccia);
   2. dalla cartella principale, `python3 tools/third-party-notices.py --fetch` (scarica quelle di Rust);
   3. `python3 tools/third-party-notices.py` (riscrive il file);
   4. in `crates/app/ui`, `npx vitest --clearCache`.
5. Controllate: `python3 tools/third-party-notices.py --check` e `tools/release-check.sh v0.1.0-rc.1` (con la vostra
   versione).
6. Fate il commit su un ramo e aprite una pull request: la Action «Release» costruisce i pacchetti con il numero nuovo,
   senza rilasciarli. Quando le verifiche sono verdi, portatela su `main`.
7. Create l'etichetta su quel commit e inviatela: `git tag v0.1.0-rc.1`, poi `git push origin v0.1.0-rc.1`.
8. Aspettate la Action «Release» nella scheda Actions di GitHub. Controlla che l'etichetta coincida con la versione, rifà
   le verifiche, costruisce i pacchetti sui tre sistemi e crea il rilascio **come bozza**. Se il numero contiene `-rc`
   (versione di prova), la bozza è segnata «pre-release».
9. Nella pagina dei rilasci scaricate i file dalla bozza e provateli (lista «Pacchetti» del `README.md`). La bozza ha sette
   file.
10. Se tutto va bene, pubblicate la bozza dalla stessa pagina. **Nessun passo la pubblica da solo.**

Chi ha provato una `rc` con il `.deb` e installa poi la versione finale dovrebbe sentirsi dire da `apt` che è un passo indietro
(«downgrade»): per il sistema `0.1.0` è più vecchia di `0.1.0-rc.1`. Cosa chiede di preciso `apt` è da provare.

Se qualcosa va storto:

- se un pacchetto non si costruisce, il rilascio non viene creato: non esistono rilasci a metà;
- per rifare la stessa versione dopo un errore passeggero, rilanciate la Action; se la bozza c'è già, cancellatela prima;
- se va corretto il codice, meglio un numero nuovo (`rc.2`) che spostare un'etichetta già inviata.

La stessa Action costruisce i pacchetti, senza rilasciarli e senza segreti, anche sulle pull request che toccano i file
dei pacchetti, la versione o le dipendenze di Rust.

## Firma: come aggiungere i certificati di Apple

Oggi non ci sono certificati. Il pacchetto per macOS ha solo una firma locale («ad hoc»), senza la quale non partirebbe
su Apple Silicon; il testo del rilascio dice che i pacchetti non sono firmati.

Per firmare e far notarizzare (il controllo automatico di Apple) l'app servono un account Apple Developer e un
certificato «Developer ID Application». Su GitHub, in Settings → Secrets and variables → Actions, aggiungete questi sei
segreti, con questi nomi:

| Segreto | Cosa contiene |
|---|---|
| `APPLE_CERTIFICATE` | il certificato con la chiave privata, esportato in un file `.p12` e codificato in base64 (`base64 -i certificato.p12`) |
| `APPLE_CERTIFICATE_PASSWORD` | la password scelta per il file `.p12` |
| `APPLE_SIGNING_IDENTITY` | il nome del certificato, come compare nel portachiavi (`Developer ID Application: …`) |
| `APPLE_ID` | l'indirizzo dell'account Apple Developer |
| `APPLE_PASSWORD` | una «password per le app» di quell'account, non la password principale |
| `APPLE_TEAM_ID` | il codice del gruppo di sviluppo |

- O tutti e sei, o nessuno: se c'è il certificato e ne manca un altro, la Action si ferma.
- Il testo del rilascio si adegua da solo.
- La riga di comando per macOS resta senza firma di Apple: la Action firma solo l'app.
- I segreti vengono usati solo per le etichette di versione. Certificati, chiavi e password non vanno mai nel repository.
- Questa strada **non è mai stata provata**: al primo rilascio firmato controllate che l'app si apra senza avvisi.

## Firma per Windows: non è ancora preparata

Senza firma SmartScreen mostra «PC protetto da Windows». I certificati per Windows si usano in modi molto diversi (un
file, un dispositivo fisico, un servizio in cloud): preparare la Action senza sapere quale sarà vorrebbe dire scrivere
alla cieca. Quando il certificato ci sarà, andrà aggiunto il passo che firma e cambiato `--signed-windows no` in
`release.yml`, che oggi è fisso.

## Linux

Non c'è una firma di sistema: valgono le somme di controllo.

## Su Linux solo il `.deb`, niente AppImage

Deciso dall'utente il 27 dicembre 2026, prima della prima versione di prova.

Un'AppImage porta con sé circa 200 file di librerie di sistema (WebKitGTK, GTK e altre), per lo più con licenza LGPL.
`THIRD-PARTY-NOTICES.md` dice che quelle librerie sono usate ma non distribuite: con l'AppImage non sarebbe vero. Il
`.deb` non le contiene: le chiede al sistema, che le fornisce e le aggiorna.

Il prezzo: l'app si installa solo su Debian, Ubuntu e derivate. Per le altre distribuzioni non c'è ancora un pacchetto.

Per riportare l'AppImage servono note complete sulle librerie che contiene: l'elenco preso dal pacchetto costruito, una
per una con versione e licenza, i testi delle licenze (LGPL e le altre) e dove trovare i sorgenti corrispondenti.
