//! Applies the stylesheets of others in a process of their own, whose memory is
//! capped.
//!
//! The engine has no limit on memory, and an allocator cannot make it fail: it
//! may neither unwind nor return null without the process being aborted. A
//! process of its own can simply end. It is the running executable started
//! again, so that there is nothing more to distribute or to find: see
//! [`start_renderer_if_asked`] and `docs/decisions/xslt-engine.md`.

use std::ffi::OsStr;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, PoisonError, mpsc};
use std::thread::{Builder, sleep};
use std::time::{Duration, Instant};

use crate::region;
use crate::render::{RenderError, TIMEOUT, USER_STACK, check, engine_error, on_thread, transform};

/// The only argument of the executable when it is started as a renderer.
const ARGUMENT: &str = "--invoice-renderer";

/// The memory of a renderer, for all that it does: request, invoice, stylesheet,
/// transformation and page. See [`region`].
const MEMORY: usize = 256 << 20;
/// What is added to it for the invoice: so many times its size, up to a maximum.
/// It is not kept apart: a stylesheet can use what the invoice leaves of it.
const MEMORY_FOR_INVOICE: usize = 8;
const MAX_FOR_INVOICE: usize = 400 << 20;

/// The most that a renderer can occupy, but for the few MB of any process: its
/// code, and the stacks of the threads that only wait.
const MOST: usize = MEMORY + MAX_FOR_INVOICE + USER_STACK;
const _: () = assert!(MOST <= 720 << 20);

/// The largest page taken from the stylesheet of others, before it is cleaned.
const MAX_PAGE: usize = 64 << 20;

/// How long after its deadline a renderer ends by itself: the engine checks the
/// time only between a step and the next.
const HARD_STOP: Duration = Duration::from_secs(1);
/// How long after that it is no longer waited for.
const MARGIN: Duration = Duration::from_secs(2);

/// How many renderers work at once for this process. The others wait.
const MAX_RENDERERS: usize = 2;

/// Whether a host that never called [`start_renderer_if_asked`] may do the work
/// itself, without limits on memory. Only the tests may: most have a `main` that
/// is not theirs. No program is built with this feature.
const IN_PROCESS: bool = cfg!(feature = "testing");
// The tests cannot see what a build without the feature does: it does not
// compile if it would work in process.
const _: () = assert!(cfg!(feature = "testing") || !IN_PROCESS);

/// How often a wait looks whether it is still wanted.
const LOOK: Duration = Duration::from_millis(50);

/// Exit codes of a renderer that ends without answering.
const FAILED: i32 = 1;
const TOO_LARGE: i32 = 3;
const TOO_SLOW: i32 = 4;

/// The first byte of a request: what to do with the stylesheet.
const APPLY: u8 = b'A';
const CHECK: u8 = b'C';

/// The first byte of an answer: what the text after it is.
const PAGE: u8 = b'P';
const STYLESHEET_ERROR: u8 = b'S';
const TRANSFORM_ERROR: u8 = b'T';

/// Whether this executable can be started as a renderer.
static AVAILABLE: AtomicBool = AtomicBool::new(false);
/// To be called first in the `main` of an executable that renders with
/// [`View::Custom`](crate::View::Custom) or imports stylesheets, before anything
/// reads the arguments.
///
/// The executable starts itself again to work on such a stylesheet: in that
/// process this function does the work and does not return. In the others it
/// returns at once, and from then on such processes are used. Without this call
/// those operations fail with [`RenderError::Unavailable`]. See also
/// [`CappedAllocator`](crate::CappedAllocator).
pub fn start_renderer_if_asked() {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next().as_deref() == Some(OsStr::new(ARGUMENT)) && arguments.next().is_none() {
        // The message of a panic may quote the invoice.
        std::panic::set_hook(Box::new(|_| {}));
        end(serve().map_or(FAILED, |()| 0));
    }
    AVAILABLE.store(true, Ordering::Relaxed);
}

/// Whether the result is not wanted any more.
pub(crate) type Cancelled<'a> = &'a (dyn Fn() -> bool + Sync);

