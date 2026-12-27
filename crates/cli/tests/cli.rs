use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use assert_cmd::cargo::cargo_bin;
use serde_json::Value;
use tempfile::TempDir;

const NOTE_VALID: &str = "Nota: \"valida\" indica solo che il documento non è stato modificato dopo la firma. La catena di certificati, la revoca e la scadenza non vengono verificate.";
const NOTE_NAME: &str =
    "Nota: il nome del firmatario è quello dichiarato nel certificato e non è stato verificato.";

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../core/tests/fixtures")
        .join(name)
}

/// A working folder with the given fixtures, and room for the index beside it.
struct Folder {
    temp: TempDir,
}

impl Folder {
    fn new(fixtures: &[&str]) -> Folder {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir(temp.path().join("fatture")).unwrap();
        for name in fixtures {
            fs::copy(fixture(name), temp.path().join("fatture").join(name)).unwrap();
        }
        Folder { temp }
    }

    /// The five invoices of the list tests.
    fn standard() -> Folder {
        Folder::new(&["ordinaria.xml", "ordinaria.xml.p7m", "lotto.xml"])
    }

    fn path(&self) -> PathBuf {
        self.temp.path().join("fatture")
    }

    fn run(&self, command: &str, extra: &[&str]) -> Output {
        let db = self.temp.path().join("index.sqlite");
        let mut args = vec![command.into(), self.path().into_os_string()];
        args.push("--db".into());
        args.push(db.into_os_string());
        args.extend(extra.iter().map(Into::into));
        invoice(&args)
    }
}

fn invoice<S: AsRef<std::ffi::OsStr>>(args: &[S]) -> Output {
    Command::new(cargo_bin("invoice"))
        .args(args)
        .output()
        .expect("failed to run the invoice binary")
}

fn on_file(command: &str, file: &Path, extra: &[&str]) -> Output {
    let mut args = vec![command.into(), file.as_os_str().to_owned()];
    args.extend(extra.iter().map(std::ffi::OsString::from));
    invoice(&args)
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("killed by a signal")
}

