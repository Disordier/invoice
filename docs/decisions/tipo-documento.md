# Tabella TipoDocumento

Fonte unica per `crates/core/src/doctype.rs`. Scaricata il 2026-12-23.

## Versione usata

Specifiche tecniche FatturaPA **versione 1.5** (20 novembre 2026), l'ultima pubblicata. La pagina ufficiale la indica
come "documentazione valida dal 11 gennaio 2027"; fino ad allora è in vigore la versione 1.4 (vedi sotto).

Pagina: https://www.fatturapa.gov.it/it/norme-e-regole/documentazione-fattura-elettronica/formato-fatturapa/

I file seguenti stanno sotto `https://www.fatturapa.gov.it/export/documenti/fatturapa/v1.5/`
(la data è l'intestazione HTTP `Last-Modified`).

| File | Data | Uso |
|---|---|---|
| `RappresentazioneTabellareFattOrdinaria.pdf` / `.xlsx` | 24 e 25 novembre 2026 | testi TD01-TD06, TD16-TD29 |
| `RappresentazioneTabellareFattSemplificata.pdf` / `.xlsx` | 25 e 26 novembre 2026 | testi TD07-TD09 |
| `Specifiche_tecniche_del_formato_FatturaPA_V1.5.pdf` | 24 novembre 2026 | versione, data, controllo dei testi |
| `Schema_VFPR12_v1.2.4.xsd`, `Schema_VFPA12_v1.2.4.xsd`, `Schema_VFSM10_v1.0.3.xsd` | 24 e 25 novembre 2026 | controllo dell'elenco dei codici |

L'elenco dei codici coincide in tutti i documenti. Negli XSD ordinari i testi di TD20 ("ex art. 6 c.9-bis
d.lgs. 471/97 o ...") e TD29 ("art. 72 del D.Lgs. 10/2026") differiscono dalle specifiche tecniche e dalla
rappresentazione tabellare, che concordano tra loro e sono quelle trascritte qui.

## Titolo nelle viste

Le viste intitolano il documento senza i riferimenti normativi (`doc_type_title`): "TD24 – Fattura differita",
non "... di cui all'art. 72, comma 4, lett. a), del D.Lgs. 10/2026". I riferimenti cambiano da una versione
all'altra del tracciato e su una fattura emessa prima sarebbero sbagliati. La descrizione ufficiale completa
resta in `doc_type_label` e nell'uscita JSON di `list`.

## Tabella

Testi della rappresentazione tabellare, con la sola iniziale resa maiuscola. TD07-TD09 sono della fattura
semplificata (FSM10), gli altri della fattura ordinaria (FPA12/FPR12).

| Codice | Descrizione |
|---|---|
| TD01 | Fattura |
| TD02 | Acconto/anticipo su fattura |
| TD03 | Acconto/anticipo su parcella |
| TD04 | Nota di credito |
| TD05 | Nota di debito |
| TD06 | Parcella |
| TD07 | Fattura semplificata |
| TD08 | Nota di credito semplificata |
| TD09 | Nota di debito semplificata |
| TD16 | Integrazione fattura reverse charge interno |
| TD17 | Integrazione/autofattura per acquisto servizi dall'estero |
| TD18 | Integrazione per acquisto di beni intraunionali |
| TD19 | Integrazione/autofattura per acquisto di beni da soggetti non residenti (art. 64, comma 2, e art. 72, comma 5, del D.Lgs. 10/2026) |
| TD20 | Autofattura per regolarizzazione e integrazione delle fatture (ex art. 31, c.11, TU Sanzioni tributarie amministrative e penali o art. 97, comma 5, del D.Lgs. 10/2026) |
| TD21 | Autofattura per splafonamento |
| TD22 | Estrazione beni da Deposito IVA |
| TD23 | Estrazione beni da Deposito IVA con versamento dell'IVA |
| TD24 | Fattura differita di cui all'art. 72, comma 4, lett. a), del D.Lgs. 10/2026 |
| TD25 | Fattura differita di cui all'art. 72, comma 4, lett. b), del D.Lgs. 10/2026 |
| TD26 | Cessione di beni ammortizzabili e passaggi interni (art. 63 del D.Lgs. 10/2026) |
| TD27 | Fattura per autoconsumo o per cessioni gratuite senza rivalsa |
| TD28 | Acquisti da San Marino con IVA (fattura cartacea) |
| TD29 | Comunicazione per omessa o irregolare fatturazione (art. 31, comma 10, del TU Sanzioni tributarie amministrative e penali) |

## Differenze rispetto alla versione 1.4

La 1.4 è valida dal 1 aprile 2025. Testi dalla sua rappresentazione tabellare ordinaria
(https://www.fatturapa.gov.it/export/documenti/fatturapa/v1.4/RappresentazioneTabellareFattOrdinaria-1.xlsx).
La 1.5 cambia solo le descrizioni, per i riferimenti al D.Lgs. 10/2026 e "intraunionali"; i codici sono gli stessi.

| Codice | Descrizione nella 1.4 |
|---|---|
| TD18 | Integrazione per acquisto di beni intracomunitari |
| TD19 | Integrazione/autofattura per acquisto di beni ex art.17 c.2 DPR 633/72 |
| TD20 | Autofattura per regolarizzazione e integrazione delle fatture (ex art. 6 c.9-bis d.lgs. 471/97 o art. 46 c.5 d.l. 331/93) |
| TD24 | Fattura differita di cui all'art. 21, comma 4, terzo periodo lett. a) DPR 633/72 |
| TD25 | Fattura differita di cui all'art. 21, comma 4, terzo periodo lett. b) DPR 633/72 |
| TD26 | Cessione di beni ammortizzabili e per passaggi interni (ex art.36 DPR 633/72) |
| TD29 | Comunicazione per omessa o irregolare fatturazione (art. 6, comma 8, D.Lgs. 471/97) |
