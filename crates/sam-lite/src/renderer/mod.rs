use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;

use crate::parser::Phoneme;

pub mod incremental;
pub use incremental::IncrementalSamRenderer;

// Frequency data for each of the three formant waveforms
const FREQUENCY_DATA: (&[u8], &[u8], &[u8]) = (
    &[
        0x00, // ' *' 00
        0x13, // '.*' 01
        0x13, // '?*' 02
        0x13, // ',*' 03
        0x13, // '-*' 04
        0x0A, // 'IY' 05
        0x0E, // 'IH' 06
        0x13, // 'EH' 07
        0x18, // 'AE' 08
        0x1B, // 'AA' 09
        0x17, // 'AH' 10
        0x15, // 'AO' 11
        0x10, // 'UH' 12
        0x14, // 'AX' 13
        0x0E, // 'IX' 14
        0x12, // 'ER' 15
        0x0E, // 'UX' 16
        0x12, // 'OH' 17
        0x12, // 'RX' 18
        0x10, // 'LX' 19
        0x0D, // 'WX' 20
        0x0F, // 'YX' 21
        0x0B, // 'WH' 22
        0x12, // 'R*' 23
        0x0E, // 'L*' 24
        0x0B, // 'W*' 25
        0x09, // 'Y*' 26
        0x06, // 'M*' 27
        0x06, // 'N*' 28
        0x06, // 'NX' 29
        0x06, // 'DX' 30
        0x11, // 'Q*' 31
        0x06, // 'S*' 32
        0x06, // 'SH' 33
        0x06, // 'F*' 34
        0x06, // 'TH' 35
        0x0E, // '/H' 36
        0x10, // '/X' 37
        0x09, // 'Z*' 38
        0x0A, // 'ZH' 39
        0x08, // 'V*' 40
        0x0A, // 'DH' 41
        0x06, // 'CH' 42
        0x06, // '**' 43
        0x06, // 'J*' 44
        0x05, // '**' 45
        0x06, // '**' 46
        0x00, // '**' 47
        0x13, // 'EY' 48
        0x1B, // 'AY' 49
        0x15, // 'OY' 50
        0x1B, // 'AW' 51
        0x12, // 'OW' 52
        0x0D, // 'UW' 53
        0x06, // 'B*' 54
        0x06, // '**' 55
        0x06, // '**' 56
        0x06, // 'D*' 57
        0x06, // '**' 58
        0x06, // '**' 59
        0x06, // 'G*' 60
        0x06, // '**' 61
        0x06, // '**' 62
        0x06, // 'GX' 63
        0x06, // '**' 64
        0x06, // '**' 65
        0x06, // 'P*' 66
        0x06, // '**' 67
        0x06, // '**' 68
        0x06, // 'T*' 69
        0x06, // '**' 70
        0x06, // '**' 71
        0x06, // 'K*' 72
        0x0A, // '**' 73
        0x0A, // '**' 74
        0x06, // 'KX' 75
        0x06, // '**' 76
        0x06, // '**' 77
        0x2C, // 'UL' 78
        0x13, // 'UM' 79
    ],
    &[
        0x00, // ' *' 00
        0x43, // '.*' 01
        0x43, // '?*' 02
        0x43, // ',*' 03
        0x43, // '-*' 04
        0x54, // 'IY' 05
        0x49, // 'IH' 06
        0x43, // 'EH' 07
        0x3F, // 'AE' 08
        0x28, // 'AA' 09
        0x2C, // 'AH' 10
        0x1F, // 'AO' 11
        0x25, // 'UH' 12
        0x2D, // 'AX' 13
        0x49, // 'IX' 14
        0x31, // 'ER' 15
        0x24, // 'UX' 16
        0x1E, // 'OH' 17
        0x33, // 'RX' 18
        0x25, // 'LX' 19
        0x1D, // 'WX' 20
        0x45, // 'YX' 21
        0x18, // 'WH' 22
        0x32, // 'R*' 23
        0x1E, // 'L*' 24
        0x18, // 'W*' 25
        0x53, // 'Y*' 26
        0x2E, // 'M*' 27
        0x36, // 'N*' 28
        0x56, // 'NX' 29
        0x36, // 'DX' 30
        0x43, // 'Q*' 31
        0x49, // 'S*' 32
        0x4F, // 'SH' 33
        0x1A, // 'F*' 34
        0x42, // 'TH' 35
        0x49, // '/H' 36
        0x25, // '/X' 37
        0x33, // 'Z*' 38
        0x42, // 'ZH' 39
        0x28, // 'V*' 40
        0x2F, // 'DH' 41
        0x4F, // 'CH' 42
        0x4F, // '**' 43
        0x42, // 'J*' 44
        0x4F, // '**' 45
        0x6E, // '**' 46
        0x00, // '**' 47
        0x48, // 'EY' 48
        0x27, // 'AY' 49
        0x1F, // 'OY' 50
        0x2B, // 'AW' 51
        0x1E, // 'OW' 52
        0x22, // 'UW' 53
        0x1A, // 'B*' 54
        0x1A, // '**' 55
        0x1A, // '**' 56
        0x42, // 'D*' 57
        0x42, // '**' 58
        0x42, // '**' 59
        0x6E, // 'G*' 60
        0x6E, // '**' 61
        0x6E, // '**' 62
        0x54, // 'GX' 63
        0x54, // '**' 64
        0x54, // '**' 65
        0x1A, // 'P*' 66
        0x1A, // '**' 67
        0x1A, // '**' 68
        0x42, // 'T*' 69
        0x42, // '**' 70
        0x42, // '**' 71
        0x6D, // 'K*' 72
        0x56, // '**' 73
        0x6D, // '**' 74
        0x54, // 'KX' 75
        0x54, // '**' 76
        0x54, // '**' 77
        0x7F, // 'UL' 78
        0x7F, // 'UM' 79
    ],
    &[
        0x00, // ' *' 00
        0x5B, // '.*' 01
        0x5B, // '?*' 02
        0x5B, // ',*' 03
        0x5B, // '-*' 04
        0x6E, // 'IY' 05
        0x5D, // 'IH' 06
        0x5B, // 'EH' 07
        0x58, // 'AE' 08
        0x59, // 'AA' 09
        0x57, // 'AH' 10
        0x58, // 'AO' 11
        0x52, // 'UH' 12
        0x59, // 'AX' 13
        0x5D, // 'IX' 14
        0x3E, // 'ER' 15
        0x52, // 'UX' 16
        0x58, // 'OH' 17
        0x3E, // 'RX' 18
        0x6E, // 'LX' 19
        0x50, // 'WX' 20
        0x5D, // 'YX' 21
        0x5A, // 'WH' 22
        0x3C, // 'R*' 23
        0x6E, // 'L*' 24
        0x5A, // 'W*' 25
        0x6E, // 'Y*' 26
        0x51, // 'M*' 27
        0x79, // 'N*' 28
        0x65, // 'NX' 29
        0x79, // 'DX' 30
        0x5B, // 'Q*' 31
        0x63, // 'S*' 32
        0x6A, // 'SH' 33
        0x51, // 'F*' 34
        0x79, // 'TH' 35
        0x5D, // '/H' 36
        0x52, // '/X' 37
        0x5D, // 'Z*' 38
        0x67, // 'ZH' 39
        0x4C, // 'V*' 40
        0x5D, // 'DH' 41
        0x65, // 'CH' 42
        0x65, // '**' 43
        0x79, // 'J*' 44
        0x65, // '**' 45
        0x79, // '**' 46
        0x00, // '**' 47
        0x5A, // 'EY' 48
        0x58, // 'AY' 49
        0x58, // 'OY' 50
        0x58, // 'AW' 51
        0x58, // 'OW' 52
        0x52, // 'UW' 53
        0x51, // 'B*' 54
        0x51, // '**' 55
        0x51, // '**' 56
        0x79, // 'D*' 57
        0x79, // '**' 58
        0x79, // '**' 59
        0x70, // 'G*' 60
        0x6E, // '**' 61
        0x6E, // '**' 62
        0x5E, // 'GX' 63
        0x5E, // '**' 64
        0x5E, // '**' 65
        0x51, // 'P*' 66
        0x51, // '**' 67
        0x51, // '**' 68
        0x79, // 'T*' 69
        0x79, // '**' 70
        0x79, // '**' 71
        0x65, // 'K*' 72
        0x65, // '**' 73
        0x70, // '**' 74
        0x5E, // 'KX' 75
        0x5E, // '**' 76
        0x5E, // '**' 77
        0x08, // 'UL' 78
        0x01, // 'UM' 79
    ],
);

const AMPLITUDE_DATA: &[(u8, u8, u8)] = &[
    (0x00, 0x00, 0x00), // ' *' 00
    (0x00, 0x00, 0x00), // '.*' 01
    (0x00, 0x00, 0x00), // '?*' 02
    (0x00, 0x00, 0x00), // ',*' 03
    (0x00, 0x00, 0x00), // '-*' 04
    (0x0D, 0x0A, 0x08), // 'IY' 05
    (0x0D, 0x0B, 0x07), // 'IH' 06
    (0x0E, 0x0D, 0x08), // 'EH' 07
    (0x0F, 0x0E, 0x08), // 'AE' 08
    (0x0F, 0x0D, 0x01), // 'AA' 09
    (0x0F, 0x0C, 0x01), // 'AH' 10
    (0x0F, 0x0C, 0x00), // 'AO' 11
    (0x0F, 0x0B, 0x01), // 'UH' 12
    (0x0C, 0x09, 0x00), // 'AX' 13
    (0x0D, 0x0B, 0x07), // 'IX' 14
    (0x0C, 0x0B, 0x05), // 'ER' 15
    (0x0F, 0x0C, 0x01), // 'UX' 16
    (0x0F, 0x0C, 0x00), // 'OH' 17
    (0x0D, 0x0C, 0x06), // 'RX' 18
    (0x0D, 0x08, 0x01), // 'LX' 19
    (0x0D, 0x08, 0x00), // 'WX' 20
    (0x0E, 0x0C, 0x07), // 'YX' 21
    (0x0D, 0x08, 0x00), // 'WH' 22
    (0x0C, 0x0A, 0x05), // 'R*' 23
    (0x0D, 0x08, 0x01), // 'L*' 24
    (0x0D, 0x08, 0x00), // 'W*' 25
    (0x0D, 0x0A, 0x08), // 'Y*' 26
    (0x0C, 0x03, 0x00), // 'M*' 27
    (0x09, 0x09, 0x00), // 'N*' 28
    (0x09, 0x06, 0x03), // 'NX' 29
    (0x00, 0x00, 0x00), // 'DX' 30
    (0x00, 0x00, 0x00), // 'Q*' 31
    (0x00, 0x00, 0x00), // 'S*' 32
    (0x00, 0x00, 0x00), // 'SH' 33
    (0x00, 0x00, 0x00), // 'F*' 34
    (0x00, 0x00, 0x00), // 'TH' 35
    (0x00, 0x00, 0x00), // '/H' 36
    (0x00, 0x00, 0x00), // '/X' 37
    (0x0B, 0x03, 0x00), // 'Z*' 38
    (0x0B, 0x05, 0x01), // 'ZH' 39
    (0x0B, 0x03, 0x00), // 'V*' 40
    (0x0B, 0x04, 0x00), // 'DH' 41
    (0x00, 0x00, 0x00), // 'CH' 42
    (0x00, 0x00, 0x00), // '**' 43
    (0x01, 0x00, 0x00), // 'J*' 44
    (0x0B, 0x05, 0x01), // '**' 45
    (0x00, 0x0A, 0x0E), // '**' 46
    (0x02, 0x02, 0x01), // '**' 47
    (0x0E, 0x0E, 0x09), // 'EY' 48
    (0x0F, 0x0D, 0x01), // 'AY' 49
    (0x0F, 0x0C, 0x00), // 'OY' 50
    (0x0F, 0x0D, 0x01), // 'AW' 51
    (0x0F, 0x0C, 0x00), // 'OW' 52
    (0x0D, 0x08, 0x00), // 'UW' 53
    (0x02, 0x00, 0x00), // 'B*' 54
    (0x04, 0x01, 0x00), // '**' 55
    (0x00, 0x00, 0x00), // '**' 56
    (0x02, 0x00, 0x00), // 'D*' 57
    (0x04, 0x01, 0x00), // '**' 58
    (0x00, 0x00, 0x00), // '**' 59
    (0x01, 0x00, 0x00), // 'G*' 60
    (0x04, 0x01, 0x00), // '**' 61
    (0x00, 0x00, 0x00), // '**' 62
    (0x01, 0x00, 0x00), // 'GX' 63
    (0x04, 0x01, 0x00), // '**' 64
    (0x00, 0x00, 0x00), // '**' 65
    (0x00, 0x00, 0x00), // 'P*' 66
    (0x00, 0x00, 0x00), // '**' 67
    (0x00, 0x00, 0x00), // '**' 68
    (0x00, 0x00, 0x00), // 'T*' 69
    (0x00, 0x00, 0x00), // '**' 70
    (0x00, 0x00, 0x00), // '**' 71
    (0x00, 0x00, 0x00), // 'K*' 72
    (0x0C, 0x0A, 0x07), // '**' 73
    (0x00, 0x00, 0x00), // '**' 74
    (0x00, 0x00, 0x00), // 'KX' 75
    (0x00, 0x0A, 0x05), // '**' 76
    (0x00, 0x00, 0x00), // '**' 77
    (0x0F, 0x00, 0x13), // 'UL' 78
    (0x0F, 0x00, 0x10), // 'UM' 79
];