/// The page of the invoice `xml` made with `xsl`, not cleaned, and the time by
/// which the whole work is to be done.
pub(crate) fn apply(
    xml: &[u8],
    xsl: &[u8],
    cancelled: Cancelled,
) -> Result<(String, Instant), RenderError> {
    let xml = Some(xml);
    let time = TIMEOUT;
    let available = AVAILABLE.load(Ordering::Relaxed);
    perform(Request { xml, xsl, time }, available, IN_PROCESS, cancelled)
}

/// Checks that `xsl` can be used, without running it.
pub(crate) fn validate(xsl: &[u8]) -> Result<(), RenderError> {
    let request = Request {
        xml: None,
        xsl,
        time: TIMEOUT,
    };
    let available = AVAILABLE.load(Ordering::Relaxed);
    perform(request, available, IN_PROCESS, &|| false).map(|_| ())
}

fn perform(
    request: Request,
    available: bool,
    in_process: bool,
    cancelled: Cancelled,
) -> Result<(String, Instant), RenderError> {
    if available {
        let program = executable().map_err(|_| engine_error())?;
        return in_turn(Command::new(program), request, cancelled);
    }
    if !in_process {
        return Err(RenderError::Unavailable);
    }
    let deadline = Instant::now() + request.time;
    request.work(deadline).map(|page| (page, deadline))
}

/// Has the program of `command` do the work, as soon as it may.
fn in_turn(
    command: Command,
    request: Request,
    cancelled: Cancelled,
) -> Result<(String, Instant), RenderError> {
    let _turn = Turn::wait(request.time, cancelled)?;
    let deadline = Instant::now() + request.time;
    ask(command, request, cancelled).map(|page| (page, deadline))
}

/// What a renderer is asked. It is sent as a byte, three numbers of 64 bits (the
/// time in milliseconds and the two sizes), the stylesheet and the invoice.
#[derive(Clone, Copy)]
struct Request<'a> {
    /// Without it, the stylesheet is only checked.
    xml: Option<&'a [u8]>,
    xsl: &'a [u8],
    time: Duration,
}

impl Request<'_> {
    const HEADER: usize = 1 + 3 * 8;

    fn send(&self, to: &mut impl Write) -> io::Result<()> {
        let xml = self.xml.unwrap_or_default();
        to.write_all(&[if self.xml.is_some() { APPLY } else { CHECK }])?;
        for number in [
            self.time.as_millis() as u64,
            self.xsl.len() as u64,
            xml.len() as u64,
        ] {
            to.write_all(&number.to_le_bytes())?;
        }
        to.write_all(self.xsl)?;
        to.write_all(xml)?;
        to.flush()
    }

    /// The page, or nothing if there is no invoice.
    fn work(&self, deadline: Instant) -> Result<String, RenderError> {
        let result = on_thread(USER_STACK, || match self.xml {
            Some(xml) => transform(xml, self.xsl, deadline, USER_STACK),
            None => check(self.xsl).map(|()| String::new()),
        });
        // The engine does not say why it stopped.
        if Instant::now() > deadline {
            return Err(RenderError::TooSlow);
        }
        result.and_then(|page| {
            if page.len() > MAX_PAGE {
                return Err(RenderError::TooLarge);
            }
            Ok(page)
        })
    }
}

/// The right to have a renderer at work, given back when dropped.
struct Turn;

static AT_WORK: Mutex<usize> = Mutex::new(0);
static ENDED: Condvar = Condvar::new();

impl Turn {
    /// Not longer than `most`, which each of those at work has too: the queue
    /// cannot grow without end.
    fn wait(most: Duration, cancelled: Cancelled) -> Result<Turn, RenderError> {
        let last = Instant::now() + most;
        let mut at_work = AT_WORK.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if cancelled() {
                return Err(RenderError::Cancelled);
            }
            if *at_work < MAX_RENDERERS {
                *at_work += 1;
                return Ok(Turn);
            }
            if Instant::now() > last {
                return Err(RenderError::TooSlow);
            }
            at_work = ENDED
                .wait_timeout(at_work, LOOK)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        *AT_WORK.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
        ENDED.notify_one();
    }
}

