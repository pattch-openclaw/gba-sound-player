//! `gba-viz` — the album visualiser's timeline (`ALVZ1`), read and refused (ALBUM-PLAYER.md §8).
//!
//! The analysis is the bake's (`scripts/album_viz.py`): loudness and onsets are computed once per
//! album, on the album's own sample clock, and the ROM only reads a table. This crate is that
//! reader. `README.md` is the format, and both sides are written against it.
//!
//! Host-pure so the application, its host gates and any probe use one implementation: no `agb`,
//! no allocation, no unsafe.
#![no_std]
#![forbid(unsafe_code)]

pub mod alvz1;

pub use alvz1::{Alvz1, Loud, Refusal};