const SAMPLED_CONSONANT_FLAGS: &[u8] = &[
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0xF1, 0xE2, 0xD3, 0xBB, 0x7C, 0x95, 0x01, 0x02, 0x03, 0x03, 0x00, 0x72, 0x00, 0x02, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x1B, 0x00, 0x00, 0x19, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

#[derive(Debug, Eq, PartialEq)]
struct FrequencyData {
    f1: Vec<u8>,
    f2: Vec<u8>,
    f3: Vec<u8>,
}

fn set_mouth_and_throat(mouth: u8, throat: u8) -> FrequencyData {
    // TODO: Convert to constructor?

    fn trans(factor: u8, frequency: u8) -> u8 {
        // Compute (((factor * frequency) / 256) % 256) * 2
        // Note: this assumes all of the frequencies are 7 bit values (to prevent overflowing).
        ((((factor as u16 * frequency as u16) >> 8) & 0xff) << 1) as u8
    }

    let mut frequency_data = FrequencyData {
        f1: FREQUENCY_DATA.0.into(),
        f2: FREQUENCY_DATA.1.into(),
        f3: FREQUENCY_DATA.2.into(),
    };

    // recalculate formant frequencies 5..29 for the mouth (F1) and throat (F2)
    for index in 5..30 {
        // recalculate f1 (mouth formant)
        frequency_data.f1[index] = trans(mouth, frequency_data.f1[index]);

        // recalculate f2 (throat formant)
        frequency_data.f2[index] = trans(throat, frequency_data.f2[index]);
    }

    // recalculate formant frequencies 48..53
    for index in 48..54 {
        // recalculate f1 (mouth formant)
        frequency_data.f1[index] = trans(mouth, frequency_data.f1[index]);

        // recalculate f2 (throat formant)
        frequency_data.f2[index] = trans(throat, frequency_data.f2[index]);
    }

    frequency_data
}

#[derive(Debug, Eq, PartialEq)]
pub struct Frame {
    pub pitch: u8,

    // Frequencies
    pub f1: u8,
    pub f2: u8,
    pub f3: u8,

    // Amplitudes
    pub a1: u8,
    pub a2: u8,
    pub a3: u8,

    pub sampled_consonant_flag: u8,
}

impl Frame {
    fn new() -> Self {
        Self {
            pitch: 0,
            f1: 0,
            f2: 0,
            f3: 0,
            a1: 0,
            a2: 0,
            a3: 0,
            sampled_consonant_flag: 0,
        }
    }
}

const RISING_INFLECTION: u8 = 255;
//const FALLING_INFLECTION: u8 = 1;

enum Inflection {
    Rising,
    Falling,
}

const STRESS_PITCH_TABLE: &[u8] = &[0x00, 0xE0, 0xE6, 0xEC, 0xF3, 0xF9, 0x00, 0x06, 0x0C, 0x06];

/// Apply rising or falling inflection to the last 30 frames of the frame vec.
fn add_inflection(inflection: Inflection, frames: &mut [Frame]) {
    // store the location of the punctuation
    let end = frames.len();

    let mut position = end.saturating_sub(30);

    let mut a;

    // FIXME: Explain this fix better, it's not obvious
    // ML : A =, fixes a problem with invalid pitch with '.'
    loop {
        // TODO: Bounds checking
        a = frames[position].pitch;
        if a != 127 {
            break;
        }

        position += 1;
    }

    while position < end {
        // Add the inflection direction
        match inflection {
            Inflection::Falling => a += 1,
            Inflection::Rising => a -= 1,
        }

        // Set the inflection
        frames[position].pitch = a;

        // Advance position to the next non-255 value, stopping at the end
        loop {
            position += 1;

            // TODO: Investigate why the un-equals check is here, possible bug?
            if position == end || frames[position].pitch != RISING_INFLECTION {
                break;
            }
        }
    }
}

// TODO: Figure out pitch range
fn create_frames(
    pitch: u8,
    phonemes: &[crate::parser::Phoneme],
    frequency_data: &FrequencyData,
) -> Vec<Frame> {
    let mut frames = Vec::new();

    for phoneme in phonemes {
        if phoneme.index == crate::parser::PHONEME_PERIOD {
            add_inflection(Inflection::Falling, &mut frames);
        } else if phoneme.index == crate::parser::PHONEME_QUESTION_MARK {
            add_inflection(Inflection::Rising, &mut frames);
        }

        // get the stress amount (more stress = higher pitch)
        let phase1 = STRESS_PITCH_TABLE[phoneme.stress as usize];

        // get number of frames to write
        // copy from the source to the frames list
        frames.extend((0..phoneme.length).map(|_| Frame {
            pitch: (pitch.wrapping_add(phase1)),

            f1: frequency_data.f1[phoneme.index],
            f2: frequency_data.f2[phoneme.index],
            f3: frequency_data.f3[phoneme.index],

            a1: AMPLITUDE_DATA[phoneme.index].0,
            a2: AMPLITUDE_DATA[phoneme.index].1,
            a3: AMPLITUDE_DATA[phoneme.index].2,

            sampled_consonant_flag: SAMPLED_CONSONANT_FLAGS[phoneme.index],
        }));
    }

    frames
}

const BLEND_RANK: &[u8] = &[
    0x00, 0x1F, 0x1F, 0x1F, 0x1F, 0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x05, 0x05,
    0x02, 0x0A, 0x02, 0x08, 0x05, 0x05, 0x0B, 0x0A, 0x09, 0x08, 0x08, 0xA0, 0x08, 0x08, 0x17, 0x1F,
    0x12, 0x12, 0x12, 0x12, 0x1E, 0x1E, 0x14, 0x14, 0x14, 0x14, 0x17, 0x17, 0x1A, 0x1A, 0x1D, 0x1D,
    0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x1A, 0x1D, 0x1B, 0x1A, 0x1D, 0x1B, 0x1A, 0x1D, 0x1B, 0x1A,
    0x1D, 0x1B, 0x17, 0x1D, 0x17, 0x17, 0x1D, 0x17, 0x17, 0x1D, 0x17, 0x17, 0x1D, 0x17, 0x17, 0x17,
];

const OUT_BLEND_LENGTH: &[u8] = &[
    0x00, 0x02, 0x02, 0x02, 0x02, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04,
    0x04, 0x04, 0x03, 0x02, 0x04, 0x04, 0x02, 0x02, 0x02, 0x02, 0x02, 0x01, 0x01, 0x01, 0x01, 0x01,
    0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x02, 0x02, 0x02, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x05,
    0x05, 0x05, 0x05, 0x05, 0x04, 0x04, 0x02, 0x00, 0x01, 0x02, 0x00, 0x01, 0x02, 0x00, 0x01, 0x02,
    0x00, 0x01, 0x02, 0x00, 0x02, 0x02, 0x00, 0x01, 0x03, 0x00, 0x02, 0x03, 0x00, 0x02, 0xA0, 0xA0,
];

const IN_BLEND_LENGTH: &[u8] = &[
    0x00, 0x02, 0x02, 0x02, 0x02, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04,
    0x04, 0x04, 0x03, 0x03, 0x04, 0x04, 0x03, 0x03, 0x03, 0x03, 0x03, 0x01, 0x02, 0x03, 0x02, 0x01,
    0x03, 0x03, 0x03, 0x03, 0x01, 0x01, 0x03, 0x03, 0x03, 0x02, 0x02, 0x03, 0x02, 0x03, 0x00, 0x00,
    0x05, 0x05, 0x05, 0x05, 0x04, 0x04, 0x02, 0x00, 0x02, 0x02, 0x00, 0x03, 0x02, 0x00, 0x04, 0x02,
    0x00, 0x03, 0x02, 0x00, 0x02, 0x02, 0x00, 0x02, 0x03, 0x00, 0x03, 0x03, 0x00, 0x03, 0xB0, 0xA0,
];

/*
fn interpolate_buffer(buffer: &mut [u8], change: Option<i8>) {
    let width = buffer.len() - 1;

    let change = change.unwrap_or_else(|| buffer[width] as i8 - buffer[0] as i8);

    let sign = change < 0;
    let remainder = change.unsigned_abs() % width as u8;
    let div = change.checked_div(width as i8).unwrap_or(0);

    //println!("sign remainder div change width {} {} {} {} {}", sign, remainder, div, change, width);

    let mut error = 0;

    for position in 1..width {
        // Ensure value is 7 bits so i8 can be used
        assert!(buffer[position - 1] < 128);

        let mut value = buffer[position - 1] as i8 + div;

        error += remainder;

        if error >= width as u8 {
            // accumulated a whole integer error, so adjust output
            error -= width as u8;

            if sign {
                value -= 1;
            } else if value != 0 {
                // if value is 0, we always leave it alone
                value += 1;
            }
        }

        buffer[position] = value as u8;
    }

    //println!("iterated {} times, len = {}", width - 1, buffer.len());
}
*/

fn interpolate<F>(width: u8, mut table: F, frame: isize, change: i8)
where
    F: FnMut(usize, Option<u8>) -> u8,
{
    let sign = change < 0;
    let remainder = change.unsigned_abs() % width;
    let div = change.checked_div(width as i8).unwrap_or(0);

    let mut error = 0;

    for position in (frame + 1)..(frame + width as isize) {
        // The reference implementation has a bug where the starting frame can sometimes be a
        // negative index. In JavaScript such an array lookup will result in a NaN value, causing
        // the interpolator to write a NaN value, and creating NaN feedback for the rest of the
        // interpolation sequence.
        if position < 1 {
            table(position as usize, Some(0));
            continue;
        }

        let value = table(position as usize - 1, None);

        // Ensure value is 7 bits so i8 can be used safely
        //assert!(value < 128);

        let mut value = value as i16 + div as i16;

        error += remainder;
        if error >= width {
            // Accumulated a whole integer error, so adjust output
            error -= width;

            if sign {
                value -= 1;
            } else if value != 0 {
                // If value is zero it should always be left alone
                value += 1;
            }
        }

        table(position as usize, Some(value as u8));
    }
}

fn create_transitions(frames: &mut Vec<Frame>, phonemes: &[Phoneme]) -> usize {
    let mut boundary: usize = 0;

    for position in 0..(phonemes.len() - 1) {
        let phoneme = phonemes[position].index;
        let next_phoneme = phonemes[position + 1].index;

        // get the ranking of each phoneme
        let next_rank = BLEND_RANK[next_phoneme];
        let rank = BLEND_RANK[phoneme];

        // compare the rank - lower rank value is stronger
        let (out_blend_frames, in_blend_frames) = match rank.cmp(&next_rank) {
            // Same rank, so use out blend lengths from each phoneme
            Ordering::Equal => (OUT_BLEND_LENGTH[phoneme], OUT_BLEND_LENGTH[next_phoneme]),

            // Next phoneme is stronger, so use its blend lengths
            Ordering::Less => (
                IN_BLEND_LENGTH[next_phoneme],
                OUT_BLEND_LENGTH[next_phoneme],
            ),

            // Current phoneme is stronger, so use its blend lengths. Note: the out/in are swapped
            Ordering::Greater => (OUT_BLEND_LENGTH[phoneme], IN_BLEND_LENGTH[phoneme]),
        };

        boundary = boundary.wrapping_add(phonemes[position].length as usize);

        let trans_end = boundary + in_blend_frames as usize;
        let trans_start = boundary as isize - out_blend_frames as isize;
        let trans_length = out_blend_frames + in_blend_frames; // total transition

        // TODO: What does the & 128 do? Check for positive numbers?
        if (trans_length.wrapping_sub(2)) & 128 == 0 {
            // unlike the other values, the pitches[] interpolates from
            // the middle of the current phoneme to the middle of the
            // next phoneme

            // half the width of the current and next phoneme
            let cur_width = phonemes[position].length >> 1;
            let next_width = phonemes[position + 1].length >> 1;

            // Interpolate the pitch
            // TODO: The start position for pitch doesn't seem correct, needs verification
            let pitch = (frames[boundary + next_width as usize].pitch as i16
                - frames[boundary - cur_width as usize].pitch as i16) as i8;

            interpolate(
                cur_width + next_width,
                |index, value| {
                    if let Some(value) = value {
                        // The reference implementation has a bug where it tries to interpolate off
                        // of the end of the frame list. This creates new frames that shouldn't
                        // actually exist. To prevent any indexing panics a new frame is added when
                        // writing off of the end. The new frame is populated with zeroes to mimic
                        // the behavior of "undefined" values in JavaScript in a safe way.
                        if index == frames.len() {
                            frames.push(Frame::new());
                        }

                        frames[index].pitch = value
                    }

                    // TODO: This check is only necessary for debugging
                    if index == frames.len() {
                        0
                    } else {
                        frames[index].pitch
                    }
                },
                trans_start,
                pitch,
            );

            //let mut buffer = frames[range.clone()].iter().map(|frame| frame.pitch).collect::<Vec<_>>();
            //interpolate_buffer(&mut buffer, Some(pitch));
            //frames[range.clone()].iter_mut().zip(buffer.into_iter()).for_each(|(frame, value)| frame.pitch = value);

            // Interpolate the other values
            //let range = trans_start as usize..(trans_start as usize + trans_length as usize + 1);

            // The reference implementation has a bug here where it on some occasions tries to
            // interpolate one frame beyond the end of the frame list. This causes the change delta
            // to become NaN, causing the interpolator to leave the frames untouched (this might
            // not be the desired result). To prevent any panics the interpolation is skipped when
            // trans_end goes beyond the frame list.
            if trans_end >= frames.len() {
                continue;
            }

            let change = frames
                .get(trans_start as usize)
                .map(|frame| frames[trans_end].f1 as i8 - frame.f1 as i8)
                .unwrap_or(0);
            interpolate(
                trans_length,
                |index, value| {
                    if let Some(value) = value {
                        // The reference implementation has a bug where it tries to interpolate off
                        // of the end of the frame list. This creates new frames that shouldn't
                        // actually exist. To prevent any indexing panics a new frame is added when
                        // writing off of the end. The new frame is populated with zeroes to mimic
                        // the behavior of "undefined" values in JavaScript in a safe way.
                        //if index == frames.len() {
                        //frames.push(Frame::new());
                        //}

                        frames[index].f1 = value
                    }

                    frames[index].f1
                },
                trans_start,
                change,
            );

            let change = frames
                .get(trans_start as usize)
                .map(|frame| frames[trans_end].f2 as i8 - frame.f2 as i8)
                .unwrap_or(0);
            interpolate(
                trans_length,
                |index, value| {
                    if let Some(value) = value {
                        frames[index].f2 = value
                    }

                    frames[index].f2
                },
                trans_start,
                change,
            );

            let change = frames
                .get(trans_start as usize)
                .map(|frame| frames[trans_end].f3 as i8 - frame.f3 as i8)
                .unwrap_or(0);
            interpolate(
                trans_length,
                |index, value| {
                    if let Some(value) = value {
                        frames[index].f3 = value
                    }

                    frames[index].f3
                },
                trans_start,
                change,
            );

            let change = frames
                .get(trans_start as usize)
                .map(|frame| frames[trans_end].a1 as i8 - frame.a1 as i8)
                .unwrap_or(0);
            interpolate(
                trans_length,
                |index, value| {
                    if let Some(value) = value {
                        frames[index].a1 = value
                    }

                    frames[index].a1
                },
                trans_start,
                change,
            );

            let change = frames
                .get(trans_start as usize)
                .map(|frame| frames[trans_end].a2 as i8 - frame.a2 as i8)
                .unwrap_or(0);
            interpolate(
                trans_length,
                |index, value| {
                    if let Some(value) = value {
                        frames[index].a2 = value
                    }

                    frames[index].a2
                },
                trans_start,
                change,
            );

            let change = frames
                .get(trans_start as usize)
                .map(|frame| frames[trans_end].a3 as i8 - frame.a3 as i8)
                .unwrap_or(0);
            interpolate(
                trans_length,
                |index, value| {
                    if let Some(value) = value {
                        frames[index].a3 = value
                    }

                    frames[index].a3
                },
                trans_start,
                change,
            );
        }
    }

    // add the length of last phoneme
    boundary + phonemes[phonemes.len() - 1].length as usize
}

const AMPLITUDE_RESCALE_TABLE: &[u8] = &[
    0x00, 0x01, 0x02, 0x02, 0x02, 0x03, 0x03, 0x04, 0x04, 0x05, 0x06, 0x08, 0x09, 0x0B, 0x0D, 0x0F,
];

pub struct PreparedFrames {
    // TODO: How does this relate to frames.len()?
    pub frame_count: usize,
    pub frames: Vec<Frame>,
}

pub fn prepare_frames(
    phonemes: &[Phoneme],
    pitch: u8,
    mouth: u8,
    throat: u8,
    sing_mode: bool,
) -> PreparedFrames {
    let frequency_data = set_mouth_and_throat(mouth, throat);
    let mut frames = create_frames(pitch, phonemes, &frequency_data);
    let t = create_transitions(&mut frames, phonemes);

    if !sing_mode {
        // Assing pitch contour
        // subtract half the frequency of the formant 1.
        // this adds variety to the voice
        for frame in frames.iter_mut() {
            frame.pitch = frame.pitch.saturating_sub(frame.f1 >> 1);
        }
    }

    // Rescale volume from decibels to the linear scale.
    for frame in frames.iter_mut() {
        frame.a1 = AMPLITUDE_RESCALE_TABLE[(frame.a1 as usize).min(15)];
        frame.a2 = AMPLITUDE_RESCALE_TABLE[(frame.a2 as usize).min(15)];
        frame.a3 = AMPLITUDE_RESCALE_TABLE[(frame.a3 as usize).min(15)];
    }

    PreparedFrames {
        frame_count: t,
        frames,
    }
}

// Timetable for more accurate C64 simulation
const TIMETABLE: &[[u8; 5]] = &[
    [162, 167, 167, 127, 128], // formants synth
    [226, 60, 60, 0, 0],       // unvoiced sample 0
    [225, 60, 59, 0, 0],       // unvoiced sample 1
    [200, 0, 0, 54, 55],       // voiced sample 0
    [199, 0, 0, 54, 54],       // voiced sample 1
];

/// `position` counts timetable units: this many units per output sample.
/// Inherited from the original engine's write-head clock — the whole
/// `TIMETABLE` is authored in these units, so it is a data convention,
/// not a tunable (TTS_PLAN F0 leg 3).
const UNITS_PER_SAMPLE: usize = 50;

/// Compile-time companion of [`TIMETABLE`]: each entry's whole-sample
/// quotient and sub-sample remainder. `ary` advances the sample count
/// with these and one conditional subtract, so **no divide executes on
/// the render path**: thumbv4t (Thumb-1, no `umulhi`) lowers a constant
/// `position / 50` to a `__aeabi_uidiv` libcall, and the old expression
/// ran once per `ary` — i.e. per bit-write inside `render_sample`
/// (TTS_PLAN "F0 leg 5 as landed": ≈ 225 c/output-sample outside the
/// unit spans plus a division inside them). `r < UNITS_PER_SAMPLE`
/// makes the carry a *single* conditional subtract (`rem + r < 100`);
/// both properties are pinned by `output_buffer_tests`.
const fn timetable_qr() -> [[(u8, u8); 5]; 5] {
    let mut out = [[(0u8, 0u8); 5]; 5];
    let mut i = 0;
    while i < TIMETABLE.len() {
        let mut j = 0;
        while j < TIMETABLE[i].len() {
            let v = TIMETABLE[i][j] as usize;
            out[i][j] = ((v / UNITS_PER_SAMPLE) as u8, (v % UNITS_PER_SAMPLE) as u8);
            j += 1;
        }
        i += 1;
    }
    out
}
const TIMETABLE_QR: [[(u8, u8); 5]; 5] = timetable_qr();

/// Slack past the logical capacity that the write paths may touch (F0 leg
/// 3b). Sized from the worst single unit, not guessed:
///
/// * Both drives (`process_frames`, `render_next_impl`) check the buffer is
///   not full **before starting a unit**, so a unit enters at
///   `samples ≤ capacity − 1` (the incremental drive is stricter, refusing
///   at `samples + 512 ≥ capacity`).
/// * The largest single unit is the sampled-consonant expansion: the voiced
///   page loop runs 256 bytes × 8 bits; a bit advances ≤ 2 samples once the
///   row is a bit-path row (`TIMETABLE_QR` rows 1–4 at columns 1–4: q = 1,
///   carry ≤ 1), the row-0 entry bit ≤ 4 (q ≤ 3, carry ≤ 1), and a voiced
///   unit's own `ary(0, ·)` ahead of an interleaved expansion ≤ 5.
///   Worst advance: 5 + 4 + (2048 − 1) × 2 = 4105 samples.
/// * Every store lays at most a 5-byte window at or past the write head.
///
/// Highest byte any unit can touch: `capacity − 1 + 4105 + 5` = capacity +
/// 4109; `SLACK` covers it with margin, and `expansion_cannot_escape_the_pad`
/// replays the worst case so the derivation is pinned, not asserted.
/// Pad bytes are **write-only by contract**: every reader clamps to
/// `capacity`, so what the pad holds is unobservable content-wise.
const SLACK: usize = 4112;

pub struct OutputBuffer {
    /// Physical store: `capacity + SLACK` bytes. The `SLACK` tail exists so
    /// the write paths store unconditionally (F0 leg 3b) — the per-store
    /// bounds checks left the render path; the overflow a unit can still
    /// run past the logical end lands in the pad and is never read.
    pub buffer: Vec<u8>,
    /// Logical capacity — the bytes a reader may ever reach. Public through
    /// [`OutputBuffer::capacity`] only; `buffer.len()` is the physical size
    /// and no longer a capacity expression.
    capacity: usize,
    /// The carried sample count. Private by rule: it moves only at `ary` /
    /// `write_expansion` (advances) and at a reset (`drain`,
    /// `set_written_samples`), so `sample_count()` never divides and a
    /// desync of the triple is not expressible from outside this module.
    samples: usize,
    /// The carried `position % UNITS_PER_SAMPLE`, always `< UNITS_PER_SAMPLE`.
    rem: u8,
    pub old_timetable_index: usize,
}

impl OutputBuffer {
    pub fn new(size: usize) -> Self {
        Self {
            // Initialize to 128 (silence in u8 format) — capacity and pad
            // alike; the pad value never reaches a reader, the prefill is
            // shared only because it is the same allocation.
            buffer: vec![128; size + SLACK],
            capacity: size,
            samples: 0,
            rem: 0,
            old_timetable_index: 0,
        }
    }

    /// Logical capacity — the writable span readers bound to. `buffer.len()`
    /// is the physical size (capacity + `SLACK`) and never a capacity.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Raw write head in timetable units — **derived, never stored**
    /// (F0 leg 3b). `position` was exactly `samples · UNITS_PER_SAMPLE + rem`
    /// at every historical write site, so carrying it as a field cost one
    /// read-modify-write per bit (and a load of `TIMETABLE` beside it) for a
    /// number only diagnostics read. The Σ-advance identity holds by
    /// construction: the carry replays every `TIMETABLE` advance exactly.
    /// Diagnostics and the probe's Σ-advance leg; the render path never
    /// needs it.
    #[must_use]
    pub fn position(&self) -> usize {
        self.samples * UNITS_PER_SAMPLE + self.rem as usize
    }

    /// Sets the write head to exactly `written_samples` whole samples
    /// already written (`rem` returns to 0). The only external mutation
    /// path for the write head: the bench's drain-shift truncation and
    /// its per-chunk reset, both of which land on sample boundaries.
    pub fn set_written_samples(&mut self, written_samples: usize) {
        self.samples = written_samples;
        self.rem = 0;
    }

    /// Returns the number of samples currently written — the carried
    /// `position / UNITS_PER_SAMPLE`, not a division (F0 leg 3).
    #[must_use]
    pub fn sample_count(&self) -> usize {
        self.samples
    }

    /// Returns the number of samples of free space remaining, against the
    /// **logical** capacity — the pad is not free space.
    #[must_use]
    pub fn free_space(&self) -> usize {
        self.capacity.saturating_sub(self.sample_count())
    }

    /// Returns true if the buffer is full (no space for more samples).
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.free_space() == 0
    }

    /// Collects all written samples and resets the write position to zero.
    ///
    /// This enables a drain-and-retry pattern: when `render_next()` returns
    /// false because the buffer is full, the caller drains the collected
    /// samples into an external buffer, then calls this to reset the write
    /// head so rendering can continue from the beginning of the internal
    /// buffer. The returned `Vec<u8>` contains the written portion up to the
    /// logical capacity, in order (a unit may have carried the write head
    /// past capacity into the pad — F0 leg 3b's contract is that pad bytes
    /// are never handed out).
    #[must_use]
    pub fn drain(&mut self) -> Vec<u8> {
        let count = self.sample_count().min(self.capacity);
        let samples = self.buffer[..count].to_vec();
        self.samples = 0;
        self.rem = 0;
        self.old_timetable_index = 0;
        samples
    }

    /// F0 leg 2 placement arm: pinned under `place-iwram` for the case where
    /// a copy survives out of line; in practice `write`/`ary` inline into
    /// their callers and land wherever the caller lands — the iwram arm's
    /// measured win comes through the pinned bit-expansion body, whose
    /// inlined copy of this write path is `nm`-visible at `0x0300022c`.
    /// Advance the write head by one `TIMETABLE` step and lay the 5-byte
    /// write-ahead window at the new head.
    ///
    /// **Caller contract** (F0 leg 3b, the price of unconditional stores):
    /// called only when the current unit entered with the buffer not full
    /// (both drives check before every unit); the pad then holds the worst
    /// overshoot — its derivation is at [`SLACK`]. The mixer calls this once
    /// per voiced unit; the bit path reaches it only through the out-of-
    /// range guard in `render_sample_inner` (8 calls). Per-bit writes go
    /// through [`OutputBuffer::write_expansion`].
    #[cfg_attr(
        all(target_arch = "arm", feature = "place-iwram"),
        unsafe(link_section = ".iwram")
    )]
    fn ary(&mut self, index: usize, array: [u8; 5]) {
        // TODO: index seems to be 0..=2, needs to be verified more on longer sentences
        //
        // Carry (samples, rem) from the compile-time quotient table — adds
        // and one conditional subtract, no divide (F0 leg 3; see
        // `TIMETABLE_QR`). F0 leg 3b: the raw `position` RMW and the
        // `TIMETABLE` load beside it are gone — `position()` derives the
        // same number from the carry — and the stores are unconditional
        // under the pad contract (was: a bounds check per byte). Replay
        // stays pinned against the old `position / 50` oracle by
        // `carried_state_matches_division_over_ary_walk`; the fold/hash
        // pins hold the resulting bytes.
        let (q, r) = TIMETABLE_QR[self.old_timetable_index][index];
        self.samples += q as usize;
        let mut rem = self.rem + r;
        if rem >= UNITS_PER_SAMPLE as u8 {
            rem -= UNITS_PER_SAMPLE as u8;
            self.samples += 1;
        }
        self.rem = rem;
        self.old_timetable_index = index;

        debug_assert!(
            (self.rem as usize) < UNITS_PER_SAMPLE,
            "rem escaped the carry band"
        );

        // Write a little bit in advance; the pad, not a check, bounds this.
        let base = self.samples;
        debug_assert!(
            base + array.len() <= self.buffer.len(),
            "ary window escaped the pad — caller broke the unit contract"
        );
        self.buffer[base..base + array.len()].copy_from_slice(&array);
    }

    fn get(&self) -> &[u8] {
        let end = self.samples.min(self.capacity);
        &self.buffer[..end]
    }

    /// F0 leg 2 placement arm — see [`OutputBuffer::ary`].
    #[cfg_attr(
        all(target_arch = "arm", feature = "place-iwram"),
        unsafe(link_section = ".iwram")
    )]
    fn write(&mut self, index: usize, a: u8) {
        // Scale by 16 and write 5 times
        // Note: renderer passes in values that are > 16, these are overflowing
        let scaled = (a & 15) * 16;

        self.ary(index, [scaled, scaled, scaled, scaled, scaled]);
    }

    /// F0 leg 3b — **one `SAMPLE_TABLE` byte's eight-window bit expansion in
    /// one pass**, replacing eight generic `write` calls. The plan's in-loop
    /// write-path shrink (TTS_PLAN.md "F0 leg 3 (second item) as landed"
    /// re-scope): visible-span stores, a slack-padded buffer, and register-
    /// resident carry state.
    ///
    /// *Why the stores shrink byte-identically.* Bit *k*'s value is visible
    /// exactly on `[s_k, s_{k+1})` — the distance the **next** bit advances —
    /// and bit 7's full `[s_7, s_7 + 5)` window is the write-ahead tail
    /// nothing overwrites. Storing each earlier bit's value when the next
    /// advance closes its span tiles `[s_0, s_7 + 5)` exactly once for any
    /// advance sequence (a zero advance stores nothing and the later bit
    /// wins, as the overlapping full-window stores did before). The old
    /// shape stored 5 bytes per bit of which only the first 1–2 survived —
    /// ≥ 60 % of the stores were dead on arrival, each behind a bounds
    /// check, on top of four EWRAM read-modify-writes per bit (`position`,
    /// `samples`, `rem`, `old_timetable_index`). Here: 1–2 stores per bit
    /// plus one 5-byte flush, **no per-bit RMW at all** (state lives in
    /// locals and writes back once; `position()` is derived, so the raw
    /// counter and the `TIMETABLE` load beside it are gone from the render
    /// path — `TIMETABLE_QR` alone is read, once per bit), and **no
    /// per-store check** (the [`SLACK`] pad is the bound).
    ///
    /// The first bit may enter from the mixer row (`old_timetable_index = 0`,
    /// advance 127–167 units — q = 2 or 3), which is why the carry keeps the
    /// generic `QR` quotient rather than assuming q ≡ 1; rows 1–4 at columns
    /// 1–4 (the bit-path interior) are the `d_samples ∈ {{8, 10}}` band the
    /// harvest pins. Byte-identity is witnessed twice: the harvest re-runs
    /// through this body unchanged, and
    /// `expansion_matches_legacy_write_loop` drives the pre-leg-3b loop as a
    /// per-bit oracle over every pattern × family shape × entry (row, rem).
    #[cfg_attr(
        all(target_arch = "arm", feature = "place-iwram"),
        unsafe(link_section = ".iwram")
    )]
    fn write_expansion(&mut self, pattern: u8, scaled1: u8, scaled0: u8, row1: usize, row0: usize) {
        let mut samples = self.samples;
        let mut rem = self.rem;
        let mut row = self.old_timetable_index;
        // The previous bit's scaled value, stored when this bit's advance
        // closes its visible span. Set before first use (the k == 7 store is
        // skipped by the same guard that skips reading it).
        let mut prev = 0u8;

        // Bits are consumed MSB-first, matching the old `sample & 128` /
        // `sample <<= 1` loop.
        for k in (0..8).rev() {
            let set = (pattern >> k) & 1 != 0;
            let next = if set { row1 } else { row0 };
            let (q, r) = TIMETABLE_QR[row][next];
            let base = samples;
            samples += q as usize;
            let mut nrem = rem + r;
            if nrem >= UNITS_PER_SAMPLE as u8 {
                nrem -= UNITS_PER_SAMPLE as u8;
                samples += 1;
            }
            rem = nrem;
            row = next;
            if k != 7 {
                // The previous bit's value was visible exactly over the
                // distance this bit advanced: [base_pre_advance, samples).
                debug_assert!(samples <= self.buffer.len());
                self.buffer[base..samples].fill(prev);
            }
            prev = if set { scaled1 } else { scaled0 };
        }

        // The last window is the write-ahead tail: nothing overwrites it, so
        // it stores whole. The pad, not a check, bounds it.
        debug_assert!(
            samples + 5 <= self.buffer.len(),
            "expansion escaped the pad"
        );
        self.buffer[samples..samples + 5].fill(prev);

        self.samples = samples;
        self.rem = rem;
        self.old_timetable_index = row;
        debug_assert!(
            (rem as usize) < UNITS_PER_SAMPLE,
            "rem escaped the carry band"
        );
    }
}

