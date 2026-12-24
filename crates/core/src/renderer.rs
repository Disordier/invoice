//! Applies the stylesheets of others in a process of their own, whose memory is
//! capped.
//!
//! The engine has no limit on memory, and an allocator cannot make it fail: it
//! may neither unwind nor return null without the process being aborted. A
//! process of its own can simply end. It is the running executable started
//! again, so that there is nothing more to distribute or to find: see
//! [`start_renderer_if_asked`] and `docs/decisions/xslt-engine.md`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::ffi::OsStr;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio, exit};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::render::{RenderError, TIMEOUT, engine_error, on_engine_thread, transform_custom};

/// The only argument of the executable when it is started as a renderer.
const ARGUMENT: &str = "--invoice-renderer";

/// What a transformation may allocate beyond what was there when it began: the
/// invoice and the stylesheet.
const MEMORY: isize = 256 << 20;

/// Exit codes of a renderer. With 0 it has answered.
const FAILED: i32 = 1;
const TOO_LARGE: i32 = 3;

/// The first byte of an answer: what the text after it is.
const PAGE: u8 = b'P';
const STYLESHEET_ERROR: u8 = b'S';
const TRANSFORM_ERROR: u8 = b'T';

/// Whether this executable can be started as a renderer.
static AVAILABLE: AtomicBool = AtomicBool::new(false);
/// Only ever set in a renderer.
static CAPPED: AtomicBool = AtomicBool::new(false);
static LEFT: AtomicIsize = AtomicIsize::new(MEMORY);
static EXCEEDED: AtomicBool = AtomicBool::new(false);

/// The allocator of the system, which in a renderer also counts. Elsewhere it
/// only reads a flag.
///
/// An executable that calls [`start_renderer_if_asked`] must have it as its
/// `#[global_allocator]`: a renderer without it refuses to work.
pub struct CappedAllocator;

impl CappedAllocator {
    #[inline]
    fn take(size: usize) {
        if CAPPED.load(Ordering::Relaxed) {
            count(size);
        }
    }

    #[inline]
    fn give(size: usize) {
        if CAPPED.load(Ordering::Relaxed) {
            LEFT.fetch_add(size as isize, Ordering::Relaxed);
        }
    }
}

/// Takes `size` bytes from what is left. The thread that asks for too much gets
/// no answer: it stays here until [`watch`] ends the process.
#[cold]
fn count(size: usize) {
    // A `Layout` never exceeds `isize::MAX`.
    let size = size as isize;
    let left = LEFT.fetch_sub(size, Ordering::Relaxed);
    // The others go on, or the process could not end in order.
    if left < size && !EXCEEDED.swap(true, Ordering::Relaxed) {
        loop {
            sleep(Duration::from_secs(1));
        }
    }
}

// SAFETY: every call goes to `System` with the arguments received, and gives
// back its result. What is added neither allocates nor unwinds.
unsafe impl GlobalAlloc for CappedAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        Self::take(layout.size());
        // SAFETY: the caller keeps the contract of `alloc`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        Self::take(layout.size());
        // SAFETY: the caller keeps the contract of `alloc_zeroed`.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        // SAFETY: `block` came from `System`, with this layout.
        unsafe { System.dealloc(block, layout) }
        Self::give(layout.size());
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // Both blocks may exist for a while.
        Self::take(size);
        // SAFETY: `block` came from `System`, with this layout; the caller keeps
        // the rest of the contract of `realloc`.
        let moved = unsafe { System.realloc(block, layout, size) };
        Self::give(layout.size());
        moved
    }
}

/// To be called first in the `main` of an executable that renders with
/// [`View::Custom`](crate::View::Custom), before anything reads the arguments.
///
/// The executable starts itself again to apply such a stylesheet: in that
/// process this function does the work and does not return. In the others it
/// returns at once, and from then on [`render`](crate::render()) uses such a
/// process. Without this call the stylesheet is applied in the process of the
/// caller, **with no limit on memory**. See also [`CappedAllocator`].
pub fn start_renderer_if_asked() {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next().as_deref() == Some(OsStr::new(ARGUMENT)) && arguments.next().is_none() {
        // The message of a panic may quote the invoice.
        std::panic::set_hook(Box::new(|_| {}));
        exit(serve().map_or(FAILED, |()| 0));
    }
    AVAILABLE.store(true, Ordering::Relaxed);
}

