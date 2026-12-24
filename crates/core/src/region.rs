//! The memory of a renderer: one block of fixed size, taken from the system at
//! the start, in which every allocation has to fit.
//!
//! Counting what is allocated would not limit what the process occupies: the
//! allocator of each system adds its own headers and rounding, and keeps what
//! lies free between two blocks in use. Here all of that is inside the block.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::UnsafeCell;
use std::ops::Range;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::{sleep, yield_now};
use std::time::Duration;

use dlmalloc::Dlmalloc;

const PAGE: usize = 1 << 16;

/// Where the block is, once there is one. Written once, the start last.
static START: AtomicUsize = AtomicUsize::new(0);
static END: AtomicUsize = AtomicUsize::new(0);
static EXCEEDED: AtomicBool = AtomicBool::new(false);
static REGION: Region = Region {
    busy: AtomicBool::new(false),
    heap: UnsafeCell::new(Dlmalloc::new_with_allocator(Block)),
};

/// The allocator of the system. In a renderer, that of its block.
///
/// An executable that calls
/// [`start_renderer_if_asked`](crate::start_renderer_if_asked) must have it as
/// its `#[global_allocator]`: a renderer without it refuses to work. In the other
/// processes it only reads a number that stays zero.
pub struct CappedAllocator;

/// From here on the whole process allocates only within `size` bytes. False if
/// they are not there, or if [`CappedAllocator`] is not in use.
pub(crate) fn enclose(size: usize) -> bool {
    let size = size.next_multiple_of(PAGE);
    let Ok(layout) = Layout::from_size_align(size, PAGE) else {
        return false;
    };
    if START.load(Ordering::Relaxed) != 0 {
        return false;
    }
    // SAFETY: the size is not zero for any size asked by a renderer.
    let start = unsafe { System.alloc(layout) } as usize;
    if start == 0 {
        return false;
    }
    END.store(start + size, Ordering::Relaxed);
    START.store(start, Ordering::Release);
    let probe = std::hint::black_box(Box::new(0u8));
    block().contains(&(&raw const *probe as usize))
}

/// Whether something did not fit. The thread that asked for it waits for the end
/// of the process.
pub(crate) fn exceeded() -> bool {
    EXCEEDED.load(Ordering::Relaxed)
}

/// Empty if there is no block.
#[inline]
fn block() -> Range<usize> {
    match START.load(Ordering::Acquire) {
        0 => 0..0,
        start => start..END.load(Ordering::Relaxed),
    }
}

// SAFETY: a request goes either to `System` or to the heap of the block, which
// both keep the contract, and a block of memory goes back to where its address
// says that it came from. Nothing here allocates or unwinds.
unsafe impl GlobalAlloc for CappedAllocator {
    #[inline]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if block().is_empty() {
            // SAFETY: the caller keeps the contract of `alloc`.
            return unsafe { System.alloc(layout) };
        }
        // SAFETY: a layout is always valid for the heap.
        let new = REGION.with(|heap| unsafe { heap.malloc(layout.size(), layout.align()) });
        if new.is_null() {
            wait_for_the_end();
            // SAFETY: as above.
            return unsafe { System.alloc(layout) };
        }
        new
    }

    #[inline]
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if block().is_empty() {
            // SAFETY: the caller keeps the contract of `alloc_zeroed`. The
            // system gives pages that are zero without writing them.
            return unsafe { System.alloc_zeroed(layout) };
        }
        // The heap of a block does not know what is zero in it.
        // SAFETY: the same contract, and `new` holds `layout.size()` bytes.
        unsafe {
            let new = self.alloc(layout);
            if !new.is_null() {
                new.write_bytes(0, layout.size());
            }
            new
        }
    }

    #[inline]
    unsafe fn dealloc(&self, old: *mut u8, layout: Layout) {
        if block().contains(&(old as usize)) {
            // SAFETY: only the heap gives addresses of the block.
            REGION.with(|heap| unsafe { heap.free(old, layout.size(), layout.align()) });
        } else {
            // SAFETY: all other addresses come from `System`.
            unsafe { System.dealloc(old, layout) }
        }
    }

    #[inline]
    unsafe fn realloc(&self, old: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if block().is_empty() {
            // SAFETY: the caller keeps the contract of `realloc`, and without a
            // block every address comes from `System`.
            return unsafe { System.realloc(old, layout, size) };
        }
        if block().contains(&(old as usize)) {
            // SAFETY: only the heap gives addresses of the block.
            let new = REGION
                .with(|heap| unsafe { heap.realloc(old, layout.size(), layout.align(), size) });
            if !new.is_null() {
                return new;
            }
        }
        // From before the block, or it does not fit any more.
        // SAFETY: the caller guarantees that `size` is valid for this alignment,
        // and that `old` holds `layout.size()` bytes; the two do not overlap.
        unsafe {
            let new = self.alloc(Layout::from_size_align_unchecked(size, layout.align()));
            if !new.is_null() {
                new.copy_from_nonoverlapping(old, layout.size().min(size));
                self.dealloc(old, layout);
            }
            new
        }
    }
}

/// The first thread that finds no room stays here until the process ends. The
/// others, which are few and small, go on: the process has to end in order.
#[cold]
fn wait_for_the_end() {
    if !EXCEEDED.swap(true, Ordering::Relaxed) {
        loop {
            sleep(Duration::from_secs(1));
        }
    }
}

/// The heap of the block. A lock of the standard library could allocate.
struct Region {
    busy: AtomicBool,
    heap: UnsafeCell<Dlmalloc<Block>>,
}

// SAFETY: the heap is reached only through `with`, by one thread at a time.
unsafe impl Sync for Region {}

impl Region {
    #[inline]
    fn with<T>(&self, work: impl FnOnce(&mut Dlmalloc<Block>) -> T) -> T {
        while self
            .busy
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            yield_now();
        }
        // SAFETY: `busy` was free and is now ours.
        let result = work(unsafe { &mut *self.heap.get() });
        self.busy.store(false, Ordering::Release);
        result
    }
}

/// Where the heap takes its memory: the whole block, at its first request. Given
/// in parts, what is left of one could not be joined to the next in time.
struct Block;

static GIVEN: AtomicBool = AtomicBool::new(false);

// SAFETY: the block is given once and is never taken back.
unsafe impl dlmalloc::Allocator for Block {
    fn alloc(&self, size: usize) -> (*mut u8, usize, u32) {
        let block = block();
        if size > block.len() || GIVEN.swap(true, Ordering::Relaxed) {
            return (null_mut(), 0, 0);
        }
        (block.start as *mut u8, block.len(), 0)
    }

    fn remap(&self, _: *mut u8, _: usize, _: usize, _: bool) -> *mut u8 {
        null_mut()
    }

    fn free_part(&self, _: *mut u8, _: usize, _: usize) -> bool {
        false
    }

    fn free(&self, _: *mut u8, _: usize) -> bool {
        false
    }

    fn can_release_part(&self, _: u32) -> bool {
        false
    }

    fn allocates_zeros(&self) -> bool {
        false
    }

    fn page_size(&self) -> usize {
        PAGE
    }
}
