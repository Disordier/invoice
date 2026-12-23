//! Writes a folder of synthetic invoices to try the application at size:
//! `cargo run -p invoice-core --release --example gen_load -- <cartella> <n>`.

#[path = "../tests/common/load_gen.rs"]
// The expected answers are for the load test.
#[allow(dead_code)]
mod load_gen;

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut arguments = std::env::args_os().skip(1);
    let folder = arguments.next().map(PathBuf::from);
    let files = arguments.next().and_then(|n| n.to_str()?.parse().ok());
    let (Some(folder), Some(files), None) = (folder, files, arguments.next()) else {
        eprintln!("uso: gen_load <cartella> <numero di file>");
        return ExitCode::FAILURE;
    };

    match load_gen::write(&folder, files) {
        Ok(expected) => {
            println!("Scritti {files} file, {} fatture.", expected.invoices);
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("Impossibile scrivere le fatture: {error}");
            ExitCode::FAILURE
        }
    }
}
