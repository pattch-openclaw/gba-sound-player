//! `crash-probe` — the hardware diagnostic for the open hardware-only crash
//! (`HARDWARE-CRASH.md` §6, experiment E4). **Never a product image**: like
//! `no-page-fill` and `obj-shadow-iwram` this feature is off in every shipped and
//! gated artifact; `make album-crash-probe-rom` is the only build that turns it on.
//!
//! It exists because the crash reproduces only on carts, and a cart has no log —
//! `agb::println!` is a no-op there (agb 0.25's `print.rs` handshakes with mGBA at
//! `0x04FF_F780`) — so the screen is the only readout. Three instruments, each
//! answering a question the emulator cannot:
//!
//! 1. **The stack guard** (the decisive H1 test). At boot a 512 B pattern is
//!    written into the free stack region directly above `__iwram_end` — the first
//!    bytes a stack overflow hits on the ULI2 arm, which leaves only ~1.9 KB of
//!    stack headroom (ALBUM-PLAYER.md §10.3). A touch means the stack reached
//!    `__iwram_end` — it is logged and the run *continues*, because boot's own
//!    prefill reaches the boundary on every run (the arm's margin is zero; #236
//!    recorded the old frame needing 6,444 B of 6,392) and a fatal stop there
//!    would hide the mid-song crash this instrument exists to find. See
//!    `check_guard`.
//! 2. **The stack high-water.** The lowest SP sampled at the vblank handler, the
//!    timer1 feeder, after every producer frame, and at every pass end. These are
//!    the sampled points, not the true peak — the guard is the exhaustive
//!    instrument; this one names the depth the run actually reached.
//! 3. **The state HUD.** Three text rows on the **foreground overlay layer** (BG2,
//!    map rows 0–2), rebuilt at 1 Hz on the video clock: frame latch, push count,
//!    transport state, scene, `min_sp`, guard status. When the ROM dies, the last
//!    frame on screen is the state at death (within the tick cadence). BG2 is the
//!    layer C22 reserves for scene-region overlays: `Priority::P0`, frontmost of
//!    every background, page-filled once at construction and repainted by nothing
//!    during the run — so a cell written there persists. The scene map (BG1) cannot
//!    serve: every scene entry repaints it, and a HUD written there is overwritten
//!    between ticks.
//!
//! Every reading is also mirrored to `agb::println!`, which works on mGBA — that
//! is the channel the instrument's own gate reads (`HARDWARE-CRASH.md` §7 E4): a
//! diagnostic that cannot prove it draws is worse than none.
//!
//! **The tick commits, because the run will not.** Since `CHROME-OBJ`, a pass that
//! served nothing to the foreground map and moved no focus takes no `commit()`:
//! the chrome is presented by the vblank handler's range shadow, and a map's cells
//! reach VRAM only through a commit. So during steady playback — the exact window
//! this instrument exists to watch — nothing else flushes, and HUD cells written
//! into any map would sit in RAM forever, unseen. The tick therefore applies its
//! rows to the overlay and commits in the same call, once a second: seconds apart,
//! so `VBlankIntrWait` takes its fast path and halts for nothing. The one cost it
//! pays that a product path would not: a tick coinciding with a navigation pass
//! makes that pass's second commit stall for up to one video period — rare, eaten
//! by the ring's prefill, and the instrument's own to pay. §5.7's one-commit
//! discipline binds the product path; this feature is off it.
//!
//! **What v1 does not catch** (the documented follow-up, §6.3): a wild write that
//! skips the guard band — a corrupted DMA destination, a jump landing below
//! `__iwram_end`. The VRAM-checksum leg is the next instrument. And a smash is
//! only reported once something checks: the guard is read after every producer
//! frame and at every pass end, so an overflow that corrupts fatally *within* a
//! push dies before its own check — the println mirror and the frozen screen are
//! then the evidence, exactly as they are today, minus the ambiguity.
//!
//! Distinct from `examples/album_probe` — the sibling spike whose §2.2/D4 rule
//! forbids `#[path]`-including it into the app. That one is a measurement rig
//! kept outside; this is the app's own diagnostic, feature-gated like
//! `deep-audit` and `input-replay`, re-implemented in app source as that rule
//! requires.

use album_player::transport::State;
use album_player::{chrome, glyphs, surface};

/// The guard's length in bytes. It sits at the *bottom* of the free stack — the
/// 512 B directly above `__iwram_end`, where a stack overflowing into the placed
/// statics must pass through. Wide enough that the guard catches a descent the SP
/// sampler misses (boot's prefill reaches `__iwram_end` between samples — see
/// `check_guard`); narrow enough to leave most of the free stack unguarded.
pub const GUARD_LEN: usize = 512;

