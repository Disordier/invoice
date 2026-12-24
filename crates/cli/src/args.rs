//! The commands and their options. All the help texts are in Italian.

use std::path::PathBuf;

use clap::builder::PossibleValuesParser;
use clap::{Args, Parser, Subcommand, value_parser};

const EXIT_CODES: &str = "\
Codici di uscita:
  0   operazione riuscita
  1   errore durante l'esecuzione
  2   comando o argomenti errati
  3   'verify --strict': almeno una firma non è valida, o un allegato del
      messaggio non è leggibile
  70  errore interno imprevisto";

#[derive(Parser)]
#[command(
    name = "invoice",
    version,
    about = "Visualizzatore di fatture elettroniche.",
    after_help = EXIT_CODES,
    override_usage = "invoice <COMANDO>"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    #[command(
        about = "Aggiorna l'indice delle fatture di una cartella",
        override_usage = "invoice scan [OPZIONI] <CARTELLA>"
    )]
    Scan(ScanArgs),
    #[command(
        about = "Aggiorna l'indice ed elenca le fatture di una cartella",
        override_usage = "invoice list [OPZIONI] <CARTELLA>",
        after_help = "Ogni riga riporta: data, tipo, numero, cedente, cessionario, segni e file.\n\
                      Segni: [F] firmata, [M] marcata, [P] da PEC, [L n/m] lotto, [*] contrassegnata.\n\
                      Con --json, 'body' è la posizione nel file 'path' oppure, se c'è 'member', \
                      in quell'allegato del messaggio 'path'. Invece --body N di render, verify e \
                      attachments conta le fatture attraverso tutto il messaggio."
    )]
    List(ListArgs),
    #[command(
        about = "Trasforma una fattura in HTML",
        override_usage = "invoice render [OPZIONI] <FILE>",
        after_help = "L'HTML va aperto in un visualizzatore che non esegua script, \
                      perché i fogli di stile personalizzati non vengono controllati."
    )]
    Render(RenderArgs),
    #[command(
        about = "Mostra le firme e le marche temporali di un file",
        override_usage = "invoice verify [OPZIONI] <FILE>"
    )]
    Verify(VerifyArgs),
    #[command(
        about = "Elenca o estrae gli allegati di una fattura",
        override_usage = "invoice attachments [OPZIONI] <FILE>"
    )]
    Attachments(AttachmentsArgs),
    #[command(
        subcommand,
        about = "Caselle PEC: le elenca e ne scarica le fatture",
        override_usage = "invoice pec <COMANDO>",
        after_help = MAILBOXES
    )]
    Pec(PecCommand),
}

#[derive(Subcommand)]
pub enum PecCommand {
    #[command(
        about = "Elenca le caselle PEC",
        override_usage = "invoice pec list [OPZIONI] [CARTELLA]",
        after_help = MAILBOXES
    )]
    List(PecListArgs),
    #[command(
        about = "Scarica le fatture dalle caselle PEC e aggiorna l'indice della cartella",
        override_usage = "invoice pec fetch [OPZIONI] <CARTELLA>",
        after_help = MAILBOXES
    )]
    Fetch(PecFetchArgs),
}

const MAILBOXES: &str = "\
Le caselle si configurano dall'app, non da riga di comando: indirizzo del server,
utente e password, che resta nel portachiavi del sistema. Le caselle vengono
solo lette.";

#[derive(Args)]
pub struct PecListArgs {
    #[arg(
        value_name = "CARTELLA",
        help = "Cartella di lavoro di cui mostrare l'ultima posizione scaricata"
    )]
    pub folder: Option<PathBuf>,
    #[arg(
        long = "dettagli",
        help = "Mostra anche server, porta, utente e cartella della casella"
    )]
    pub details: bool,
}

#[derive(Args)]
pub struct PecFetchArgs {
    #[command(flatten)]
    pub index: IndexArgs,
    #[arg(
        long = "casella",
        value_name = "NOME",
        help = "Solo questa casella, anche se non è attiva (predefinito: tutte le attive)"
    )]
    pub mailbox: Option<String>,
    #[arg(
        long = "riscarica-tutto",
        help = "Rilegge tutti i messaggi, non solo quelli nuovi; chiede conferma"
    )]
    pub again: bool,
    #[arg(
        long = "si",
        requires = "again",
        help = "Non chiede conferma per --riscarica-tutto"
    )]
    pub yes: bool,
}

#[derive(Args)]
pub struct ScanArgs {
    #[command(flatten)]
    pub index: IndexArgs,
    #[arg(
        long,
        help = "Associa l'indice a questa cartella, se era di un'altra: serve quando la \
                cartella è stata spostata o rinominata, e conserva i contrassegni"
    )]
    pub rebind: bool,
}

