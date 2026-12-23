//! Replaces the English strings built into clap.

use clap::error::{ContextKind, ContextValue, Error, ErrorKind};
use clap::{Arg, ArgAction, ColorChoice, Command, CommandFactory};

use crate::args::Cli;

const TEMPLATE: &str = "{about-with-newline}\nUso: {usage}\n\n{all-args}{after-help}";
const OPTIONS: &str = "Opzioni";

/// The command line with Italian help.
pub fn command() -> Command {
    let version = Arg::new("version")
        .short('V')
        .long("version")
        .action(ArgAction::Version)
        .help("Mostra la versione")
        .help_heading(OPTIONS);
    localize(Cli::command()).arg(version)
}

fn localize(command: Command) -> Command {
    let help = Arg::new("help")
        .short('h')
        .long("help")
        .action(ArgAction::Help)
        .help("Mostra questo aiuto")
        .help_heading(OPTIONS);
    command
        .help_template(TEMPLATE)
        .color(ColorChoice::Never)
        .disable_help_flag(true)
        .disable_help_subcommand(true)
        .disable_version_flag(true)
        .subcommand_help_heading("Comandi")
        .subcommand_value_name("COMANDO")
        .mut_args(|arg| {
            let heading = if arg.is_positional() {
                "Argomenti"
            } else {
                OPTIONS
            };
            // clap accepts the two settings only where there is a value.
            let valued = arg.get_action().takes_values();
            arg.help_heading(heading)
                .hide_default_value(valued)
                .hide_possible_values(valued)
        })
        .arg(help)
        .mut_subcommands(localize)
}

/// What is wrong with the arguments.
pub fn message(error: &Error) -> String {
    let text = |kind| match error.get(kind) {
        Some(ContextValue::String(value)) => value.clone(),
        Some(ContextValue::Strings(values)) => values.join(", "),
        _ => String::new(),
    };
    let argument = text(ContextKind::InvalidArg);
    let value = text(ContextKind::InvalidValue);
    let what = match error.kind() {
        ErrorKind::UnknownArgument => format!("Argomento non riconosciuto: '{argument}'."),
        ErrorKind::InvalidSubcommand => {
            format!(
                "Comando non riconosciuto: '{}'.",
                text(ContextKind::InvalidSubcommand)
            )
        }
        ErrorKind::InvalidValue | ErrorKind::ValueValidation => {
            let mut what = if value.is_empty() {
                format!("Manca il valore per '{argument}'.")
            } else {
                format!("Valore non valido '{value}' per '{argument}'.")
            };
            let allowed = text(ContextKind::ValidValue);
            if !allowed.is_empty() {
                what.push_str(&format!(" Valori ammessi: {allowed}."));
            }
            what
        }
        ErrorKind::MissingRequiredArgument => {
            format!("Mancano argomenti obbligatori: {argument}.")
        }
        ErrorKind::MissingSubcommand => "Manca il comando.".to_owned(),
        ErrorKind::ArgumentConflict => {
            let other = text(ContextKind::PriorArg);
            if other == argument {
                format!("L'opzione '{argument}' è ripetuta.")
            } else {
                format!("L'opzione '{argument}' non può essere usata insieme a '{other}'.")
            }
        }
        ErrorKind::NoEquals
        | ErrorKind::TooManyValues
        | ErrorKind::TooFewValues
        | ErrorKind::WrongNumberOfValues => {
            format!("Numero di valori non valido per '{argument}'.")
        }
        ErrorKind::InvalidUtf8 => "Un argomento non è un testo valido.".to_owned(),
        _ => "Argomenti non validi.".to_owned(),
    };
    format!("Errore: {what} Per l'aiuto aggiungere --help al comando.")
}

#[cfg(test)]
mod tests {
    /// clap checks the definition only in debug builds, by panicking.
    #[test]
    fn the_command_line_is_well_formed() {
        super::command().debug_assert();
    }
}
