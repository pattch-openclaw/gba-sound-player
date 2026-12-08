//! `ALVZ1`, read and refused. The layout and every rule are `README.md`'s.
//!
//! Refuse before indexing: every header field is validated, then the length the header implies is
//! checked against the slice, then the checksum, and only then are the sections addressed. The
//! checksum goes last so a blob that is both wrong and stale reports the field that is wrong.

/// The first four bytes of every blob.
pub const MAGIC: [u8; 4] = *b"ALVZ";
/// The only version this reader knows.
pub const VERSION: u32 = 1;
/// The fixed header, in bytes.
pub const HEADER_BYTES: usize = 32;
/// `streams` bit for the mono 16 Hz loudness stream.
pub const STREAM_LOUD: u32 = 1 << 0;
/// `streams` bit for the onset stream.
pub const STREAM_BEAT: u32 = 1 << 1;
/// Every bit this version defines.
pub const STREAMS_KNOWN: u32 = STREAM_LOUD | STREAM_BEAT;
/// The legal `tick_shift` range: 64 to 16,384 samples a tick.
pub const TICK_SHIFT_MIN: u32 = 6;
/// See [`TICK_SHIFT_MIN`].
pub const TICK_SHIFT_MAX: u32 = 14;

/// A blob that failed validation, by rule. The payload is what the rule was checked against, so a
/// log line can say which field was wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Shorter than the 32-byte header.
    TooShort {
        /// Bytes present.
        have: usize,
    },
    /// The first four bytes are not `ALVZ`.
    BadMagic,
    /// The version field is not 1.
    UnsupportedVersion {
        /// The version the blob declared.
        version: u32,
    },
    /// `tick_shift` is outside `6..=14`.
    TickShiftOutOfRange {
        /// The shift the blob declared.
        tick_shift: u32,
    },
    /// `album_samples` is zero.
    EmptyAlbum,
    /// `n_ticks` is not `ceil(album_samples / (1 << tick_shift))`.
    TickCountInconsistent {
        /// The count the blob declared.
        n_ticks: u32,
        /// The count the header's own samples and shift derive.
        expected: u32,
    },
    /// `streams` sets a bit this version does not define.
    UnknownStreams {
        /// The mask the blob declared.
        streams: u32,
    },
    /// `streams` is zero. An album without visualiser data ships an empty blob, not a header.
    NoStreams,
    /// The slice is not the length the header implies.
    LengthInconsistent {
        /// Bytes present.
        have: usize,
        /// Bytes the header implies.
        expected: usize,
    },
    /// The stored checksum is not FNV-1a/32 over the sections.
    ChecksumMismatch {
        /// The value in the header.
        stored: u32,
        /// The value the sections produce.
        computed: u32,
    },
    /// The blob was analysed at another clock than the album's manifest declares.
    RateMismatch {
        /// The blob's clock.
        blob: u32,
        /// The manifest's clock.
        album: u32,
    },
    /// The blob's timeline is not the manifest's: another track list, or a stale bake.
    AlbumSamplesMismatch {
        /// The blob's album length.
        blob: u32,
        /// The manifest's album length.
        album: u32,
    },
}

impl core::fmt::Display for Refusal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match *self {
            Refusal::TooShort { have } => {
                write!(f, "ALVZ1: {have} B is shorter than the 32 B header")
            }
            Refusal::BadMagic => write!(f, "ALVZ1: the magic is not ALVZ"),
            Refusal::UnsupportedVersion { version } => {
                write!(f, "ALVZ1: version {version}, this reader knows 1")
            }
            Refusal::TickShiftOutOfRange { tick_shift } => {
                write!(f, "ALVZ1: tick_shift {tick_shift} is outside 6..=14")
            }
            Refusal::EmptyAlbum => write!(f, "ALVZ1: album_samples is 0"),
            Refusal::TickCountInconsistent { n_ticks, expected } => {
                write!(
                    f,
                    "ALVZ1: n_ticks {n_ticks}, the header's samples and shift derive {expected}"
                )
            }
            Refusal::UnknownStreams { streams } => {
                write!(f, "ALVZ1: streams {streams:#x} sets an undefined bit")
            }
            Refusal::NoStreams => write!(
                f,
                "ALVZ1: no streams; an album without viz ships an empty blob"
            ),
            Refusal::LengthInconsistent { have, expected } => {
                write!(f, "ALVZ1: {have} B, the header implies {expected} B")
            }
            Refusal::ChecksumMismatch { stored, computed } => {
                write!(
                    f,
                    "ALVZ1: checksum {stored:#010x}, the sections give {computed:#010x}"
                )
            }
            Refusal::RateMismatch { blob, album } => {
                write!(
                    f,
                    "ALVZ1: analysed at {blob} Hz, the album plays at {album} Hz; re-bake"
                )
            }
            Refusal::AlbumSamplesMismatch { blob, album } => {
                write!(
                    f,
                    "ALVZ1: a {blob}-sample timeline, the album is {album} samples; re-bake"
                )
            }
        }
    }
}

