//! `stack-hog` — §14 Fixture B, the hardware hog (`HARDWARE-CRASH.md` §13/§14; #238, #321).
//! **Never a product image**: like `crash-probe` and `stack-probe` this feature is off in every
//! shipped and gated artifact, and `make album-stack-hog-rom` / `make album-stack-hog-test` are the
//! only builds that turn it on.
//!
//! ## What it is
//!
//! §13 proved the crash's mechanism with a one-off build: a deliberately deep stack frame ("the
//! hog") held live across the ULI2 decode in `Producer::next_frame_planar` — the single per-frame
//! decode chokepoint that the boot prefill and steady playback both go through — seated the decode
//! entry 56 B above `__iwram_end`, and the decoder's 1,416 B descent then ran 1,360 B *below* the
//! floor, through the codec's own `ola_` thunk and MDCT tables. One variable (the hog), opposite
//! outcomes: the control survived, the hog died at the first decode.
//!
//! This module is that hog, made permanent as the fixture §14's sequencing rules require *before*
//! the margin work (#321) starts: a fixture that states the worst case instead of hoping for it.
//! Its rules (§14):
//!
//! - the **pre-fix** build must cross the floor **within seconds, on any audio — silence
//!   included**, under real hardware IRQ timing;
//! - the **post-fix** build's recovered budget is what makes it pass — the hog defines the bar
//!   #321 has to clear, and no fix iteration is judged by playthroughs of a 49-minute album whose
//!   crash position varies run to run;
//! - it is calibrated **once on a cart** against the current build; a fixture that never failed on
//!   the machine that crashes is not a falsifier. That calibration is the reporter's step — the
//!   mGBA leg (`make album-stack-hog-test`) proves the seat and the death here.
//!
//! ## Sizing — `BYTES`
//!
//! §13's measured breach: 3,456 B seated the decode entry at 0x03006640, 56 B above the product's
//! floor (0x03006608), on the crash-probe build. This fixture also carries `stack-probe`, whose
//! sampler code sits in the `.iwram`-pinned decode bodies and lifts the floor to 0x03006654 (§14's
//! first measurement, +76 B) — so the same seat lands *below* the floor here, and every sampled
//! decode path breaches on the first frame whatever the content (`dec_chan` alone descends 168 B
//! below the decode entry, plus the 68 B unsampled ASM band). That is Fixture B's premise: the hog
//! is content-independent, so silence breaches too.
//!
//! The sizing rule (§14) is "exceed PV-13's measured decode peak by the margin the fix is meant to
//! buy back". The product build's measured decode peak is 1,884 B above the floor (PV-13's first
//! measurement, `guarantee=1816` after the band), so §13's 3,456 B puts the fixture ~1.4 KB past
//! it on mGBA — the budget #321 must buy back, plus the ~360 B hardware depth (§12: the cart's
//! sampled low-water sits deeper than mGBA's) on a cart. **Re-size only with a measurement**: the
//! cart calibration run's `hog:` line, or §13's A/B table — never to make a number look better.

/// The hog's reserved depth, in bytes — §13's measured breach value (the module header carries the
/// arithmetic and the re-sizing rule).
pub const BYTES: usize = 3456;

/// Run `decode` inside a frame of [`BYTES`] bytes held live across it.
///
/// The reservation is real, not aspirational: the array is zero-initialised (the writes touch every
/// byte of it) and its address is handed to `black_box` *after* the call, so the compiler cannot
/// prove the frame dead and elide the `sub sp`. §13 measured the seat moving 1:1 with the hog
/// (1,536 → 0x03006DC0, 2,560 → 0x030069C0, 3,456 → 0x03006640); this is the same shape, and
/// `make album-stack-hog-test` reads the seat back from the `hog:` line rather than trusting it.
///
/// `#[inline(never)]` keeps the frame one named thing in the linker map — the fixture's whole
/// claim is a depth, and a depth has to be attributable.
#[inline(never)]
pub fn across_decode<T>(decode: impl FnOnce() -> T) -> T {
    let hog = [0u8; BYTES];
    let out = decode();
    // The liveness barrier: the array's address escapes to an opaque call after the decode, so
    // neither the reservation nor the initialisation can be folded away.
    core::hint::black_box(&hog);
    out
}

/// §13's `CRASHDIAG`, as the fixture's read-out: print the seated decode-entry SP against
/// `__iwram_end`, once, on the first frame.
///
/// mGBA is where this is read (`agb::println!` is a no-op on a cart; the screen is the log there,
/// and the crash-probe HUD plus the death are the cart's story). The reading is the entry of this
/// function — a few frames below [`across_decode`]'s seat, the hog's frame included — and it is
/// printed *from inside the breach*: on the first frame the prologue has already written below the
/// floor when this runs, which is the fixture doing its job, not a fault in the read-out. The print
/// path itself is ROM code and calls no `.iwram` codec text, so the line completes before the
/// decode reaches the smashed tables.
pub fn seated_entry() {
    // One writer, the main-loop context (the producer and the boot prefill; the IRQ handlers never
    // decode — the same argument `crates/uli-lite-gba`'s `stack_probe` relies on), so a volatile
    // flag is the whole synchronisation.
    static mut PRINTED: u8 = 0;
    unsafe {
        let slot = core::ptr::addr_of_mut!(PRINTED);
        if core::ptr::read_volatile(slot) != 0 {
            return;
        }
        core::ptr::write_volatile(slot, 1);
    }
    let sp: u32;
    // SAFETY: reading the stack pointer has no side effects.
    unsafe { core::arch::asm!("mov {}, sp", out(reg) sp) };
    unsafe extern "C" {
        static __iwram_end: u8;
    }
    let floor = core::ptr::addr_of!(__iwram_end) as u32;
    let margin = sp as i64 - floor as i64;
    agb::println!(
        "[album-rom] hog: seat={BYTES} entry=0x{sp:08X} floor=0x{floor:08X} margin={margin} — the fixture's decode entry vs __iwram_end (first frame only)"
    );
}
