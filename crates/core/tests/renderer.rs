//! The stylesheets of others in a process of their own, with its memory capped.
//!
//! This binary is a host as the command line and the application are: it has
//! the allocator and calls `start_renderer_if_asked` first. That needs a `main`
//! of its own, so it has no test harness. It also makes the measure of the
//! memory meaningful: no other test runs in this process.

use std::time::{Duration, Instant};

use invoice_core::{CappedAllocator, RenderError, View, render, start_renderer_if_asked};

#[global_allocator]
static ALLOCATOR: CappedAllocator = CappedAllocator;

const INVOICE: &str = include_str!("fixtures/ordinaria.xml");
const TOO_LARGE: &str = "Il foglio di stile produce un documento troppo grande.";

fn main() {
    start_renderer_if_asked();
    for (name, test) in [
        ("foglio_che_raddoppia", foglio_che_raddoppia as fn()),
        ("pagina_ed_errori_come_prima", pagina_ed_errori_come_prima),
        ("gli_altri_thread_non_contano", gli_altri_thread_non_contano),
        ("allegato_grande", allegato_grande),
    ] {
        test();
        println!("test {name} ... ok");
    }
}

fn custom(xml: &str, body: &str) -> Result<String, RenderError> {
    let sheet = format!(
        r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
        xmlns:str="http://exslt.org/strings" exclude-result-prefixes="str">
        <xsl:template match="/">{body}</xsl:template>
        <xsl:template name="loop"><p><xsl:call-template name="loop"/></p></xsl:template>
        </xsl:stylesheet>"#
    );
    render(xml.as_bytes(), None, &View::Custom(sheet.into()))
}

/// Doubles a string 30 times, each with `step`, which reads it from `$s`.
fn doubling(step: &str) -> Result<String, RenderError> {
    let sheet = format!(
        r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
        xmlns:str="http://exslt.org/strings">
        <xsl:template match="/"><xsl:call-template name="t">
          <xsl:with-param name="s" select="'x'"/><xsl:with-param name="n" select="30"/>
        </xsl:call-template></xsl:template>
        <xsl:template name="t"><xsl:param name="s"/><xsl:param name="n"/><xsl:choose>
          <xsl:when test="$n > 0"><xsl:call-template name="t">
            {step}<xsl:with-param name="n" select="$n - 1"/>
          </xsl:call-template></xsl:when>
          <xsl:otherwise><p><xsl:value-of select="string-length($s)"/></p></xsl:otherwise>
        </xsl:choose></xsl:template></xsl:stylesheet>"#
    );
    render(INVOICE.as_bytes(), None, &View::Custom(sheet.into()))
}

fn foglio_che_raddoppia() {
    for step in [
        r#"<xsl:with-param name="s" select="concat($s, $s)"/>"#,
        // Without `concat`, whose work the engine can count.
        r#"<xsl:with-param name="s"><xsl:value-of select="$s"/><xsl:value-of select="$s"/></xsl:with-param>"#,
        r#"<xsl:with-param name="s" select="string(str:replace($s, 'x', 'xx'))"/>"#,
    ] {
        let peak = memory::watch_children();
        let start = Instant::now();
        let result = doubling(step);
        let time = start.elapsed();
        let child = peak.finish();
        assert_eq!(result.unwrap_err().to_string(), TOO_LARGE, "{step}");
        assert!(time < Duration::from_secs(10), "{time:?}: {step}");
        memory::assert_under_a_gigabyte(child);
    }
}

