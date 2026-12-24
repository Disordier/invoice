//! The executable of the application, started again by the engine to apply a
//! stylesheet of the user: it does so without opening a window, and with its
//! memory capped.

use std::process::Command;
use std::time::Duration;

use invoice_core::RenderError;
use invoice_core::renderer_testing::render_by;

fn by_the_application(template: &str) -> Result<String, RenderError> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_invoice-app"));
    // Without these no window can open.
    command.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
    let sheet = format!(
        r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">{template}</xsl:stylesheet>"#
    );
    let time = Duration::from_secs(20);
    render_by(command, time, b"<a>testo</a>", sheet.as_bytes(), &|| false)
}

#[test]
fn the_application_is_its_own_renderer() {
    let page = by_the_application(
        r#"<xsl:template match="/"><p><xsl:value-of select="a"/></p></xsl:template>"#,
    );
    assert_eq!(page.unwrap().trim_end(), "<p>testo</p>");
}

#[test]
fn its_memory_is_capped() {
    let page = by_the_application(
        r#"<xsl:template match="/"><xsl:call-template name="t"><xsl:with-param name="s" select="'x'"/>
        </xsl:call-template></xsl:template>
        <xsl:template name="t"><xsl:param name="s"/><xsl:call-template name="t">
        <xsl:with-param name="s" select="concat($s, $s)"/></xsl:call-template></xsl:template>"#,
    );
    assert!(matches!(page, Err(RenderError::TooLarge)), "{page:?}");
}
