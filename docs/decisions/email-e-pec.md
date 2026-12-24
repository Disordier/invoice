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

La dimensione del file è limitata a 100 MB da `read_invoice_file`, con cui va letto il messaggio.