/// Sampled data for consonants, consisting of five 256-byte sections
/// (1,280 B). F0 leg 2 hot-table subject (TTS_PLAN.md): the sampled-consonant
/// path reads it **once per bit**, so the ROM arm pays a cartridge
/// first-access on every bit of every unvoiced phoneme. `static`, not `const`
/// or a slice: one object with an address, so the placement attribute moves
/// the bytes themselves — a slice `const` would move only a pointer and leave
/// the 1,280-byte blob in `.rodata` (the ratified pattern is uli-lite-gba's
/// `Q3`/`CLZ6`). `place-ewram` → `.ewram` (zero stack cost); `place-iwram` →
/// `.iwram` (zero wait states, costs stack budget); neither → today's
/// `.rodata` (the ROM arm).
#[cfg_attr(
    all(target_arch = "arm", feature = "place-ewram"),
    unsafe(link_section = ".ewram")
)]
#[cfg_attr(
    all(target_arch = "arm", feature = "place-iwram"),
    unsafe(link_section = ".iwram")
)]
static SAMPLE_TABLE: [u8; 1280] = [
    //00  T', S, Z  (coronal)
    0x38, 0x84, 0x6B, 0x19, 0xC6, 0x63, 0x18, 0x86, 0x73, 0x98, 0xC6, 0xB1, 0x1C, 0xCA, 0x31, 0x8C,
    0xC7, 0x31, 0x88, 0xC2, 0x30, 0x98, 0x46, 0x31, 0x18, 0xC6, 0x35, 0x0C, 0xCA, 0x31, 0x0C, 0xC6,
    //20
    0x21, 0x10, 0x24, 0x69, 0x12, 0xC2, 0x31, 0x14, 0xC4, 0x71, 0x08, 0x4A, 0x22, 0x49, 0xAB, 0x6A,
    0xA8, 0xAC, 0x49, 0x51, 0x32, 0xD5, 0x52, 0x88, 0x93, 0x6C, 0x94, 0x22, 0x15, 0x54, 0xD2, 0x25,
    //40
    0x96, 0xD4, 0x50, 0xA5, 0x46, 0x21, 0x08, 0x85, 0x6B, 0x18, 0xC4, 0x63, 0x10, 0xCE, 0x6B, 0x18,
    0x8C, 0x71, 0x19, 0x8C, 0x63, 0x35, 0x0C, 0xC6, 0x33, 0x99, 0xCC, 0x6C, 0xB5, 0x4E, 0xA2, 0x99,
    //60
    0x46, 0x21, 0x28, 0x82, 0x95, 0x2E, 0xE3, 0x30, 0x9C, 0xC5, 0x30, 0x9C, 0xA2, 0xB1, 0x9C, 0x67,
    0x31, 0x88, 0x66, 0x59, 0x2C, 0x53, 0x18, 0x84, 0x67, 0x50, 0xCA, 0xE3, 0x0A, 0xAC, 0xAB, 0x30,
    //80
    0xAC, 0x62, 0x30, 0x8C, 0x63, 0x10, 0x94, 0x62, 0xB1, 0x8C, 0x82, 0x28, 0x96, 0x33, 0x98, 0xD6,
    0xB5, 0x4C, 0x62, 0x29, 0xA5, 0x4A, 0xB5, 0x9C, 0xC6, 0x31, 0x14, 0xD6, 0x38, 0x9C, 0x4B, 0xB4,
    //A0
    0x86, 0x65, 0x18, 0xAE, 0x67, 0x1C, 0xA6, 0x63, 0x19, 0x96, 0x23, 0x19, 0x84, 0x13, 0x08, 0xA6,
    0x52, 0xAC, 0xCA, 0x22, 0x89, 0x6E, 0xAB, 0x19, 0x8C, 0x62, 0x34, 0xC4, 0x62, 0x19, 0x86, 0x63,
    //C0
    0x18, 0xC4, 0x23, 0x58, 0xD6, 0xA3, 0x50, 0x42, 0x54, 0x4A, 0xAD, 0x4A, 0x25, 0x11, 0x6B, 0x64,
    0x89, 0x4A, 0x63, 0x39, 0x8A, 0x23, 0x31, 0x2A, 0xEA, 0xA2, 0xA9, 0x44, 0xC5, 0x12, 0xCD, 0x42,
    //E0
    0x34, 0x8C, 0x62, 0x18, 0x8C, 0x63, 0x11, 0x48, 0x66, 0x31, 0x9D, 0x44, 0x33, 0x1D, 0x46, 0x31,
    0x9C, 0xC6, 0xB1, 0x0C, 0xCD, 0x32, 0x88, 0xC4, 0x73, 0x18, 0x86, 0x73, 0x08, 0xD6, 0x63, 0x58,
    //100 CH', J', SH, ZH  (palato-alveolar)
    0x07, 0x81, 0xE0, 0xF0, 0x3C, 0x07, 0x87, 0x90, 0x3C, 0x7C, 0x0F, 0xC7, 0xC0, 0xC0, 0xF0, 0x7C,
    0x1E, 0x07, 0x80, 0x80, 0x00, 0x1C, 0x78, 0x70, 0xF1, 0xC7, 0x1F, 0xC0, 0x0C, 0xFE, 0x1C, 0x1F,
    //120
    0x1F, 0x0E, 0x0A, 0x7A, 0xC0, 0x71, 0xF2, 0x83, 0x8F, 0x03, 0x0F, 0x0F, 0x0C, 0x00, 0x79, 0xF8,
    0x61, 0xE0, 0x43, 0x0F, 0x83, 0xE7, 0x18, 0xF9, 0xC1, 0x13, 0xDA, 0xE9, 0x63, 0x8F, 0x0F, 0x83,
    //140
    0x83, 0x87, 0xC3, 0x1F, 0x3C, 0x70, 0xF0, 0xE1, 0xE1, 0xE3, 0x87, 0xB8, 0x71, 0x0E, 0x20, 0xE3,
    0x8D, 0x48, 0x78, 0x1C, 0x93, 0x87, 0x30, 0xE1, 0xC1, 0xC1, 0xE4, 0x78, 0x21, 0x83, 0x83, 0xC3,
    //160
    0x87, 0x06, 0x39, 0xE5, 0xC3, 0x87, 0x07, 0x0E, 0x1C, 0x1C, 0x70, 0xF4, 0x71, 0x9C, 0x60, 0x36,
    0x32, 0xC3, 0x1E, 0x3C, 0xF3, 0x8F, 0x0E, 0x3C, 0x70, 0xE3, 0xC7, 0x8F, 0x0F, 0x0F, 0x0E, 0x3C,
    //180
    0x78, 0xF0, 0xE3, 0x87, 0x06, 0xF0, 0xE3, 0x07, 0xC1, 0x99, 0x87, 0x0F, 0x18, 0x78, 0x70, 0x70,
    0xFC, 0xF3, 0x10, 0xB1, 0x8C, 0x8C, 0x31, 0x7C, 0x70, 0xE1, 0x86, 0x3C, 0x64, 0x6C, 0xB0, 0xE1,
    //1A0
    0xE3, 0x0F, 0x23, 0x8F, 0x0F, 0x1E, 0x3E, 0x38, 0x3C, 0x38, 0x7B, 0x8F, 0x07, 0x0E, 0x3C, 0xF4,
    0x17, 0x1E, 0x3C, 0x78, 0xF2, 0x9E, 0x72, 0x49, 0xE3, 0x25, 0x36, 0x38, 0x58, 0x39, 0xE2, 0xDE,
    //1C0
    0x3C, 0x78, 0x78, 0xE1, 0xC7, 0x61, 0xE1, 0xE1, 0xB0, 0xF0, 0xF0, 0xC3, 0xC7, 0x0E, 0x38, 0xC0,
    0xF0, 0xCE, 0x73, 0x73, 0x18, 0x34, 0xB0, 0xE1, 0xC7, 0x8E, 0x1C, 0x3C, 0xF8, 0x38, 0xF0, 0xE1,
    //1E0
    0xC1, 0x8B, 0x86, 0x8F, 0x1C, 0x78, 0x70, 0xF0, 0x78, 0xAC, 0xB1, 0x8F, 0x39, 0x31, 0xDB, 0x38,
    0x61, 0xC3, 0x0E, 0x0E, 0x38, 0x78, 0x73, 0x17, 0x1E, 0x39, 0x1E, 0x38, 0x64, 0xE1, 0xF1, 0xC1,
    //200 P', F, V, TH, DH  ([labio]dental)
    0x4E, 0x0F, 0x40, 0xA2, 0x02, 0xC5, 0x8F, 0x81, 0xA1, 0xFC, 0x12, 0x08, 0x64, 0xE0, 0x3C, 0x22,
    0xE0, 0x45, 0x07, 0x8E, 0x0C, 0x32, 0x90, 0xF0, 0x1F, 0x20, 0x49, 0xE0, 0xF8, 0x0C, 0x60, 0xF0,
    //220
    0x17, 0x1A, 0x41, 0xAA, 0xA4, 0xD0, 0x8D, 0x12, 0x82, 0x1E, 0x1E, 0x03, 0xF8, 0x3E, 0x03, 0x0C,
    0x73, 0x80, 0x70, 0x44, 0x26, 0x03, 0x24, 0xE1, 0x3E, 0x04, 0x4E, 0x04, 0x1C, 0xC1, 0x09, 0xCC,
    //240
    0x9E, 0x90, 0x21, 0x07, 0x90, 0x43, 0x64, 0xC0, 0x0F, 0xC6, 0x90, 0x9C, 0xC1, 0x5B, 0x03, 0xE2,
    0x1D, 0x81, 0xE0, 0x5E, 0x1D, 0x03, 0x84, 0xB8, 0x2C, 0x0F, 0x80, 0xB1, 0x83, 0xE0, 0x30, 0x41,
    //260
    0x1E, 0x43, 0x89, 0x83, 0x50, 0xFC, 0x24, 0x2E, 0x13, 0x83, 0xF1, 0x7C, 0x4C, 0x2C, 0xC9, 0x0D,
    0x83, 0xB0, 0xB5, 0x82, 0xE4, 0xE8, 0x06, 0x9C, 0x07, 0xA0, 0x99, 0x1D, 0x07, 0x3E, 0x82, 0x8F,
    //280
    0x70, 0x30, 0x74, 0x40, 0xCA, 0x10, 0xE4, 0xE8, 0x0F, 0x92, 0x14, 0x3F, 0x06, 0xF8, 0x84, 0x88,
    0x43, 0x81, 0x0A, 0x34, 0x39, 0x41, 0xC6, 0xE3, 0x1C, 0x47, 0x03, 0xB0, 0xB8, 0x13, 0x0A, 0xC2,
    //2A0
    0x64, 0xF8, 0x18, 0xF9, 0x60, 0xB3, 0xC0, 0x65, 0x20, 0x60, 0xA6, 0x8C, 0xC3, 0x81, 0x20, 0x30,
    0x26, 0x1E, 0x1C, 0x38, 0xD3, 0x01, 0xB0, 0x26, 0x40, 0xF4, 0x0B, 0xC3, 0x42, 0x1F, 0x85, 0x32,
    //2C0
    0x26, 0x60, 0x40, 0xC9, 0xCB, 0x01, 0xEC, 0x11, 0x28, 0x40, 0xFA, 0x04, 0x34, 0xE0, 0x70, 0x4C,
    0x8C, 0x1D, 0x07, 0x69, 0x03, 0x16, 0xC8, 0x04, 0x23, 0xE8, 0xC6, 0x9A, 0x0B, 0x1A, 0x03, 0xE0,
    //2E0
    0x76, 0x06, 0x05, 0xCF, 0x1E, 0xBC, 0x58, 0x31, 0x71, 0x66, 0x00, 0xF8, 0x3F, 0x04, 0xFC, 0x0C,
    0x74, 0x27, 0x8A, 0x80, 0x71, 0xC2, 0x3A, 0x26, 0x06, 0xC0, 0x1F, 0x05, 0x0F, 0x98, 0x40, 0xAE,
    //300 /H  (palatal)
    0x01, 0x7F, 0xC0, 0x07, 0xFF, 0x00, 0x0E, 0xFE, 0x00, 0x03, 0xDF, 0x80, 0x03, 0xEF, 0x80, 0x1B,
    0xF1, 0xC2, 0x00, 0xE7, 0xE0, 0x18, 0xFC, 0xE0, 0x21, 0xFC, 0x80, 0x3C, 0xFC, 0x40, 0x0E, 0x7E,
    //320
    0x00, 0x3F, 0x3E, 0x00, 0x0F, 0xFE, 0x00, 0x1F, 0xFF, 0x00, 0x3E, 0xF0, 0x07, 0xFC, 0x00, 0x7E,
    0x10, 0x3F, 0xFF, 0x00, 0x3F, 0x38, 0x0E, 0x7C, 0x01, 0x87, 0x0C, 0xFC, 0xC7, 0x00, 0x3E, 0x04,
    //340
    0x0F, 0x3E, 0x1F, 0x0F, 0x0F, 0x1F, 0x0F, 0x02, 0x83, 0x87, 0xCF, 0x03, 0x87, 0x0F, 0x3F, 0xC0,
    0x07, 0x9E, 0x60, 0x3F, 0xC0, 0x03, 0xFE, 0x00, 0x3F, 0xE0, 0x77, 0xE1, 0xC0, 0xFE, 0xE0, 0xC3,
    //360
    0xE0, 0x01, 0xDF, 0xF8, 0x03, 0x07, 0x00, 0x7E, 0x70, 0x00, 0x7C, 0x38, 0x18, 0xFE, 0x0C, 0x1E,
    0x78, 0x1C, 0x7C, 0x3E, 0x0E, 0x1F, 0x1E, 0x1E, 0x3E, 0x00, 0x7F, 0x83, 0x07, 0xDB, 0x87, 0x83,
    //380
    0x07, 0xC7, 0x07, 0x10, 0x71, 0xFF, 0x00, 0x3F, 0xE2, 0x01, 0xE0, 0xC1, 0xC3, 0xE1, 0x00, 0x7F,
    0xC0, 0x05, 0xF0, 0x20, 0xF8, 0xF0, 0x70, 0xFE, 0x78, 0x79, 0xF8, 0x02, 0x3F, 0x0C, 0x8F, 0x03,
    //3a0
    0x0F, 0x9F, 0xE0, 0xC1, 0xC7, 0x87, 0x03, 0xC3, 0xC3, 0xB0, 0xE1, 0xE1, 0xC1, 0xE3, 0xE0, 0x71,
    0xF0, 0x00, 0xFC, 0x70, 0x7C, 0x0C, 0x3E, 0x38, 0x0E, 0x1C, 0x70, 0xC3, 0xC7, 0x03, 0x81, 0xC1,
    //3c0
    0xC7, 0xE7, 0x00, 0x0F, 0xC7, 0x87, 0x19, 0x09, 0xEF, 0xC4, 0x33, 0xE0, 0xC1, 0xFC, 0xF8, 0x70,
    0xF0, 0x78, 0xF8, 0xF0, 0x61, 0xC7, 0x00, 0x1F, 0xF8, 0x01, 0x7C, 0xF8, 0xF0, 0x78, 0x70, 0x3C,
    //3e0
    0x7C, 0xCE, 0x0E, 0x21, 0x83, 0xCF, 0x08, 0x07, 0x8F, 0x08, 0xC1, 0x87, 0x8F, 0x80, 0xC7, 0xE3,
    0x00, 0x07, 0xF8, 0xE0, 0xEF, 0x00, 0x39, 0xF7, 0x80, 0x0E, 0xF8, 0xE1, 0xE3, 0xF8, 0x21, 0x9F,
    //400 /X  (glottal)
    0xC0, 0xFF, 0x03, 0xF8, 0x07, 0xC0, 0x1F, 0xF8, 0xC4, 0x04, 0xFC, 0xC4, 0xC1, 0xBC, 0x87, 0xF0,
    0x0F, 0xC0, 0x7F, 0x05, 0xE0, 0x25, 0xEC, 0xC0, 0x3E, 0x84, 0x47, 0xF0, 0x8E, 0x03, 0xF8, 0x03,
    //420
    0xFB, 0xC0, 0x19, 0xF8, 0x07, 0x9C, 0x0C, 0x17, 0xF8, 0x07, 0xE0, 0x1F, 0xA1, 0xFC, 0x0F, 0xFC,
    0x01, 0xF0, 0x3F, 0x00, 0xFE, 0x03, 0xF0, 0x1F, 0x00, 0xFD, 0x00, 0xFF, 0x88, 0x0D, 0xF9, 0x01,
    //440
    0xFF, 0x00, 0x70, 0x07, 0xC0, 0x3E, 0x42, 0xF3, 0x0D, 0xC4, 0x7F, 0x80, 0xFC, 0x07, 0xF0, 0x5E,
    0xC0, 0x3F, 0x00, 0x78, 0x3F, 0x81, 0xFF, 0x01, 0xF8, 0x01, 0xC3, 0xE8, 0x0C, 0xE4, 0x64, 0x8F,
    //460
    0xE4, 0x0F, 0xF0, 0x07, 0xF0, 0xC2, 0x1F, 0x00, 0x7F, 0xC0, 0x6F, 0x80, 0x7E, 0x03, 0xF8, 0x07,
    0xF0, 0x3F, 0xC0, 0x78, 0x0F, 0x82, 0x07, 0xFE, 0x22, 0x77, 0x70, 0x02, 0x76, 0x03, 0xFE, 0x00,
    //480
    0xFE, 0x67, 0x00, 0x7C, 0xC7, 0xF1, 0x8E, 0xC6, 0x3B, 0xE0, 0x3F, 0x84, 0xF3, 0x19, 0xD8, 0x03,
    0x99, 0xFC, 0x09, 0xB8, 0x0F, 0xF8, 0x00, 0x9D, 0x24, 0x61, 0xF9, 0x0D, 0x00, 0xFD, 0x03, 0xF0,
    //4a0
    0x1F, 0x90, 0x3F, 0x01, 0xF8, 0x1F, 0xD0, 0x0F, 0xF8, 0x37, 0x01, 0xF8, 0x07, 0xF0, 0x0F, 0xC0,
    0x3F, 0x00, 0xFE, 0x03, 0xF8, 0x0F, 0xC0, 0x3F, 0x00, 0xFA, 0x03, 0xF0, 0x0F, 0x80, 0xFF, 0x01,
    //4c0
    0xB8, 0x07, 0xF0, 0x01, 0xFC, 0x01, 0xBC, 0x80, 0x13, 0x1E, 0x00, 0x7F, 0xE1, 0x40, 0x7F, 0xA0,
    0x7F, 0xB0, 0x00, 0x3F, 0xC0, 0x1F, 0xC0, 0x38, 0x0F, 0xF0, 0x1F, 0x80, 0xFF, 0x01, 0xFC, 0x03,
    //4e0
    0xF1, 0x7E, 0x01, 0xFE, 0x01, 0xF0, 0xFF, 0x00, 0x7F, 0xC0, 0x1D, 0x07, 0xF0, 0x0F, 0xC0, 0x7E,
    0x06, 0xE0, 0x07, 0xE0, 0x0F, 0xF8, 0x06, 0xC1, 0xFE, 0x01, 0xFC, 0x03, 0xE0, 0x0F, 0x00, 0xFC,
];

