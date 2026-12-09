//! The ARM half: the shared shadow and its two hooks, kept separate and named so each owner of a
//! VBlank write stays attributable (`CHROME-OBJ`'s OAM path has the same pair):
//!
//! - [`present`], from the vblank handler, inside its audio-clock bracket: the dirty palette run and
//!   the pulse's registers, then one frame of the pulse's decay. It waits on nothing (§11 note (5),
//!   ruling 2).
//! - [`republish`], right after agb's commit, which rewrites the blend registers from its own frame:
//!   the shadow's registers again, without stepping.
//!
//! The main loop writes the shadow through [`publish`] and nothing else; it never needs a commit.

use super::shadow::Shadow;
use agb::external::critical_section::{self, CriticalSection, Mutex};
use core::cell::RefCell;

/// The shadow the vblank handler presents.
pub static SHADOW: Mutex<RefCell<Shadow>> = Mutex::new(RefCell::new(Shadow::new()));

const PALETTE_BG: usize = 0x0500_0000;
const REG_BLDCNT: usize = 0x0400_0050;
const REG_BLDY: usize = 0x0400_0054;

fn write16(addr: usize, value: u16) {
    // SAFETY: fixed, aligned I/O and palette addresses on this hardware; 16-bit writes are the
    // access width both regions take.
    unsafe { core::ptr::write_volatile(addr as *mut u16, value) }
}

fn write_registers((bldcnt, bldy): (u16, u16)) {
    write16(REG_BLDCNT, bldcnt);
    write16(REG_BLDY, bldy);
}

/// The vblank half: present what changed and integrate one frame.
pub fn present(cs: CriticalSection<'_>) {
    let mut s = SHADOW.borrow_ref_mut(cs);
    if !s.active {
        return;
    }
    if s.palette.dirty {
        s.palette.dirty = false;
        let base = PALETTE_BG + usize::from(s.palette.bank) * 32;
        let mut n = 1;
        while n < 16 {
            write16(base + n * 2, s.palette.words[n]);
            n += 1;
        }
    }
    let regs = s.step();
    write_registers(regs);
}

/// The post-commit half: put the shadow's registers back inside the same VBlank, without stepping.
pub fn republish() {
    critical_section::with(|cs| {
        let s = SHADOW.borrow_ref(cs);
        if s.active {
            write_registers(s.registers());
        }
    });
}

/// The main loop's publish: `write` fills the shadow (the scenes' and the pulse's halves), inside one
/// short critical section.
#[inline]
pub fn publish(write: impl FnOnce(&mut Shadow)) {
    critical_section::with(|cs| {
        let mut s = SHADOW.borrow_ref_mut(cs);
        s.active = true;
        write(&mut s);
    });
}

/// Stop presenting and put the colour-effect unit back, before the verdict takes the screen.
/// Returns the handler's counters: `(presents, kicks)`.
pub fn stop() -> (u32, u32) {
    critical_section::with(|cs| {
        let mut s = SHADOW.borrow_ref_mut(cs);
        s.active = false;
        write_registers((0, 0));
        (s.presents, s.kicks)
    })
}
