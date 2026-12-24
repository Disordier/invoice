//! The executable of the application, started again to apply a stylesheet of the
//! user: it does so without opening a window, and with its memory capped.

use std::io::Write;
use std::process::{Command, Output, Stdio};

/// Speaks to it as the engine does: the length of the stylesheet, the
/// stylesheet, the invoice.
fn renderer(sheet: &str) -> Output {
    let mut process = Command::new(env!("CARGO_BIN_EXE_invoice-app"))
        .arg("--invoice-renderer")
        // Without these no window can open.
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = process.stdin.take().unwrap();
    input
        .write_all(&(sheet.len() as u64).to_le_bytes())
        .unwrap();
    input.write_all(sheet.as_bytes()).unwrap();
    input.write_all(b"<a>testo</a>").unwrap();
    drop(input);
    process.wait_with_output().unwrap()
}

#[test]
fn the_application_is_its_own_renderer() {
    let output = renderer(
        r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
        <xsl:template match="/"><p><xsl:value-of select="a"/></p></xsl:template></xsl:stylesheet>"#,
    );
    assert!(output.status.success());
    let answer = String::from_utf8(output.stdout).unwrap();
    assert_eq!(answer.trim_end(), "P<p>testo</p>");
}

#[test]
fn its_memory_is_capped() {
    let output = renderer(
        r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
        <xsl:template match="/"><xsl:call-template name="t"><xsl:with-param name="s" select="'x'"/>
        </xsl:call-template></xsl:template>
        <xsl:template name="t"><xsl:param name="s"/><xsl:call-template name="t">
        <xsl:with-param name="s" select="concat($s, $s)"/></xsl:call-template></xsl:template>
        </xsl:stylesheet>"#,
    );
    assert_eq!(output.status.code(), Some(3));
    assert!(output.stdout.is_empty());
}