const SAMPLED_CONSONANT_VALUES_ZERO: &[u8] = &[0x18, 0x1A, 0x17, 0x17, 0x17];

/// F0 leg 2 placement arm: the bit-expansion loop — one `SAMPLE_TABLE` read
/// and eight `OutputBuffer::write`s per byte. It survives out of line on its
/// own size (3,812 B in the release link — `nm` evidence, not hoped-for), so
/// no `inline(never)` is needed for the pin to exist; this body and the two
/// tables are what the iwram arm's −5.0 c/sample rides on (unv 18.0 → 13.5).
#[cfg_attr(
    all(target_arch = "arm", feature = "place-iwram"),
    unsafe(link_section = ".iwram")
)]
fn render_sample_inner(
    output: &mut OutputBuffer,
    sample_page: u16,
    off: u8,
    index1: u8,
    value1: u8,
    index0: u8,
    value0: u8,
) {
    let idx = sample_page as usize + off as usize;
    if idx >= SAMPLE_TABLE.len() {
        // Out-of-range guard: eight generic windows, kept verbatim — the
        // `& 15` rescale turns `128` into 0 (a reference quirk, preserved
        // bit-exactly; the fold pins and the harvest cover this shape).
        for _ in 0..8 {
            output.write(index1 as usize, 128);
        }
        return;
    }
    // F0 leg 3b: the eight-window expansion in one pass — see
    // `OutputBuffer::write_expansion`. The `& 15` rescale hoists out of the
    // bit loop: both driver values are constant for the whole call.
    output.write_expansion(
        SAMPLE_TABLE[idx],
        (value1 & 15) * 16,
        (value0 & 15) * 16,
        index1 as usize,
        index0 as usize,
    );
}

