//! The `render` command.

use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, IsTerminal, Write};
use std::path::Path;

use invoice_core::{RenderError, View, render, stylesheet_text, write_new_file};

use crate::args::RenderArgs;
use crate::{Failure, document};

const NOT_ON_TERMINAL: &str = "L'HTML non viene scritto sul terminale: \
    usare -o <file> oppure redirigere l'output.";

pub fn command(args: &RenderArgs, out: &mut dyn Write) -> Result<u8, Failure> {
    if would_flood_the_terminal(args.output.as_deref(), std::io::stdout().is_terminal()) {
        return Err(Failure::usage(NOT_ON_TERMINAL));
    }
    if let Some(output) = &args.output
        && same_file(output, &args.file)
    {
        return Err(Failure::usage(
            "Il file di --output è il file di ingresso: scegliere un altro nome.",
        ));
    }
    if args.view.is_some() && args.xsl.is_some() {
        return Err(Failure::usage(
            "--xsl e --view non si usano insieme: --xsl sostituisce la vista.",
        ));
    }
    let xml = document::xml(&args.file)?;
    let body = document::body_index(&xml, args.body)?;
    let view = view(args.view.as_deref(), args.xsl.as_deref())?;
    let html = render(&xml, Some(body), &view).map_err(|e| Failure::runtime(e.to_string()))?;
    match &args.output {
        Some(path) => save(path, html.as_bytes(), args.force)?,
        None => out.write_all(html.as_bytes())?,
    }
    Ok(0)
}

/// Markup built from an invoice goes to a file or to another program.
fn would_flood_the_terminal(output: Option<&Path>, stdout_is_terminal: bool) -> bool {
    output.is_none() && stdout_is_terminal
}

/// The stylesheet of the user, if given, or else the view called `name`.
fn view(name: Option<&str>, xsl: Option<&Path>) -> Result<View, Failure> {
    Ok(match (xsl, name) {
        (Some(path), _) => {
            let unreadable = |_| RenderError::Stylesheet("non leggibile dal disco".into());
            let text = fs::read(path)
                .map_err(unreadable)
                .and_then(|xsl| stylesheet_text(&xsl))
                .map_err(|e| Failure::runtime(e.to_string()))?;
            View::Custom(text.into())
        }
        (None, Some("completa")) => View::Completa,
        (None, _) => View::Semplificata,
    })
}

/// Whether `output` exists and is the file at `input`, however either is named.
fn same_file(output: &Path, input: &Path) -> bool {
    let (Ok(canonical_output), Ok(canonical_input)) =
        (fs::canonicalize(output), fs::canonicalize(input))
    else {
        return false;
    };
    if canonical_output == canonical_input {
        return true;
    }
    // Where names ignore case, two canonical paths can still be one file.
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let identity = |path| fs::metadata(path).map(|m| (m.dev(), m.ino())).ok();
        identity(&canonical_output) == identity(&canonical_input)
    }
    #[cfg(not(unix))]
    false
}

fn save(path: &Path, bytes: &[u8], force: bool) -> Result<(), Failure> {
    let failed = || Failure::runtime(format!("Impossibile scrivere «{}».", path.display()));
    if force {
        return replace(path, bytes).map_err(|_| failed());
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

/// Writes beside `path` and renames over it: a failure leaves the old file
/// whole, and a symbolic link is replaced rather than written through. On Unix
/// the new file has the permissions of the old one.
fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let folder = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let temporary = write_new_file(folder, "invoice-render.tmp", &[])?;
    let written = fill(&temporary, path, bytes).and_then(|()| fs::rename(&temporary, path));
    written.inspect_err(|_| {
        let _ = fs::remove_file(&temporary);
    })
}

/// Writes the empty file `temporary`, which is going to replace `old`.
fn fill(temporary: &Path, old: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).open(temporary)?;
    // Before the content, which the old file may have kept private.
    #[cfg(unix)]
    if let Ok(metadata) = fs::metadata(old) {
        use std::os::unix::fs::PermissionsExt;
        let mode = metadata.permissions().mode() & 0o777;
        file.set_permissions(fs::Permissions::from_mode(mode))?;
    }
    #[cfg(not(unix))]
    let _ = old;
    file.write_all(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_is_never_dumped_on_a_terminal() {
        let file = Some(Path::new("out.html"));
        assert!(would_flood_the_terminal(None, true));
        assert!(!would_flood_the_terminal(None, false));
        assert!(!would_flood_the_terminal(file, true));
        assert!(!would_flood_the_terminal(file, false));
    }
}