/// The BIOS's stack pointer: the top of the stack region, and the address the
/// entry check already refuses to boot below `__iwram_end`.
const SP_TOP: usize = 0x0300_7F00;

/// One word of the guard's pattern.
const GUARD_WORD: u32 = 0xDE_AD_BE_EF;

/// How many video frames between HUD ticks. 60 ≈ 1 Hz on the 59.73 Hz clock.
const HUD_EVERY_FRAMES: u32 = 60;

/// Whether the guard has been armed (pattern written, checks meaningful).
static mut ARMED: bool = false;

/// The guard band's first address (`__iwram_end` at arm time).
static mut GUARD_BASE: u32 = 0;

/// The lowest SP the main-loop context has been seen at. One writer: main. The
/// IRQ side keeps its own static, so the two never race on a read-modify-write.
static mut SP_MIN_MAIN: u32 = u32::MAX;

/// The lowest SP an interrupt handler has been seen at. One writer: IRQ context.
/// agb's `InterruptHandler` keeps IME off across the trampoline, so the vblank
/// and feeder handlers never nest — a single writer after all.
static mut SP_MIN_IRQ: u32 = u32::MAX;

/// The video-frame latch of the last HUD tick, for the 1 Hz cadence. One writer:
/// the pass tail (main context).
static mut LAST_TICK: u32 = 0;

/// The first guard touch's byte offset into the band, or `u32::MAX` if the stack
/// never reached it. One writer: the main context (`check_guard` runs from the
/// push site and the pass tail). The HUD reads it.
static mut SMASH_OFF: u32 = u32::MAX;

/// The HUD's write batch. EWRAM like the app's other `Writes`: 3,608 B is a stack
/// temporary the W3.4a ruling moved off the frame, and the probe adds no
/// exception to it.
#[unsafe(link_section = ".ewram")]
static mut PROBE_WRITES: surface::Writes = surface::Writes::new();

/// Arm the guard: check the free stack region can hold it, write the pattern,
/// and announce the geometry. Called once at boot, before any deep work runs.
///
/// A guard that cannot be armed cannot falsify H1, so the run stops by name
/// rather than continue blind.
pub fn arm() {
    unsafe extern "C" {
        static __iwram_end: u8;
    }
    let end = core::ptr::addr_of!(__iwram_end) as usize;
    let sp: usize;
    unsafe { core::arch::asm!("mov {}, sp", out(reg) sp) };
    if end + GUARD_LEN > SP_TOP {
        agb::println!(
            "[album-rom] probe: FAIL not enough free stack to arm the guard: iwram_end=0x{end:08X} free={} B",
            SP_TOP - end
        );
        loop {
            core::hint::spin_loop();
        }
    }
    unsafe {
        GUARD_BASE = end as u32;
        let base = end as *mut u32;
        let mut i = 0;
        while i < GUARD_LEN / 4 {
            base.add(i).write_volatile(GUARD_WORD);
            i += 1;
        }
        // Read it back before trusting it. A pattern that did not stick would
        // report a phantom smash at the first check and pin the cause on the
        // stack when the fault is really the layout. The region is free stack
        // (`.iwram` ends at `__iwram_end`; `size -A` confirms it), so a write
        // that does not land here is a layout fact worth stopping on.
        let rb = end as *const u32;
        let mut bad = usize::MAX;
        let mut i = 0;
        while i < GUARD_LEN / 4 {
            if rb.add(i).read_volatile() != GUARD_WORD {
                bad = i;
                break;
            }
            i += 1;
        }
        if bad != usize::MAX {
            agb::println!(
                "[album-rom] probe: FAIL guard write did not stick at word {bad}: 0x{end:08X} is not writable free stack — instrument unreliable"
            );
            loop {
                core::hint::spin_loop();
            }
        }
        ARMED = true;
    }
    agb::println!(
        "[album-rom] probe: armed guard=0x{end:08X} len={} free={} sp0=0x{sp:08X}",
        GUARD_LEN,
        SP_TOP - end
    );
}

/// Sample the stack pointer from the main-loop context: after every producer
/// frame and at every pass end.
#[inline]
pub fn sample_sp_main() {
    let sp: u32;
    unsafe { core::arch::asm!("mov {}, sp", out(reg) sp) };
    unsafe {
        // SAFETY: single writer (main context); the IRQ side keeps its own static.
        if sp < SP_MIN_MAIN {
            SP_MIN_MAIN = sp;
        }
    }
}