/// F0 leg 2 placement arm — the unvoiced/interleaved-sample driver around
/// [`render_sample_inner`]. In every link measured it fully inlines into its
/// callers (no out-of-line symbol under any arm), so its copies ride the
/// callers' sections; the attribute pins the rare out-of-line copy and marks
/// the body as leg-2-scoped.
#[cfg_attr(
    all(target_arch = "arm", feature = "place-iwram"),
    unsafe(link_section = ".iwram")
)]
fn render_sample(
    output: &mut OutputBuffer,
    last_sample_offset: usize,
    consonant_flag: u8,
    pitch: u8,
) -> usize {
    // mask low three bits and subtract 1 get value to
    // convert 0 bits on unvoiced samples.
    let kind = (consonant_flag & 7) - 1;

    // determine which value to use from table { 0x18, 0x1A, 0x17, 0x17, 0x17 }
    // T', S, Z               0          0x18   coronal
    // CH', J', SH, ZH        1          0x1A   palato-alveolar
    // P', F, V, TH, DH       2          0x17   [labio]dental
    // /H                     3          0x17   palatal
    // /X                     4          0x17   glottal

    let sample_page: u16 = kind as u16 * 256; // unsigned short
    let mut off = consonant_flag & 248; // unsigned char

    if off == 0 {
        // voiced phoneme: Z*, ZH, V*, DH
        let mut phase1 = (pitch >> 4) ^ 255; // unsigned char

        off = (last_sample_offset & 0xFF) as u8; // unsigned char

        loop {
            render_sample_inner(output, sample_page, off, 3, 26, 4, 6);
            off = off.wrapping_add(1);

            let (new_phase1, overflowed) = phase1.overflowing_add(1);
            phase1 = new_phase1;
            if overflowed {
                break;
            }
        }

        return off as usize;
    }

    // unvoiced
    off ^= 255; // unsigned char

    let value0 = SAMPLED_CONSONANT_VALUES_ZERO[kind as usize]; // unsigned char

    loop {
        render_sample_inner(output, sample_page, off, 2, 5, 1, value0);

        off = off.wrapping_add(1);
        if off == 0 {
            break;
        }
    }

    last_sample_offset
}

