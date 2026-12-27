//! Counting allocator (SPEC.md 1.10: "No heap allocation per tick in
//! `SimSet` systems after warm-up | Allocation-counting test `CORE-07`";
//! 15.1 Allocation row: "The counting allocator lives in `ufg_testkit`, the
//! only crate that may use `unsafe`").
//!
//! A global allocator that counts every allocation and deallocation, so a
//! test can reset the counters after warm-up and assert that running ticks
//! allocates nothing.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
static DEALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

/// Wraps the system allocator and counts every call. `unsafe` is allowed in
/// this crate only (1.10).
pub struct CountingAllocator;

// SAFETY: delegates to the system allocator; the counters are atomic.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: the system allocator is a valid global allocator.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        DEALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: `ptr` came from this allocator.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

/// Allocation and deallocation counts since the last reset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Counts {
    pub allocations: usize,
    pub deallocations: usize,
}

/// Current counts.
pub fn counts() -> Counts {
    Counts {
        allocations: ALLOCATIONS.load(Ordering::Relaxed),
        deallocations: DEALLOCATIONS.load(Ordering::Relaxed),
    }
}

/// Reset both counters to zero (call after warm-up, before measuring ticks).
pub fn reset() {
    ALLOCATIONS.store(0, Ordering::Relaxed);
    DEALLOCATIONS.store(0, Ordering::Relaxed);
}
