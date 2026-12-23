//! The `render` command.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::Path;

use invoice_core::{View, render};

use crate::args::RenderArgs;
use crate::{Failure, document};

const NEEDS_OFFICIAL: &str = "La vista ministeriale richiede il foglio di stile ufficiale, \
    che non è incluso nel programma: scaricarlo dal sito dell'Agenzia delle Entrate \
    e indicarlo con --xsl <file>.";

pub fn command(args: &RenderArgs, out: &mut dyn Write) -> Result<u8, Failure> {
    let view = view(args.view.as_deref(), args.xsl.as_deref())?;
    let xml = document::xml(&args.file)?;
    let body = document::body_index(&xml, args.body)?;
    let html = render(&xml, Some(body), &view).map_err(|e| Failure::runtime(e.to_string()))?;
    match &args.output {
        Some(path) => save(path, html.as_bytes(), args.force)?,
        None => out.write_all(html.as_bytes())?,
    }
    Ok(0)
}

fn view(name: Option<&str>, xsl: Option<&Path>) -> Result<View, Failure> {
    let xsl = xsl.map(Path::to_path_buf);
    match (name, xsl) {
        (None, Some(path)) => Ok(View::Custom(path)),
        (Some("ministeriale"), Some(path)) => Ok(View::Ministeriale(path)),
        (Some("ministeriale"), None) => Err(Failure::usage(NEEDS_OFFICIAL)),
        (Some(_), Some(_)) => Err(Failure::usage(
            "--xsl si può usare da solo o con --view ministeriale.",
        )),
        (Some("completa"), None) => Ok(View::Completa),
        (_, None) => Ok(View::Semplificata),
    }
}

fn save(path: &Path, bytes: &[u8], force: bool) -> Result<(), Failure> {
    let failed = || Failure::runtime(format!("Impossibile scrivere «{}».", path.display()));
    if force {
        return fs::write(path, bytes).map_err(|_| failed());
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| match error.kind() {
            ErrorKind::AlreadyExists => Failure::runtime(format!(
                "Il file «{}» esiste già: usare --force per sovrascriverlo.",
                path.display()
            )),
            _ => failed(),
        })?;
    file.write_all(bytes).map_err(|_| {
        // Ours, and incomplete.
        let _ = fs::remove_file(path);
        failed()
    })
}
