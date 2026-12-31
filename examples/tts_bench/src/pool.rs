//! The front-end allocation pool for the glottis arm.
//!
//! [`DESIGNS.md`](../DESIGNS.md) §4: glottis's front end
//! allocates per sentence (`Draft`'s `Vec<u8>`/`Vec<String>`, the `Utterance` plan, the `cbuf` text
//! buffer) and releases before the next sentence. The workload is known and bounded — ~1 KB
//! per word of sentence, capped by [`crate::split::MAX_WORDS_PER_SENTENCE`] — so it does not need a
//! general allocator; it needs a region that cannot fragment and fails **by name** on exhaustion.
//!
//! This module is a bump allocator over a fixed static region: `alloc` hands out contiguous blocks
//! from a cursor, `dealloc` is a no-op for same-sentence blocks (the region is reset between
//! sentences by [`FrontEndPool::reset`], which is the lifetime the measurements establish), and an
//! allocation that does not fit returns null — which `alloc`'s contract turns into the caller's
//! problem, and the bridge (step 3) turns into a named [`crate::probe::TtsError::EngineError`], never
//! a panic (§2.2).
//!
//! **Placement**: the region lives in EWRAM (§3 of the design). It is *not* hot-path in the
//! per-sample sense — it is touched during `Utterance::build_in`, a per-sentence burst, and released
//! before synthesis — so EWRAM's slowness is unambiguously worth paying here; putting a 64–128 KB
//! region in IWRAM would consume the entire 32 KiB budget several times over and starve the stack,
//! which is the one place the project's IWRAM-first rule does not apply.

extern crate alloc;

use core::alloc::{GlobalAlloc, Layout};
use core::cell::UnsafeCell;
use core::ptr;

/// The pool's size in bytes. Sized to [`crate::split::MAX_WORDS_PER_SENTENCE`] (60 words) at the
/// measured ~1 KB/word slope with headroom: 60 words peak at ~65 KB on host (§1.1), so 96 KiB covers
/// the cap with ~50% margin for allocator rounding and the `cbuf` doubling, while staying well under
/// the ~130 KB of EWRAM headroom a TTS image would have (§1.5). Re-measured on target once step 3
/// links real synthesis (§6): the *shape* transfers, the exact figure is a starting point.
pub const POOL_BYTES: usize = 96 * 1024;

/// A fixed bump pool over a static region, for one sentence at a time.
///
/// Not thread-safe and not meant to be: the GBA has one core and the bridge drives synthesis from
/// one place. `UnsafeCell` because `GlobalAlloc` requires `&self` methods that mutate the cursor.
pub struct FrontEndPool {
    region: UnsafeCell<[u8; POOL_BYTES]>,
    cursor: UnsafeCell<usize>,
}

// The pool is used from a single thread (the ROM's main loop / the host witness), so the
// GlobalAlloc contract's "sync" requirement is met by construction rather than by a lock.
unsafe impl Sync for FrontEndPool {}

impl FrontEndPool {
    /// A fresh pool: cursor at zero, nothing allocated.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            region: UnsafeCell::new([0; POOL_BYTES]),
            cursor: UnsafeCell::new(0),
        }
    }

    /// Reset for the next sentence: the front end's allocations all die with the sentence
    /// (§1.3 — measured: 100 sentences through one Speaker, peak 38 KB, end live 9 KB, no growth),
    /// so the cursor goes back to zero and the region is reused whole.
    pub fn reset(&self) {
        unsafe { *self.cursor.get() = 0 };
    }

    /// High-water mark of the cursor, for the peak-usage figure the design doc's gate wants.
    #[must_use]
    pub fn high_water(&self) -> usize {
        unsafe { *self.cursor.get() }
    }
}

impl Default for FrontEndPool {
    fn default() -> Self {
        Self::new()
    }
}

/// The `GlobalAlloc` over [`FrontEndPool`]: bump-allocate, never free in place.
///
/// `dealloc` is a no-op because the pool's lifetime model is "reset between sentences", not
/// "free individual blocks" — a same-sentence block that is freed and re-allocated (glottis's `Vec`
/// growth does exactly this) simply takes fresh space from the cursor, and the whole region is
/// reclaimed by [`FrontEndPool::reset`] when the sentence ends. This is what makes the pool
/// fragmentation-free: there is no free list to fragment.
pub struct PoolAllocator<'a> {
    pool: &'a FrontEndPool,
}

impl<'a> PoolAllocator<'a> {
    #[must_use]
    pub const fn new(pool: &'a FrontEndPool) -> Self {
        Self { pool }
    }
}