/// A validated `ALVZ1` blob.
#[derive(Debug, Clone, Copy)]
pub struct Alvz1<'a> {
    rate_hz: u32,
    tick_shift: u32,
    n_ticks: u32,
    album_samples: u32,
    loud: Option<&'a [u8]>,
    beat: Option<&'a [u8]>,
}

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// FNV-1a/32, the checksum every blob in this tree uses.
pub fn fnv1a32(bytes: &[u8]) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for &b in bytes {
        hash ^= u32::from(b);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

/// Bytes the `loud` section takes for `n_ticks` ticks: one 4-bit level per pair of ticks, two
/// levels a byte.
pub const fn loud_bytes(n_ticks: u32) -> usize {
    (n_ticks as usize).div_ceil(4)
}

/// Bytes the `beat` section takes for `n_ticks` ticks.
pub const fn beat_bytes(n_ticks: u32) -> usize {
    (n_ticks as usize).div_ceil(8)
}

impl<'a> Alvz1<'a> {
    /// Validate `bytes` and address its sections. Nothing is read past a check that guards it.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, Refusal> {
        if bytes.len() < HEADER_BYTES {
            return Err(Refusal::TooShort { have: bytes.len() });
        }
        if bytes[0..4] != MAGIC {
            return Err(Refusal::BadMagic);
        }
        let version = word(bytes, 4);
        if version != VERSION {
            return Err(Refusal::UnsupportedVersion { version });
        }
        let rate_hz = word(bytes, 8);
        let tick_shift = word(bytes, 12);
        let n_ticks = word(bytes, 16);
        let streams = word(bytes, 20);
        let album_samples = word(bytes, 24);
        let stored = word(bytes, 28);
        if !(TICK_SHIFT_MIN..=TICK_SHIFT_MAX).contains(&tick_shift) {
            return Err(Refusal::TickShiftOutOfRange { tick_shift });
        }
        if album_samples == 0 {
            return Err(Refusal::EmptyAlbum);
        }
        let expected = album_samples.div_ceil(1 << tick_shift);
        if n_ticks != expected {
            return Err(Refusal::TickCountInconsistent { n_ticks, expected });
        }
        if streams & !STREAMS_KNOWN != 0 {
            return Err(Refusal::UnknownStreams { streams });
        }
        if streams == 0 {
            return Err(Refusal::NoStreams);
        }
        let loud_len = if streams & STREAM_LOUD != 0 {
            loud_bytes(n_ticks)
        } else {
            0
        };
        let beat_len = if streams & STREAM_BEAT != 0 {
            beat_bytes(n_ticks)
        } else {
            0
        };
        let expected_len = HEADER_BYTES + loud_len + beat_len;
        if bytes.len() != expected_len {
            return Err(Refusal::LengthInconsistent {
                have: bytes.len(),
                expected: expected_len,
            });
        }
        let computed = fnv1a32(&bytes[HEADER_BYTES..]);
        if computed != stored {
            return Err(Refusal::ChecksumMismatch { stored, computed });
        }
        let body = &bytes[HEADER_BYTES..];
        let (loud, rest) = body.split_at(loud_len);
        Ok(Self {
            rate_hz,
            tick_shift,
            n_ticks,
            album_samples,
            loud: (loud_len != 0).then_some(loud),
            beat: (beat_len != 0).then_some(rest),
        })
    }

    /// The cross-check against `ALBM1`: the same clock and the same album length, or a named refusal.
    pub fn agrees_with(&self, rate_hz: u32, album_samples: u32) -> Result<(), Refusal> {
        if self.rate_hz != rate_hz {
            return Err(Refusal::RateMismatch {
                blob: self.rate_hz,
                album: rate_hz,
            });
        }
        if self.album_samples != album_samples {
            return Err(Refusal::AlbumSamplesMismatch {
                blob: self.album_samples,
                album: album_samples,
            });
        }
        Ok(())
    }

    /// The clock the blob was analysed at.
    pub fn rate_hz(&self) -> u32 {
        self.rate_hz
    }

    /// `log2` of the samples in a tick.
    pub fn tick_shift(&self) -> u32 {
        self.tick_shift
    }

    /// Ticks on the timeline.
    pub fn n_ticks(&self) -> u32 {
        self.n_ticks
    }

    /// The album's length in samples.
    pub fn album_samples(&self) -> u32 {
        self.album_samples
    }

    /// Whether the `loud` stream is present.
    pub fn has_loud(&self) -> bool {
        self.loud.is_some()
    }

    /// Whether the `beat` stream is present.
    pub fn has_beat(&self) -> bool {
        self.beat.is_some()
    }

    /// The tick an album sample position falls in: a shift, never a divide. A position at or past
    /// the end reads the last tick.
    pub fn tick_at(&self, album_sample: u32) -> u32 {
        (album_sample >> self.tick_shift).min(self.n_ticks - 1)
    }

    /// Tick `tick`'s mono loudness, `0..=15`, or `None` when the stream is absent or the tick is off
    /// the end. Levels are 16 Hz, so ticks `2j` and `2j + 1` read the same level `j`: two shifts and
    /// a nibble select.
    pub fn loud(&self, tick: u32) -> Option<u8> {
        if tick >= self.n_ticks {
            return None;
        }
        let level = tick >> 1;
        let byte = *self.loud?.get((level >> 1) as usize)?;
        Some(if level & 1 == 0 {
            byte & 0x0f
        } else {
            byte >> 4
        })
    }

    /// Whether tick `tick` is an onset, or `None` when the stream is absent or the tick is off the end.
    pub fn beat(&self, tick: u32) -> Option<bool> {
        if tick >= self.n_ticks {
            return None;
        }
        let byte = *self.beat?.get((tick >> 3) as usize)?;
        Some(byte >> (tick & 7) & 1 == 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const N: usize = 64;

    /// A blob written straight from `README.md`'s table, independently of the Python writer.
    fn blob(streams: u32, album_samples: u32, tick_shift: u32, buf: &mut [u8; N]) -> usize {
        let n_ticks = album_samples.div_ceil(1 << tick_shift);
        buf[0..4].copy_from_slice(&MAGIC);
        let header = [
            VERSION,
            32_768,
            tick_shift,
            n_ticks,
            streams,
            album_samples,
            0,
        ];
        for (i, value) in header.iter().enumerate() {
            buf[4 + 4 * i..8 + 4 * i].copy_from_slice(&value.to_le_bytes());
        }
        let mut at = HEADER_BYTES;
        if streams & STREAM_LOUD != 0 {
            // Level j is j (mod 16): byte b holds levels 2b (low) and 2b + 1 (high).
            for b in 0..loud_bytes(n_ticks) {
                let lo = (2 * b) as u8 & 0x0f;
                buf[at + b] = lo | (((lo + 1) & 0x0f) << 4);
            }
            at += loud_bytes(n_ticks);
        }
        if streams & STREAM_BEAT != 0 {
            for b in 0..beat_bytes(n_ticks) {
                buf[at + b] = 0;
            }
            buf[at] = 0b0000_0001; // tick 0
            buf[at + 1] = 0b1000_0000; // tick 15
            at += beat_bytes(n_ticks);
        }
        let sum = fnv1a32(&buf[HEADER_BYTES..at]);
        buf[28..32].copy_from_slice(&sum.to_le_bytes());
        at
    }

    #[test]
    fn a_two_stream_blob_reads_back() {
        let mut buf = [0u8; N];
        // 20 ticks of 1,024 samples, the last one partial.
        let len = blob(STREAMS_KNOWN, 19 * 1024 + 1, 10, &mut buf);
        let viz = Alvz1::parse(&buf[..len]).unwrap();
        assert_eq!(viz.n_ticks(), 20);
        assert!(viz.has_loud() && viz.has_beat());
        // 20 ticks → 10 levels → 5 bytes; ticks 2j and 2j + 1 read level j.
        assert_eq!(loud_bytes(20), 5);
        assert_eq!(viz.loud(0), Some(0));
        assert_eq!(viz.loud(1), Some(0));
        assert_eq!(viz.loud(2), Some(1));
        assert_eq!(viz.loud(7), Some(3));
        assert_eq!(viz.loud(19), Some(9));
        assert_eq!(viz.loud(20), None);
        assert_eq!(viz.beat(0), Some(true));
        assert_eq!(viz.beat(1), Some(false));
        assert_eq!(viz.beat(15), Some(true));
        assert_eq!(viz.beat(20), None, "trailing padding bits are not ticks");
        assert_eq!(viz.tick_at(0), 0);
        assert_eq!(viz.tick_at(1023), 0);
        assert_eq!(viz.tick_at(1024), 1);
        assert_eq!(
            viz.tick_at(u32::MAX),
            19,
            "past the end reads the last tick"
        );
        assert_eq!(viz.agrees_with(32_768, 19 * 1024 + 1), Ok(()));
        assert_eq!(
            viz.agrees_with(16_384, 19 * 1024 + 1),
            Err(Refusal::RateMismatch {
                blob: 32_768,
                album: 16_384
            })
        );
        assert_eq!(
            viz.agrees_with(32_768, 1),
            Err(Refusal::AlbumSamplesMismatch {
                blob: 19 * 1024 + 1,
                album: 1
            })
        );
    }

    #[test]
    fn one_stream_alone_is_legal_and_the_other_reads_none() {
        let mut buf = [0u8; N];
        let len = blob(STREAM_BEAT, 4096, 10, &mut buf);
        let viz = Alvz1::parse(&buf[..len]).unwrap();
        assert!(!viz.has_loud());
        assert_eq!(viz.loud(0), None);
        assert_eq!(viz.beat(0), Some(true));
    }

    #[test]
    fn every_header_rule_refuses_by_name() {
        let mut buf = [0u8; N];
        let len = blob(STREAMS_KNOWN, 4096, 10, &mut buf);
        let good = buf;
        let set = |at: usize, value: u32| {
            let mut bad = good;
            bad[at..at + 4].copy_from_slice(&value.to_le_bytes());
            bad
        };
        assert_eq!(
            Alvz1::parse(&good[..31]).unwrap_err(),
            Refusal::TooShort { have: 31 }
        );
        let mut bad = good;
        bad[0] = b'X';
        assert_eq!(Alvz1::parse(&bad[..len]).unwrap_err(), Refusal::BadMagic);
        assert_eq!(
            Alvz1::parse(&set(4, 2)[..len]).unwrap_err(),
            Refusal::UnsupportedVersion { version: 2 }
        );
        assert_eq!(
            Alvz1::parse(&set(12, 5)[..len]).unwrap_err(),
            Refusal::TickShiftOutOfRange { tick_shift: 5 }
        );
        assert_eq!(
            Alvz1::parse(&set(24, 0)[..len]).unwrap_err(),
            Refusal::EmptyAlbum
        );
        assert_eq!(
            Alvz1::parse(&set(16, 5)[..len]).unwrap_err(),
            Refusal::TickCountInconsistent {
                n_ticks: 5,
                expected: 4
            }
        );
        assert_eq!(
            Alvz1::parse(&set(20, 4)[..len]).unwrap_err(),
            Refusal::UnknownStreams { streams: 4 }
        );
        assert_eq!(
            Alvz1::parse(&set(20, 0)[..len]).unwrap_err(),
            Refusal::NoStreams
        );
        assert_eq!(
            Alvz1::parse(&good[..len - 1]).unwrap_err(),
            Refusal::LengthInconsistent {
                have: len - 1,
                expected: len
            }
        );
        let mut bad = good;
        bad[HEADER_BYTES] ^= 1;
        assert!(matches!(
            Alvz1::parse(&bad[..len]).unwrap_err(),
            Refusal::ChecksumMismatch { .. }
        ));
    }
}
