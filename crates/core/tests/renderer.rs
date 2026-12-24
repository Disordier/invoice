//! The stylesheets of others in a process of their own, with its memory capped.
//!
//! This binary is a host as the command line and the application are: it has
//! the allocator and calls `start_renderer_if_asked` first. That needs a `main`
//! of its own, so it has no test harness. It also makes the measure of the
//! memory meaningful: no other test runs in this process.

use std::process::Command;
use std::time::{Duration, Instant};

use invoice_core::{
    CappedAllocator, RenderError, Store, StoreError, View, render, start_renderer_if_asked,
};

#[global_allocator]
static ALLOCATOR: CappedAllocator = CappedAllocator;

const INVOICE: &str = include_str!("fixtures/ordinaria.xml");
const TOO_LARGE: &str = "Il foglio di stile produce un documento troppo grande.";

const TOO_SLOW: &str = "Il foglio di stile impiega troppo tempo.";
/// What this executable is to do instead of the tests, when they start it.
const ROLE: &str = "RENDERER_TEST_ROLE";

fn main() {
    let role = std::env::var(ROLE).unwrap_or_default();
    if std::env::args().count() == 2 {
        // Started as a renderer.
        misbehaving::renderer(&role);
    }
    start_renderer_if_asked();
    if role == "slow host" {
        let _ = slow();
        return;
    }
    for (name, test) in [
        ("foglio_che_raddoppia", foglio_che_raddoppia as fn()),
        ("fogli_enormi_da_compilare", fogli_enormi_da_compilare),
        ("importazione", importazione),
        ("pagina_ed_errori_come_prima", pagina_ed_errori_come_prima),
        ("al_piu_due_alla_volta", al_piu_due_alla_volta),
        (
            "finisce_con_chi_lo_ha_avviato",
            finisce_con_chi_lo_ha_avviato,
        ),
        ("risposte_sbagliate", misbehaving::risposte_sbagliate),
        ("scadenze", misbehaving::scadenze),
        // Last: they take memory in this process, whose peak is measured above.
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

/// Small files that become huge when they are compiled, before any of their
/// templates runs. Both can be imported: they are under 1 MB.
fn huge_to_compile() -> [(&'static str, String); 2] {
    let head = r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">"#;
    let tail = r#"<xsl:template match="/"><p>x</p></xsl:template></xsl:stylesheet>"#;

    // Each set takes a copy of all the attributes of the first.
    let text = "x".repeat(5000);
    let attributes: String = (0..40)
        .map(|i| format!(r#"<xsl:attribute name="a{i}">{text}</xsl:attribute>"#))
        .collect();
    let users: String = (0..10_000)
        .map(|i| format!(r#"<xsl:attribute-set name="b{i}" use-attribute-sets="a"/>"#))
        .collect();
    let sets = format!(
        r#"{head}<xsl:attribute-set name="a">{attributes}</xsl:attribute-set>{users}{tail}"#
    );

    let part = r#"<a b="{c}"/>"#.repeat(1000);
    let uses = "&e;".repeat(800);
    let entities = format!(
        r#"<!DOCTYPE xsl:stylesheet [<!ENTITY e '{part}'>]>{head}<xsl:template name="t">{uses}</xsl:template>{tail}"#
    );
    assert!(sets.len() < 1_000_000 && entities.len() < 20_000);
    [("attribute sets", sets), ("entities", entities)]
}

fn fogli_enormi_da_compilare() {
    for (name, sheet) in huge_to_compile() {
        let peak = memory::watch_children();
        let start = Instant::now();
        let result = render(INVOICE.as_bytes(), None, &View::Custom(sheet.into()));
        let time = start.elapsed();
        let child = peak.finish();
        println!("{name}: {time:?}, {child} kB");
        assert_eq!(result.unwrap_err().to_string(), TOO_LARGE, "{name}");
        memory::assert_under_a_gigabyte(child);
    }
}

/// The check at import is under the same limits, and not in this process.
fn importazione() {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::open(&folder.path().join("store.sqlite")).unwrap();
    for (name, sheet) in huge_to_compile() {
        let peak = memory::watch_children();
        let result = store.add_stylesheet(name, sheet.as_bytes());
        let child = peak.finish();
        println!("import of {name}: {child} kB");
        let error = result.unwrap_err();
        assert!(
            matches!(error, StoreError::Invalid(RenderError::TooLarge)),
            "{error:?}"
        );
        assert_eq!(error.to_string(), TOO_LARGE);
        memory::assert_under_a_gigabyte(child);
    }
    let error = store.add_stylesheet("no", b"<a>\n<b></a>").unwrap_err();
    assert_eq!(
        error.to_string(),
        "foglio di stile non valido: XML non valido alla riga 2"
    );
    let synthetic = include_bytes!("fixtures/foglio_sintetico.xsl");
    store.add_stylesheet("buono", synthetic).unwrap();
    let names: Vec<_> = store.stylesheets().unwrap();
    assert_eq!(names.len(), 1);
    assert_eq!(names[0].name, "buono");
}

/// Never ends by itself.
fn slow() -> Result<String, RenderError> {
    let each = r#"<xsl:for-each select="//*">"#;
    let end = "</xsl:for-each>";
    custom(INVOICE, &format!("{}x{}", each.repeat(12), end.repeat(12)))
}

/// Also when some of them fail, which must not keep the others out.
fn al_piu_due_alla_volta() {
    let peak = memory::watch_children();
    // Long enough for all to be there together, if they could.
    let long = r#"<p><xsl:for-each select="//*"><xsl:for-each select="//*"><xsl:for-each select="//*[1]"><i>x</i></xsl:for-each></xsl:for-each></xsl:for-each></p>"#;
    std::thread::scope(|scope| {
        for i in 0..8 {
            scope.spawn(move || {
                if i % 2 == 0 {
                    custom(INVOICE, r#"<xsl:value-of select="1 +"/>"#).unwrap_err();
                }
                let _ = custom(INVOICE, long);
            });
        }
    });
    let together = peak.together();
    println!("renderers at once: {together}");
    assert!(together <= 2, "{together}");
    custom(INVOICE, "<p>pagina</p>").unwrap();
}

/// Whoever closes the application does not leave a renderer at work.
fn finisce_con_chi_lo_ha_avviato() {
    // There is no way to see it elsewhere.
    if !cfg!(target_os = "linux") {
        return;
    }
    let mut host = Command::new(std::env::current_exe().unwrap())
        .env(ROLE, "slow host")
        .spawn()
        .unwrap();
    let start = Instant::now();
    let renderer = loop {
        if let Some(renderer) = memory::children(host.id()).pop() {
            break renderer;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "no renderer");
        std::thread::sleep(Duration::from_millis(5));
    };
    // Time for it to read the request.
    std::thread::sleep(Duration::from_millis(500));
    assert!(memory::is_running(&renderer));
    host.kill().unwrap();
    host.wait().unwrap();
    let start = Instant::now();
    while memory::is_running(&renderer) {
        assert!(start.elapsed() < Duration::from_secs(3), "still there");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Renderers that do not keep to the protocol, and limits of time shorter than
/// the real one.
mod misbehaving {
    use std::io::{Write, stdout};
    use std::thread::sleep;

    use invoice_core::renderer_testing::render_by;

    use super::*;

    /// What a renderer with this role does, if it is not an ordinary one.
    pub fn renderer(role: &str) {
        match role {
            "mute" => sleep(Duration::from_secs(60)),
            "too long" => {
                let _ = stdout().write_all(b"P\xff\xff\xff\xff\xff\xff\xff\xff");
                while stdout().write_all(&[b'x'; 1 << 16]).is_ok() {}
            }
            "cut short" => {
                let _ = stdout().write_all(b"P\x0a\0\0\0\0\0\0\0abc");
            }
            "unknown" => {
                let _ = stdout().write_all(b"?\x03\0\0\0\0\0\0\0abc");
            }
            _ => return,
        }
        std::process::exit(0);
    }

    fn by(role: &str, time: Duration, sheet: &str) -> (Result<String, RenderError>, Duration) {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.env(ROLE, role);
        let start = Instant::now();
        let result = render_by(command, time, INVOICE.as_bytes(), sheet.as_bytes());
        (result, start.elapsed())
    }

    pub fn risposte_sbagliate() {
        let second = Duration::from_secs(1);
        let (result, time) = by("too long", second, "");
        assert_eq!(result.unwrap_err().to_string(), TOO_LARGE);
        assert!(time < second, "{time:?}");
        for role in ["cut short", "unknown"] {
            assert_eq!(
                by(role, second, "").0.unwrap_err().to_string(),
                "trasformazione non riuscita: errore interno del motore XSLT",
                "{role}"
            );
        }
    }

    pub fn scadenze() {
        // The host does not trust the renderer to end.
        let (result, time) = by("mute", Duration::ZERO, "");
        assert_eq!(result.unwrap_err().to_string(), TOO_SLOW);
        assert!(time < Duration::from_secs(5), "{time:?}");

        // The engine stops between a step and the next.
        let each = r#"<xsl:for-each select="//*">"#;
        let steps = format!("{}x{}", each.repeat(12), "</xsl:for-each>".repeat(12));
        // One step that lasts for hours, which only the end of the process stops.
        let one_step = r#"<xsl:value-of select="translate(str:padding(9000000, 'a'),
            str:padding(1000000, 'b'), '')"/>"#;
        let half = Duration::from_millis(500);
        for (body, limit) in [(steps.as_str(), 1400), (one_step, 3000)] {
            let sheet = format!(
                r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:str="http://exslt.org/strings"><xsl:template match="/">{body}</xsl:template></xsl:stylesheet>"#
            );
            let (result, time) = by("", half, &sheet);
            println!("stopped after {time:?}");
            assert_eq!(result.unwrap_err().to_string(), TOO_SLOW);
            // Sooner than what comes next would have done: the renderer that ends
            // by itself after 1.5 s, the host after 3.5 s.
            assert!(time < Duration::from_millis(limit), "{time:?}");
        }
    }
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

    pub struct Watch(Arc<AtomicBool>, JoinHandle<(u64, usize)>);

    /// Samples the peak of the children: the kernel keeps it for each process,
    /// so the last sample misses only what a child does in its last millisecond.
    pub fn watch_children() -> Watch {
        let done = Arc::new(AtomicBool::new(false));
        let stop = done.clone();
        Watch(
            done,
            spawn(move || {
                let (mut peak, mut together) = (0, 0);
                while !stop.load(Ordering::Relaxed) {
                    let children = children(std::process::id());
                    together = together.max(children.len());
                    for child in children {
                        peak = peak.max(high_water_mark(&child).unwrap_or(0));
                    }
                    sleep(Duration::from_millis(1));
                }
                (peak, together)
            }),
        )
    }

    impl Watch {
        pub fn finish(self) -> u64 {
            self.end().0
        }

        /// How many children there were at once.
        pub fn together(self) -> usize {
            self.end().1
        }

        fn end(self) -> (u64, usize) {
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

    /// One that has ended, but has not been waited for, does not count.
    pub fn is_running(process: &str) -> bool {
        fs::read_to_string(format!("/proc/{process}/status"))
            .is_ok_and(|status| !status.contains("State:\tZ"))
    }

    pub fn children(process: u32) -> Vec<String> {
        let tasks = fs::read_dir(format!("/proc/{process}/task"));
        tasks
            .into_iter()
            .flatten()
            .flatten()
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

        pub fn together(self) -> usize {
            0
        }
    }

    pub fn children(_process: u32) -> Vec<String> {
        Vec::new()
    }

    pub fn is_running(_process: &str) -> bool {
        false
    }

    pub fn assert_under_a_gigabyte(_child: u64) {}
}