/// Precomputed sin table: replaces libm::sinf to avoid its stack usage on
/// embedded targets. The other F0 leg 2 hot table: the oscillator loop reads
/// it **twice per sample, five samples per output sample** (10 cartridge
/// lookups per voiced sample on the ROM arm). `static` for the same reason as
/// [`SAMPLE_TABLE`] — the placement attribute must move the bytes, not a
/// pointer; the `const` this replaces materialized a copy per use site.
#[cfg_attr(
    all(target_arch = "arm", feature = "place-ewram"),
    unsafe(link_section = ".ewram")
)]
#[cfg_attr(
    all(target_arch = "arm", feature = "place-iwram"),
    unsafe(link_section = ".iwram")
)]
pub static SIN_TABLE: [i16; 256] = [
    0, 3, 6, 9, 12, 15, 18, 21, 24, 27, 30, 33, 36, 39, 42, 45, 48, 51, 54, 57, 59, 62, 65, 67, 70,
    73, 75, 78, 80, 82, 85, 87, 89, 91, 94, 96, 98, 100, 102, 103, 105, 107, 108, 110, 112, 113,
    114, 116, 117, 118, 119, 120, 121, 122, 123, 123, 124, 125, 125, 126, 126, 126, 126, 126, 127,
    126, 126, 126, 126, 126, 125, 125, 124, 123, 123, 122, 121, 120, 119, 118, 117, 116, 114, 113,
    112, 110, 108, 107, 105, 103, 102, 100, 98, 96, 94, 91, 89, 87, 85, 82, 80, 78, 75, 73, 70, 67,
    65, 62, 59, 57, 54, 51, 48, 45, 42, 39, 36, 33, 30, 27, 24, 21, 18, 15, 12, 9, 6, 3, 0, -3, -6,
    -9, -12, -15, -18, -21, -24, -27, -30, -33, -36, -39, -42, -45, -48, -51, -54, -57, -59, -62,
    -65, -67, -70, -73, -75, -78, -80, -82, -85, -87, -89, -91, -94, -96, -98, -100, -102, -103,
    -105, -107, -108, -110, -112, -113, -114, -116, -117, -118, -119, -120, -121, -122, -123, -123,
    -124, -125, -125, -126, -126, -126, -126, -126, -127, -126, -126, -126, -126, -126, -125, -125,
    -124, -123, -123, -122, -121, -120, -119, -118, -117, -116, -114, -113, -112, -110, -108, -107,
    -105, -103, -102, -100, -98, -96, -94, -91, -89, -87, -85, -82, -80, -78, -75, -73, -70, -67,
    -65, -62, -59, -57, -54, -51, -48, -45, -42, -39, -36, -33, -30, -27, -24, -21, -18, -15, -12,
    -9, -6, -3,
];

fn sinus(x: u8) -> i16 {
    SIN_TABLE[x as usize]
}

/// F0 leg 2 placement arm: the batch render loop (sync `speak()` path).
/// Pinned under `place-iwram` with the tables and the bit-expansion body;
/// called once per batch, so pinning costs one call per word and removes
/// cartridge fetch from the whole render loop. `inline(never)` under
/// `place-iwram` is load-bearing, not style: without it fat LTO inlines this
/// body into `render`/`render_limited` and the attribute moves nothing — the
/// placement must exist in the placed image, not in the feature string (`nm`
/// is the evidence). The streaming producer's drive
/// (`IncrementalSamRenderer::render_next_impl`) is deliberately NOT pinned —
/// measured net-loss, see its doc comment.
#[cfg_attr(all(target_arch = "arm", feature = "place-iwram"), inline(never))]
#[cfg_attr(
    all(target_arch = "arm", feature = "place-iwram"),
    unsafe(link_section = ".iwram")
)]
pub fn process_frames(output: &mut OutputBuffer, speed: u8, prepared_frames: &PreparedFrames) {
    let mut frame_count = prepared_frames.frame_count;
    let frames = &prepared_frames.frames;

    let mut speed_counter = speed;
    let mut phase1 = 0;
    let mut phase2 = 0;
    let mut phase3 = 0;
    let mut last_sample_offset = 0;
    let mut pos = 0;

    // Safety limit to prevent infinite loops (very high to allow long texts)
    // Note: For corpus-sized texts (266+ words), we need millions of iterations.
    // This is a safety net, not a performance constraint.
    const MAX_ITERATIONS: usize = 10_000_000;

    // These two variables are not supposed to underflow, however due to a bug in the reference
    // implementation glottal_pulse can be set to NaN, which will lock it to that value.
    let mut glottal_pulse = frames[0].pitch as isize;
    let mut mem38 = (glottal_pulse * 3) / 4;

    let mut iteration = 0;

    while frame_count > 0 && iteration < MAX_ITERATIONS {
        iteration += 1;

        // Early exit if buffer is full (the carried sample count is the
        // sample index — no divide, F0 leg 3). This is the unit-boundary
        // check behind `ary`'s pad contract (F0 leg 3b), so it keys the
        // LOGICAL capacity — entering a unit below `capacity` is what
        // bounds the worst-case overshoot inside `SLACK`.
        if output.sample_count() >= output.capacity() {
            break;
        }

        if pos >= frames.len() {
            break;
        }
        let flags = frames[pos].sampled_consonant_flag;

        // unvoiced sampled phoneme?
        if flags & 248 != 0 {
            last_sample_offset =
                render_sample(output, last_sample_offset, flags, frames[pos & 0xff].pitch);

            // skip ahead two in the phoneme buffer
            pos += 2;
            frame_count -= 2;
            speed_counter = speed;
        } else {
            {
                // Rectangle wave consisting of:
                //   0-128 = 0x90
                // 128-255 = 0x70

                // simulate the glottal pulse and formants
                let mut ary = [0_u8; 5];

                // TODO: Check if u16 is sufficient for these values
                let mut /* unsigned int */ p1: u32 = phase1 * 256; // Fixed point integers because we need to divide later on
                let mut /* unsigned int */ p2: u32 = phase2 * 256;
                let mut /* unsigned int */ p3: u32 = phase3 * 256;

                for sample in ary.iter_mut() {
                    // Sine oscillators
                    let /* signed char */ sp1 = sinus(((p1 >> 8) & 0xff) as u8);
                    let /* signed char */ sp2 = sinus(((p2 >> 8) & 0xff) as u8);

                    // Square oscillator
                    let /* signed char */ rp3: i8 = if 0xff & (p3 >> 8) < 129 {
                        -0x70
                    } else {
                        0x70
                    };

                    let /* signed int */ sin1: i32 = sp1 as i32 * (/* (unsigned char) */ frames[pos].a1 & 0x0F) as i32;
                    let /* signed int */ sin2: i32 = sp2 as i32 * (/* (unsigned char) */ frames[pos].a2 & 0x0F) as i32;
                    let /* signed int */ rect: i32 = rp3 as i32 * (/* (unsigned char) */ frames[pos].a3 & 0x0F) as i32;

                    // Sum the oscillators and convert to unsigned 8 bit audio
                    let mix = (sin1 + sin2 + rect + 4096) / 32;

                    *sample = mix as u8;

                    p1 += frames[pos].f1 as u32 * 256 / 4; // Compromise, this becomes a shift and works well
                    p2 += frames[pos].f2 as u32 * 256 / 4;
                    p3 += frames[pos].f3 as u32 * 256 / 4;
                }

                output.ary(0, ary);
            }

            speed_counter -= 1;

            if speed_counter == 0 {
                pos += 1; //go to next amplitude

                // decrement the frame count
                frame_count -= 1;

                if frame_count == 0 {
                    return;
                }

                speed_counter = speed;
            }

            glottal_pulse -= 1;

            if glottal_pulse != 0 {
                // not finished with a glottal pulse

                mem38 -= 1;

                // within the first 75% of the glottal pulse?
                // is the count non-zero and the sampled flag is zero?
                if mem38 != 0 || flags == 0 {
                    // update the phase of the formants
                    // TODO: we should have a switch to disable this, it causes a pretty nice voice without the masking!
                    phase1 += frames[pos].f1 as u32; // & 0xFF;
                    phase2 += frames[pos].f2 as u32; // & 0xFF;
                    phase3 += frames[pos].f3 as u32; // & 0xFF;

                    continue;
                }

                // voiced sampled phonemes interleave the sample with the
                // glottal pulse. The sample flag is non-zero, so render
                // the sample for the phoneme.
                last_sample_offset =
                    render_sample(output, last_sample_offset, flags, frames[pos & 0xFF].pitch);
            }
        }

        // The reference implementation has a bug and tries to read beyond the end of the frame
        // list. In JavaScript this returns undefined, but in rust this results in a panic.
        if frame_count == 0 {
            break;
        }

        glottal_pulse = frames[pos].pitch as isize;
        if glottal_pulse > 0 {
            mem38 = (glottal_pulse * 3) / 4;
        }

        // reset the formant wave generators to keep them in
        // sync with the glottal pulse
        phase1 = 0;
        phase2 = 0;
        phase3 = 0;
    }
}

/// Calculate the buffer size needed for synthesis based on phoneme lengths and speed.
///
/// This is the canonical sizing formula used by both `render()` and future streaming
/// synthesizers to ensure identical behavior. The formula matches rustsam's reference
/// implementation: `176.4 * (sum of phoneme lengths) * speed + 1`.
pub fn calculate_buffer_size(phonemes: &[Phoneme], speed: u8) -> usize {
    let total_phoneme_length: usize = phonemes.iter().map(|p| p.length as usize).sum();
    let calculated_size = (176.4_f32 * total_phoneme_length as f32 * speed as f32) as usize + 1;

    // Minimum buffer size, capped at GBA EWRAM limit (256 KB total, but we need room for other data)
    // For long texts, this will truncate - proper solution is streaming synthesis.
    // Cap at 128 KiB to leave room for stack, heap, and other allocations.
    calculated_size.max(1024).min(128 * 1024)
}