/// Sample the stack pointer from an interrupt handler: the vblank handler and
/// the timer1 feeder, the two contexts that run while the main loop is deep in a
/// frame.
#[inline]
pub fn sample_sp_irq() {
    let sp: u32;
    unsafe { core::arch::asm!("mov {}, sp", out(reg) sp) };
    unsafe {
        // SAFETY: single writer (IRQ context; agb's trampoline holds IME off, so
        // the vblank and feeder handlers never nest).
        if sp < SP_MIN_IRQ {
            SP_MIN_IRQ = sp;
        }
    }
}

/// Check the guard band. `Some(offset)` is the first differing word's byte
/// offset into the band: the stack descended where it must not. `None` is intact
/// (or not armed).
pub fn guard_smash() -> Option<u32> {
    unsafe {
        if !ARMED {
            return None;
        }
        let base = GUARD_BASE as *const u32;
        let mut i = 0;
        while i < GUARD_LEN / 4 {
            let w = base.add(i).read_volatile();
            if w != GUARD_WORD {
                return Some(i as u32 * 4);
            }
            i += 1;
        }
        None
    }
}

/// Check the guard and record the first touch. The touch is *logged and the run
/// continues* — not a fatal stop. Boot's prefill decode reaches `__iwram_end` on
/// every run: the ULI2 arm's stack has zero margin (#236 recorded the old frame
/// needing 6,444 B of the 6,392 it leaves), and a fatal stop there would hide the
/// mid-song crash this instrument exists to find. The HUD carries the touch
/// forward (`G=HIT+<off>`) and the println mirror logs it once.
///
/// What a touch means: the stack's lowest word landed on `__iwram_end`, the last
/// free byte before the placed statics. It has *not* proven corruption — SP may
/// have stopped exactly at the boundary — but it proves the margin is zero, so
/// one deeper frame (or an IRQ stacking on a deep decode, which shares this
/// stack) crosses into the statics. That is H1's mechanism, and the reason the
/// crash is content- and timing-dependent rather than frame-exact.
pub fn check_guard() {
    if let Some(off) = guard_smash() {
        unsafe {
            if SMASH_OFF == u32::MAX {
                SMASH_OFF = off;
                let min_sp = SP_MIN_MAIN.min(SP_MIN_IRQ);
                agb::println!(
                    "[album-rom] probe: NOTE stack reached the guard at +{off} (min_sp=0x{min_sp:08X}): the stack touched __iwram_end — zero margin, HARDWARE-CRASH.md §4 H1; continuing"
                );
            }
        }
    }
}

/// Whether the 1 Hz HUD tick is due: `HUD_EVERY_FRAMES` video frames since the
/// last. One writer (the pass tail), so no race on the latch.
pub fn hud_due(frame: u32) -> bool {
    unsafe {
        if frame.wrapping_sub(LAST_TICK) >= HUD_EVERY_FRAMES {
            LAST_TICK = frame;
            true
        } else {
            false
        }
    }
}

