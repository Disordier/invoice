mod args;
mod attachments;
mod document;
mod italian;
mod listing;
mod pec;
mod render;
mod terminal;
mod verify;

use std::ffi::OsString;
use std::io::{BufWriter, Write};
use std::process::ExitCode;

use clap::FromArgMatches;
use clap::error::ErrorKind;

use args::{Cli, Command};
use invoice_core::{CappedAllocator, start_renderer_if_asked};
use terminal::{Out, clean, warn};

/// Caps the memory of the process that applies a stylesheet of the user.
#[global_allocator]
static ALLOCATOR: CappedAllocator = CappedAllocator;

/// Exit codes, as documented in `--help` and in the README.
const RUNTIME_ERROR: u8 = 1;
const USAGE_ERROR: u8 = 2;
const NOT_VALID: u8 = 3;
const INTERNAL_ERROR: u8 = 70;

/// Why a command stopped; the message is for the user.
struct Failure {
    code: u8,
    message: String,
}

impl Failure {
    fn runtime(message: impl Into<String>) -> Failure {
        Failure {
            code: RUNTIME_ERROR,
            message: message.into(),
        }
    }

    fn usage(message: impl Into<String>) -> Failure {
        Failure {
            code: USAGE_ERROR,
            message: message.into(),
        }
    }
}

/// Only writing the output is propagated with `?`.
impl From<std::io::Error> for Failure {
    fn from(_: std::io::Error) -> Failure {
        Failure::runtime("Impossibile scrivere l'output.")
    }
}

fn main() -> ExitCode {
    start_renderer_if_asked();
    // A panic message may quote an invoice: it must never reach the terminal.
    // The hook does nothing else, so that a panic on a thread of the library
    // still becomes its error.
    std::panic::set_hook(Box::new(|_| {}));
    let code = std::panic::catch_unwind(command_line).unwrap_or_else(|_| {
        warn("Errore interno imprevisto.");
        INTERNAL_ERROR
    });
    ExitCode::from(code)
}

/// The whole program, returning its exit code.
fn command_line() -> u8 {
    #[cfg(debug_assertions)]
    if let Ok(message) = std::env::var("INVOICE_TEST_PANIC") {
        panic!("{message}");
    }
    // Stands for the XSLT thread of the library, which is joined and handled.
    #[cfg(debug_assertions)]
    if let Ok(message) = std::env::var("INVOICE_TEST_THREAD_PANIC") {
        assert!(
            std::thread::spawn(move || panic!("{message}"))
                .join()
                .is_err()
        );
    }

    let mut out = BufWriter::new(Out::new(std::io::stdout().lock()));
    let result = run(std::env::args_os().collect(), &mut out)
        .and_then(|code| Ok(out.flush().map(|()| code)?));
    result.unwrap_or_else(|failure| {
        warn(&clean(&failure.message));
        failure.code
    })
}

fn run(arguments: Vec<OsString>, out: &mut dyn Write) -> Result<u8, Failure> {
    let parsed = italian::command()
        .try_get_matches_from(arguments)
        .and_then(|matches| Cli::from_arg_matches(&matches));
    let cli = match parsed {
        Ok(cli) => cli,
        Err(error) => match error.kind() {
            ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => {
                write!(out, "{}", error.render())?;
                return Ok(0);
            }
            ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => {
                warn(error.render().to_string().trim_end());
                return Ok(USAGE_ERROR);
            }
            _ => return Err(Failure::usage(italian::message(&error))),
        },
    };
    match cli.command {
        Command::Scan(args) => listing::scan_command(&args, out),
        Command::List(args) => listing::list_command(&args, out),
        Command::Render(args) => render::command(&args, out),
        Command::Verify(args) => verify::command(&args, out),
        Command::Attachments(args) => attachments::command(&args, out),
        Command::Pec(command) => pec::system_command(&command, out),
    }
}