fn out(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn err(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

fn json(output: &Output) -> Value {
    assert!(!output.stdout.contains(&0x1b), "ANSI codes in JSON");
    serde_json::from_slice(&output.stdout).expect("stdout is not JSON")
}

#[test]
fn version_flag_prints_name_and_version() {
    let output = invoice(&["--version"]);
    assert!(output.status.success());
    assert_eq!(
        out(&output),
        format!("invoice {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn list_shows_one_row_per_invoice_and_the_scan_on_stderr() {
    let folder = Folder::standard();
    let output = folder.run("list", &[]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    let text = out(&output);
    assert_eq!(text.lines().count(), 5, "{text}");
    let row = text
        .lines()
        .find(|l| l.contains("42/A") && l.ends_with("ordinaria.xml"))
        .unwrap();
    assert_eq!(
        row,
        "15/03/2026  TD01  42/A  ALFA SRL  ROSSI MARIO  ordinaria.xml"
    );
    assert!(
        text.lines()
            .any(|l| l.contains("[F]") && l.ends_with("ordinaria.xml.p7m"))
    );
    assert!(text.contains("[L 3/3]"), "{text}");
    assert!(err(&output).contains("3 aggiunti"), "{}", err(&output));
    assert!(err(&output).contains("0 saltati per errori"));
}

#[test]
fn list_filters_and_pages() {
    let folder = Folder::standard();
    let rows = |extra: &[&str]| {
        let output = folder.run("list", extra);
        assert_eq!(code(&output), 0, "{}", err(&output));
        out(&output).lines().count()
    };
    assert_eq!(rows(&["--text", "42"]), 2);
    assert_eq!(rows(&["--year", "2026", "--month", "5"]), 3);
    assert_eq!(rows(&["--year", "2019"]), 0);
    assert_eq!(rows(&["--supplier", "IT01234567890"]), 5);
    assert_eq!(rows(&["--customer", "nessuno"]), 0);
    assert_eq!(rows(&["--flagged"]), 0);
    assert_eq!(rows(&["--unflagged"]), 5);
    assert_eq!(rows(&["--limit", "2"]), 2);
    assert_eq!(rows(&["--limit", "2", "--offset", "4"]), 1);
}

#[test]
fn list_says_when_the_limit_cuts_the_result() {
    let folder = Folder::standard();
    let cut = |extra: &[&str]| {
        let output = folder.run("list", extra);
        assert_eq!(code(&output), 0, "{}", err(&output));
        err(&output)
            .lines()
            .find(|l| l.starts_with("Righe mostrate"))
            .map(str::to_owned)
    };
    assert_eq!(
        cut(&["--limit", "2"]).as_deref(),
        Some("Righe mostrate: 2 di 5 corrispondenti (vedi --limit e --offset).")
    );
    // The total is that of the filter, not of the index.
    assert_eq!(
        cut(&["--limit", "1", "--text", "42", "--json"]).as_deref(),
        Some("Righe mostrate: 1 di 2 corrispondenti (vedi --limit e --offset).")
    );
    assert_eq!(cut(&["--limit", "5"]), None);
    assert_eq!(cut(&["--limit", "2", "--offset", "4"]), None);
    assert_eq!(cut(&[]), None);
}

#[test]
fn list_as_json() {
    let folder = Folder::standard();
    let output = folder.run("list", &["--json"]);
    assert_eq!(code(&output), 0);
    let rows = json(&output);
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), 5);
    let row = rows.iter().find(|r| r["path"] == "ordinaria.xml").unwrap();
    assert_eq!(row["number"], "42/A");
    assert_eq!(row["date"], "2026-03-15");
    assert_eq!(row["body"], 1);
    assert_eq!(row["supplier"]["name"], "ALFA SRL");

    let none = folder.run("list", &["--json", "--year", "2019"]);
    assert_eq!(json(&none), serde_json::json!([]));
}

#[test]
fn files_in_error_stay_listed_until_they_change() {
    let folder = Folder::new(&["ordinaria.xml", "rotto.xml", "metadati_MT.xml"]);
    let output = folder.run("scan", &[]);
    assert_eq!(code(&output), 0);
    assert!(out(&output).contains("1 saltato per errore"));
    let broken = "  rotto.xml: fattura non leggibile: ";
    assert!(err(&output).contains(broken), "{}", err(&output));
    let total = |output: &Output| {
        let text = err(output);
        let line = text.lines().find(|l| l.starts_with("Nell'indice: "));
        line.expect("no total").to_owned()
    };
    let one = "Nell'indice: 1 file saltato per errore";
    assert!(total(&output).starts_with(one), "{}", total(&output));

    // The next runs do not read the file again, but still know about it.
    let output = folder.run("list", &["--errors"]);
    assert_eq!(code(&output), 0);
    assert_eq!(out(&output).lines().count(), 1);
    assert!(err(&output).contains("0 saltati per errori"));
    assert!(total(&output).starts_with(one));
    assert_eq!(err(&output).matches(broken).count(), 1);
    // Without the option, how many and how to see them.
    let output = folder.run("list", &[]);
    assert_eq!(
        total(&output),
        "Nell'indice: 1 file saltato per errore (per l'elenco: list --errors)."
    );
    assert!(!err(&output).contains("rotto.xml"));

    fs::copy(fixture("rotto.xml"), folder.path().join("altro.xml")).unwrap();
    let output = folder.run("list", &["--errors"]);
    assert_eq!(total(&output), "Nell'indice: 2 file saltati per errori.");
    // Met in this run too, listed once.
    assert_eq!(err(&output).matches("  altro.xml: ").count(), 1);
    fs::remove_file(folder.path().join("altro.xml")).unwrap();

    fs::copy(fixture("lotto.xml"), folder.path().join("rotto.xml")).unwrap();
    let output = folder.run("list", &["--errors"]);
    assert_eq!(total(&output), "Nell'indice: 0 file saltati per errori.");
    assert!(!err(&output).contains("  rotto.xml"));
}

/// The lines of stderr from the total of the index on.
#[cfg(unix)]
fn errors_listed(output: &Output) -> Vec<String> {
    let text = err(output);
    let lines = text.lines().skip_while(|l| !l.starts_with("Nell'indice: "));
    lines.map(str::to_owned).collect()
}

/// These are not in the index, but every run meets them again.
#[cfg(unix)]
#[test]
fn what_could_not_be_read_is_listed_apart() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new(&["rotto.xml"]);
    let closed = |name: &str, mode| {
        let path = folder.path().join(name);
        let _ = fs::create_dir(&path);
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    };
    closed("chiusa", 0o000);
    let one = folder.run("list", &["--errors"]);
    closed("vietata", 0o000);
    let two = folder.run("list", &["--errors"]);
    closed("chiusa", 0o755);
    closed("vietata", 0o755);
    let none = folder.run("list", &["--errors"]);

    let lines = errors_listed(&one);
    assert_eq!(lines.len(), 4, "{lines:?}");
    assert_eq!(lines[0], "Nell'indice: 1 file saltato per errore.");
    assert!(lines[1].starts_with("  rotto.xml: "));
    assert_eq!(
        lines[2..],
        [
            "Non accessibile in questa scansione: 1 cartella o nome di file.",
            "  chiusa: Impossibile leggere il file."
        ]
    );
    // Not read again, but still in the index.
    let lines = errors_listed(&two);
    assert_eq!(lines.len(), 5, "{lines:?}");
    assert_eq!(
        lines[2],
        "Non accessibili in questa scansione: 2 cartelle o nomi di file."
    );
    assert_eq!(errors_listed(&none).len(), 2);
}

#[cfg(target_os = "linux")]
#[test]
fn names_that_are_not_text_are_listed_apart() {
    use std::os::unix::ffi::OsStrExt;
    let folder = Folder::new(&["rotto.xml"]);
    let name = std::ffi::OsStr::from_bytes(b"\xFF.xml");
    fs::write(folder.path().join(name), "x").unwrap();
    for _ in 0..2 {
        let lines = errors_listed(&folder.run("list", &["--errors"]));
        assert_eq!(lines.len(), 4, "{lines:?}");
        assert!(
            lines[2].ends_with(": 1 cartella o nome di file."),
            "{lines:?}"
        );
        assert!(lines[3].contains("caratteri non validi"), "{lines:?}");
    }
}

#[test]
fn scan_reports_what_it_did() {
    let folder = Folder::standard();
    let output = folder.run("scan", &[]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert!(out(&output).contains("3 aggiunti"), "{}", out(&output));
    assert!(out(&folder.run("scan", &[])).contains("3 invariati"));
}

#[test]
fn one_is_singular_in_the_summary() {
    let folder = Folder::new(&["ordinaria.xml"]);
    let output = folder.run("scan", &[]);
    assert_eq!(
        out(&output),
        "Scansione: 1 aggiunto, 0 aggiornati, 0 rimossi, 0 invariati, 0 non fatture, \
         0 saltati per errori.\n"
    );
}

#[test]
fn a_missing_folder_is_a_runtime_error() {
    let folder = Folder::new(&[]);
    fs::remove_dir(folder.path()).unwrap();
    for command in ["scan", "list"] {
        let output = folder.run(command, &[]);
        assert_eq!(code(&output), 1);
        assert!(err(&output).contains("cartella"), "{}", err(&output));
    }
    assert!(!folder.temp.path().join("index.sqlite").exists());
}

#[test]
fn a_database_that_is_not_an_index_is_refused_and_left_alone() {
    let folder = Folder::new(&["ordinaria.xml"]);
    let db = folder.temp.path().join("index.sqlite");
    fs::write(&db, "appunti miei\n").unwrap();
    for command in ["scan", "list"] {
        let output = folder.run(command, &[]);
        assert_eq!(code(&output), 1);
        assert!(out(&output).is_empty());
        assert_eq!(
            err(&output),
            format!(
                "Il file «{}» non è un indice delle fatture e non è stato modificato: \
                 indicarne un altro con --db.\n",
                db.display()
            )
        );
    }
    assert_eq!(fs::read_to_string(&db).unwrap(), "appunti miei\n");
}

#[test]
fn a_database_in_use_by_another_program_is_refused() {
    let folder = Folder::new(&["ordinaria.xml"]);
    let db = folder.temp.path().join("index.sqlite");
    let mut content = b"SQLite format 3\0".to_vec();
    content.resize(4096, 0);
    fs::write(&db, &content).unwrap();
    fs::write(db.with_extension("sqlite-journal"), "registro").unwrap();
    let output = folder.run("scan", &[]);
    assert_eq!(code(&output), 1);
    assert_eq!(
        err(&output),
        format!(
            "Il file «{}» sembra in uso o lasciato incompleto da un altro programma \
             e non è stato modificato: indicarne un altro con --db.\n",
            db.display()
        )
    );
    assert_eq!(fs::read(&db).unwrap(), content);
    assert_eq!(names(folder.temp.path()).len(), 3);
}

#[test]
fn an_index_follows_a_moved_folder_only_when_told_to() {
    let folder = Folder::new(&["ordinaria.xml"]);
    assert_eq!(code(&folder.run("scan", &[])), 0);
    let db = folder.temp.path().join("index.sqlite");
    let db = db.to_str().unwrap();
    let list =
        |folder: &Path, extra: &[&str]| on_file("list", folder, &[&["--db", db], extra].concat());
    let hash = json(&list(&folder.path(), &["--json"]))[0]["content_hash"].clone();
    {
        let index = invoice_core::Index::open(Path::new(db)).unwrap();
        index.set_flag(hash.as_str().unwrap(), true).unwrap();
    }

    let old = fs::canonicalize(folder.path()).unwrap();
    let new = folder.temp.path().join("spostate");
    fs::rename(folder.path(), &new).unwrap();
    for output in [on_file("scan", &new, &["--db", db]), list(&new, &[])] {
        assert_eq!(code(&output), 1);
        assert!(out(&output).is_empty());
        assert_eq!(
            err(&output),
            format!(
                "L'indice «{db}» appartiene a un'altra cartella di lavoro: «{}». \
                 Se quella cartella è stata spostata o rinominata, i contrassegni sono \
                 ancora in questo indice: per associarlo alla nuova posizione ripetere \
                 'invoice scan' con --rebind. Altrimenti indicare un altro indice con --db.\n",
                old.display().to_string().trim_start_matches(r"\\?\")
            )
        );
    }

    let output = on_file("scan", &new, &["--db", db, "--rebind"]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert!(out(&output).contains("1 invariato"), "{}", out(&output));
    let output = list(&new, &["--flagged"]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert_eq!(out(&output).lines().count(), 1);
    // Only `scan` can do it.
    assert_eq!(code(&list(&new, &["--rebind"])), 2);
}

#[cfg(unix)]
#[test]
fn the_name_of_the_other_folder_has_no_control_characters() {
    let temp = tempfile::tempdir().unwrap();
    let hostile = temp.path().join("a\u{1b}[31m\nb");
    let other = temp.path().join("altra");
    fs::create_dir(&hostile).unwrap();
    fs::create_dir(&other).unwrap();
    let db = temp.path().join("index.sqlite");
    let db = db.to_str().unwrap();
    assert_eq!(code(&on_file("scan", &hostile, &["--db", db])), 0);
    let message = err(&on_file("scan", &other, &["--db", db]));
    assert_eq!(message.lines().count(), 1, "{message:?}");
    assert!(message.contains("a??b»"), "{message:?}");
    assert!(!message.contains('\u{1b}'));
}

#[test]
fn text_output_has_no_control_characters_from_invoices_or_names() {
    let folder = Folder::new(&[]);
    let xml = fs::read_to_string(fixture("ordinaria.xml"))
        .unwrap()
        .replace("ALFA SRL", "ALFA&#10;FINTA\u{9b}31mSRL");
    let name = if cfg!(unix) {
        "a\u{1b}[31m\nb.xml"
    } else {
        "a.xml"
    };
    fs::write(folder.path().join(name), xml).unwrap();

    let output = folder.run("list", &[]);
    let text = out(&output);
    assert_eq!(text.lines().count(), 1, "{text:?}");
    assert!(text.contains("ALFA?FINTA?SRL"), "{text:?}");
    assert!(
        text.chars().all(|c| c == '\n' || !c.is_control()),
        "{text:?}"
    );

    let output = folder.run("list", &["--json"]);
    assert!(!out(&output).contains('\u{9b}'));
    assert_eq!(
        json(&output)[0]["supplier"]["name"],
        "ALFA\nFINTA\u{9b}31mSRL"
    );
}

#[test]
fn render_writes_html_on_stdout() {
    for file in ["ordinaria.xml", "ordinaria.xml.p7m"] {
        for view in ["semplificata", "completa"] {
            let output = on_file("render", &fixture(file), &["--view", view]);
            assert_eq!(code(&output), 0, "{}", err(&output));
            assert!(out(&output).contains("<html"));
            assert!(out(&output).contains("42/A"));
        }
    }
}

#[test]
fn render_takes_one_body_counting_from_one() {
    let output = on_file("render", &fixture("lotto.xml"), &["--body", "3"]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert!(out(&output).contains("Servizio 3"));
    assert!(!out(&output).contains("Servizio 1"));
    for body in ["9", "0"] {
        let output = on_file("render", &fixture("lotto.xml"), &["--body", body]);
        assert_eq!(code(&output), 1);
        assert!(out(&output).is_empty());
        assert!(err(&output).contains("non esiste"), "{}", err(&output));
    }
}

#[test]
fn render_to_a_file_does_not_overwrite_without_force() {
    let temp = tempfile::tempdir().unwrap();
    let target = temp.path().join("out.html");
    let target = target.to_str().unwrap();
    let file = fixture("ordinaria.xml");
    assert_eq!(code(&on_file("render", &file, &["-o", target])), 0);
    assert!(fs::read_to_string(target).unwrap().contains("42/A"));

    fs::write(target, "mio").unwrap();
    let output = on_file("render", &file, &["-o", target]);
    assert_eq!(code(&output), 1);
    assert!(err(&output).contains("--force"));
    assert_eq!(fs::read_to_string(target).unwrap(), "mio");

    assert_eq!(
        code(&on_file("render", &file, &["-o", target, "--force"])),
        0
    );
    assert!(fs::read_to_string(target).unwrap().contains("42/A"));
}

#[test]
fn render_never_writes_over_its_input() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("f.xml");
    fs::copy(fixture("ordinaria.xml"), &file).unwrap();
    let original = fs::read(&file).unwrap();
    // The same file, spelled in another way.
    let roundabout = temp.path().join(".").join("f.xml");
    for target in [&file, &roundabout] {
        for extra in [&[][..], &["--force"]] {
            let mut args = vec!["-o", target.to_str().unwrap()];
            args.extend(extra);
            let output = on_file("render", &file, &args);
            assert_eq!(code(&output), 2, "{}", err(&output));
            assert!(
                err(&output).contains("file di ingresso"),
                "{}",
                err(&output)
            );
            assert_eq!(fs::read(&file).unwrap(), original);
        }
    }
}

#[cfg(unix)]
#[test]
fn render_with_force_replaces_a_link_instead_of_writing_through_it() {
    let temp = tempfile::tempdir().unwrap();
    let other = temp.path().join("altro.txt");
    fs::write(&other, "mio").unwrap();
    let link = temp.path().join("out.html");
    std::os::unix::fs::symlink(&other, &link).unwrap();

    let target = link.to_str().unwrap();
    let output = on_file(
        "render",
        &fixture("ordinaria.xml"),
        &["-o", target, "--force"],
    );
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert_eq!(fs::read_to_string(&other).unwrap(), "mio");
    assert!(!link.symlink_metadata().unwrap().is_symlink());
    assert!(fs::read_to_string(&link).unwrap().contains("42/A"));
    assert_eq!(names(temp.path()), ["altro.txt", "out.html"]);
}

#[cfg(unix)]
#[test]
fn render_with_force_keeps_the_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let target = temp.path().join("out.html");
    for mode in [0o600, 0o400, 0o664] {
        let _ = fs::remove_file(&target);
        fs::write(&target, "mio").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(mode)).unwrap();
        let output = on_file(
            "render",
            &fixture("ordinaria.xml"),
            &["-o", target.to_str().unwrap(), "--force"],
        );
        assert_eq!(code(&output), 0, "{}", err(&output));
        assert!(fs::read_to_string(&target).unwrap().contains("42/A"));
        let found = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
        assert_eq!(found, mode, "{found:o}");
        assert_eq!(names(temp.path()), ["out.html"]);
    }
}

#[test]
fn render_with_a_stylesheet_of_the_user() {
    let temp = tempfile::tempdir().unwrap();
    let xsl = temp.path().join("mio.xsl");
    fs::write(
        &xsl,
        r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><html><body>foglio mio</body></html></xsl:template></xsl:stylesheet>"#,
    )
    .unwrap();
    let xsl = xsl.to_str().unwrap();
    let file = fixture("ordinaria.xml");

    let output = on_file("render", &file, &["--xsl", xsl]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert!(out(&output).contains("foglio mio"));

    let output = on_file("render", &file, &["--view", "completa", "--xsl", xsl]);
    assert_eq!(code(&output), 2);
    assert!(err(&output).contains("non si usano insieme"));
}

#[test]
fn render_with_a_stylesheet_that_takes_too_much_memory() {
    let temp = tempfile::tempdir().unwrap();
    let xsl = temp.path().join("raddoppia.xsl");
    // Each step holds twice the text of the one before.
    fs::write(
        &xsl,
        r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><xsl:call-template name="t"><xsl:with-param name="s" select="'x'"/><xsl:with-param name="n" select="30"/></xsl:call-template></xsl:template>
<xsl:template name="t"><xsl:param name="s"/><xsl:param name="n"/><xsl:choose>
<xsl:when test="$n > 0"><xsl:call-template name="t"><xsl:with-param name="s"><xsl:value-of select="$s"/><xsl:value-of select="$s"/></xsl:with-param><xsl:with-param name="n" select="$n - 1"/></xsl:call-template></xsl:when>
<xsl:otherwise><p><xsl:value-of select="string-length($s)"/></p></xsl:otherwise>
</xsl:choose></xsl:template></xsl:stylesheet>"#,
    )
    .unwrap();
    let file = fixture("ordinaria.xml");
    let output = on_file("render", &file, &["--xsl", xsl.to_str().unwrap()]);
    assert_eq!(code(&output), 1, "{}", err(&output));
    assert!(
        err(&output).contains("Il foglio di stile produce un documento troppo grande."),
        "{}",
        err(&output)
    );
    assert!(output.stdout.is_empty());
}

#[test]
fn render_with_a_stylesheet_that_cannot_be_read() {
    let temp = tempfile::tempdir().unwrap();
    let missing = temp.path().join("manca.xsl");
    let file = fixture("ordinaria.xml");

    // A folder is there but cannot be read as a file.
    for xsl in [missing.as_path(), temp.path()] {
        let output = on_file("render", &file, &["--xsl", xsl.to_str().unwrap()]);
        assert_eq!(code(&output), 1, "{}", err(&output));
        assert!(
            err(&output).contains("foglio di stile non leggibile dal disco"),
            "{}",
            err(&output)
        );
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn verify_states_the_result_and_its_limits() {
    let output = on_file("verify", &fixture("ordinaria.xml.p7m"), &[]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    let text = out(&output);
    for label in [
        "Tipo: CAdES",
        "Soggetto: ",
        "Emittente: ",
        "Data: ",
        "Esito: valida",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    assert!(text.contains(" UTC"), "{text}");
    let last: Vec<_> = text.lines().rev().take(2).collect();
    assert_eq!(last, [NOTE_NAME, NOTE_VALID]);
}

#[test]
fn verify_exit_codes() {
    let tampered = fixture("ordinaria_manomessa.xml.p7m");
    let output = on_file("verify", &tampered, &[]);
    assert_eq!(code(&output), 0);
    assert!(
        out(&output).contains("Esito: NON valida"),
        "{}",
        out(&output)
    );
    assert_eq!(code(&on_file("verify", &tampered, &["--strict"])), 3);

    let xades = fixture("ordinaria_xades.xml");
    let output = on_file("verify", &xades, &["--strict"]);
    assert_eq!(code(&output), 3);
    assert!(out(&output).contains("Esito: non verificata: "));

    let good = fixture("ordinaria.xml.p7m");
    assert_eq!(code(&on_file("verify", &good, &["--strict"])), 0);

    let output = on_file("verify", &fixture("ordinaria.xml"), &["--strict"]);
    assert_eq!(code(&output), 0);
    assert!(out(&output).starts_with("Nessuna firma presente.\n"));
    assert!(out(&output).contains(NOTE_VALID));
}

#[test]
fn verify_as_json() {
    let output = on_file("verify", &fixture("ordinaria.xml.p7m"), &["--json"]);
    let report = json(&output);
    assert_eq!(report["signatures"][0]["type"], "CAdES");
    assert_eq!(report["signatures"][0]["result"], "valida");
    assert_eq!(report["timestamps"], serde_json::json!([]));
}

fn extract(file: &Path, target: &Path) -> Output {
    on_file(
        "attachments",
        file,
        &["--extract", target.to_str().unwrap()],
    )
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn attachments_are_listed() {
    let file = fixture("allegati.xml");
    let output = on_file("attachments", &file, &[]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert_eq!(out(&output).lines().count(), 4);
    let rows = json(&on_file("attachments", &file, &["--json"]));
    assert_eq!(rows[0]["index"], 1);
    assert_eq!(rows[0]["name"], "nota.txt");
    assert_eq!(rows[0]["size"], 4);
    let output = on_file("attachments", &file, &["--body", "2"]);
    assert_eq!(code(&output), 1);
}

#[test]
fn attachments_are_extracted_inside_the_folder_without_overwriting() {
    let temp = tempfile::tempdir().unwrap();
    let target = temp.path().join("a/b");
    let file = fixture("allegati.xml");

    let output = extract(&file, &target);
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert_eq!(out(&output).lines().count(), 4);
    assert_eq!(
        names(&target),
        ["dati.txt", "doc.pdf", "evil.sh", "nota.txt"]
    );
    assert_eq!(names(temp.path()), ["a"]);
    assert_eq!(names(&temp.path().join("a")), ["b"]);

    fs::write(target.join("nota.txt"), "mio").unwrap();
    assert_eq!(code(&extract(&file, &target)), 0);
    assert_eq!(code(&extract(&file, &target)), 0);
    assert_eq!(fs::read_to_string(target.join("nota.txt")).unwrap(), "mio");
    assert_eq!(
        fs::read_to_string(target.join("nota (2).txt")).unwrap(),
        "ciao"
    );
    assert!(target.join("nota (3).txt").exists());
}

#[cfg(unix)]
#[test]
fn extraction_never_writes_through_a_symlink() {
    let temp = tempfile::tempdir().unwrap();
    let target = temp.path().join("dentro");
    fs::create_dir(&target).unwrap();
    let outside = temp.path().join("fuori.txt");
    std::os::unix::fs::symlink(&outside, target.join("nota.txt")).unwrap();

    assert_eq!(code(&extract(&fixture("allegati.xml"), &target)), 0);
    assert!(!outside.exists());
    assert!(target.join("nota (2).txt").exists());
}

#[test]
fn a_broken_attachment_does_not_stop_the_others() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("guasta.xml");
    let xml = fs::read_to_string(fixture("allegati.xml"))
        .unwrap()
        .replace("JVBERi0xLjQ=", "non base64!");
    fs::write(&file, xml).unwrap();
    let target = temp.path().join("estratti");

    let output = extract(&file, &target);
    assert_eq!(code(&output), 1);
    assert!(err(&output).contains("Allegato 2: impossibile decodificare il contenuto."));
    assert_eq!(names(&target), ["dati.txt", "evil.sh", "nota.txt"]);
}

#[test]
fn a_missing_file_is_a_runtime_error() {
    for command in ["render", "verify", "attachments"] {
        let output = on_file(command, Path::new("non-esiste.xml"), &[]);
        assert_eq!(code(&output), 1, "{command}");
        assert!(
            err(&output).contains("Impossibile leggere il file"),
            "{}",
            err(&output)
        );
    }
}

#[test]
fn a_file_over_the_size_limit_is_refused() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("enorme.xml");
    // Sparse where the file system allows it.
    let limit = 100 * 1024 * 1024;
    fs::File::create(&file).unwrap().set_len(limit + 1).unwrap();
    for command in ["render", "verify", "attachments"] {
        let output = on_file(command, &file, &[]);
        assert_eq!(code(&output), 1, "{command}");
        assert_eq!(
            err(&output),
            "Il file è troppo grande: il massimo è 100 MB.\n"
        );
    }
}

#[test]
fn help_is_in_italian() {
    let commands: [&[&str]; 6] = [
        &["--help"],
        &["scan", "--help"],
        &["list", "--help"],
        &["render", "--help"],
        &["verify", "--help"],
        &["attachments", "-h"],
    ];
    for args in commands {
        let output = invoice(args);
        assert_eq!(code(&output), 0);
        let text = out(&output);
        assert!(text.contains("Uso: invoice"), "{text}");
        assert!(text.contains("Opzioni:"), "{text}");
        assert!(text.contains("Mostra questo aiuto"), "{text}");
        for english in [
            "Usage",
            "Options",
            "Arguments",
            "Commands:",
            "Print ",
            "[default",
            "possible values",
            "[OPTIONS]",
            "COMMAND",
        ] {
            assert!(!text.contains(english), "{english}: {text}");
        }
    }
    let root = out(&invoice(&["--help"]));
    assert!(root.contains("Comandi:"));
    assert!(root.contains("Codici di uscita:"), "{root}");
    assert!(root.contains("70"));
    let list = out(&invoice(&["list", "--help"]));
    assert!(list.contains("finché non vengono corretti"), "{list}");
    let render = out(&invoice(&["render", "--help"]));
    assert!(render.contains("non esegua script"), "{render}");
}

#[test]
fn usage_errors_are_in_italian_and_exit_with_2() {
    let cases: [(&[&str], &str); 9] = [
        (&[], "Uso: invoice"),
        (&["boh"], "Comando non riconosciuto: 'boh'."),
        (&["verify"], "Mancano argomenti obbligatori"),
        (
            &["verify", "x", "--boh"],
            "Argomento non riconosciuto: '--boh'.",
        ),
        (&["list", "x", "--month", "13"], "Valore non valido '13'"),
        (&["list", "x", "--limit"], "Manca il valore"),
        (
            &["list", "x", "--flagged", "--unflagged"],
            "non può essere usata insieme",
        ),
        (
            &["render", "x", "--view", "ministeriale"],
            "Valori ammessi: semplificata, completa.",
        ),
        (
            &["render", "x", "--view", "boh"],
            "Valori ammessi: semplificata, completa.",
        ),
    ];
    for (args, expected) in cases {
        let output = invoice(args);
        assert_eq!(code(&output), 2, "{args:?}");
        assert!(
            err(&output).contains(expected),
            "{args:?}: {}",
            err(&output)
        );
        for english in ["error:", "Usage", "For more information"] {
            assert!(!err(&output).contains(english), "{}", err(&output));
        }
    }
}

#[test]
fn error_messages_have_no_control_characters() {
    let hostile = "a\u{1b}[31m\nb";
    for args in [
        &["verify", hostile][..],
        &["verify", "x", hostile],
        &[hostile],
    ] {
        let message = err(&invoice(args));
        assert_eq!(message.lines().count(), 1, "{message:?}");
        assert!(message.contains("a??b"), "{message:?}");
        assert!(!message.contains('\u{1b}'), "{message:?}");
    }
}

/// The trigger exists in debug builds only.
#[cfg(debug_assertions)]
#[test]
fn a_panic_prints_a_fixed_line() {
    let output = Command::new(cargo_bin("invoice"))
        .args(["verify", "x"])
        .env("INVOICE_TEST_PANIC", "contenuto riservato")
        .output()
        .unwrap();
    assert_eq!(code(&output), 70);
    assert_eq!(err(&output), "Errore interno imprevisto.\n");
    assert!(out(&output).is_empty());
}

/// The library turns the panic of its own threads into an error: the process
/// must go on, and the panic message must not show.
#[cfg(debug_assertions)]
#[test]
fn a_handled_panic_on_another_thread_is_silent_and_not_fatal() {
    let output = Command::new(cargo_bin("invoice"))
        .args(["verify", "non-esiste.xml"])
        .env("INVOICE_TEST_THREAD_PANIC", "contenuto riservato")
        .output()
        .unwrap();
    assert_eq!(code(&output), 1);
    assert_eq!(
        err(&output),
        "Impossibile leggere il file «non-esiste.xml».\n"
    );
}

/// A DER element with a definite length.
fn der(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut element = vec![tag];
    let length = content.len().to_be_bytes();
    let length = &length[length.iter().take_while(|&&b| b == 0).count()..];
    if content.len() < 128 {
        element.push(content.len() as u8);
    } else {
        element.push(0x80 | length.len() as u8);
        element.extend(length);
    }
    element.extend(content);
    element
}

/// A minimal `TimeStampedData` (RFC 5544) around `content`, without evidence.
fn timestamped(content: &[u8]) -> Vec<u8> {
    // 1.2.840.113549.1.9.16.1.31
    let oid = der(6, &[42, 134, 72, 134, 247, 13, 1, 9, 16, 1, 31]);
    let data = [der(2, &[1]), der(4, content), der(0x30, &[])].concat();
    der(0x30, &[oid, der(0xa0, &der(0x30, &data))].concat())
}

/// `ordinaria.xml.p7m` inside a timestamped envelope.
fn tsd_file(dir: &Path) -> PathBuf {
    let file = dir.join("ordinaria.xml.p7m.tsd");
    let signed = fs::read(fixture("ordinaria.xml.p7m")).unwrap();
    fs::write(&file, timestamped(&signed)).unwrap();
    file
}

fn assert_attachment_of_ordinaria(file: &Path) {
    let output = on_file("attachments", file, &[]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert_eq!(out(&output), "1  nota.txt  TXT  -  4 byte\n");

    let temp = tempfile::tempdir().unwrap();
    let output = extract(file, temp.path());
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert_eq!(names(temp.path()), ["nota.txt"]);
    assert_eq!(
        fs::read_to_string(temp.path().join("nota.txt")).unwrap(),
        "ciao"
    );
}

#[test]
fn attachments_of_a_signed_file() {
    assert_attachment_of_ordinaria(&fixture("ordinaria.xml.p7m"));
}

#[test]
fn a_timestamped_file_is_rendered_verified_and_searched_for_attachments() {
    let temp = tempfile::tempdir().unwrap();
    let file = tsd_file(temp.path());

    let output = on_file("render", &file, &[]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert!(out(&output).contains("42/A"));

    let output = on_file("verify", &file, &["--strict"]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert!(out(&output).contains("Esito: valida"), "{}", out(&output));

    assert_attachment_of_ordinaria(&file);
}

/// A message with these files attached, as they are.
fn message(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut message = b"From: a@example.com\r\nMIME-Version: 1.0\r\n\
        Content-Type: multipart/mixed; boundary=\"confine\"\r\n\r\n"
        .to_vec();
    for (name, bytes) in files {
        let headers = format!(
            "--confine\r\nContent-Type: application/octet-stream\r\n\
             Content-Disposition: attachment; filename=\"{name}\"\r\n\r\n"
        );
        message.extend([headers.as_bytes(), bytes, b"\r\n"].concat());
    }
    message.extend(b"--confine--\r\n");
    message
}

/// A folder with `a.eml`, which holds a receipt, one invoice, a broken file and
/// a batch of three.
fn folder_with_a_message() -> (Folder, PathBuf) {
    let folder = Folder::new(&[]);
    let read = |name| fs::read(fixture(name)).unwrap();
    let content = message(&[
        ("daticert.xml", b"<postacert/>"),
        (
            "IT01234567890_00001.xml.p7m",
            &read("ordinaria_b64.xml.p7m"),
        ),
        ("IT01234567890_00009.xml", &read("rotto.xml")),
        ("lotto.xml", &read("lotto.xml")),
    ]);
    let path = folder.path().join("a.eml");
    fs::write(&path, content).unwrap();
    (folder, path)
}

#[test]
fn list_shows_the_invoices_inside_a_message() {
    let (folder, _) = folder_with_a_message();
    let output = folder.run("list", &["--errors"]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    let text = out(&output);
    assert_eq!(text.lines().count(), 4, "{text}");
    assert!(
        text.lines()
            .any(|l| l.contains("42/A") && l.ends_with("  a.eml › IT01234567890_00001.xml.p7m")),
        "{text}"
    );
    assert!(
        err(&output).contains("  a.eml: Allegato «IT01234567890_00009.xml»: "),
        "{}",
        err(&output)
    );

    let rows = json(&folder.run("list", &["--json", "--text", "42/A"]));
    assert_eq!(rows[0]["path"], "a.eml");
    assert_eq!(rows[0]["member"], "IT01234567890_00001.xml.p7m");
    assert_eq!(rows[0]["body"], 1);
    // In the attached file, not in the message, where these are 2, 3 and 4.
    let rows = json(&folder.run("list", &["--json", "--year", "2026", "--month", "5"]));
    let rows = rows.as_array().unwrap();
    let mut bodies: Vec<_> = rows.iter().map(|r| r["body"].as_u64().unwrap()).collect();
    bodies.sort();
    assert_eq!(bodies, [1, 2, 3]);
    assert!(rows.iter().all(|r| r["member"] == "lotto.xml"));

    let plain = json(&Folder::standard().run("list", &["--json"]));
    let rows = plain.as_array().unwrap();
    assert!(rows.iter().all(|r| r.get("member").is_none()));
}

#[test]
fn the_invoices_of_a_message_are_numbered_through_its_files() {
    let (_folder, path) = folder_with_a_message();
    let warning = "Allegato «IT01234567890_00009.xml»: ";
    // The third is the second of the batch.
    for (body, file, inner) in [
        ("1", "ordinaria.xml", "1"),
        ("2", "lotto.xml", "1"),
        ("3", "lotto.xml", "2"),
    ] {
        let output = on_file("render", &path, &["--body", body]);
        assert_eq!(code(&output), 0, "{}", err(&output));
        assert!(err(&output).starts_with(warning), "{}", err(&output));
        let alone = on_file("render", &fixture(file), &["--body", inner]);
        assert!(output.stdout == alone.stdout, "{body}");
    }
    for command in ["render", "verify", "attachments"] {
        for body in ["9", "0"] {
            let output = on_file(command, &path, &["--body", body]);
            assert_eq!(code(&output), 1);
            let expected =
                format!("La fattura {body} non esiste: il file ne contiene 4, numerate da 1.\n");
            assert!(err(&output).ends_with(&expected), "{}", err(&output));
        }
    }
    let attachments = |path: &Path, body| out(&on_file("attachments", path, &["--body", body]));
    assert_eq!(
        attachments(&path, "1"),
        attachments(&fixture("ordinaria.xml"), "1")
    );
}

#[test]
fn verify_takes_one_invoice_of_a_message() {
    let (_folder, path) = folder_with_a_message();
    let output = on_file("verify", &path, &["--body", "1", "--strict"]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    let alone = on_file("verify", &fixture("ordinaria_b64.xml.p7m"), &[]);
    assert_eq!(out(&output), out(&alone));
    let output = on_file("verify", &path, &["--body", "3"]);
    assert!(out(&output).starts_with("Nessuna firma presente."));
}

#[test]
fn verify_checks_every_invoice_file_of_a_message() {
    let folder = Folder::new(&[]);
    let path = folder.path().join("a.eml");
    let read = |name| fs::read(fixture(name)).unwrap();
    let (good, tampered) = (
        read("ordinaria.xml.p7m"),
        read("ordinaria_manomessa.xml.p7m"),
    );
    let (first, second) = ("IT01234567890_1.xml.p7m", "IT01234567890_2.xml.p7m");
    let write = |files: &[(&str, &[u8])]| fs::write(&path, message(files)).unwrap();
    let lot = read("lotto.xml");
    let verify = |extra: &[&str]| on_file("verify", &path, extra);

    // All valid; one without signatures does not fail, as when it is alone.
    write(&[
        ("daticert.xml", b"<postacert/>"),
        (first, &good),
        ("lotto.xml", &lot),
    ]);
    let output = verify(&["--strict"]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert_eq!(err(&output), "");
    let text = out(&output);
    assert!(
        text.starts_with(&format!("File: {first}\nFirma 1\n")),
        "{text}"
    );
    assert!(
        text.contains("  Esito: valida\n\nFile: lotto.xml\nNessuna firma presente.\n"),
        "{text}"
    );
    assert_eq!(text.matches(NOTE_VALID).count(), 1);
    assert!(!text.contains("daticert"));

    // A signature that is not valid.
    write(&[(first, &good), (second, &tampered)]);
    let output = verify(&["--strict"]);
    assert_eq!(code(&output), 3);
    assert!(out(&output).contains("Esito: valida"));
    assert!(out(&output).contains("Esito: NON valida"));
    assert_eq!(code(&verify(&[])), 0);
    let output = verify(&["--strict", "--body", "1"]);
    assert_eq!(code(&output), 0);
    assert!(!out(&output).contains("File: ") && !out(&output).contains("NON valida"));
    assert_eq!(code(&verify(&["--strict", "--body", "2"])), 3);

    // One that cannot be read, in either order.
    let cut = &good[..good.len() / 2];
    for files in [
        [(first, &good[..]), (second, cut)],
        [(second, cut), (first, &good)],
    ] {
        write(&files);
        let output = verify(&["--strict"]);
        assert_eq!(code(&output), 3);
        assert!(out(&output).contains("Esito: valida"));
        let warning = format!("Allegato «{second}»: ");
        assert!(err(&output).starts_with(&warning), "{}", err(&output));
        assert_eq!(code(&verify(&[])), 0);
        assert_eq!(code(&verify(&["--strict", "--body", "1"])), 0);
    }

    let files = json(&verify(&["--json"]));
    assert_eq!(files.as_array().unwrap().len(), 2);
    assert_eq!(files[0]["member"], second);
    assert!(files[0]["error"].as_str().unwrap().contains("danneggiato"));
    assert_eq!(files[1]["member"], first);
    assert_eq!(files[1]["signatures"][0]["result"], "valida");
    assert!(files[1].get("error").is_none());
}

#[test]
fn a_message_without_invoices() {
    let folder = Folder::new(&[]);
    let path = folder.path().join("a.eml");
    fs::write(&path, message(&[("daticert.xml", b"<postacert/>")])).unwrap();
    for command in ["render", "verify", "attachments"] {
        let output = on_file(command, &path, &[]);
        assert_eq!(code(&output), 1);
        assert_eq!(
            err(&output),
            "Il messaggio non contiene fatture leggibili.\n"
        );
    }
    fs::write(&path, "").unwrap();
    let output = on_file("render", &path, &[]);
    assert_eq!(code(&output), 1);
    assert!(err(&output).starts_with("Il messaggio di posta è danneggiato"));
}

// The download is tested inside the crate, with a fake server: the program has
// only the keychain and the settings of the user, which these tests do not touch.

#[test]
fn pec_help_says_that_the_mailboxes_are_configured_in_the_app() {
    for arguments in [
        &["pec", "--help"][..],
        &["pec", "list", "--help"],
        &["pec", "fetch", "--help"],
    ] {
        let output = invoice(arguments);
        assert_eq!(code(&output), 0, "{}", err(&output));
        assert!(
            out(&output).contains("Le caselle si configurano dall'app"),
            "{}",
            out(&output)
        );
    }
    let help = out(&invoice(&["pec", "fetch", "--help"]));
    for option in [
        "--casella <NOME>",
        "--riscarica-tutto",
        "--si",
        "--db <FILE>",
    ] {
        assert!(help.contains(option), "{help}");
    }
    // Nothing turns off TLS or gives a password.
    assert!(!help.to_lowercase().contains("password <"), "{help}");
    assert!(!help.contains("tls"), "{help}");
}

#[test]
fn pec_wrong_arguments_are_usage_errors() {
    for arguments in [
        &["pec"][..],
        &["pec", "fetch"],
        &["pec", "fetch", ".", "--si"],
        &["pec", "fetch", ".", "--password", "x"],
    ] {
        let output = invoice(arguments);
        assert_eq!(code(&output), 2, "{arguments:?} {}", err(&output));
        assert_eq!(out(&output), "");
    }
}