pub fn render(
    phonemes: &[Phoneme],
    pitch: u8,
    mouth: u8,
    throat: u8,
    speed: u8,
    sing_mode: bool,
) -> Vec<u8> {
    let prepared_frames = prepare_frames(phonemes, pitch, mouth, throat, sing_mode);
    let size = calculate_buffer_size(phonemes, speed);

    let mut output = OutputBuffer::new(size);

    process_frames(&mut output, speed, &prepared_frames);

    // The carried sample count is the actual number written (matching
    // rustsam), clamped to the logical capacity (the pad is never output).
    let len = output.sample_count().min(output.capacity());

    // Skip leading silence: find first non-128 byte and return from there
    let mut start = 0;
    for i in 0..len {
        if output.buffer[i] != 128 {
            start = i;
            break;
        }
    }

    output.buffer[start..len].to_vec()
}

/// Render with a sample limit for flow-controlled synthesis.
///
/// This variant stops synthesis after producing `max_samples` samples,
/// enabling the producer to respect ring buffer capacity and implement
/// backpressure. Returns exactly `max_samples` samples (or fewer if the
/// text is shorter), with unused portions filled with silence.
pub fn render_limited(
    phonemes: &[Phoneme],
    pitch: u8,
    mouth: u8,
    throat: u8,
    speed: u8,
    sing_mode: bool,
    max_samples: usize,
) -> Vec<u8> {
    let prepared_frames = prepare_frames(phonemes, pitch, mouth, throat, sing_mode);

    // Allocate buffer for the requested limit (or 16 KiB, whichever is smaller)
    let size = max_samples.min(16384);
    let mut output = OutputBuffer::new(size);

    // Process frames with early exit when limit is reached
    process_frames(&mut output, speed, &prepared_frames);

    let len = output.sample_count().min(output.capacity());

    // Skip leading silence: find first non-128 byte and return from there
    let mut start = 0;
    for i in 0..len {
        if output.buffer[i] != 128 {
            start = i;
            break;
        }
    }

    // Return only the actual audio data (from first non-silence to end)
    let audio_len = len - start;
    let mut result = output.buffer[start..len].to_vec();

    // If we need to fill up to max_samples, pad with silence (128)
    if audio_len < max_samples {
        result.extend(vec![128; max_samples - audio_len]);
    }

    result
}

#[cfg(test)]
mod output_buffer_tests {
    use super::*;

    /// The compile-time companion table must reproduce every TIMETABLE
    /// entry exactly, and every remainder must be strictly below
    /// `UNITS_PER_SAMPLE` — that property is what makes `ary`'s carry a
    /// single conditional subtract (`rem + r < 2·UNITS_PER_SAMPLE`) and
    /// no division or loop.
    #[test]
    fn timetable_qr_matches_table_and_carries_in_one_subtract() {
        for (i, row) in TIMETABLE.iter().enumerate() {
            for (j, &v) in row.iter().enumerate() {
                let (q, r) = TIMETABLE_QR[i][j];
                assert_eq!(
                    q as usize * UNITS_PER_SAMPLE + r as usize,
                    v as usize,
                    "TIMETABLE[{i}][{j}] = {v} not reproduced by ({q}, {r})"
                );
                assert!((r as usize) < UNITS_PER_SAMPLE, "remainder escape");
            }
        }
    }

    /// Replay the removed computation as the oracle: drive `ary` over real
    /// TIMETABLE advances (deterministic LCG, no wall clock, no rand dep —
    /// test-authoring rule 7) and after every step compare the carried
    /// `(samples, rem)` against `position / 50` and `position % 50`. The
    /// bytes `ary` lays are written at `base = samples`, so an equal
    /// `samples` is also an equal write position; stream equality itself
    /// stays with the fold/hash pins.
    #[test]
    fn carried_state_matches_division_over_ary_walk() {
        // F0 leg 3b: `position` is derived from the carry, so this leg now
        // replays the **Σ-advance identity**: an independent unit counter
        // must equal `position()` after every step, and the carried pair
        // must equal the old `position / 50` division. The buffer is sized
        // so the walk never breaks `ary`'s unit contract (200k calls ×
        // ≤ 5-sample advance).
        let mut buf = OutputBuffer::new(1_000_010);
        let mut state: u32 = 0x1234_5678;
        let mut units_sum: usize = 0;
        let mut prev: usize = 0;
        for step in 0..200_000u32 {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let index = (state >> 16) as usize % TIMETABLE[0].len();
            units_sum += TIMETABLE[prev][index] as usize;
            prev = index;
            buf.ary(index, [step as u8; 5]);
            assert_eq!(
                buf.position(),
                units_sum,
                "Σ-advance diverged at step {step}"
            );
            assert_eq!(
                buf.sample_count(),
                units_sum / UNITS_PER_SAMPLE,
                "quotient diverged at step {step}"
            );
            assert_eq!(
                buf.rem,
                (units_sum % UNITS_PER_SAMPLE) as u8,
                "remainder diverged at step {step}"
            );
        }
        // The walk must actually reach the carry many times, or the leg
        // proves nothing: 200k advances of ~50–226 units is ~400k samples.
        assert!(buf.sample_count() > 100_000);
    }

    /// The external truncation/reset path lands on whole samples and
    /// re-zeroes the carry — the drain-shift contract (F0 leg 5).
    #[test]
    fn set_written_samples_resets_the_triple() {
        let mut buf = OutputBuffer::new(64);
        buf.ary(0, [7; 5]);
        assert!(buf.rem > 0 || buf.sample_count() > 0);
        buf.set_written_samples(123);
        assert_eq!(buf.sample_count(), 123);
        assert_eq!(buf.position(), 123 * UNITS_PER_SAMPLE);
        assert_eq!(buf.rem, 0);
        buf.set_written_samples(0);
        assert_eq!(buf.sample_count(), 0);
        assert_eq!(buf.position(), 0);
        assert_eq!(buf.rem, 0);
    }

    /// The pre-leg-3b bit loop, kept verbatim as the differential oracle:
    /// per-bit generic `write` (full 5-byte window, per-store clip). A test
    /// that re-implemented the old scheme would agree with itself; this one
    /// calls the surviving machinery.
    fn legacy_expansion(out: &mut OutputBuffer, idx: usize, i1: usize, v1: u8, i0: usize, v0: u8) {
        let mut sample = SAMPLE_TABLE[idx];
        for _ in 0..8 {
            if sample & 128 != 0 {
                out.write(i1, v1);
            } else {
                out.write(i0, v0);
            }
            sample <<= 1;
        }
    }

    /// F0 leg 3b's equivalence claim, witnessed per bit: `write_expansion`
    /// (deferred visible-span stores, register carry, no `TIMETABLE` load)
    /// must land the buffer, the carry pair, the Σ-advance position and the
    /// exit row **identically** to the legacy per-bit `write` loop — over
    /// every `SAMPLE_TABLE` index (hence every reachable pattern) on every
    /// family page, both driver families' entry rows, every entry `rem`,
    /// **and** the mixer-row entry (row 0, where q ≠ 1: advance 127–167).
    /// The harvest is the permanent structural oracle beside this one.
    #[test]
    fn expansion_matches_legacy_write_loop() {
        // (page base, row1, value1, row0, value0) — the six `render_sample`
        // call shapes, values as the driver passes them (un-scaled: both
        // sides scale).
        let families: [(usize, usize, u8, usize, u8); 6] = [
            (0, 3, 26, 4, 6), // voiced overlay (Z*, ZH, V*, DH)
            (0, 2, 5, 1, SAMPLED_CONSONANT_VALUES_ZERO[0]),
            (256, 2, 5, 1, SAMPLED_CONSONANT_VALUES_ZERO[1]),
            (512, 2, 5, 1, SAMPLED_CONSONANT_VALUES_ZERO[2]),
            (768, 2, 5, 1, SAMPLED_CONSONANT_VALUES_ZERO[3]),
            (1024, 2, 5, 1, SAMPLED_CONSONANT_VALUES_ZERO[4]),
        ];
        for (page, i1, v1, i0, v0) in families {
            let entry_rows = [i1, i0, 0usize]; // incl. the mixer-row entry (q ≠ 1)
            for off in 0..256usize {
                let idx = page + off;
                for &row in entry_rows.iter() {
                    for rem0 in 0..50u8 {
                        let mut a = OutputBuffer::new(96);
                        let mut b = OutputBuffer::new(96);
                        for o in [&mut a, &mut b] {
                            o.samples = 8;
                            o.rem = rem0;
                            o.old_timetable_index = row;
                        }
                        b.write_expansion(
                            SAMPLE_TABLE[idx],
                            (v1 & 15) * 16,
                            (v0 & 15) * 16,
                            i1,
                            i0,
                        );
                        legacy_expansion(&mut a, idx, i1, v1, i0, v0);
                        // Mid-buffer entry: no clip interacts, so the whole
                        // physical span must match byte for byte, and so
                        // must the carry, the position and the exit row.
                        assert_eq!(
                            a.samples, b.samples,
                            "samples diverged at idx {idx} row {row} rem {rem0}"
                        );
                        assert_eq!(
                            a.rem, b.rem,
                            "rem diverged at idx {idx} row {row} rem {rem0}"
                        );
                        assert_eq!(
                            a.position(),
                            b.position(),
                            "position diverged at idx {idx} row {row} rem {rem0}"
                        );
                        assert_eq!(
                            a.old_timetable_index, b.old_timetable_index,
                            "exit row diverged at idx {idx} row {row} rem {rem0}"
                        );
                        let span = a.samples.max(b.samples) + 5;
                        assert_eq!(
                            &a.buffer[..span],
                            &b.buffer[..span],
                            "bytes diverged at idx {idx} row {row} rem {rem0}"
                        );
                    }
                }
            }
        }
    }

    /// The [`SLACK`] derivation as a falsification leg: replay the worst
    /// single unit — a mixer `ary` ahead of a full voiced page of 256
    /// expansions — entering at the contractual worst (`samples =
    /// capacity − 1`, the pre-unit not-full check), and assert the pad
    /// holds: the write head plus its 5-byte window stays inside the
    /// physical buffer, and every byte a **reader** can reach matches the
    /// legacy per-bit oracle that clips at capacity. Shrink `SLACK` or grow
    /// a unit's worst advance and this leg fires (the debug asserts inside
    /// the write paths carry the same bound).
    #[test]
    fn expansion_cannot_escape_the_pad() {
        let mut fast = OutputBuffer::new(256);
        let mut oracle = OutputBuffer::new(256);
        for o in [&mut fast, &mut oracle] {
            o.samples = o.capacity - 1; // worst legal unit entry
            o.rem = 49; // worst carry entry: every bit carries
        }
        // A mixer window first (a voiced unit may interleave after `ary`).
        fast.ary(0, [7; 5]);
        oracle.ary(0, [7; 5]);
        // 256 expansions of a page-1 pattern from row 0: the first bit
        // takes the row-0 column (q = 3, r = 17 — the widest entry), the
        // rest advance at the family band's top. `write_expansion` takes
        // the raw pattern and the ALREADY-scaled pair; the oracle takes the
        // table index and the raw driver values it scales itself — wire
        // both sides from the same bytes.
        let idx = 256 + 0xFF;
        for _ in 0..256 {
            fast.write_expansion(SAMPLE_TABLE[idx], (0x0A & 15) * 16, 0, 2, 1);
            legacy_expansion(&mut oracle, idx, 2, 0x0A, 1, 0x00);
        }
        assert!(
            fast.samples + 5 <= fast.buffer.len(),
            "pad escaped: samples {} + 5 > physical {} — SLACK derivation is wrong (the debug asserts fired in debug builds; this leg pins it in release too)",
            fast.samples,
            fast.buffer.len()
        );
        assert_eq!(fast.samples, oracle.samples);
        assert_eq!(fast.rem, oracle.rem);
        assert_eq!(fast.position(), oracle.position());
        // Reader-visible content is identical: the oracle clipped its
        // overflow stores at capacity, the fast body stored into the pad,
        // and the pad is by contract unobservable.
        assert_eq!(
            &fast.buffer[..fast.capacity],
            &oracle.buffer[..oracle.capacity]
        );
        // And `drain` honors the clamp: it hands out capacity bytes, never
        // a pad byte, even with the head past capacity.
        let drained = fast.drain();
        assert_eq!(drained.len(), fast.capacity);
    }
}