/// The state at the last tick, as the HUD shows it. A pure writer into the scene
/// map buffer: no commit, no OAM, no gfx handle — the run's own 1 Hz clock
/// commit flushes the cells to screen.
pub fn tick(
    scene: surface::SceneId,
    state: State,
    pushes: u32,
    frame: u32,
    ui_bg: &mut surface::Painted,
    tilesets: &surface::Tilesets,
    gfx: &mut agb::display::Graphics<'_>,
    focus: Option<usize>,
) {
    let writes = unsafe { &mut *core::ptr::addr_of_mut!(PROBE_WRITES) };
    writes.clear();
    let min_sp = unsafe { SP_MIN_MAIN.min(SP_MIN_IRQ) };
    // Row 0: F=<frame latch> P=<pushes> T=<transport>.
    put_str(writes, 0, 0, "F=");
    put_hex(writes, 2, 0, frame, 8);
    put_str(writes, 10, 0, " P=");
    put_hex(writes, 13, 0, pushes, 8);
    put_str(writes, 21, 0, " T=");
    // x=24, not 23: the '=' belongs to the label, and writing the transport char
    // over it left the row reading "TP".
    put_char(writes, 24, 0, transport_char(state));
    // Row 1: SP=<min_sp> G=<guard>. OK while the band is intact, HIT+<off> once
    // the stack has touched it — a touch is logged and the run continues, so this
    // is the state at death, not a stop.
    let smash_off = unsafe { SMASH_OFF };
    put_str(writes, 0, 1, "SP=");
    put_hex(writes, 3, 1, min_sp, 8);
    if smash_off == u32::MAX {
        put_str(writes, 11, 1, " G=OK");
    } else {
        put_str(writes, 11, 1, " G=HIT+");
        // x=18, not 17: the '+' is the last cell of the label, and the offset
        // starting at 17 wrote over it, leaving "G=HIT0000".
        put_hex(writes, 18, 1, smash_off, 4);
    }
    // Row 2: S=<scene> CRASHPROBE1.
    put_str(writes, 0, 2, "S=");
    put_hex(writes, 2, 2, scene as u32, 2);
    put_str(writes, 4, 2, " CRASHPROBE1");
    // Overlay (BG2, frontmost) and the flush in one call: the run commits nothing on a
    // steady pass, so the instrument carries its own commit — see the module header.
    // `focus` keeps the ring right: every commit rebuilds the OAM frame, and a sprite
    // not shown into this one disappears from it.
    ui_bg.apply_overlay(writes, tilesets);
    ui_bg.commit(gfx, focus);
    // The println mirror is the mGBA channel: the instrument proves itself there
    // before it goes to a cart, where the screen is the only readout.
    let guard = if smash_off == u32::MAX { "OK" } else { "HIT" };
    agb::println!(
        "[album-rom] probe: frame={frame} pushes={pushes} scene={} transport={} min_sp=0x{min_sp:08X} guard={guard}",
        scene as u8,
        transport_char(state)
    );
    // `stack-probe` (PV-13, #238): the codec's own decode-path minima ride the
    // mirror too — the four sample points above land after the decode, so they
    // never see the descent this line names (HARDWARE-CRASH.md §12/§13). The two
    // IRQ handler entries (#321's first piece) ride beside them: a cart has no
    // println, and the screen is the log, so the IRQ half of the transient has to
    // survive a run that dies mid-decode.
    #[cfg(all(feature = "stack-probe", feature = "backend-uli2", target_arch = "arm"))]
    {
        let minima = album_player::backend::uli2::stack_probe::minima();
        agb::println!(
            "[album-rom] probe: codec frame=0x{:08X} chan=0x{:08X} eg_slow=0x{:08X} huff_slow=0x{:08X} vblank=0x{:08X} feeder=0x{:08X}",
            minima[0],
            minima[1],
            minima[2],
            minima[3],
            minima[4],
            minima[5]
        );
    }
}

/// The transport state as one character: the HUD's row is 30 columns and a word
/// would not fit beside the rest. `?` is an unlisted state — a new variant, not a
/// probe bug.
fn transport_char(s: State) -> char {
    match s {
        State::Idle => 'I',
        State::Playing => 'P',
        State::Paused => 'U',
        State::Buffering => 'B',
        State::Repriming => 'R',
        _ => '?',
    }
}

/// Write `s` at text line `line`, starting at column `x`. A text line is two
/// tile rows (§5.5a), so each character costs two map cells.
fn put_str(writes: &mut surface::Writes, x: u32, line: u32, s: &str) {
    for (i, ch) in s.chars().enumerate() {
        put_char(writes, x + i as u32, line, ch);
    }
}

/// Write `val` as `digits` upper-case hex characters, most significant first, at
/// text line `line`, column `x`. No allocation: the HUD runs once a second on a
/// path with a bounded heap.
fn put_hex(writes: &mut surface::Writes, x: u32, line: u32, val: u32, digits: usize) {
    let mut i = digits;
    while i > 0 {
        i -= 1;
        let nib = (val >> (i as u32 * 4)) & 0xF;
        let ch = if nib < 10 {
            char::from(b'0' + nib as u8)
        } else {
            char::from(b'A' + (nib - 10) as u8)
        };
        // The most significant nibble (i == digits-1) goes at the leftmost cell:
        // x + (digits-1-i). Writing it at x+i put the least significant nibble
        // first and showed every value digit-reversed on screen — the println
        // mirror formats through Rust, so mGBA never exposed it.
        put_char(writes, x + (digits - 1 - i) as u32, line, ch);
    }
}

/// Write one character at column `x`, text line `line`: its two tile rows from
/// the glyph bank, or the scene's fill where the font has no tile (a space, or a
/// character outside §5.5a's U+0020–U+007E cut).
fn put_char(writes: &mut surface::Writes, x: u32, line: u32, ch: char) {
    let mut row = 0;
    while row < glyphs::TILE_ROWS_PER_LINE {
        let (tile, source) = match glyphs::tile_for(ch, row as usize) {
            Some(t) if t != glyphs::BLANK_TILE => (t, surface::Source::Glyph),
            _ => (chrome::FILL_SCENE, surface::Source::Chrome),
        };
        // `push` returns false when the batch is full; a 30-column HUD cannot
        // fill it, and a dropped cell is a gap, not a crash.
        let _ = writes.push(surface::Write {
            x: x as u8,
            y: (line * 2 + row as u32) as u8,
            tile,
            bank: chrome::BANK_TEXT,
            source,
        });
        row += 1;
    }
}