/// The page of the invoice `xml` made with `xsl`, not cleaned.
pub(crate) fn apply(xml: &[u8], xsl: &[u8]) -> Result<String, RenderError> {
    if AVAILABLE.load(Ordering::Relaxed) {
        ask(xml, xsl).unwrap_or_else(|_| Err(engine_error()))
    } else {
        on_engine_thread(|| transform_custom(xml, xsl, Instant::now() + TIMEOUT, || ()))
    }
}

/// Has a new renderer do the work. It ends by itself in any case, so waiting for
/// it needs no limit.
fn ask(xml: &[u8], xsl: &[u8]) -> io::Result<Result<String, RenderError>> {
    let mut command = Command::new(executable()?);
    command
        .arg(ARGUMENT)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        /// Or a console may show for a moment beside the window.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut renderer = command.spawn()?;
    if let Some(mut input) = renderer.stdin.take() {
        // One that has already ended says why with its exit code.
        let _ = input
            .write_all(&(xsl.len() as u64).to_le_bytes())
            .and_then(|()| input.write_all(xsl))
            .and_then(|()| input.write_all(xml));
    }
    let output = renderer.wait_with_output()?;
    match output.status.code() {
        Some(0) => {}
        Some(TOO_LARGE) => return Ok(Err(RenderError::TooLarge)),
        _ => return Err(io::ErrorKind::Other.into()),
    }
    let mut answer = output.stdout;
    if answer.is_empty() {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    let kind = answer.remove(0);
    let text = String::from_utf8(answer).map_err(|_| io::ErrorKind::InvalidData)?;
    match kind {
        PAGE => Ok(Ok(text)),
        STYLESHEET_ERROR => Ok(Err(RenderError::Stylesheet(text))),
        TRANSFORM_ERROR => Ok(Err(RenderError::Transform(text))),
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

/// The running executable. On Linux it is reached even after an update has
/// replaced or removed its file.
fn executable() -> io::Result<PathBuf> {
    if cfg!(target_os = "linux") {
        Ok(PathBuf::from("/proc/self/exe"))
    } else {
        std::env::current_exe()
    }
}

/// The work of a renderer: reads what [`ask`] writes, and answers it.
fn serve() -> io::Result<()> {
    let mut input = Vec::new();
    io::stdin().lock().read_to_end(&mut input)?;
    let (length, rest) = input
        .split_first_chunk()
        .ok_or(io::ErrorKind::UnexpectedEof)?;
    let (xsl, xml) = usize::try_from(u64::from_le_bytes(*length))
        .ok()
        .and_then(|length| rest.split_at_checked(length))
        .ok_or(io::ErrorKind::UnexpectedEof)?;

    let deadline = Instant::now() + TIMEOUT;
    std::thread::Builder::new().spawn(move || watch(deadline))?;
    let result = on_engine_thread(|| transform_custom(xml, xsl, deadline, cap));
    let (kind, text) = match result {
        Ok(page) => (PAGE, page),
        Err(RenderError::TooLarge) => exit(TOO_LARGE),
        Err(RenderError::Stylesheet(why)) => (STYLESHEET_ERROR, why),
        Err(RenderError::Transform(why)) => (TRANSFORM_ERROR, why),
        // The invoice was read before asking.
        Err(RenderError::Parse(_)) => return Err(io::ErrorKind::InvalidData.into()),
    };
    let mut output = io::stdout().lock();
    output.write_all(&[kind])?;
    output.write_all(text.as_bytes())?;
    output.flush()
}

/// Ends the process when it exceeds its memory, or some time after `deadline`:
/// the engine checks the time only between a step and the next.
fn watch(deadline: Instant) {
    let last = deadline + Duration::from_secs(2);
    loop {
        if EXCEEDED.load(Ordering::Relaxed) {
            exit(TOO_LARGE);
        }
        if Instant::now() > last {
            exit(FAILED);
        }
        sleep(Duration::from_millis(5));
    }
}

/// From here on the memory counts.
fn cap() {
    CAPPED.store(true, Ordering::Relaxed);
    let before = LEFT.load(Ordering::Relaxed);
    let probe = std::hint::black_box(vec![0u8; 64]);
    let counted = LEFT.load(Ordering::Relaxed) != before;
    drop(probe);
    if !counted {
        // The executable lacks the allocator: better no page than no limit.
        exit(FAILED);
    }
}
