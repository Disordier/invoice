# Tabelle dei codici FatturaPA

Testi usati dalle viste Semplificata e Completa (`crates/core/xsl/comune.xsl.inc`). Scaricati il 2026-12-23.
La tabella `TipoDocumento` è in `tipo-documento.md`. Il test `ogni_codice_ha_la_descrizione_ufficiale` legge questo file
e controlla che i due fogli mostrino esattamente questi testi.

## Fonte

Specifiche tecniche FatturaPA **versione 1.5**, la stessa di `tipo-documento.md`, che riporta anche la pagina ufficiale
e le note sulla validità. File sotto `https://www.fatturapa.gov.it/export/documenti/fatturapa/v1.5/`:

| File | SHA-256 | Uso |
|---|---|---|
| `RappresentazioneTabellareFattOrdinaria.xlsx` | `29a5ecb6082a3bec1368208ff35d96ffe510e43ae6ee5764ee36948f8415d1d8` | tutte le tabelle |
| `RappresentazioneTabellareFattSemplificata.xlsx` | `76cfa2466622936a5e5ba526e82de7a47e8497c45e482f5b400e677a36fd37ca` | controllo di `RegimeFiscale` e `Natura` |
| `Schema_VFPR12_v1.2.4.xsd` | `0b238434b0ad24c4cfc543afd6d1adcabc5978cdeab0b4235b0bc72f748e7b31` | N2, N3, N6; controllo dell'elenco dei codici |
| `Schema_VFSM10_v1.0.3.xsd` | `1935e450005087ea69dc20abe5200db7f9c2cbbb59985aae8f7552b5036f3f8c` | controllo dell'elenco dei codici |

## Criteri di trascrizione

- Testo della rappresentazione tabellare ordinaria, con iniziale maiuscola e spazi doppi ridotti a uno. Per RF10 e RF16
  la spaziatura è quella della tabellare semplificata, che non ha i refusi dell'altra.
- **N2, N3 e N6** non sono più ammessi dal 2021 e mancano nella tabellare: il testo viene dallo schema XSD, che li
  elenca ancora. Servono per le fatture emesse prima.
- I testi sono quelli della 1.5 anche per le fatture più vecchie, come per `TipoDocumento`: i riferimenti normativi
  possono quindi essere diversi da quelli in vigore alla data della fattura.
- Un codice assente dalle tabelle (per esempio RF03, che manca anche nello schema) è mostrato da solo, senza descrizione.
- Nello schema XSD alcune descrizioni hanno parole diverse (per esempio RF01 "Regime ordinario"). Vale la tabellare.

Le voci brevi dei campi `EsigibilitaIVA`, `SocioUnico`, `StatoLiquidazione`, `SoggettoEmittente` e
`TipoCessionePrestazione`, e il tipo di `ScontoMaggiorazione`, vengono dai "valori ammessi" della stessa tabellare.

## RegimeFiscale

| Codice | Descrizione |
|---|---|
| RF01 | Ordinario |
| RF02 | Contribuenti minimi (art.1, c.96-117, L. 244/07) |
| RF04 | Produttori agricoli; attività agricole connesse (Artt. 133 e 135 del D.Lgs. 10/2026) |
| RF05 | Vendita sali e tabacchi (art. 139, comma 1, lett. a), del D.Lgs. 10/2026) |
| RF06 | Commercio fiammiferi |
| RF07 | Editoria (Art. 139, comma 1, lett. b), del D.Lgs. 10/2026) |
| RF08 | Telefonia/telecomunicazioni (Art. 139, comma 1, lett. c), del D.Lgs. 10/2026) |
| RF09 | Rivendita documenti di viaggio e sosta (Art. 139, comma 1, lett. d), del D.Lgs. 10/2026) |
| RF10 | Intrattenimenti, giochi e altre attività (Art. 139, comma 6, del D.Lgs. 10/2026) |
| RF11 | Agenzie di viaggio e turismo (Art. 141 del D.Lgs. 10/2026) |
| RF12 | Agriturismo (art.5, c.2, L. 413/91) |
| RF13 | Vendite a domicilio (art. 39, c. 6 D.Lgs. 33/2025) |
| RF14 | Rivendita beni usati, arte e antiquariato (Artt. 143, 147 del D.Lgs. 10/2026) |
| RF15 | Agenzie di vendite all'asta beni usati (Art. 148 del D.Lgs. 10/2026) |
| RF16 | IVA per cassa P.A. (Art. 24, comma 5, del D.Lgs. 10/2026) |
| RF17 | IVA per cassa (Art. 132 del D.Lgs. 10/2026) |
| RF18 | Altro |
| RF19 | Regime forfetario (Artt. 232-243, D.Lgs. 117/2026) |
| RF20 | Regime transfrontaliero di Franchigia IVA (Direttiva UE 2020/285) |
| RF21 | Regime forfetario di cui all’art. 86 del Decreto Legislativo n. 117 del 3 luglio 2017 |

## CondizioniPagamento

| Codice | Descrizione |
|---|---|
| TP01 | Pagamento a rate |
| TP02 | Pagamento completo |
| TP03 | Anticipo |

## ModalitaPagamento