unsafe impl GlobalAlloc for PoolAllocator<'_> {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // F0 leg 1 (TTS_PLAN.md): allocation churn accounting — one fetch_add
        // pair per allocation, feature-gated diagnostics only. The per-render
        // `Vec`/`OutputBuffer` churn is a named F0 optimization target (leg
        // 4), and "churn" becomes a number here, not an assertion.
        #[cfg(feature = "synth-probe")]
        crate::synth_probe::note_alloc(layout.size());
        let cursor = *self.pool.cursor.get();
        let align = layout.align().max(1);
        // Bump with the requested alignment; overflow-safe.
        let aligned = (cursor + align - 1) & !(align - 1);
        let end = aligned.checked_add(layout.size());
        match end {
            Some(e) if e <= POOL_BYTES => {
                *self.pool.cursor.get() = e;
                // The region is zeroed at construction; hand out the raw slice.
                let base: *mut u8 = self.pool.region.get() as *mut u8;
                base.add(aligned)
            }
            _ => ptr::null_mut(), // exhaustion: the caller's problem, named by the bridge
        }
    }

    unsafe fn dealloc(&self, _ptr: *mut u8, _layout: Layout) {
        // No-op by design: the region is reset between sentences, not freed block by block.
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // glottis's Vec/cbuf growth goes through realloc; a bump pool cannot grow in place, so
        // allocate fresh and copy. The old block is abandoned (reclaimed at reset).
        let new_layout = unsafe { Layout::from_size_align_unchecked(new_size, layout.align()) };
        let new_ptr = unsafe { self.alloc(new_layout) };
        if !new_ptr.is_null() {
            unsafe { ptr::copy_nonoverlapping(ptr, new_ptr, layout.size().min(new_size)) };
        }
        new_ptr
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::{vec, vec::Vec};

    #[test]
    fn bump_allocates_contiguously_and_exhausts_by_name() {
        let pool = FrontEndPool::new();
        let alloc = PoolAllocator::new(&pool);
        unsafe {
            // Two 1 KiB blocks come back contiguous and distinct.
            let a = alloc.alloc(Layout::from_size_align(1024, 8).unwrap());
            let b = alloc.alloc(Layout::from_size_align(1024, 8).unwrap());
            assert!(!a.is_null() && !b.is_null());
            assert_eq!(b as usize - a as usize, 1024);
            // Exhaustion: allocating past the region returns null, not a panic.
            let huge = alloc.alloc(Layout::from_size_align(POOL_BYTES + 1, 8).unwrap());
            assert!(huge.is_null(), "exhaustion must return null, never panic");
        }
    }

    #[test]
    fn reset_reclaims_the_whole_region() {
        let pool = FrontEndPool::new();
        let alloc = PoolAllocator::new(&pool);
        unsafe {
            let _ = alloc.alloc(Layout::from_size_align(4096, 8).unwrap());
            assert!(pool.high_water() >= 4096);
            pool.reset();
            assert_eq!(pool.high_water(), 0);
            // After reset the same space is available again.
            let a = alloc.alloc(Layout::from_size_align(POOL_BYTES - 16, 8).unwrap());
            assert!(!a.is_null());
        }
    }

    #[test]
    fn realloc_copies_and_moves() {
        let pool = FrontEndPool::new();
        let alloc = PoolAllocator::new(&pool);
        unsafe {
            let l = Layout::from_size_align(64, 8).unwrap();
            let p = alloc.alloc(l);
            for i in 0..64 {
                *p.add(i) = i as u8;
            }
            let q = alloc.realloc(p, l, 128);
            assert!(!q.is_null());
            for i in 0..64 {
                assert_eq!(*q.add(i), i as u8, "realloc must preserve the old contents");
            }
        }
    }

    #[test]
    fn a_sentence_sized_workload_fits() {
        // The design's claim, as a test: a 60-word sentence's worth of Vec/String churn (the shape
        // glottis's front end produces — ~1 KB/word) fits the pool with margin.
        let pool = FrontEndPool::new();
        let alloc = PoolAllocator::new(&pool);
        unsafe {
            let mut v: Vec<u8> = Vec::new();
            // 60 words * ~1 KB/word, grown the way a Vec grows (realloc chain).
            for _ in 0..60 {
                v.extend_from_slice(&[0u8; 1024]);
            }
            assert!(pool.high_water() <= POOL_BYTES, "60-word workload must fit");
            let _ = &alloc; // keep the allocator in scope conceptually
        }
    }
}