fn pagina_ed_errori_come_prima() {
    let html = custom(INVOICE, r#"<p><xsl:value-of select="//Numero"/> è €</p>"#).unwrap();
    assert!(html.contains("<p>42/A è €</p>"), "{html}");

    let error = custom(INVOICE, r#"<xsl:value-of select="1 +"/>"#).unwrap_err();
    assert!(matches!(error, RenderError::Stylesheet(_)));
    assert_eq!(
        error.to_string(),
        "foglio di stile non valido: errore XSLT alla riga 3"
    );
    let error = custom(INVOICE, r#"<xsl:call-template name="loop"/>"#).unwrap_err();
    assert_eq!(
        error.to_string(),
        "trasformazione non riuscita: il foglio di stile non è applicabile a questa fattura"
    );
}

/// What this process holds or allocates meanwhile is not of the stylesheet, and
/// one that is stopped does not disturb the others.
fn gli_altri_thread_non_contano() {
    let held = std::hint::black_box(vec![1u8; 300 << 20]);
    std::thread::scope(|scope| {
        let hostile = scope.spawn(|| {
            doubling(r#"<xsl:with-param name="s" select="concat($s, $s)"/>"#)
                .unwrap_err()
                .to_string()
        });
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..5 {
                    custom(INVOICE, "<p>pagina</p>").unwrap();
                }
            });
        }
        assert_eq!(hostile.join().unwrap(), TOO_LARGE);
    });
    drop(held);
    custom(INVOICE, "<p>pagina</p>").unwrap();
}

/// The invoice itself is not counted: only what the stylesheet makes of it.
fn allegato_grande() {
    let size = 90_000_000;
    let xml = INVOICE.replace("Y2lhbw==", &"A".repeat(size));
    let html = custom(
        &xml,
        r#"<p><xsl:value-of select="string-length(//Attachment)"/></p>"#,
    )
    .unwrap();
    assert!(html.contains(&format!("<p>{size}</p>")));
}

/// The largest resident memory, in kB, of this process and of its children.
#[cfg(target_os = "linux")]
mod memory {
    use std::fs;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread::{JoinHandle, sleep, spawn};
    use std::time::Duration;

    const GIGABYTE: u64 = 1_000_000;

    pub struct Watch(Arc<AtomicBool>, JoinHandle<u64>);

    /// Samples the peak of the children: the kernel keeps it for each process,
    /// so the last sample misses only what a child does in its last millisecond.
    pub fn watch_children() -> Watch {
        let done = Arc::new(AtomicBool::new(false));
        let stop = done.clone();
        Watch(
            done,
            spawn(move || {
                let mut peak = 0;
                while !stop.load(Ordering::Relaxed) {
                    for child in children() {
                        peak = peak.max(high_water_mark(&child).unwrap_or(0));
                    }
                    sleep(Duration::from_millis(1));
                }
                peak
            }),
        )
    }

    impl Watch {
        pub fn finish(self) -> u64 {
            self.0.store(true, Ordering::Relaxed);
            self.1.join().unwrap()
        }
    }

    pub fn assert_under_a_gigabyte(child: u64) {
        let own = high_water_mark("self").unwrap();
        println!("peak of resident memory: {own} kB, renderer {child} kB");
        assert!(own < GIGABYTE, "{own} kB");
        // Also that there is a child, and that the measure is of its work.
        assert!((10_000..GIGABYTE).contains(&child), "{child} kB");
    }

    fn children() -> Vec<String> {
        let tasks = fs::read_dir("/proc/self/task").unwrap().flatten();
        tasks
            .filter_map(|task| fs::read_to_string(task.path().join("children")).ok())
            .flat_map(|list| {
                list.split_whitespace()
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    fn high_water_mark(process: &str) -> Option<u64> {
        let status = fs::read_to_string(format!("/proc/{process}/status")).ok()?;
        let line = status.lines().find_map(|l| l.strip_prefix("VmHWM:"))?;
        line.trim().strip_suffix(" kB")?.parse().ok()
    }
}

/// Elsewhere there is no such measure: only the error is checked.
#[cfg(not(target_os = "linux"))]
mod memory {
    pub struct Watch;

    pub fn watch_children() -> Watch {
        Watch
    }

    impl Watch {
        pub fn finish(self) -> u64 {
            0
        }
    }

    pub fn assert_under_a_gigabyte(_child: u64) {}
}