/// F0 leg 3 item 2 — the **harvest** the bit-expansion LUT design is keyed
/// to (TTS_PLAN.md). The design question, asked before any LUT existed:
///
/// *Is a byte's eight-window expansion phase-free — does the composed
/// content (and the net advance) depend only on the byte and the driver
/// shape, or also on the entry carry state `(rem, old_timetable_index)`
/// that `ary` inherits from history?*
///
/// **Answered 2027-01-01 by this harvest: NOT phase-free, on every pattern
/// the table actually carries.** The sub-sample carry crossing (1.08–1.2
/// samples per bit from `TIMETABLE`) lands on a different bit depending on
/// the entry `rem`, so both the composed bytes and the net advance move
/// with the phase. Structure of the dependence, as measured (pinned by the
/// assertions at the end of the sweep):
///
/// * 584 reachable (family, pattern) pairs; **0 phase-free**; 3–9 classes
///   per pair (median 5); `d_samples ∈ {8, 9, 10}`.
/// * Classes are **contiguous intervals of `rem` per row** — a selector is
///   a few compares — but the classes are *not* shifts of one pattern
///   (tail-anchored in only 20 of 584 pairs): the bit that receives the
///   extra sample changes, which is what no shift can express.
/// * A per-(pattern, class) composed-content table would be ≈ 40 KiB —
///   un-piniable in `.iwram` (it is the stack budget, leg 2) and out of
///   proportion for a table whose reads are not the bottleneck (`write`
///   is placement-invariant).
///
/// Consequence (the re-scope this harvest existed to price): the plan's
/// "256-entry LUT of two-word values, two stores" cannot express the exact
/// semantics. The lever remains real — the per-bit work is `write` = 130.3
/// c/output-sample — but it is bought in the loop (visible-span stores, a
/// slack-padded buffer killing the per-byte bounds checks, a specialized
/// carry), not by a lookup that replaces it. Recorded in TTS_PLAN.md with
/// this harvest as the witness.
///
/// **Corrected by the third item's landing (2027-01-01):** the price named
/// above was attributed to the wrong window — the probe's `write` bracket
/// contains the *voiced mixer* `ary(0, ·)` call (five distinct sample bytes
/// per unit), not this loop. Measured here: the bit path is `unv` ≈ 13.5
/// c/output-sample plus an interleaved share of `book` (≈ 41). The in-loop
/// shrink still landed (CORE 262.0 → 248.0), its wins split across both
/// write paths — TTS_PLAN "F0 leg 3 (third item) as landed".
///
/// Method: drive the real `render_sample_inner` (real `write`/`ary`, real
/// `TIMETABLE_QR` carry) over a sentinel-filled buffer, once per
/// (driver, pattern, rem, row), and compare the composed span. This module
/// is the permanent oracle: the pinned counts below fire by name if a
/// TIMETABLE/SAMPLE_TABLE re-author changes the phase structure, and it is
/// the equivalence base for whatever loop-shrink implementation lands.
#[cfg(test)]
mod expansion_harvest {
    extern crate std;
    use super::*;
    use std::println;

    /// A byte no scaled value can take: scaled values are `(a & 15) * 16`,
    /// all multiples of 16, and `OutputBuffer::new` initializes to 128.
    const SENTINEL: u8 = 0xEE;

    /// The exact call shapes of `render_sample` and the `SAMPLE_TABLE` pages
    /// each driver reads: `kind = (flag & 7) − 1 ∈ 0..=4` selects page
    /// `kind · 256` and amplitude `SAMPLED_CONSONANT_VALUES_ZERO[kind]`;
    /// the voiced overlay `(3, 26, 4, 6)` (rows {3, 4}) also runs on page 0,
    /// and unvoiced `kind = 0` (driver `(2, 5, 1, 0x18)`, rows {1, 2}) shares
    /// that page with a different driver.
    ///
    /// The expanded pattern is `SAMPLE_TABLE[idx]` — the **table content**,
    /// not the position — so the sweep keys on the pattern value and visits
    /// every pattern each driver actually sees.
    const FAMILIES: &[(&str, u8, u8, u8, u8, [usize; 2], usize)] = &[
        ("voiced 3/26|4/6", 3, 26, 4, 6, [3, 4], 0),
        (
            "unv0 2/5|1/0x18",
            2,
            5,
            1,
            SAMPLED_CONSONANT_VALUES_ZERO[0],
            [1, 2],
            0,
        ),
        (
            "unv1 2/5|1/0x1A",
            2,
            5,
            1,
            SAMPLED_CONSONANT_VALUES_ZERO[1],
            [1, 2],
            1,
        ),
        (
            "unv2 2/5|1/0x17",
            2,
            5,
            1,
            SAMPLED_CONSONANT_VALUES_ZERO[2],
            [1, 2],
            2,
        ),
        (
            "unv3 2/5|1/0x17",
            2,
            5,
            1,
            SAMPLED_CONSONANT_VALUES_ZERO[3],
            [1, 2],
            3,
        ),
        (
            "unv4 2/5|1/0x17",
            2,
            5,
            1,
            SAMPLED_CONSONANT_VALUES_ZERO[4],
            [1, 2],
            4,
        ),
    ];

    /// The observable result of expanding one pattern: where the composed
    /// span starts relative to the entry `samples`, its bytes, and where the
    /// write head lands. The exit row is excluded from class identity: it is
    /// a pure function of the pattern's LSB (pinned in `expand`).
    #[derive(PartialEq, Eq, Clone, Debug)]
    struct Outcome {
        first_offset: usize,
        content: Vec<u8>,
        d_samples: i64,
    }

    fn expand(idx: usize, i1: u8, v1: u8, i0: u8, v0: u8, rem0: u8, row0: usize) -> Outcome {
        let mut ob = OutputBuffer::new(512);
        for b in ob.buffer.iter_mut() {
            *b = SENTINEL;
        }
        // Mid-buffer entry: no bound-clipping can distort the composition.
        ob.samples = 64;
        ob.rem = rem0;
        ob.old_timetable_index = row0;
        let entry = ob.samples;

        let pattern = SAMPLE_TABLE[idx];
        render_sample_inner(
            &mut ob,
            (idx & !255) as u16,
            (idx & 255) as u8,
            i1,
            v1,
            i0,
            v0,
        );

        // The last `ary` advanced, then laid [samples, samples+5); nothing
        // moves afterwards, so the composed span ends exactly there.
        let end = ob.samples + 5;
        assert!(end < ob.capacity(), "span escaped the probe buffer");
        let mut first = entry;
        while ob.buffer[first] == SENTINEL {
            first += 1;
            assert!(
                first < end,
                "pattern {pattern:#04X} wrote nothing (row {row0}, rem {rem0})"
            );
        }
        for (i, &b) in ob.buffer[first..end].iter().enumerate() {
            assert_ne!(b, SENTINEL, "sentinel inside written span at {}", first + i);
        }
        // Bits are consumed MSB-first, so the last write carries the LSB:
        // the exit row is a pure function of the pattern.
        let want_row: usize = if pattern & 1 == 1 {
            i1 as usize
        } else {
            i0 as usize
        };
        assert_eq!(
            ob.old_timetable_index, want_row,
            "exit row not LSB-keyed at {idx}"
        );

        Outcome {
            first_offset: first - entry,
            content: ob.buffer[first..end].to_vec(),
            d_samples: ob.samples as i64 - entry as i64,
        }
    }

    /// Tail-anchored comparison: the composed span always ends at
    /// `exit_samples + 5`, so if phase only shifts content against the exit
    /// head, the reversed contents of all classes prefix-match one longest
    /// pattern. A single stored pattern per (family, pattern) plus a class →
    /// length selector would then replace a per-class content table.
    fn tail_anchored(classes: &[(Outcome, Vec<(usize, u8)>)]) -> bool {
        let mut revs: Vec<Vec<u8>> = classes
            .iter()
            .map(|(o, _)| o.content.iter().copied().rev().collect())
            .collect();
        revs.sort_by_key(|r| core::cmp::Reverse(r.len()));
        for w in revs.windows(2) {
            if w[1] != &w[0][..w[1].len()] {
                return false;
            }
        }
        true
    }

    #[test]
    fn harvest_expansion_phase_classes() {
        let mut hist: std::collections::BTreeMap<usize, usize> = Default::default();
        let mut max_classes = 0usize;
        let mut phase_free = 0usize;
        let mut pairs = 0usize;
        let mut runs = 0usize;
        let mut content_len_max = 0usize;
        let mut d_samples_span: (i64, i64) = (i64::MAX, i64::MIN);
        let mut contiguous_ok = true;
        let mut tail_ok_count = 0usize;
        let mut full_phase_bytes = 0usize;
        let mut example_shown = 0usize;

        for (name, i1, v1, i0, v0, rows, kind) in FAMILIES {
            // Distinct patterns this driver actually sees, with a witness idx.
            let mut seen: std::collections::BTreeMap<u8, usize> = Default::default();
            for idx in (*kind * 256)..(*kind * 256 + 256) {
                seen.entry(SAMPLE_TABLE[idx]).or_insert(idx);
            }
            println!("harvest: family {name}: {} distinct patterns", seen.len());

            for (pattern, idx) in seen {
                pairs += 1;
                // Class all 100 entry states (2 rows x 50 rems) by outcome.
                let mut classes: Vec<(Outcome, Vec<(usize, u8)>)> = Vec::new();
                for row0 in rows.iter().copied() {
                    for rem0 in 0..50u8 {
                        runs += 1;
                        let o = expand(idx, *i1, *v1, *i0, *v0, rem0, row0);
                        match classes.iter_mut().find(|(co, _)| *co == o) {
                            Some(c) => c.1.push((row0, rem0)),
                            None => classes.push((o, vec![(row0, rem0)])),
                        }
                    }
                }
                let n = classes.len();
                *hist.entry(n).or_insert(0) += 1;
                max_classes = max_classes.max(n);
                if n == 1 {
                    phase_free += 1;
                }
                content_len_max = content_len_max.max(classes[0].0.content.len());
                for (o, _) in &classes {
                    d_samples_span.0 = d_samples_span.0.min(o.d_samples);
                    d_samples_span.1 = d_samples_span.1.max(o.d_samples);
                    full_phase_bytes += o.content.len();
                }
                let tail_ok = tail_anchored(&classes);
                if tail_ok {
                    tail_ok_count += 1;
                }

                // Contiguity: per row, is the class partition of the 50 rems
                // a set of contiguous intervals? (If classes are thresholded
                // phases, a per-pattern selector is one compare.)
                for row0 in rows.iter().copied() {
                    let ids: Vec<usize> = (0..50u8)
                        .map(|rem0| {
                            let o = expand(idx, *i1, *v1, *i0, *v0, rem0, row0);
                            classes.iter().position(|(co, _)| *co == o).unwrap()
                        })
                        .collect();
                    let flips = ids.windows(2).filter(|w| w[0] != w[1]).count();
                    let distinct = ids.iter().collect::<std::collections::BTreeSet<_>>().len();
                    if flips != distinct - 1 {
                        contiguous_ok = false;
                    }
                }

                if n > 1 && example_shown < 2 {
                    example_shown += 1;
                    println!(
                        "example {name} pattern {pattern:#04X}: {n} classes; tail_anchored={tail_ok}; \
                         d_samples {:?}; spans {:?}",
                        classes.iter().map(|c| c.0.d_samples).collect::<Vec<_>>(),
                        classes
                            .iter()
                            .map(|c| (c.0.first_offset, c.0.content.len()))
                            .collect::<Vec<_>>(),
                    );
                    for (o, members) in classes.iter().take(3) {
                        println!(
                            "  off={} d={} len={} members={} entry={:?} content={:02X?}",
                            o.first_offset,
                            o.d_samples,
                            o.content.len(),
                            members.len(),
                            members[0],
                            o.content,
                        );
                    }
                }
            }
        }

        println!("harvest: drivers-family pairs = {pairs}; expansions = {runs}");
        println!("harvest: phase-free pairs = {phase_free} of {pairs}");
        println!("harvest: classes-per-pair histogram = {hist:?} (max {max_classes})");
        println!(
            "harvest: max composed span len = {content_len_max} B; d_samples span = {d_samples_span:?}"
        );
        println!("harvest: class partitions contiguous-in-rem per row = {contiguous_ok}");
        println!("harvest: tail-anchored pairs = {tail_ok_count} of {pairs}");
        println!("harvest: per-(pattern,class) content table size = {full_phase_bytes} B");

        // The harvest of record (2027-01-01), pinned as a permanent witness:
        // each line fires by name if a data re-author changes what a LUT
        // could express — this is the design premise, not a mood.
        assert_eq!(
            pairs, 584,
            "the reachable (family, pattern) space moved (was 584): re-run the harvest"
        );
        assert_eq!(
            phase_free, 0,
            "a phase-free pattern appeared: the carry is no longer phase-dependent"
        );
        assert!(
            (3..=9).contains(&max_classes),
            "class structure left the harvested band (max {max_classes})"
        );
        assert!(
            contiguous_ok,
            "phase classes stopped being contiguous in rem: a selector is no longer a compare"
        );
        assert_eq!(
            d_samples_span,
            (8, 10),
            "net-advance band moved: re-price the per-bit carry"
        );
        assert!(
            content_len_max <= 13,
            "composed span grew ({content_len_max} B): re-size the slack pad"
        );
        assert!(
            tail_ok_count * 20 <= pairs,
            "single-pattern tail-anchor now holds for {tail_ok_count}/{pairs}: re-open it?"
        );
    }
}