| Codice | Descrizione |
|---|---|
| MP01 | Contanti |
| MP02 | Assegno |
| MP03 | Assegno circolare |
| MP04 | Contanti presso Tesoreria |
| MP05 | Bonifico |
| MP06 | Vaglia cambiario |
| MP07 | Bollettino bancario |
| MP08 | Carta di pagamento |
| MP09 | RID |
| MP10 | RID utenze |
| MP11 | RID veloce |
| MP12 | RIBA |
| MP13 | MAV |
| MP14 | Quietanza erario |
| MP15 | Giroconto su conti di contabilità speciale |
| MP16 | Domiciliazione bancaria |
| MP17 | Domiciliazione postale |
| MP18 | Bollettino di c/c postale |
| MP19 | SEPA Direct Debit |
| MP20 | SEPA Direct Debit CORE |
| MP21 | SEPA Direct Debit B2B |
| MP22 | Trattenuta su somme già riscosse |
| MP23 | PagoPA |

## Natura

| Codice | Descrizione |
|---|---|
| N1 | Escluse ex art. 29 del D.Lgs. 10/2026 |
| N2 | Non soggette |
| N2.1 | Non soggette ad IVA ai sensi dell’art. 2, comma1, art.15, artt. 17-20, art.22 D.Lgs. 10/2026 |
| N2.2 | Non soggette - altri casi |
| N3 | Non imponibili |
| N3.1 | Non imponibili - esportazioni |
| N3.2 | Non imponibili - cessioni intraunionali |
| N3.3 | Non imponibili - cessioni verso San Marino |
| N3.4 | Non imponibili - operazioni assimilate alle cessioni all'esportazione |
| N3.5 | Non imponibili - a seguito di dichiarazioni d'intento |
| N3.6 | Non imponibili - altre operazioni che non concorrono alla formazione del plafond |
| N4 | Esenti |
| N5 | Regime del margine / IVA non esposta in fattura |
| N6 | Inversione contabile (per le operazioni in reverse charge ovvero nei casi di autofatturazione per acquisti extra UE di servizi ovvero per importazioni di beni nei soli casi previsti) |
| N6.1 | Inversione contabile - cessione di rottami e altri materiali di recupero |
| N6.2 | Inversione contabile - cessione di oro e argento ai sensi della legge 7/2000 nonché di oreficeria usata ad OPO |
| N6.3 | Inversione contabile - subappalto nel settore edile |
| N6.4 | Inversione contabile - cessione di fabbricati |
| N6.5 | Inversione contabile - cessione di telefoni cellulari |
| N6.6 | Inversione contabile - cessione di prodotti elettronici |
| N6.7 | Inversione contabile - prestazioni comparto edile e settori connessi |
| N6.8 | Inversione contabile - operazioni settore energetico |
| N6.9 | Inversione contabile - altri casi |
| N7 | IVA assolta in altro Stato UE e regimi OSS/IOSS (prestazione di servizi di telecomunicazioni, tele-radiodiffusione ed elettronici art. 23 e artt. 149-151 del D.Lgs. 10/2026) |

## TipoCassa

| Codice | Descrizione |
|---|---|
| TC01 | Cassa nazionale previdenza e assistenza avvocati e procuratori legali |
| TC02 | Cassa previdenza dottori commercialisti |
| TC03 | Cassa previdenza e assistenza geometri |
| TC04 | Cassa nazionale previdenza e assistenza ingegneri e architetti liberi professionisti |
| TC05 | Cassa nazionale del notariato |
| TC06 | Cassa nazionale previdenza e assistenza ragionieri e periti commerciali |
| TC07 | Ente nazionale assistenza agenti e rappresentanti di commercio (ENASARCO) |
| TC08 | Ente nazionale previdenza e assistenza consulenti del lavoro (ENPACL) |
| TC09 | Ente nazionale previdenza e assistenza medici (ENPAM) |
| TC10 | Ente nazionale previdenza e assistenza farmacisti (ENPAF) |
| TC11 | Ente nazionale previdenza e assistenza veterinari (ENPAV) |
| TC12 | Ente nazionale previdenza e assistenza impiegati dell'agricoltura (ENPAIA) |
| TC13 | Fondo previdenza impiegati imprese di spedizione e agenzie marittime |
| TC14 | Istituto nazionale previdenza giornalisti italiani (INPGI) |
| TC15 | Opera nazionale assistenza orfani sanitari italiani (ONAOSI) |
| TC16 | Cassa autonoma assistenza integrativa giornalisti italiani (CASAGIT) |
| TC17 | Ente previdenza periti industriali e periti industriali laureati (EPPI) |
| TC18 | Ente previdenza e assistenza pluricategoriale (EPAP) |
| TC19 | Ente nazionale previdenza e assistenza biologi (ENPAB) |
| TC20 | Ente nazionale previdenza e assistenza professione infermieristica (ENPAPI) |
| TC21 | Ente nazionale previdenza e assistenza psicologi (ENPAP) |
| TC22 | INPS |

## TipoRitenuta

| Codice | Descrizione |
|---|---|
| RT01 | Ritenuta persone fisiche |
| RT02 | Ritenuta persone giuridiche |
| RT03 | Contributo INPS |
| RT04 | Contributo ENASARCO |
| RT05 | Contributo ENPAM |
| RT06 | Altro contributo previdenziale |