/// The working folder and its index.
#[derive(Args)]
pub struct IndexArgs {
    #[arg(value_name = "CARTELLA", help = "Cartella che contiene le fatture")]
    pub folder: PathBuf,
    #[arg(
        long,
        value_name = "FILE",
        help = "File dell'indice (predefinito: uno per cartella, tra i dati dell'utente)"
    )]
    pub db: Option<PathBuf>,
}

#[derive(Args)]
pub struct ListArgs {
    #[command(flatten)]
    pub index: IndexArgs,
    #[arg(long, value_name = "ANNO", help = "Solo le fatture di quest'anno")]
    pub year: Option<i32>,
    #[arg(
        long,
        value_name = "MESE",
        value_parser = value_parser!(u32).range(1..=12),
        help = "Solo le fatture di questo mese (da 1 a 12)"
    )]
    pub month: Option<u32>,
    #[arg(
        long,
        value_name = "ID",
        help = "Solo questo cedente: partita IVA con il paese, altrimenti codice fiscale, \
                altrimenti nome in minuscolo"
    )]
    pub supplier: Option<String>,
    #[arg(
        long,
        value_name = "ID",
        help = "Solo questo cessionario, come --supplier"
    )]
    pub customer: Option<String>,
    #[arg(
        long,
        conflicts_with = "unflagged",
        help = "Solo le fatture contrassegnate"
    )]
    pub flagged: bool,
    #[arg(long, help = "Solo le fatture non contrassegnate")]
    pub unflagged: bool,
    #[arg(
        long,
        value_name = "TESTO",
        help = "Solo le fatture che contengono tutte le parole"
    )]
    pub text: Option<String>,
    #[arg(
        long,
        value_name = "N",
        default_value_t = 100,
        help = "Numero massimo di righe (predefinito: 100)"
    )]
    pub limit: u32,
    #[arg(
        long,
        value_name = "N",
        default_value_t = 0,
        help = "Righe da saltare (predefinito: 0)"
    )]
    pub offset: u32,
    #[arg(long, help = "Scrive il risultato in formato JSON")]
    pub json: bool,
    #[arg(
        long,
        help = "Elenca tutti i file saltati per errori, con il motivo: restano \
                nell'elenco finché non vengono corretti o tolti"
    )]
    pub errors: bool,
}

#[derive(Args)]
pub struct RenderArgs {
    #[arg(
        value_name = "FILE",
        help = "Fattura: .xml, .p7m o .tsd, oppure messaggio .eml o .msg"
    )]
    pub file: PathBuf,
    #[arg(
        long,
        value_name = "VISTA",
        value_parser = PossibleValuesParser::new(["semplificata", "completa"]),
        help = "semplificata (predefinita) o completa"
    )]
    pub view: Option<String>,
    #[arg(
        long,
        value_name = "FILE",
        help = "Foglio di stile XSLT 1.0 proprio, al posto delle viste incluse"
    )]
    pub xsl: Option<PathBuf>,
    #[arg(
        long,
        value_name = "N",
        default_value_t = 1,
        help = "Fattura del lotto o del messaggio, a partire da 1 (predefinito: 1)"
    )]
    pub body: u32,
    #[arg(
        short,
        long,
        value_name = "FILE",
        help = "Scrive l'HTML in un file; senza, l'output va rediretto"
    )]
    pub output: Option<PathBuf>,
    #[arg(long, help = "Sovrascrive il file di --output, se esiste")]
    pub force: bool,
}

#[derive(Args)]
pub struct VerifyArgs {
    #[arg(
        value_name = "FILE",
        help = "Fattura: .xml, .p7m o .tsd, oppure messaggio .eml o .msg"
    )]
    pub file: PathBuf,
    #[arg(
        long,
        value_name = "N",
        help = "Solo il file con questa fattura del messaggio, a partire da 1 \
                (predefinito: tutti i file di fattura del messaggio)"
    )]
    pub body: Option<u32>,
    #[arg(long, help = "Scrive il risultato in formato JSON")]
    pub json: bool,
    #[arg(
        long,
        help = "Esce con il codice 3 se una firma non è 'valida' o se un allegato del messaggio \
                non è leggibile"
    )]
    pub strict: bool,
}

#[derive(Args)]
pub struct AttachmentsArgs {
    #[arg(
        value_name = "FILE",
        help = "Fattura: .xml, .p7m o .tsd, oppure messaggio .eml o .msg"
    )]
    pub file: PathBuf,
    #[arg(
        long,
        value_name = "N",
        default_value_t = 1,
        help = "Fattura del lotto o del messaggio, a partire da 1 (predefinito: 1)"
    )]
    pub body: u32,
    #[arg(
        long,
        value_name = "CARTELLA",
        help = "Estrae gli allegati nella cartella, senza sovrascrivere"
    )]
    pub extract: Option<PathBuf>,
    #[arg(long, help = "Scrive il risultato in formato JSON")]
    pub json: bool,
}
