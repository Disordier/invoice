use clap::Parser;

/// Visualizzatore di fatture elettroniche.
#[derive(Parser)]
#[command(name = "invoice", version)]
struct Cli {}

fn main() {
    Cli::parse();
}