/// A renderer seen by who started it. It does not outlive this.
struct Renderer(Child);

impl Drop for Renderer {
    fn drop(&mut self) {
        // It may have ended already.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Renderer {
    /// Why it has given no answer, which its exit code says.
    fn failure(&mut self, last: Instant) -> RenderError {
        loop {
            match self.0.try_wait() {
                Ok(Some(status)) => {
                    return match status.code() {
                        Some(TOO_LARGE) => RenderError::TooLarge,
                        Some(TOO_SLOW) => RenderError::TooSlow,
                        _ => engine_error(),
                    };
                }
                Ok(None) if Instant::now() < last => sleep(Duration::from_millis(1)),
                Ok(None) => return RenderError::TooSlow,
                Err(_) => return engine_error(),
            }
        }
    }
}

/// Has the program of `command`, started as a renderer, do the work. That it
/// keeps to its limits is not taken for granted.
fn ask(
    mut command: Command,
    request: Request,
    cancelled: Cancelled,
) -> Result<String, RenderError> {
    command
        .arg(ARGUMENT)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Or a console may show for a moment beside the window.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let last = Instant::now() + request.time + HARD_STOP + MARGIN;
    let mut child = command.spawn().map_err(|_| engine_error())?;
    let pipes = (child.stdin.take(), child.stdout.take());
    let renderer = Renderer(child);
    let (Some(mut input), Some(output)) = pipes else {
        return Err(engine_error());
    };

    std::thread::scope(move |scope| {
        // Dropped, and so ended, before the scope waits for the two threads,
        // which could otherwise be blocked on it.
        let mut renderer = renderer;
        let (sender, answer) = mpsc::channel();
        let send = move || -> ChildStdin {
            // If it has ended already, its exit code says why.
            let _ = request.send(&mut input);
            // Kept open with the handle of the thread: a renderer that sees it
            // closed knows that nobody waits for it any more.
            input
        };
        let _open = Builder::new()
            .spawn_scoped(scope, send)
            .map_err(|_| engine_error())?;
        Builder::new()
            .spawn_scoped(scope, move || sender.send(read_answer(output)))
            .map_err(|_| engine_error())?;
        loop {
            return match answer.recv_timeout(LOOK) {
                Ok(Ok(result)) => result,
                Ok(Err(_)) => Err(renderer.failure(last)),
                Err(mpsc::RecvTimeoutError::Disconnected) => Err(engine_error()),
                Err(mpsc::RecvTimeoutError::Timeout) if cancelled() => Err(RenderError::Cancelled),
                Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() > last => {
                    Err(RenderError::TooSlow)
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
            };
        }
    })
}

/// The answer of a renderer: a byte, the size of the text and the text. An error
/// if it ends before it is complete.
fn read_answer(mut from: impl Read) -> io::Result<Result<String, RenderError>> {
    let mut kind = [0];
    from.read_exact(&mut kind)?;
    let size = read_number(&mut from)?;
    if size > MAX_PAGE as u64 {
        return Ok(Err(RenderError::TooLarge));
    }
    let mut text = vec![0; size as usize];
    from.read_exact(&mut text)?;
    let Ok(text) = String::from_utf8(text) else {
        return Ok(Err(engine_error()));
    };
    Ok(match kind[0] {
        PAGE => Ok(text),
        STYLESHEET_ERROR => Err(RenderError::Stylesheet(text)),
        TRANSFORM_ERROR => Err(RenderError::Transform(text)),
        _ => Err(engine_error()),
    })
}

fn read_number(from: &mut impl Read) -> io::Result<u64> {
    let mut number = [0; 8];
    from.read_exact(&mut number)?;
    Ok(u64::from_le_bytes(number))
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

/// The work of a renderer: reads the request that [`ask`] sends, and answers it.
fn serve() -> io::Result<()> {
    let mut input = io::stdin().lock();
    let mut header = [0; Request::HEADER];
    input.read_exact(&mut header)?;
    let mut numbers = &header[1..];
    let time = Duration::from_millis(read_number(&mut numbers)?);
    let deadline = Instant::now() + time;
    let mut size = || usize::try_from(read_number(&mut numbers)?).map_err(io::Error::other);
    let (xsl_size, xml_size) = (size()?, size()?);

    let for_invoice = xml_size.saturating_mul(MEMORY_FOR_INVOICE);
    if !region::enclose(MEMORY + for_invoice.min(MAX_FOR_INVOICE)) {
        // The executable may lack the allocator: better no page than no limit.
        end(FAILED);
    }
    Builder::new().spawn(move || watch(deadline + HARD_STOP))?;
    let mut xsl = vec![0; xsl_size];
    input.read_exact(&mut xsl)?;
    let mut xml = vec![0; xml_size];
    input.read_exact(&mut xml)?;
    drop(input);
    Builder::new().spawn(end_with_the_host)?;

    let request = Request {
        xml: (header[0] == APPLY).then_some(&xml),
        xsl: &xsl,
        time,
    };
    let (kind, text) = match request.work(deadline) {
        Ok(page) => (PAGE, page),
        Err(RenderError::Stylesheet(why)) => (STYLESHEET_ERROR, why),
        Err(RenderError::Transform(why)) => (TRANSFORM_ERROR, why),
        Err(RenderError::TooLarge) => end(TOO_LARGE),
        Err(RenderError::TooSlow) => end(TOO_SLOW),
        // None of these can come from here.
        Err(RenderError::Parse(_) | RenderError::Unavailable | RenderError::Cancelled) => {
            end(FAILED)
        }
    };
    let mut output = io::stdout().lock();
    output.write_all(&[kind])?;
    output.write_all(&(text.len() as u64).to_le_bytes())?;
    output.write_all(text.as_bytes())?;
    output.flush()
}

/// Ends a renderer at once. An orderly exit runs code of the libraries, which may
/// need the memory: on Windows after the other threads are gone, perhaps one that
/// was using the heap of the block, and then it would wait for ever, with nobody
/// left to notice. Nothing is lost: an answer has been flushed already.
fn end(code: i32) -> ! {
    #[cfg(unix)]
    // SAFETY: it ends the process, whatever its state.
    unsafe {
        libc::_exit(code)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
        // SAFETY: the handle is always valid, and is not to be closed.
        unsafe { TerminateProcess(GetCurrentProcess(), code as u32) };
        // Only if it was refused, which is not expected.
        std::process::abort()
    }
    #[cfg(not(any(unix, windows)))]
    std::process::exit(code)
}

/// Ends the process when it exceeds its memory, or at `last`.
fn watch(last: Instant) {
    loop {
        if region::exceeded() {
            end(TOO_LARGE);
        }
        if Instant::now() > last {
            end(TOO_SLOW);
        }
        sleep(Duration::from_millis(5));
    }
}

/// Ends the process when whoever started it has closed its side of the input,
/// if only by ending. Nothing else comes after the request.
fn end_with_the_host() {
    let _ = io::stdin().lock().read(&mut [0]);
    end(FAILED);
}

/// The side of the host, for the tests of this and of the other crates: with any
/// program as the renderer, and any time.
#[cfg(feature = "testing")]
#[doc(hidden)]
pub mod testing {
    use super::*;

    /// The page made by the program of `command`, not cleaned. It takes its turn
    /// with those of [`render`](crate::render()).
    pub fn render_by(
        command: Command,
        time: Duration,
        xml: &[u8],
        xsl: &[u8],
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Result<String, RenderError> {
        let xml = Some(xml);
        in_turn(command, Request { xml, xsl, time }, cancelled).map(|(page, _)| page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a program that forgot to call `start_renderer_if_asked` gets.
    #[test]
    fn without_a_renderer_a_program_does_not_do_the_work_itself() {
        let request = Request {
            xml: None,
            xsl: b"<x/>",
            time: TIMEOUT,
        };
        let error = perform(request, false, false, &|| false).unwrap_err();
        assert!(matches!(error, RenderError::Unavailable));
    }
}
