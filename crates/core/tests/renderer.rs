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

const CANCELLED: &str = "La pagina richiesta non serve più.";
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
    if role == "slow host" || role == misbehaving::STUCK_AT_EXIT {
        let _ = slow();
        return;
    }
    for (name, test) in [
        (
            "memoria_azzerata_dal_sistema",
            memoria_azzerata_dal_sistema as fn(),
        ),
        ("foglio_che_raddoppia", foglio_che_raddoppia),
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
        ("attese_e_rinunce", misbehaving::attese_e_rinunce),
        // Last: they take memory in this process, whose peak is measured above.
        ("gli_altri_thread_non_contano", gli_altri_thread_non_contano),
        ("allegato_grande", allegato_grande),
        ("fatture_grandi", fatture_grandi),
        ("tutta_la_memoria_insieme", tutta_la_memoria_insieme),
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

/// Outside a renderer the allocator is that of the system, also for memory
/// asked already zeroed: its pages are there only once they are used.
fn memoria_azzerata_dal_sistema() {
    let before = memory::own_resident();
    let zeros = std::hint::black_box(vec![0u8; 512 << 20]);
    let after = memory::own_resident();
    assert!(
        after.saturating_sub(before) < 100_000,
        "{before} kB, then {after} kB"
    );
    drop(zeros);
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

/// Of about 60 MB in lines of 76 characters, and of 40 MB of invoice lines.
fn fatture_grandi() {
    let lines = format!("{}\r\n", "A".repeat(76)).repeat(770_000);
    let broken = INVOICE.replace("Y2lhbw==", &lines);
    let (start, end) = ("<DettaglioLinee>", "</DettaglioLinee>");
    let (before, rest) = INVOICE.split_once(start).unwrap();
    let (line, after) = rest.split_once(end).unwrap();
    let line = format!("{start}{line}{end}");
    let many = format!("{before}{}{after}", line.repeat(40_000_000 / line.len()));
    drop((lines, line));
    for (name, xml) in [("attachment in lines", broken), ("many lines", many)] {
        let peak = memory::watch_children();
        let page = custom(&xml, r#"<p><xsl:value-of select="count(//*) > 10"/></p>"#);
        let child = peak.finish();
        println!("{name}, {} MB: {child} kB", xml.len() / 1_000_000);
        assert!(page.unwrap().contains("<p>true</p>"), "{name}");
        memory::assert_child_within_its_memory(child);
    }
}

/// How deep the templates of the next test call each other: to just under what
/// the engine is given of stack.
const DEPTH: usize = if cfg!(debug_assertions) { 100 } else { 340 };

/// A large invoice, and a stylesheet that takes at the same time all it can of
/// the stack, of small blocks, which occupy more than they hold, and of large
/// ones.
fn tutta_la_memoria_insieme() {
    let (start, end) = ("<Allegati>", "</Allegati>");
    let (before, rest) = INVOICE.split_once(start).unwrap();
    let (block, after) = rest.split_once(end).unwrap();
    let attachment = |size| {
        let block = block.replace("Y2lhbw==", &"QUJD".repeat(size));
        format!("{start}{block}{end}")
    };
    let xml = format!(
        "{before}{}{}{after}",
        attachment(7_000_000),
        attachment(6_990_000)
    );
    let strings: String = (0..400)
        .map(|i| {
            format!(r#"<xsl:variable name="s{i}" select="concat($s, substring($s, 2), '')"/>"#)
        })
        .collect();
    let (open, close) = ("<b>".repeat(248), "</b>".repeat(248));
    // How many rounds of short names, each with a node.
    for rounds in [0, 6] {
        let sheet = format!(
            r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
            xmlns:str="http://exslt.org/strings" exclude-result-prefixes="str">
            <xsl:template match="/"><p>
              <xsl:for-each select="(//*)[position() &lt;= {rounds}]"><xsl:variable name="a" select="position()"/>
                <xsl:for-each select="//*"><xsl:variable name="b" select="position()"/><xsl:for-each select="//*">
                  <xsl:call-template name="q"><xsl:with-param name="k"
                    select="$a * 1000000 + $b * 10000 + position() * 100"/></xsl:call-template>
                </xsl:for-each></xsl:for-each></xsl:for-each>
              <xsl:apply-templates select="/*" mode="deep"><xsl:with-param name="n" select="0"/></xsl:apply-templates>x</p>
            </xsl:template>
            <xsl:template name="q"><xsl:param name="k"/><xsl:variable name="v"><xsl:for-each select="//*">
              <xsl:element name="a{{$k + position()}}"/></xsl:for-each></xsl:variable></xsl:template>
            <xsl:template match="/*" mode="deep"><xsl:param name="n"/>
              <xsl:variable name="v">{open}
              <xsl:apply-templates select="/*[$n &lt; {depth}]" mode="deep"><xsl:with-param name="n" select="$n + 1"/></xsl:apply-templates>
              <xsl:apply-templates select="/*[$n = {depth}]" mode="rest"/>{close}</xsl:variable>x</xsl:template>
            <xsl:template match="/*" mode="rest"><xsl:variable name="s" select="str:padding(1048576, 'x')"/>
              {strings}<xsl:value-of select="string-length($s)"/></xsl:template>
            </xsl:stylesheet>"#,
            depth = DEPTH,
        );
        let peak = memory::watch_children();
        let start = Instant::now();
        let result = render(xml.as_bytes(), None, &View::Custom(sheet.into()));
        let child = peak.finish();
        println!(
            "all together, {rounds} rounds: {:?}, {child} kB",
            start.elapsed()
        );
        // It is the memory that stops it, and only once it is nearly all taken.
        assert_eq!(result.unwrap_err().to_string(), TOO_LARGE, "{rounds}");
        memory::assert_child_filled_its_memory(child);
        memory::assert_child_within_its_memory(child);
    }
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

/// Whoever closes the application does not leave a renderer at work, not even one
/// that would never get to the end of an orderly exit.
fn finisce_con_chi_lo_ha_avviato() {
    // There is no way to see it elsewhere.
    if !cfg!(target_os = "linux") {
        return;
    }
    for role in ["slow host", misbehaving::STUCK_AT_EXIT] {
        ends_with_its_host(role);
    }
}

fn ends_with_its_host(role: &str) {
    let mut host = Command::new(std::env::current_exe().unwrap())
        .env(ROLE, role)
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
        if start.elapsed() > Duration::from_secs(3) {
            let _ = Command::new("kill").args(["-9", &renderer]).status();
            panic!("still there: {role}");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Renderers that do not keep to the protocol, and limits of time shorter than
/// the real one.
mod misbehaving {
    use std::io::{Write, stdout};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread::sleep;

    use invoice_core::renderer_testing::render_by;

    use super::*;

    /// The role of a renderer whose orderly exit never ends, as when what runs at
    /// the exit needs the memory while a thread that is gone was using it. Its
    /// host is a slow one.
    pub const STUCK_AT_EXIT: &str = "stuck at exit";

    #[cfg(target_os = "linux")]
    fn stay_at_exit() {
        unsafe extern "C" {
            fn atexit(work: extern "C" fn()) -> std::ffi::c_int;
        }
        extern "C" fn stay() {
            loop {
                sleep(Duration::from_secs(1));
            }
        }
        // SAFETY: the C library has this function, and `stay` does not unwind.
        assert_eq!(unsafe { atexit(stay) }, 0);
    }
    #[cfg(not(target_os = "linux"))]
    fn stay_at_exit() {}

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
            STUCK_AT_EXIT => return stay_at_exit(),
            _ => return,
        }
        std::process::exit(0);
    }

    fn by(role: &str, time: Duration, sheet: &str) -> (Result<String, RenderError>, Duration) {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.env(ROLE, role);
        let start = Instant::now();
        let result = render_by(command, time, INVOICE.as_bytes(), sheet.as_bytes(), &|| {
            false
        });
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

    pub fn attese_e_rinunce() {
        let command = || {
            let mut command = Command::new(std::env::current_exe().unwrap());
            command.env(ROLE, "mute");
            command
        };
        let wanted = AtomicBool::new(true);
        let long = Duration::from_secs(30);
        let ask = |time, cancelled: &(dyn Fn() -> bool + Sync)| {
            render_by(command(), time, INVOICE.as_bytes(), b"", cancelled)
                .unwrap_err()
                .to_string()
        };
        std::thread::scope(|scope| {
            // Two that take all the turns until they are not wanted any more.
            let at_work =
                [0; 2].map(|_| scope.spawn(|| ask(long, &|| !wanted.load(Ordering::Relaxed))));
            sleep(Duration::from_millis(500));

            // Nobody waits longer than the work may last.
            let start = Instant::now();
            assert_eq!(ask(Duration::from_millis(300), &|| false), TOO_SLOW);
            let time = start.elapsed();
            assert!(time < Duration::from_secs(1), "{time:?}");

            // Who is not wanted any more does not wait.
            let start = Instant::now();
            let cancelled = || start.elapsed() > Duration::from_millis(300);
            assert_eq!(ask(long, &cancelled), CANCELLED);
            let time = start.elapsed();
            assert!(time < Duration::from_secs(1), "{time:?}");
            assert!(at_work.iter().all(|one| !one.is_finished()));

            // And it does not keep its renderer.
            let start = Instant::now();
            wanted.store(false, Ordering::Relaxed);
            for one in at_work {
                assert_eq!(one.join().unwrap(), CANCELLED);
            }
            let time = start.elapsed();
            assert!(time < Duration::from_secs(1), "{time:?}");
        });
        assert!(memory::children(std::process::id()).is_empty());
        custom(INVOICE, "<p>pagina</p>").unwrap();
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
            // The same if it cannot exit in order: no exit of its own does.
            let (result, time) = by(STUCK_AT_EXIT, half, &sheet);
            assert_eq!(result.unwrap_err().to_string(), TOO_SLOW);
            assert!(time < Duration::from_millis(limit), "stuck: {time:?}");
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
    /// What a renderer can take, 720 MiB, and room for what any process does.
    const RENDERER: u64 = 850_000;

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
        assert_child_within_its_memory(child);
    }

    /// The resident memory of this process now.
    pub fn own_resident() -> u64 {
        status("self", "VmRSS:").unwrap()
    }

    /// Most of the block of a renderer of a large invoice.
    pub fn assert_child_filled_its_memory(child: u64) {
        assert!(child > 600_000, "{child} kB");
    }

    pub fn assert_child_within_its_memory(child: u64) {
        // Also that there is a child, and that the measure is of its work.
        assert!((10_000..RENDERER).contains(&child), "{child} kB");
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
        status(process, "VmHWM:")
    }

    fn status(process: &str, field: &str) -> Option<u64> {
        let status = fs::read_to_string(format!("/proc/{process}/status")).ok()?;
        let line = status.lines().find_map(|l| l.strip_prefix(field))?;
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

    pub fn assert_child_within_its_memory(_child: u64) {}

    pub fn own_resident() -> u64 {
        0
    }

    pub fn assert_child_filled_its_memory(_child: u64) {}
}
