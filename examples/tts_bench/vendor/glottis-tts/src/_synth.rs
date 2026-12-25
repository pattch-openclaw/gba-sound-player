/*---------------------------------------
| KLATT-STYLE FORMANT SYNTHESIZER       |
|                                       |
| AUTHOR: ANTHONY C. BARTMAN (@ROMMIX0) |
| DATE:   8/11/2026-11/19/2026          |
---------------------------------------*/

use crate::_locus::{self, Class, Edge, Path, Side, TRACKS, VOWEL_SHARE};
use crate::_phone::*;
use crate::_utt::is_plain_vowel;
use crate::_vtbl::{ROW_LEN, TABLE_LEN, formant_tbl};
use crate::_vtm::m_sr;
use crate::_vtm::{DB_GAIN, DB_PER_HALF, G_MAX, Outside, Voice, vtm};

// pre-calculated millisecond constants for slopes
const two_ms: i32 = (m_sr as f32 * 0.002) as i32;
const five_ms: i32 = (m_sr as f32 * 0.005) as i32;
const ten_ms: i32 = (m_sr as f32 * 0.010) as i32;
const twenty_ms: i32 = (m_sr as f32 * 0.020) as i32;
const thirty_ms: i32 = (m_sr as f32 * 0.030) as i32;
const forty_ms: i32 = (m_sr as f32 * 0.040) as i32;
const fifty_ms: i32 = (m_sr as f32 * 0.050) as i32;
const sixty_ms: i32 = (m_sr as f32 * 0.060) as i32;
const fifteen_ms: i32 = (m_sr as f32 * 0.015) as i32;
const eighty_ms: i32 = (m_sr as f32 * 0.080) as i32;

// per-sample fader steps
const optime: f32 = 1.0 / two_ms as f32; // master fader
const glot_time: f32 = 1.0 / ten_ms as f32; // glottalizer
const end_time: f32 = 1.0 / fifty_ms as f32; // phrase-final

// shortest plosive closure before the burst
const min_closure: i32 = thirty_ms;

// plosive release by place (labial, alveolar, velar)
// the burst falls BURST_DECAY_DB over its length
const BURST_MS: [[f32; 3]; 2] = [[10.0, 15.0, 25.0], [10.0, 10.0, 20.0]]; // voiceless, voiced
const ASP_MS: [f32; 3] = [50.0, 55.0, 50.0];
const BURST_DECAY_DB: f32 = 12.0;

// affricate frication after the closure (voiceless, voiced), and its fall
const AFFRIC_MS: [f32; 2] = [55.0, 40.0];
const AFFRIC_DECAY_DB: f32 = 6.0;

// plosive burst trims (not affricates): overall, before an unstressed vowel, next to a sibilant
const BURST_GAIN_DB: f32 = -4.0;
const BURST_UNSTRESSED_DB: f32 = -6.0;
const BURST_SIBILANT_DB: f32 = 0.0;

// share of a phone its formants hold their first target before gliding to the second; a diphthong glides sooner
const GLIDE_AT: f32 = 0.4;
const DIPHTHONG_GLIDE_AT: f32 = 0.25;

// cut a burst into an l, r, w or y duller than an open vowel by this share of 40 log10(F1 * F2 / RELEASE_REF)
const RELEASE_FOLLOW: f32 = 0.5;
const RELEASE_REF: f32 = 600.0 * 1500.0;

// cut aspiration by the front-vowel cut or this share of the same difference, whichever is larger
const ASP_FOLLOW: f32 = 0.5;

// lip release (AH for p, b) is noise in front of the tract: hold F2 and F3 under these, eased over LIP_RAMP_MS
const LABIAL_BURST_AH: [f32; 2] = [27.0, 28.0];
const LABIAL_BURST_F2: f32 = 1100.0;
const LABIAL_BURST_F3: f32 = 2300.0;
const LABIAL_BURST_WIDEN: f32 = 800.0; // B2 and B3 added, so the release has no compact peak (a k cue)
const LIP_RAMP_MS: f32 = 5.0;

// unreleased stop: play this share of its duration as closure, merging into the next one
const UNRELEASED_SHARE: f32 = 0.5;

// fricative crossfade with a vowel or sonorant, centred on the boundary, either way: short, so the hiss starts and
// stops cleanly instead of smearing into the vowel
const FRIC_FADE_MS: f32 = 25.0;

// fricative noise rises and falls over this long next to silence or the phrase-final release
const FRIC_SILENCE_MS: f32 = 70.0;

// two different fricatives in a row dip at the switch, so they don't run together into one hiss
const FRIC_DIP_DB: f32 = 10.0;
const FRIC_DIP_MS: f32 = 30.0;

// glottal catch: dip the voice at the join when a word starts with a vowel after a vowel,
// lighter if unstressed ("Nina and"); an unstressed one after an r-coloured vowel is linked by the r ("letter and")
const GLOTTAL_DIP_DB: f32 = 24.0;
const GLOTTAL_DIP_UNSTRESSED_DB: f32 = 6.0;
const GLOTTAL_DIP_MS: f32 = 40.0;

// two different nasals in a row dip at the switch, so they don't run together into one hum ("thin men")
const NASAL_DIP_DB: f32 = 4.0;
const NASAL_DIP_MS: f32 = 30.0;

// nasal into a voiceless fricative: the velum closes before the tongue lets go,
// so leave a silent gap, then raise the noise over NASAL_GAP_RISE_MS
const NASAL_GAP_MS: f32 = 25.0;
const NASAL_GAP_RISE_MS: f32 = 20.0;

// quieter nasal after an unstressed vowel so it stays under it ("-ing", "-en"),
// unless the nasal starts a word ("the moon")
const NASAL_AFTER_UNSTRESSED_DB: f32 = 6.0;

// a nasal's voicing and nasal coupling switch within this long at its closure and release
const NASAL_EDGE_MS: f32 = 8.0;

// a vowel's F3 drops this much at its end before an r
const RHOTIC_F3: f32 = 200.0;
// and at its start after an r, or after a w (times the stress factor)
const R_AFTER_F3: f32 = 340.0;
const W_AFTER_F3: f32 = 150.0;

// a dark l pulls a vowel's F2 down (times the stress factor): through the vowel before it, at the start of the one
// after it
const LATERAL_F2_BEFORE: f32 = 150.0;
const LATERAL_F2_AFTER: f32 = 120.0;

// a back or central vowel next to sh, zh, ch or jh: F2 up this much (times the stress factor)
const POSTALVEOLAR_F2: f32 = 110.0;

// uw and uh after y: F2 up this much (times the stress factor)
const Y_BACK_F2: f32 = 140.0;

// a sibilant, t or d before a rounded vowel or w: F3 down this much
const ROUNDED_F3: f32 = 175.0;

// share of the way a schwa's F2 ends toward the vowel after the consonant that follows it
const SCHWA_ANTICIPATION: f32 = 0.2;

// a central vowel before a lip consonant: F2 down this much through the vowel (times the stress factor)
const CENTRAL_LABIAL_F2: f32 = 120.0;

// where a vowel sits before an r: phone, then F1 and F2 at its start and at its end, and how far its F3 is
// down from the start (the r colours more than the end of aa and uh)
const BEFORE_R: [(u8, f32, f32, f32, f32, f32); 6] = [
    (EH, 420.0, 2060.0, 470.0, 1900.0, 100.0),
    (IH, 300.0, 2400.0, 330.0, 2250.0, 30.0), // near ee ("near", "here")
    (AA, 706.0, 1250.0, 716.0, 1250.0, 200.0), // only a little closer than its own place
    (AO, 548.0, 808.0, 545.0, 808.0, 70.0),
    (UH, 310.0, 930.0, 370.0, 890.0, 380.0),
    (UW, 310.0, 930.0, 370.0, 890.0, 380.0),
];

// breath noise, plus extra breath and Rd as the voice dies at a phrase end (full BREATH_RAMP_MS into the release)
const BREATH_DB: f32 = 6.0;
const BREATH_END_DB: f32 = 12.0;
const BREATH_END_RD: f32 = 0.3;
const BREATH_RAMP_MS: f32 = 60.0;

// longest tail a vowel carries into the next phone, where that phone's segment (and the pitch that follows it)
// starts
const VOWEL_EXIT_MS: f32 = 50.0;
// and at least this share of the vowel, up to VOWEL_EXIT_MS
const VOWEL_EXIT_SHARE: f32 = 0.3;

// a fricative's voicing switches within this long at a vowel or sonorant, though its noise crossfades longer
const VOICE_SWITCH_MS: f32 = 10.0;

// a vowel's nasal coupling next to a nasal: up to NASAL_VOWEL_K, over NASAL_ANTIC_MS before it and NASAL_CARRY_MS after
const NASAL_VOWEL_K: f32 = 0.2;
const NASAL_ANTIC_MS: f32 = 80.0;
const NASAL_CARRY_MS: f32 = 40.0;

// aspiration (AH) and its share before an unstressed vowel or a sonorant (none after a same-word sibilant)
const ASP_DB: f32 = 15.5;
const ASP_UNSTRESSED: f32 = 0.6;
const ASP_BEFORE_SONORANT: f32 = 0.8;

// word-internal t before an unstressed schwa ("button", "Clinton"): softer still,
// this share of that aspiration, this much quieter
const SCHWA_T_ASP: f32 = 0.5;
const SCHWA_T_ASP_DB: f32 = 6.0;

// after aspiration the voicing builds up over VOICE_ONSET_MS while the aspiration fades out under it
const VOICE_ONSET_MS: f32 = 10.0;
const ASP_OVERLAP_MS: f32 = 20.0;

// an l or r after an aspirated p, t or k in its word starts voiceless:
// its voice comes in, and the aspiration fades, over this share of it
const LIQUID_DEVOICE: f32 = 0.8;

// aspiration is loud against a close front vowel: cut per kHz of the vowel's F2-F1 gap above ASP_FRONT_FROM_HZ
const ASP_FRONT_DB_PER_KHZ: f32 = 6.5;
const ASP_FRONT_FROM_HZ: f32 = 700.0;
fn asp_front_cut(f1: f32, f2: f32) -> f32 {
    ASP_FRONT_DB_PER_KHZ * ((f2 - f1) - ASP_FRONT_FROM_HZ).max(0.0) / 1000.0
}

// h: breath level (AH) before a vowel, cut like aspiration before front vowels, crossfading with the vowel's voicing
const H_DB: f32 = 12.0;
const H_EDGE_MS: f32 = 20.0;

// whisper: breath this far under the voicing it stands in for (aspiration is measured on a much lower scale)
const WHISPER_BELOW_DB: f32 = 44.0;

// the open glottis damps F1 and F2 during aspiration: bandwidth added, fading out with it
const ASP_B1_WIDEN: f32 = 400.0;
const ASP_B2_WIDEN: f32 = 70.0;

// voice bar in a voiced closure: it fades over the closure, muffled by Rd rising over its first 10 ms
const VOICE_BAR_FADE_DB: f32 = 6.0;
const VOICE_BAR_RD: f32 = 1.0;

// an unstressed vowel's source is laxer than a stressed one's: Rd up this much, so its highs fall off sooner
const UNSTRESSED_RD: f32 = 0.2;

// vowel reduction: how far a vowel of d ms gets from neutral toward its target (0..1)
const tau_vwl: f32 = 60.0;
fn reduce_k(d_ms: f32) -> f32 {
    1.0 - libm::expf(-d_ms / tau_vwl)
}
// a long vowel still moves this far toward ax, as a short one does: on its full target it sounds overdone
const MIN_VOWEL_REDUCTION: f32 = 0.2;

// a voice's lax at 100: a vowel's F2 this share of the way to ax, for a tongue that moves less, and its F1 this share
// of the way down to a nearly shut mouth's
const LAX_F2: f32 = 0.4;
const LAX_F1: f32 = 0.7;
const SHUT_F1: f32 = 300.0;
// F1 and F2 of a sound that is this much a vowel (0..1), said with this lax
fn relaxed(f1: f32, f2: f32, neutral_f2: f32, lax: f32, vowel: f32) -> (f32, f32) {
    let k = lax / 100.0 * vowel;
    (
        f1 - (f1 - SHUT_F1).max(0.0) * LAX_F1 * k,
        f2 + (neutral_f2 - f2) * LAX_F2 * k,
    )
}

// a vowel with F2 under this is a back vowel
const BACK_VOWEL_F2: f32 = 1500.0;

// k and g before a front vowel: F2 this far up (Hz), the fitted front allophones' rise over the plain ones
const VELAR_FRONT_F2: [(u8, f32); 4] = [(K, 760.0), (KK, 760.0), (G, 807.0), (GH, 807.0)];

fn db_gain(db: f32) -> f32 {
    // amplitude in dB (0 is off) to linear gain: G_MAX is full scale, every DB_PER_HALF dB under it halves it
    if db <= 0.0 {
        0.0
    } else {
        libm::powf(0.5, (G_MAX - db) / DB_PER_HALF)
    }
}

fn audible(g: f32) -> f32 {
    // a gain at or under 0 dB's gain counts as off
    if g <= DB_GAIN[0] { 0.0 } else { g }
}

fn fade(g: f32, m: f32) -> f32 {
    // scale an amplitude's gain by a fader m
    if m <= 0.0 { 0.0 } else { audible(g * m) }
}

fn lerp_gain(a: f32, b: f32, y: f32) -> f32 {
    audible(a * (1.0 - y) + b * y)
}

fn lin2smooth(x: f32) -> f32 {
    // ease from 0 to 1 as x goes from 0 to 1, slow at both ends
    x * x * (3.0 - 2.0 * x)
}

fn share_of(d: i32, pct: u8) -> i32 {
    (d as f32 * (pct as f32 / 100.0)) as i32
}

// phone features, one bit each
const VOWEL: u32 = 0x0001; // clear for a consonant
const VOICED: u32 = 0x0002;
const FRONT: u32 = 0x0004;
const BACK: u32 = 0x0008;
const NASAL: u32 = 0x0010;
const ALVEOLAR: u32 = 0x0020;
const STOP: u32 = 0x0040;
const BILABIAL: u32 = 0x0080;
const VELAR: u32 = 0x0100;
const SIBILANT: u32 = 0x0200;
const LATERAL: u32 = 0x0400;
const RHOTIC: u32 = 0x0800;
const GLIDE: u32 = 0x1000;
const DIPHTHONG: u32 = 0x2000;
const AFFRICATE: u32 = 0x8000;
const FRICATIVE: u32 = 0x10000;
const APPROXIMANT: u32 = LATERAL | RHOTIC | GLIDE;

fn feats(x: u8) -> u32 {
    match x {
        AA | AE | AH | AO | AX | AXR | ER => VOWEL | VOICED,
        A | O | U => VOWEL | VOICED, // u is not BACK: it never moves forward
        EH | EY | IH | IX | IY | E | I => VOWEL | VOICED | FRONT,
        UH | UW => VOWEL | VOICED | BACK,
        AW | AY | OW | OY => VOWEL | VOICED | DIPHTHONG,
        P | PP => STOP | BILABIAL,
        B => VOICED | STOP | BILABIAL,
        T | TT => ALVEOLAR | STOP,
        D => VOICED | ALVEOLAR | STOP,
        K | KK => STOP | VELAR,
        G => VOICED | STOP | VELAR,
        DX => VOICED | ALVEOLAR,
        M => VOICED | NASAL | BILABIAL,
        N => VOICED | NASAL | ALVEOLAR,
        NG => VOICED | NASAL | VELAR,
        F => FRICATIVE,
        V => VOICED | FRICATIVE,
        TH => FRICATIVE,
        DH => VOICED | FRICATIVE,
        S | SH => ALVEOLAR | SIBILANT | FRICATIVE,
        Z | ZH => VOICED | ALVEOLAR | SIBILANT | FRICATIVE,
        CH => ALVEOLAR | STOP | SIBILANT | AFFRICATE,
        JH => VOICED | ALVEOLAR | STOP | SIBILANT | AFFRICATE,
        L => VOICED | ALVEOLAR | LATERAL,
        LX => VOICED | LATERAL, // dark l: the tongue is back
        R | RX => VOICED | ALVEOLAR | RHOTIC,
        Y => VOICED | GLIDE,
        W | BH => VOICED | BILABIAL | GLIDE,
        GH => VOICED | VELAR | GLIDE,
        _ => 0,
    }
}

pub(crate) fn samples(ms: f32) -> i32 {
    (ms * m_sr as f32 / 1000.0) as i32
}

fn sibilant(f: u32) -> bool {
    f & (SIBILANT | AFFRICATE) == SIBILANT
}
fn obstruent(f: u32) -> bool {
    f != 0 && f & (VOWEL | NASAL | APPROXIMANT) == 0
}
fn sonorant(f: u32) -> bool {
    f & (VOWEL | NASAL | APPROXIMANT) != 0
}
fn quiet(p: u8) -> bool {
    p == PAU || p == SIL || p == AXP || p == IXP
}
fn hiss(p: u8) -> bool {
    feats(p) & FRICATIVE != 0 || p == HH
}
// sh, zh, ch and jh
fn postalveolar(p: u8) -> bool {
    matches!(p, SH | ZH | CH | JH)
}
// the central vowels: ah, ax, er and axr
fn central(p: u8) -> bool {
    matches!(p, AH | AX | ER | AXR)
}
// the phones that round the lips: the rounded vowels and w
fn rounded(p: u8) -> bool {
    matches!(p, UW | UH | OW | OY | AO | W | O | U)
}
// a vowel that brings k and g forward: the front vowels and ae
fn fronts_velars(p: u8) -> bool {
    feats(p) & FRONT != 0 || p == AE
}
// the phone's class for the boundaries between formant paths: a phrase-end release dies into silence like one
fn class(p: u8) -> Class {
    let f = feats(p);
    if quiet(p) {
        Class::Silence
    } else if f & VOWEL != 0 {
        Class::Vowel
    } else if f & (NASAL | APPROXIMANT) != 0 {
        Class::Sonorant
    } else {
        Class::Obstruent
    }
}
// formant table row for a phone (the pause uses the silent row)
fn table_row(p: u8) -> u8 {
    match p {
        PAU => SIL,
        // the boundary phones between the two groups have no rows
        A.. => p - (A - CW),
        _ => p,
    }
}
// vowels reduce() moves toward ax as they get shorter (all but ax, ix and the Spanish ones)
fn reduces(p: u8) -> bool {
    feats(p) & VOWEL != 0 && !matches!(p, AX | IX) && !is_plain_vowel(p)
}

// a word-internal t before an unstressed schwa ("button"): softened by SCHWA_T_ASP and SCHWA_T_ASP_DB
fn schwa_t(phone: u8, word_start: bool, next: u8, next_stressed: bool) -> bool {
    phone == T && !word_start && matches!(next, AX | IX) && !next_stressed
}

fn stop_place(x: u8) -> usize {
    match x {
        P | PP | B => 0,
        T | TT | D => 1,
        _ => 2,
    }
}

// plosive parts in samples: closure and burst (or an affricate's frication) play in its own segment,
// aspiration plays at the start of the next phone
#[derive(Debug)]
struct Stop {
    closure: i32,
    burst: i32,
    asp: i32,
}

fn stop_timeline(
    phone: u8,
    pdr: i32,
    prev: u8,
    next: u8,
    next_stressed: bool,
    word_start: bool,
    next_word_start: bool,
) -> Stop {
    let pf = feats(phone);
    if pf & AFFRICATE != 0 {
        // affricate: always released, its frication plays where a stop's burst would
        let fric = samples(AFFRIC_MS[(pf & VOICED != 0) as usize]).min((pdr - min_closure).max(0));
        return Stop {
            closure: pdr - fric,
            burst: fric,
            asp: 0,
        };
    }
    let nf = feats(next);

    // unreleased: before another stop or a nasal, t or d before a word starting with th or dh ("get the"),
    // and word-final t after a vowel, r, n or l before a word starting with a consonant ("not that").
    // k or g keeps its burst before a word starting with a nasal, th or dh, or it isn't heard
    // ("unique New York", "thick thistle")
    let final_t = phone == T
        && !word_start
        && (feats(prev) & VOWEL != 0 || matches!(prev, RX | N | L | LX))
        && next_word_start
        && nf & VOWEL == 0
        && !quiet(next);
    let before_dental = next_word_start && matches!(next, TH | DH);
    let place = stop_place(phone);
    let velar_kept = place == 2 && next_word_start && (nf & NASAL != 0 || before_dental);
    if !velar_kept && (nf & (NASAL | STOP) != 0 || final_t || (before_dental && place != 0)) {
        return Stop {
            closure: (pdr as f32 * UNRELEASED_SHARE) as i32,
            burst: 0,
            asp: 0,
        };
    }
    let voiced = pf & VOICED != 0;
    let mut burst = samples(BURST_MS[voiced as usize][place]);
    // a lip stop before th or dh keeps its release, without aspiration ("keep the")
    let unaspirated = matches!(phone, PP | TT | KK);
    let mut asp = if voiced || unaspirated || before_dental {
        0
    } else {
        samples(ASP_MS[place])
    };

    // too short for the whole release: burst and aspiration shrink together
    let room = (pdr - min_closure).max(0);
    if burst + asp > room {
        let k = room as f32 / (burst + asp) as f32;
        burst = (burst as f32 * k) as i32;
        asp = (asp as f32 * k) as i32;
    }

    // context only shortens the aspiration; the closure takes the time it gives up
    if nf & VOWEL != 0 {
        if !next_stressed {
            asp = (asp as f32 * ASP_UNSTRESSED) as i32;
        }
        if schwa_t(phone, word_start, next, next_stressed) {
            asp = (asp as f32 * SCHWA_T_ASP) as i32;
        }
    } else if nf & APPROXIMANT != 0 {
        asp = (asp as f32 * ASP_BEFORE_SONORANT) as i32;
    } else {
        // obstruent, phrase-final release or pause: burst only
        asp = 0;
    }

    if feats(prev) & SIBILANT != 0 && !word_start {
        asp = 0;
    }
    Stop {
        closure: pdr - burst - asp,
        burst,
        asp,
    }
}

#[derive(Clone)]
pub struct engine {
    pub tbl: &'static [u16; TABLE_LEN], // the formant table, swapped by --table
    pub vowel_glide_ms: Option<f32>, // longest a vowel's move from its first target to its second; None: all of it
    pub vowel_bw_scale: f32,         // vowel bandwidths times this (1: the table's)
    pub vowel_min_b2: f32,           // and a vowel's F2 bandwidth at least this (0: no floor)
    pub vowel_min_reduction: f32, // a vowel moves at least this share of the way to ax, however long it lasts
    pub word_catch: bool, // a vowel starting a word after a vowel starts with a glottal catch
    pub whisper: bool,    // breath in place of the voice
    vtm_eng: vtm,
    marker_A: i32,
    amp_len: i32,         // samples the amplitudes take to reach this phone's values
    amp_start: i32,       // counter value where that ramp starts
    voice_len: i32, // samples the voicing takes to switch at a fricative edge (0: it follows amp_len)
    voice_start: i32, // counter value where that switch starts
    asp_fade: i32,  // samples the aspiration takes to fade out under the voice
    dip_mid: i32, // counter value at the middle of a dip (between two fricatives, or a glottal catch)
    dip_half: i32, // samples either side of it the dip takes (0: no dip)
    dip_db: f32,  // and how deep it goes (dB)
    devoice_len: i32, // samples over which a word-final voiced fricative loses its voice (0: it keeps it)
    gap: i32,         // samples of closure at the start of a fricative after a nasal (0: none)
    path: Path,       // this phone's formant, bandwidth and Rd tracks, from counter 0
    prev_path: Path,  // the last phone's, whose tail plays at negative counts
    edge: [Edge; TRACKS], // where this phone meets the next one
    marker_B: i32,
    marker_BA: i32,
    is_first: bool,
    lost: i32, // samples of phones left out (an unreleased stop's, rounding) since take_lost_samples
    counter: i32, // control steps into this phone: one a sample, more while the speech is sped up
    steps_due: f32, // the fraction of a step left over from the last sample
    speed_c: f32, // control steps a sample for the playing phone
    speed_r1: f32,
    speed_next: f32, // for the phone the next load brings, and the ones after it
    phn_l1: u8,
    phn_c: u8,
    phn_r1: u8,
    phn_r2: u8, // the phone after phn_r1, as look_ahead gave it for this load (SIL if not)
    pft_l1: u32,
    pft_c: u32,
    pft_r1: u32,
    pdr_c: i32,
    pdr_r1: i32,
    pst_l1: bool,
    seg_c: usize, // stream index of the playing segment
    seg_r1: usize,
    seg_start: i32, // counter value when the playing segment started
    pwi_c: bool,    // phone starts a word
    pwi_r1: bool,
    stop_on: bool,  // playing a plosive's closure and burst
    stop_bar: bool, // voiced plosive after a voiced sound: a voice bar in the closure
    stop_affric: bool,
    stop_labial: bool,
    lip_hold: f32, // how far F2 and F3 are held down for a lip release (0..1)
    burst_len: i32,
    burst_decay: f32,
    burst_gain: f32,  // linear gain on the burst
    after_stop: bool, // this phone follows a released plosive
    after_stop_next: bool,
    asp_db: f32, // aspiration level carried over from a voiceless stop (0: none)
    asp_start: i32,
    asp_seg: usize,
    asp_db_next: f32,
    asp_seg_next: usize,
    pst_c: bool,
    pst_r1: bool,
    GL_V: f32,
    RD_reg: f32,
    vowel_reg: f32, // how much of a vowel this is, 0 to 1
    NZP_reg: f32,
    F1_reg: f32,
    F2_reg: f32,
    F3_reg: f32,
    B1_reg: f32,
    B2_reg: f32,
    B3_reg: f32,
    A2_reg: f32,
    A3_reg: f32,
    A4_reg: f32,
    A5_reg: f32,
    A6_reg: f32,
    A7_reg: f32,
    A8_reg: f32,
    A9_reg: f32,
    A10_reg: f32,
    AB_reg: f32,
    AF_reg: f32,
    AH_reg: f32,
    AV_reg: f32,
    NZP_reg_src: f32,
    A2_reg_src: f32,
    A3_reg_src: f32,
    A4_reg_src: f32,
    A5_reg_src: f32,
    A6_reg_src: f32,
    A7_reg_src: f32,
    A8_reg_src: f32,
    A9_reg_src: f32,
    A10_reg_src: f32,
    AB_reg_src: f32,
    AF_reg_src: f32,
    AH_reg_src: f32,
    AV_reg_src: f32,
    NZP_reg_trg: f32,
    A2_reg_trg: f32,
    A3_reg_trg: f32,
    A4_reg_trg: f32,
    A5_reg_trg: f32,
    A6_reg_trg: f32,
    A7_reg_trg: f32,
    A8_reg_trg: f32,
    A9_reg_trg: f32,
    A10_reg_trg: f32,
    AB_reg_trg: f32,
    AF_reg_trg: f32,
    AH_reg_trg: f32,
    AV_reg_trg: f32,
    master_fade: f32,
    C_A_src: u8,
    C_B_src: u8,
    RD_A_src: f32,
    RD_B_src: f32,
    NZP_A_src: f32,
    F1_A_src: f32,
    F2_A_src: f32,
    F3_A_src: f32,
    B1_A_src: f32,
    B2_A_src: f32,
    B3_A_src: f32,
    A2_src: f32,
    A3_src: f32,
    A4_src: f32,
    A5_src: f32,
    A6_src: f32,
    A7_src: f32,
    A8_src: f32,
    A9_src: f32,
    A10_src: f32,
    AB_src: f32,
    AF_src: f32,
    AH_src: f32,
    AV_src: f32,
    F1_B_src: f32,
    F2_B_src: f32,
    F3_B_src: f32,
    B1_B_src: f32,
    B2_B_src: f32,
    B3_B_src: f32,
}
impl engine {
    pub fn new() -> engine {
        engine {
            tbl: &formant_tbl,
            vowel_glide_ms: None,
            steps_due: 0.0,
            speed_c: 1.0,
            speed_r1: 1.0,
            speed_next: 1.0,
            vowel_bw_scale: 1.0,
            vowel_min_b2: 0.0,
            vowel_min_reduction: MIN_VOWEL_REDUCTION,
            word_catch: true,
            whisper: false,
            vtm_eng: vtm::new(),
            marker_A: 0,
            amp_len: 0,
            amp_start: 0,
            voice_len: 0,
            voice_start: 0,
            asp_fade: 0,
            dip_mid: 0,
            dip_half: 0,
            dip_db: 0.0,
            devoice_len: 0,
            gap: 0,
            path: Path::new(),
            prev_path: Path::new(),
            edge: [Edge::at(0.0); TRACKS],
            marker_B: 0,
            marker_BA: 0,
            is_first: true,
            lost: 0,
            counter: 0,
            phn_l1: SIL,
            phn_c: SIL,
            phn_r1: SIL,
            phn_r2: SIL,
            pft_l1: 0,
            pft_c: 0,
            pft_r1: 0,
            pdr_c: 0,
            pdr_r1: 0,
            pst_l1: false,
            pst_c: false,
            pst_r1: false,
            seg_c: 0,
            seg_r1: 0,
            seg_start: 0,
            pwi_c: true,
            pwi_r1: true,
            stop_on: false,
            stop_bar: false,
            stop_affric: false,
            stop_labial: false,
            lip_hold: 0.0,
            burst_len: 0,
            burst_decay: 0.0,
            burst_gain: 1.0,
            after_stop: false,
            after_stop_next: false,
            asp_db: 0.0,
            asp_start: 0,
            asp_seg: 0,
            asp_db_next: 0.0,
            asp_seg_next: 0,
            // traversal registers
            GL_V: 1.0, // glottalization AV level
            RD_reg: 0.0,
            vowel_reg: 0.0,
            NZP_reg: 0.0,
            F1_reg: 0.0,
            F2_reg: 0.0,
            F3_reg: 0.0,
            B1_reg: 0.0,
            B2_reg: 0.0,
            B3_reg: 0.0,
            A2_reg: 0.0,
            A3_reg: 0.0,
            A4_reg: 0.0,
            A5_reg: 0.0,
            A6_reg: 0.0,
            A7_reg: 0.0,
            A8_reg: 0.0,
            A9_reg: 0.0,
            A10_reg: 0.0,
            AB_reg: 0.0,
            AF_reg: 0.0,
            AH_reg: 0.0,
            AV_reg: 0.0,
            // source registers
            NZP_reg_src: 0.0,
            A2_reg_src: 0.0,
            A3_reg_src: 0.0,
            A4_reg_src: 0.0,
            A5_reg_src: 0.0,
            A6_reg_src: 0.0,
            A7_reg_src: 0.0,
            A8_reg_src: 0.0,
            A9_reg_src: 0.0,
            A10_reg_src: 0.0,
            AB_reg_src: 0.0,
            AF_reg_src: 0.0,
            AH_reg_src: 0.0,
            AV_reg_src: 0.0,
            // target registers
            NZP_reg_trg: 0.0,
            A2_reg_trg: 0.0,
            A3_reg_trg: 0.0,
            A4_reg_trg: 0.0,
            A5_reg_trg: 0.0,
            A6_reg_trg: 0.0,
            A7_reg_trg: 0.0,
            A8_reg_trg: 0.0,
            A9_reg_trg: 0.0,
            A10_reg_trg: 0.0,
            AB_reg_trg: 0.0,
            AF_reg_trg: 0.0,
            AH_reg_trg: 0.0,
            AV_reg_trg: 0.0,
            master_fade: 1.0, // master fader for phrase-final trigger
            C_A_src: 0,
            C_B_src: 0,
            RD_A_src: 0.0,
            RD_B_src: 0.0,
            NZP_A_src: 0.0,
            F1_A_src: 0.0,
            F2_A_src: 0.0,
            F3_A_src: 0.0,
            B1_A_src: 0.0,
            B2_A_src: 0.0,
            B3_A_src: 0.0,
            A2_src: 0.0,
            A3_src: 0.0,
            A4_src: 0.0,
            A5_src: 0.0,
            A6_src: 0.0,
            A7_src: 0.0,
            A8_src: 0.0,
            A9_src: 0.0,
            A10_src: 0.0,
            AB_src: 0.0,
            AF_src: 0.0,
            AH_src: 0.0,
            AV_src: 0.0,
            F1_B_src: 0.0,
            F2_B_src: 0.0,
            F3_B_src: 0.0,
            B1_B_src: 0.0,
            B2_B_src: 0.0,
            B3_B_src: 0.0,
        }
    }
    pub fn set_voice(&mut self, v: Voice) {
        self.vtm_eng.set_voice(v);
    }
    pub fn glide_voice(&mut self, v: Voice) {
        self.vtm_eng.glide_voice(v);
    }
    pub fn voice(&self) -> Voice {
        self.vtm_eng.voice()
    }
    pub fn set_f1_over_f0(&mut self, k: f32) {
        self.vtm_eng.f1_over_f0 = k;
    }
    pub fn set_effort(&mut self, effort: f32) {
        self.vtm_eng.effort = effort;
    }
    pub fn set_high_note_ease(&mut self, from_hz: f32, db_per_oct: f32) {
        self.vtm_eng.ease_from_hz = from_hz;
        self.vtm_eng.ease_db_per_oct = db_per_oct;
    }
    // the samples left out of what was loaded since the last call; whoever keeps time can give them back
    pub fn take_lost_samples(&mut self) -> i32 {
        core::mem::take(&mut self.lost)
    }
    fn advance(&mut self, phone: u8, dur_ms: i32, stressed: bool, seg: usize, word_start: bool) {
        self.phn_l1 = self.phn_c;
        self.phn_c = self.phn_r1;
        self.phn_r1 = phone;
        self.pft_l1 = self.pft_c;
        self.pft_c = self.pft_r1;
        self.pft_r1 = feats(phone);
        self.pdr_c = self.pdr_r1;
        self.pdr_r1 = samples(dur_ms as f32);
        self.speed_c = self.speed_r1;
        self.speed_r1 = self.speed_next;
        self.pst_l1 = self.pst_c;
        self.pst_c = self.pst_r1;
        self.pst_r1 = stressed;
        self.seg_c = self.seg_r1;
        self.seg_r1 = seg;
        self.pwi_c = self.pwi_r1;
        self.pwi_r1 = word_start;
    }
    pub fn is_running(&self) -> bool {
        self.counter < self.marker_B
    }
    pub fn is_ready(&self) -> bool {
        self.phn_c != SIL
    }
    pub fn is_not_last(&self) -> bool {
        self.phn_c == SIL || self.phn_r1 != SIL
    }
    fn fetch(&mut self) {
        // the pause uses the silent row
        let row = table_row(self.phn_c);
        // the phrase-end release after a nasal is that nasal dying away
        let row = if matches!(row, AXP | IXP) && self.pft_l1 & NASAL != 0 {
            self.phn_l1
        } else {
            row
        };
        self.read_table_row(row);
        self.copy_a_to_empty_b();
        self.pause_targets();
    }
    fn read_table_row(&mut self, row: u8) {
        let offset_src: usize = row as usize * ROW_LEN;
        //---------------source---------------------
        self.C_A_src = self.tbl[offset_src + 0] as u8; // also target during transition time
        self.C_B_src = self.tbl[offset_src + 1] as u8;
        self.RD_A_src = self.tbl[offset_src + 2] as f32 / 100.0;
        self.RD_B_src = self.tbl[offset_src + 3] as f32 / 100.0;
        self.NZP_A_src = if feats(row) & NASAL != 0 { 1.0 } else { 0.0 }; // nasal coupling: 1 for a nasal consonant
        self.F1_A_src = self.tbl[offset_src + 5] as f32;
        self.F2_A_src = self.tbl[offset_src + 6] as f32;
        self.F3_A_src = self.tbl[offset_src + 7] as f32;
        self.B1_A_src = self.tbl[offset_src + 8] as f32;
        self.B2_A_src = self.tbl[offset_src + 9] as f32;
        self.B3_A_src = self.tbl[offset_src + 10] as f32;
        self.A2_src = self.tbl[offset_src + 11] as f32;
        self.A3_src = self.tbl[offset_src + 12] as f32;
        self.A4_src = self.tbl[offset_src + 13] as f32;
        self.A5_src = self.tbl[offset_src + 14] as f32;
        self.A6_src = self.tbl[offset_src + 15] as f32;
        self.A7_src = self.tbl[offset_src + 16] as f32;
        self.A8_src = self.tbl[offset_src + 17] as f32;
        self.A9_src = self.tbl[offset_src + 18] as f32;
        self.A10_src = self.tbl[offset_src + 19] as f32;
        self.AB_src = self.tbl[offset_src + 20] as f32;
        self.AF_src = self.tbl[offset_src + 21] as f32;
        self.AH_src = self.tbl[offset_src + 22] as f32;
        self.AV_src = self.tbl[offset_src + 23] as f32;
        self.F1_B_src = self.tbl[offset_src + 25] as f32;
        self.F2_B_src = self.tbl[offset_src + 26] as f32;
        self.F3_B_src = self.tbl[offset_src + 27] as f32;
        self.B1_B_src = self.tbl[offset_src + 28] as f32;
        self.B2_B_src = self.tbl[offset_src + 29] as f32;
        self.B3_B_src = self.tbl[offset_src + 30] as f32;
    }
    fn copy_a_to_empty_b(&mut self) {
        // a B target of 0 in the table means use the A target
        if self.F1_B_src == 0.0 {
            self.F1_B_src = self.F1_A_src;
        }
        if self.F2_B_src == 0.0 {
            self.F2_B_src = self.F2_A_src;
        }
        if self.F3_B_src == 0.0 {
            self.F3_B_src = self.F3_A_src;
        }
        if self.B1_B_src == 0.0 {
            self.B1_B_src = self.B1_A_src;
        }
        if self.B2_B_src == 0.0 {
            self.B2_B_src = self.B2_A_src;
        }
        if self.B3_B_src == 0.0 {
            self.B3_B_src = self.B3_A_src;
        }
    }
    fn pause_targets(&mut self) {
        // a pause takes the next phone's start, so that phone starts on its own target;
        // before more silence it holds where the last phone left off (a first one keeps the silent row)
        if self.phn_c != PAU {
            return;
        }
        let t = if !quiet(self.phn_r1) {
            self.next_start_targets()
        } else if !self.is_first {
            self.edge.map(|e| e.value)
        } else {
            return;
        };
        [
            self.F1_A_src,
            self.F2_A_src,
            self.F3_A_src,
            self.B1_A_src,
            self.B2_A_src,
            self.B3_A_src,
        ] = [t[0], t[1], t[2], t[3], t[4], t[5]];
        [
            self.F1_B_src,
            self.F2_B_src,
            self.F3_B_src,
            self.B1_B_src,
            self.B2_B_src,
            self.B3_B_src,
        ] = [t[0], t[1], t[2], t[3], t[4], t[5]];
    }
    fn ftar(&mut self) {
        if self.pft_c & VOWEL != 0 {
            // STRESS COLORING FOR VOWEL
            let factor: f32 = if self.pst_c { 0.75 } else { 1.25 };
            self.apply_vowel_place_rules(factor);
            self.apply_vowel_sonorant_rules(factor);
            self.apply_vowel_glide_rules(factor);
            self.anticipate_next_vowel();
        } else {
            self.apply_consonant_rules();
        }
        self.apply_frication_rules();
    }
    fn apply_vowel_place_rules(&mut self, factor: f32) {
        // VOWEL BEFORE R
        // sits higher, and for the back vowels further back ("air", "four", "tour")
        if self.pft_r1 & RHOTIC != 0
            && let Some(&(_, f1a, f2a, f1b, f2b, f3_down)) =
                BEFORE_R.iter().find(|v| v.0 == self.phn_c)
        {
            (self.F1_A_src, self.F2_A_src, self.F1_B_src, self.F2_B_src) = (f1a, f2a, f1b, f2b);
            self.F3_A_src -= f3_down;
            self.F3_B_src -= f3_down;
        }

        // VELAR PINCHING RULE (more on a front vowel's F2)
        if self.pft_l1 & VELAR != 0 {
            self.F2_A_src += if self.pft_c & FRONT != 0 { 130.0 } else { 80.0 } * factor;
            self.F3_A_src -= 100.0 * factor;
        }
        if self.pft_r1 & VELAR != 0 {
            // a back vowel's F2 stays put before a velar
            if self.F2_B_src > BACK_VOWEL_F2 {
                self.F2_B_src += 80.0 * factor;
            }
            self.F3_B_src -= 100.0 * factor;
        }

        // BILABIAL ROUNDING RULE
        if self.pft_l1 & BILABIAL != 0 {
            self.F2_A_src -= 50.0 * factor;
        }
        if self.pft_r1 & BILABIAL != 0 {
            self.F2_B_src -= 50.0 * factor;
        }
        // a central vowel rounds all through before a lip consonant ("of", "the man")
        if central(self.phn_c) && (self.pft_r1 & BILABIAL != 0 || matches!(self.phn_r1, F | V)) {
            self.F2_A_src -= CENTRAL_LABIAL_F2 * factor;
            self.F2_B_src -= CENTRAL_LABIAL_F2 * factor;
        }

        // POSTALVEOLAR FRONTING
        // a back or central vowel next to sh, zh, ch or jh sits further forward: from the start after one,
        // all through before one
        if self.pft_c & (FRONT | DIPHTHONG) == 0 {
            if postalveolar(self.phn_l1) {
                self.F2_A_src += POSTALVEOLAR_F2 * factor;
            }
            if postalveolar(self.phn_r1) {
                self.F2_A_src += POSTALVEOLAR_F2 * factor;
                self.F2_B_src += POSTALVEOLAR_F2 * factor;
            }
        }

        // FRONTING AFTER Y
        // uw and uh come forward after y ("you", "cure")
        if self.phn_l1 == Y && self.pft_c & BACK != 0 {
            self.F2_A_src += Y_BACK_F2 * factor;
        }
    }
    fn apply_vowel_sonorant_rules(&mut self, factor: f32) {
        // SONORANT ADJUSTMENT
        // lower F3 after r and w (l and y keep their F3 high)
        if matches!(self.phn_l1, R | RX) {
            self.F3_A_src -= R_AFTER_F3 * factor;
        } else if self.phn_l1 == W {
            self.F3_A_src -= W_AFTER_F3 * factor;
        }
        if self.phn_r1 == W {
            // and before w (l and y keep their F3 high, r has its own rule)
            self.F3_B_src -= 150.0 * factor;
        }

        // NASALIZATION
        if self.pft_r1 & NASAL != 0 {
            self.F2_A_src += 110.0 * factor;
            self.F2_B_src += 110.0 * factor;
        }

        // WIDEN BANDWIDTH AFTER A NASAL
        if self.pft_l1 & NASAL != 0 {
            self.B1_A_src += 70.0 * factor;
            self.B1_B_src += 70.0 * factor;
        }

        // LATERAL ADJUSTMENT
        // a diphthong before an l lowers only its end
        if self.pft_r1 & LATERAL != 0 {
            if self.pft_c & DIPHTHONG == 0 {
                self.F2_A_src -= LATERAL_F2_BEFORE * factor;
                self.F2_B_src -= LATERAL_F2_BEFORE * factor;
            } else if matches!(self.phn_c, AY | OY) {
                self.F2_B_src -= 250.0 * factor;
            }
        }
        if self.pft_l1 & LATERAL != 0 && self.pft_c & DIPHTHONG == 0 {
            self.F2_A_src -= LATERAL_F2_AFTER * factor;
        }
    }
    fn apply_vowel_glide_rules(&mut self, factor: f32) {
        // VOWEL RHOTICIZATION
        if self.pft_r1 & RHOTIC != 0 {
            // r-color only the end of the vowel, same amount stressed or not,
            // and don't let F2 rise away from the r ("tour")
            self.F3_B_src -= RHOTIC_F3;
            self.F2_B_src = self.F2_B_src.min(self.F2_A_src);
        }

        // GLIDE TOWARD THE NEXT CONSONANT
        // don't let a vowel's own F2 glide head away from the next consonant's F2 ("cat", "pick"),
        // except in the diphthongs aw, ay, ow and oy
        if self.pft_c & DIPHTHONG == 0
            && self.pft_r1 & VOWEL == 0
            && !quiet(self.phn_r1)
            && self.phn_r1 != HH
        {
            let next_f2 = match _locus::loci(self.phn_r1, false) {
                Some(x) => _locus::edge_value(&x[_locus::F2], self.F2_B_src),
                None => self.tbl[table_row(self.phn_r1) as usize * ROW_LEN + 6] as f32,
            };
            if (self.F2_B_src - self.F2_A_src) * (next_f2 - self.F2_B_src) < 0.0 {
                self.F2_B_src = self.F2_A_src;
            }
        }

        // BACK VOWEL ALVEOLARIZATION
        // not before an r, where the vowel has its own place
        if self.pft_c & BACK != 0 && self.pft_r1 & RHOTIC == 0 {
            if self.pft_l1 & ALVEOLAR != 0 {
                self.F2_A_src += 250.0 * factor;
            }
            if self.pft_r1 & ALVEOLAR != 0 {
                self.F2_B_src += 250.0 * factor;
            }
        }
    }
    fn anticipate_next_vowel(&mut self) {
        // SCHWA ANTICIPATION
        // a schwa has no place of its own to hold, so its tongue is already heading for the vowel after the next
        // consonant ("a key", "a cool")
        if !matches!(self.phn_c, AX | IX)
            || self.pft_r1 & VOWEL != 0
            || quiet(self.phn_r1)
            || feats(self.phn_r2) & VOWEL == 0
        {
            return;
        }
        let next_f2 = self.tbl[table_row(self.phn_r2) as usize * ROW_LEN + 6] as f32;
        self.F2_B_src += SCHWA_ANTICIPATION * (next_f2 - self.F2_B_src);
    }
    fn apply_consonant_rules(&mut self) {
        // VELAR FRONTING
        // k and g before a front vowel close further forward, which sets their burst apart ("key" vs "car")
        // and through an l before one ("clean", "glass")
        if self.velar_fronted()
            && let Some(&(_, df2)) = VELAR_FRONT_F2.iter().find(|v| v.0 == self.phn_c)
        {
            self.F2_A_src += df2;
            self.F2_B_src += df2;
        }
        // BEFORE A FRONT VOWEL: w moves up toward it; a sibilant's F3 (which A3 follows) rises
        if self.pft_r1 & FRONT != 0 {
            if self.phn_c == W {
                self.F2_A_src += 150.0;
                self.F2_B_src += 150.0;
            }
            if self.phn_c == W || self.pft_c & SIBILANT != 0 {
                self.F3_A_src += 175.0;
                self.F3_B_src += 175.0;
            }
        }
        // BEFORE A ROUNDED VOWEL OR W: the lips round through a sibilant, t or d, lowering its F3 (and A3)
        if rounded(self.phn_r1) && (self.pft_c & SIBILANT != 0 || matches!(self.phn_c, T | TT | D))
        {
            self.F3_A_src -= ROUNDED_F3;
            self.F3_B_src -= ROUNDED_F3;
        }
        // NASALS (m, n, ng)
        if self.pft_c & NASAL != 0 {
            // lower F3 after a front vowel (not ng, whose F3 is its pinch)
            if self.phn_c != NG && self.pft_l1 & FRONT != 0 {
                self.F3_A_src -= 100.0;
                self.F3_B_src -= 100.0;
            }
            // widen B1
            self.B1_A_src += 107.0;
            self.B1_B_src += 107.0;
            // quieter after an unstressed vowel, unless the nasal starts the word
            if self.pft_l1 & VOWEL != 0 && !self.pst_l1 && !self.pwi_c {
                self.AV_src -= NASAL_AFTER_UNSTRESSED_DB;
            }
        }
    }
    fn apply_frication_rules(&mut self) {
        // a sibilant next to another fricative keeps its level, so the other doesn't drown it ("thieves fished")
        let sib_cluster = sibilant(self.pft_c) && (self.pft_l1 | self.pft_r1) & FRICATIVE != 0;
        // frication level: not for vowels, stops or affricates (which keep the table's)
        if self.pft_c & (VOWEL | STOP) == 0 {
            if self.pdr_c < eighty_ms && self.pft_l1 & STOP == 0 && !sib_cluster {
                // short fricatives don't reach AF target (less than 80 ms), lower AF
                // after a stop the noise starts at full level
                self.AF_src -= 3.0;
            }
            if self.pft_l1 & VOWEL != 0 && self.pft_r1 & VOWEL != 0 {
                // fricatives are stronger between two vowels
                self.AF_src += 3.0;
            }
        }

        if self.pft_r1 & FRONT != 0 {
            // lower AF if front vowel is next
            self.AF_src -= 3.0;
        }

        if !self.pst_l1 && !self.pst_r1 && self.pft_c & VOWEL == 0 && !sib_cluster {
            // unstressed consonant has lower AF
            self.AF_src -= 3.0;
        }
    }
    fn reduce(&mut self) {
        // move vowel targets toward the neutral vowel (AX) as the vowel gets shorter
        if !reduces(self.phn_c) {
            return;
        }
        [self.F1_A_src, self.F2_A_src, self.F3_A_src] =
            self.reduced([self.F1_A_src, self.F2_A_src, self.F3_A_src], self.pdr_c);
        [self.F1_B_src, self.F2_B_src, self.F3_B_src] =
            self.reduced([self.F1_B_src, self.F2_B_src, self.F3_B_src], self.pdr_c);
    }
    fn reduced(&self, f: [f32; 3], dur: i32) -> [f32; 3] {
        // move F1-F3 of a vowel lasting dur samples toward the neutral vowel's
        let ax_row = AX as usize * ROW_LEN;
        let k = reduce_k(dur as f32 * 1000.0 / m_sr as f32).min(1.0 - self.vowel_min_reduction);
        [0, 1, 2].map(|i| {
            let n = self.tbl[ax_row + 5 + i] as f32;
            n + (f[i] - n) * k
        })
    }
    fn quiet_next_db(&self) -> f32 {
        // how much quieter above F2 the next l, r, w or y is than an open vowel (dB; 0 if none or louder).
        // a vowel gets none: its own formants already quieten the release through the cascade
        if self.pft_r1 & APPROXIMANT == 0 {
            return 0.0;
        }
        let [f1, f2, _] = self.next_vowel_formants();
        (-40.0 * libm::log10f(f1 * f2 / RELEASE_REF)).max(0.0)
    }
    fn next_vowel_formants(&self) -> [f32; 3] {
        // next phone's F1-F3 at its start, reduced for its length like reduce() does a vowel.
        // unlike reduce(), l, r, w and y are reduced too: the release level before them was set by ear that way
        let row = table_row(self.phn_r1) as usize * ROW_LEN;
        let target = [
            self.tbl[row + 5] as f32,
            self.tbl[row + 6] as f32,
            self.tbl[row + 7] as f32,
        ];
        if matches!(self.phn_r1, AX | IX | PAU) || is_plain_vowel(self.phn_r1) {
            return target;
        }
        self.reduced(target, self.pdr_r1)
    }
    fn breathe_next_vowel(&mut self) {
        // h is the next vowel's formants, breathed
        if self.phn_c != HH || self.pft_r1 & VOWEL == 0 {
            return;
        }
        let [f1, f2, f3] = self.next_vowel_formants();
        (self.F1_A_src, self.F2_A_src, self.F3_A_src) = (f1, f2, f3);
        (self.F1_B_src, self.F2_B_src, self.F3_B_src) = (f1, f2, f3);
        self.AH_src = H_DB - asp_front_cut(f1, f2);
    }
    fn load_registers(&mut self) {
        // load for the first time: the formants start on this phone's own targets
        self.counter = 0;
        self.edge = self.start_targets().map(Edge::at);
        // source
        self.NZP_reg_src = self.NZP_A_src;
        self.A2_reg_src = 0.0;
        self.A3_reg_src = 0.0;
        self.A4_reg_src = 0.0;
        self.A5_reg_src = 0.0;
        self.A6_reg_src = 0.0;
        self.A7_reg_src = 0.0;
        self.A8_reg_src = 0.0;
        self.A9_reg_src = 0.0;
        self.A10_reg_src = 0.0;
        self.AB_reg_src = 0.0;
        self.AF_reg_src = 0.0;
        self.AH_reg_src = 0.0;
        self.AV_reg_src = 0.0;
        self.set_targets_to_a();
    }
    // work out the registers for where the phone is now: the amps from the counter, the formants from the path
    fn refresh(&mut self) {
        self.update_amp_registers();
        self.update_registers();
    }
    fn update_registers(&mut self) {
        let now = if self.counter < 0 {
            self.prev_path.at(self.prev_path.len + self.counter)
        } else {
            self.path.at(self.counter)
        };
        [
            self.F1_reg,
            self.F2_reg,
            self.F3_reg,
            self.B1_reg,
            self.B2_reg,
            self.B3_reg,
            self.RD_reg,
            self.vowel_reg,
        ] = now;
    }
    fn start_targets(&self) -> [f32; TRACKS] {
        [
            self.F1_A_src,
            self.F2_A_src,
            self.F3_A_src,
            self.B1_A_src,
            self.B2_A_src,
            self.B3_A_src,
            self.RD_A_src,
            self.vowel_share(),
        ]
    }
    fn end_targets(&self) -> [f32; TRACKS] {
        [
            self.F1_B_src,
            self.F2_B_src,
            self.F3_B_src,
            self.B1_B_src,
            self.B2_B_src,
            self.B3_B_src,
            self.RD_B_src,
            self.vowel_share(),
        ]
    }
    // how much of a vowel this phone is: h and silence take after what they lead to, a phrase-end release after
    // what it ends
    fn vowel_share(&self) -> f32 {
        let share = |features: u32| if features & VOWEL != 0 { 1.0 } else { 0.0 };
        match self.phn_c {
            PAU if quiet(self.phn_r1) => self.edge[VOWEL_SHARE].value,
            PAU | HH => share(self.pft_r1),
            AXP | IXP => share(self.pft_l1),
            _ => share(self.pft_c),
        }
    }
    // the next phone's start targets as far as they are known before it loads: its table row, a vowel reduced as
    // reduce() will. silence holds this phone's end
    fn next_start_targets(&self) -> [f32; TRACKS] {
        if quiet(self.phn_r1) {
            return self.end_targets();
        }
        let row = table_row(self.phn_r1) as usize * ROW_LEN;
        let t = |i: usize| self.tbl[row + i] as f32;
        let mut f = [t(5), t(6), t(7)];
        if reduces(self.phn_r1) {
            f = self.reduced(f, self.pdr_r1);
        }
        let share = if self.pft_r1 & VOWEL != 0 { 1.0 } else { 0.0 };
        [f[0], f[1], f[2], t(8), t(9), t(10), t(2) / 100.0, share]
    }
    // this phone's tracks over what it plays (its own part and the tail the next one carries), from the edge the
    // last one left to its edge with the next. the vowel before k or g can't see past it, so meets its plain locus
    fn build_path(&mut self) {
        let (here, there) = if matches!(self.phn_r1, AXP | IXP) {
            // a phrase-end release is this phone dying away: no place to meet, it eases from here to its own target
            let release = Side {
                class: Class::Vowel,
                loci: None,
            };
            (release, release)
        } else {
            (
                Side {
                    class: class(self.phn_c),
                    loci: _locus::loci(self.phn_c, fronts_velars(self.phn_r1)),
                },
                Side {
                    class: class(self.phn_r1),
                    loci: _locus::loci(self.phn_r1, false),
                },
            )
        };
        let (a, b, next) = (
            self.start_targets(),
            self.end_targets(),
            self.next_start_targets(),
        );
        let right = core::array::from_fn(|k| _locus::boundary(here, there, k, b[k], next[k]));
        let len = self.marker_B + self.marker_BA;
        let glide_at = if self.pft_c & DIPHTHONG != 0 {
            DIPHTHONG_GLIDE_AT
        } else {
            GLIDE_AT
        };
        let mut glide = (glide_at * len as f32) as i32;
        if self.pft_c & VOWEL != 0
            && let Some(ms) = self.vowel_glide_ms
        {
            // hold the first target and glide only at the end, as a held sung diphthong does
            glide = glide.max(len - samples(ms));
        }
        let path = Path::build(len, &self.edge, &right, &a, &b, glide);
        self.prev_path = core::mem::replace(&mut self.path, path);
        self.edge = right;
    }
    fn update_amp_registers(&mut self) {
        let now = self.counter;
        let y = if self.amp_len > 0 {
            lin2smooth(((now - self.amp_start) as f32 / self.amp_len as f32).clamp(0.0, 1.0))
        } else {
            0.0
        };
        self.update_nasal_coupling(y);
        self.update_parallel_amps(y);
        self.update_main_amps(y);
        if self.stop_on && now >= 0 {
            self.shape_stop_amps();
        }
        if self.asp_db > 0.0 && now >= 0 {
            // aspiration fades out under the first voicing pulses
            let k = 1.0 - now as f32 / self.asp_fade.max(1) as f32;
            if k > 0.0 {
                self.AH_reg = self
                    .AH_reg
                    .max(fade(db_gain(self.asp_db), self.master_fade * k));
            }
        }
    }
    fn update_nasal_coupling(&mut self, y: f32) {
        let now = self.counter;
        // the nasal coupling switches with the amplitudes
        self.NZP_reg = self.NZP_reg_src * (1.0 - y) + self.NZP_reg_trg * y;
        // partly nasalize a vowel next to a nasal (the velum lowers before one and is still rising after one),
        // except the diphthongs aw, ay, ow and oy, which sound too nasal with it ("joined")
        if self.pft_c & VOWEL != 0 && self.pft_c & DIPHTHONG == 0 {
            let near = |nasal: bool, d: i32, len: f32| {
                if nasal {
                    NASAL_VOWEL_K * (1.0 - d as f32 / samples(len) as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                }
            };
            let k = near(
                self.pft_r1 & NASAL != 0,
                self.marker_B - now,
                NASAL_ANTIC_MS,
            )
            .max(near(self.pft_l1 & NASAL != 0, now, NASAL_CARRY_MS));
            self.NZP_reg = self.NZP_reg.max(k);
        }
    }
    fn update_parallel_amps(&mut self, y: f32) {
        // update the interpolator for the parallel amps
        self.A2_reg = lerp_gain(self.A2_reg_src, self.A2_reg_trg, y);
        self.A3_reg = lerp_gain(self.A3_reg_src, self.A3_reg_trg, y);
        self.A4_reg = lerp_gain(self.A4_reg_src, self.A4_reg_trg, y);
        self.A5_reg = lerp_gain(self.A5_reg_src, self.A5_reg_trg, y);
        self.A6_reg = lerp_gain(self.A6_reg_src, self.A6_reg_trg, y);
        self.A7_reg = lerp_gain(self.A7_reg_src, self.A7_reg_trg, y);
        self.A8_reg = lerp_gain(self.A8_reg_src, self.A8_reg_trg, y);
        self.A9_reg = lerp_gain(self.A9_reg_src, self.A9_reg_trg, y);
        self.A10_reg = lerp_gain(self.A10_reg_src, self.A10_reg_trg, y);
    }
    fn update_main_amps(&mut self, y: f32) {
        let now = self.counter;
        // update the interpolator for main amps
        self.AB_reg = lerp_gain(self.AB_reg_src, self.AB_reg_trg, y);
        let (mut g_af, mut g_ah, mut g_av) = (1.0, 1.0, 1.0);
        let t = (now - self.dip_mid) as f32 / self.dip_half.max(1) as f32;
        if self.dip_half > 0 && t.abs() < 1.0 {
            let g = libm::exp2f(
                -self.dip_db / (2.0 * DB_PER_HALF) * (1.0 + libm::cosf(core::f32::consts::PI * t)),
            );
            (g_af, g_ah, g_av) = (g, g, g);
        }
        if self.gap > 0 && now >= 0 {
            let k = ((now - self.gap) as f32 / samples(NASAL_GAP_RISE_MS) as f32).clamp(0.0, 1.0);
            (g_af, g_ah) = (k, k);
        }
        if self.asp_db > 0.0 && now < 0 {
            // aspiration rises over 2 ms after the burst
            let rise = ((now - self.asp_start) as f32 / two_ms as f32).min(1.0);
            (g_af, g_ah, g_av) = (0.0, rise, 0.0);
        }
        self.AF_reg = fade(
            lerp_gain(self.AF_reg_src, self.AF_reg_trg, y),
            self.master_fade * g_af,
        );
        self.AH_reg = fade(
            lerp_gain(self.AH_reg_src, self.AH_reg_trg, y),
            self.master_fade * g_ah,
        );

        if self.devoice_len > 0 && now >= 0 {
            g_av *= (1.0 - now as f32 / self.devoice_len as f32).clamp(0.0, 1.0);
        }
        let yv = if self.voice_len > 0 {
            lin2smooth(((now - self.voice_start) as f32 / self.voice_len as f32).clamp(0.0, 1.0))
        } else {
            y
        };
        self.AV_reg = fade(
            lerp_gain(self.AV_reg_src, self.AV_reg_trg, yv),
            self.master_fade * g_av,
        );
    }
    fn shape_stop_amps(&mut self) {
        let now = self.counter;
        // the voice bar fades over the closure and holds through the burst
        let bar = if self.stop_bar {
            let t = (now.min(self.marker_A) as f32 / self.marker_A.max(1) as f32).min(1.0);
            fade(
                self.AV_reg,
                libm::exp2f(-VOICE_BAR_FADE_DB / DB_PER_HALF * t),
            )
        } else {
            0.0
        };
        if now < self.marker_A || self.burst_len == 0 {
            // closure (all of an unreleased stop): the previous phone's sound dies away over 5 ms
            let g = self.master_fade * (1.0 - now as f32 / five_ms as f32).max(0.0);
            self.AF_reg = fade(self.AF_reg_src, g);
            self.AH_reg = fade(self.AH_reg_src, g);
            self.AV_reg = if self.stop_bar {
                bar
            } else {
                fade(self.AV_reg_src, g)
            };
        } else {
            // burst: a sharp onset, then an exponential decay over its length
            let t = (now - self.marker_A) as f32 / self.burst_len.max(1) as f32;
            let g = self.burst_gain * libm::exp2f(-self.burst_decay / DB_PER_HALF * t);
            if self.stop_labial {
                // a lip release: weak noise through the vocal tract, low and falling
                self.AF_reg = 0.0;
                self.AH_reg = fade(
                    db_gain(LABIAL_BURST_AH[(self.pft_c & VOICED != 0) as usize]),
                    self.master_fade * g,
                );
            } else {
                self.AF_reg = fade(self.AF_reg, g);
                self.AH_reg = 0.0;
            }
            // a voiced affricate's frication is voiced; a stop's burst keeps the voice bar
            if !self.stop_affric {
                self.AV_reg = bar;
            }
        }
    }
    fn update_B_to_Next(&mut self) {
        // negative: the last phone's tail plays out under this one
        self.counter = -(self.marker_BA);
        self.set_sources_from_registers();
        self.set_targets_to_a();
    }
    fn set_sources_from_registers(&mut self) {
        // source (A)
        self.NZP_reg_src = self.NZP_reg;
        self.A2_reg_src = self.A2_reg;
        self.A3_reg_src = self.A3_reg;
        self.A4_reg_src = self.A4_reg;
        self.A5_reg_src = self.A5_reg;
        self.A6_reg_src = self.A6_reg;
        self.A7_reg_src = self.A7_reg;
        self.A8_reg_src = self.A8_reg;
        self.A9_reg_src = self.A9_reg;
        self.A10_reg_src = self.A10_reg;
        self.AB_reg_src = self.AB_reg;
        self.AF_reg_src = self.AF_reg;
        self.AH_reg_src = self.AH_reg;
        self.AV_reg_src = self.AV_reg;
    }
    fn set_targets_to_a(&mut self) {
        // target (B)
        self.NZP_reg_trg = self.NZP_A_src;
        self.A2_reg_trg = db_gain(self.A2_src);
        self.A3_reg_trg = db_gain(self.A3_src);
        self.A4_reg_trg = db_gain(self.A4_src);
        self.A5_reg_trg = db_gain(self.A5_src);
        self.A6_reg_trg = db_gain(self.A6_src);
        self.A7_reg_trg = db_gain(self.A7_src);
        self.A8_reg_trg = db_gain(self.A8_src);
        self.A9_reg_trg = db_gain(self.A9_src);
        self.A10_reg_trg = db_gain(self.A10_src);
        self.AB_reg_trg = db_gain(self.AB_src);
        self.AF_reg_trg = db_gain(self.AF_src);
        self.AH_reg_trg = db_gain(self.AH_src);
        self.AV_reg_trg = db_gain(self.AV_src);
    }
    pub fn load(
        &mut self,
        phone: u8,
        dur_ms: i32,
        stressed: bool,
        seg: usize,
        word_start: bool,
    ) -> bool {
        // seg: the segment's stream index, reported back by position()
        // the registers as the last phone left them, for what reads them below
        self.refresh();
        self.advance(phone, dur_ms, stressed, seg, word_start);
        if self.is_ready() {
            self.reset_phone_state();
            self.set_formant_targets();
            let stop_asp = self.set_duration_markers();
            self.set_exit_markers();
            if self.stop_on {
                self.carry_stop_aspiration(stop_asp);
            }
            self.build_path();
            self.seg_start = self.counter;
            self.set_amp_len();
            self.amp_start = 0;
            self.voice_len = 0;
            self.set_dips();
            self.set_fricative_edges();
            self.start_carried_aspiration();
        }
        self.phn_r2 = SIL;
        self.is_ready()
    }
    // play the phones loaded from here on this many times faster than their lengths: their transitions, bursts and
    // fades shrink along with them
    pub fn set_speed(&mut self, speed: f32) {
        self.speed_next = speed;
    }
    // the same for the phones that play already
    pub fn change_speed(&mut self, speed: f32) {
        (self.speed_c, self.speed_r1, self.speed_next) = (speed, speed, speed);
    }
    // how long ms of a phone loaded next will last
    pub fn real_ms(&self, ms: f32) -> f32 {
        ms / self.speed_next
    }
    // the phone after the one the next load brings, so its rules can see past it; that load forgets it
    pub fn look_ahead(&mut self, phone: u8) {
        self.phn_r2 = phone;
    }
    // a k or g here closes forward: before a front vowel, or before an l and then one
    fn velar_fronted(&self) -> bool {
        fronts_velars(self.phn_r1) || (self.phn_r1 == L && fronts_velars(self.phn_r2))
    }
    fn reset_phone_state(&mut self) {
        // aspiration left by a voiceless stop plays in this phone's carried-over region
        self.asp_db = self.asp_db_next;
        self.asp_seg = self.asp_seg_next;
        self.asp_db_next = 0.0;
        self.after_stop = self.after_stop_next;
        self.after_stop_next = false;
        self.stop_on = false;
        self.stop_labial = false;
    }
    fn set_formant_targets(&mut self) {
        // save the previous phone's end targets before fetch replaces them
        let prev_f = [self.F1_B_src, self.F2_B_src, self.F3_B_src];
        let prev_rd = self.RD_B_src;
        let (prev_b, prev_av) = ([self.B1_B_src, self.B2_B_src, self.B3_B_src], self.AV_src);

        self.fetch();

        // do formant target re-adjustments before doing anything else
        self.ftar();

        // short vowels fall short of their targets
        self.reduce();

        if self.pft_c & VOWEL != 0 && !self.pst_c {
            self.RD_A_src += UNSTRESSED_RD;
            self.RD_B_src += UNSTRESSED_RD;
        }

        // h takes the next vowel's formants
        self.breathe_next_vowel();

        // the phrase-end release is the last phone's voice dying away, so it keeps that voice's Rd
        if matches!(self.phn_c, AXP | IXP) {
            (self.RD_A_src, self.RD_B_src) = (prev_rd, prev_rd);
            // at the end of a phrase an r or a nasal keeps its tongue in place while the voice dies away
            if matches!(self.phn_l1, R | RX | ER | AXR) || self.pft_l1 & NASAL != 0 {
                [self.F1_A_src, self.F2_A_src, self.F3_A_src] = prev_f;
                [self.F1_B_src, self.F2_B_src, self.F3_B_src] = prev_f;
            }
            // and a nasal its velum, damping and level
            if self.pft_l1 & NASAL != 0 {
                [self.B1_A_src, self.B2_A_src, self.B3_A_src] = prev_b;
                [self.B1_B_src, self.B2_B_src, self.B3_B_src] = prev_b;
                self.AV_src = prev_av;
            }
        }
    }
    fn set_duration_markers(&mut self) -> i32 {
        // get duration markers so slopes can be calculated
        // (returns the aspiration a stop carries into the next phone, in samples)
        let mut stop_asp = 0;
        if self.phn_c == PAU {
            // pause plays out its whole duration
            self.marker_A = self.pdr_c.min(twenty_ms);
            self.marker_B = self.pdr_c;
        } else if self.pft_c & (STOP | AFFRICATE) == 0 {
            // not plosive nor affricate
            self.set_non_plosive_markers();
        } else {
            // plosive or affricate: closure, then burst or frication;
            // a voiceless stop's aspiration is carried into the next phone
            stop_asp = self.set_stop_markers();
        }
        stop_asp
    }
    fn set_non_plosive_markers(&mut self) {
        if self.pft_c & NASAL != 0 {
            // nasal: its own part starts at once, the murmur holds
            self.marker_A = 0;
        } else if self.pft_c & (VOWEL | APPROXIMANT) == 0 {
            // fricative transition
            if self.pft_r1 & (NASAL | APPROXIMANT) != 0 {
                // shorter before a sonorant consonant
                self.marker_A = twenty_ms;
            } else if self.pft_c & SIBILANT != 0 {
                // length sibilant a bit
                self.marker_A = sixty_ms;
            } else {
                self.marker_A = forty_ms;
            }
        } else if self.pft_c & VOWEL != 0 {
            self.marker_A = fifty_ms;
        } else {
            // l, r, w and y: the formant table's share
            self.marker_A = share_of(self.pdr_c, self.C_A_src);
        }
        self.marker_B = share_of(self.pdr_c, 100 - self.C_B_src);
        // the two parts are rounded down one by one, which can leave a sample out
        self.lost += self.pdr_c - self.marker_B - share_of(self.pdr_c, self.C_B_src);
    }
    fn set_stop_markers(&mut self) -> i32 {
        // returns the aspiration carried into the next phone, in samples
        let stop = stop_timeline(
            self.phn_c,
            self.pdr_c,
            self.phn_l1,
            self.phn_r1,
            self.pst_r1,
            self.pwi_c,
            self.pwi_r1,
        );
        self.lost += self.pdr_c - (stop.closure + stop.burst + stop.asp);
        self.marker_A = stop.closure;
        self.marker_B = stop.closure + stop.burst;
        self.burst_len = stop.burst;
        self.stop_on = true;
        self.stop_bar = self.pft_c & VOICED != 0 && self.pft_l1 & VOICED != 0;
        self.stop_affric = self.pft_c & AFFRICATE != 0;
        self.stop_labial = !self.stop_affric && stop_place(self.phn_c) == 0;
        self.burst_decay = if self.stop_affric {
            AFFRIC_DECAY_DB
        } else {
            BURST_DECAY_DB
        };
        let unstressed = self.pft_r1 & VOWEL != 0 && !self.pst_r1;
        let sibilant = (self.pft_l1 | self.pft_r1) & SIBILANT != 0;
        // a voiced stop or a t before a liquid or glide keeps its release ("gloves", "bridge", "tree")
        let follow = if (self.pft_c & VOICED != 0 || matches!(self.phn_c, T | TT))
            && self.pft_r1 & VOWEL == 0
        {
            0.0
        } else {
            -RELEASE_FOLLOW * self.quiet_next_db()
        };
        let gain_db = if self.stop_affric {
            0.0
        } else {
            BURST_GAIN_DB
                + if unstressed { BURST_UNSTRESSED_DB } else { 0.0 }
                + if sibilant { BURST_SIBILANT_DB } else { 0.0 }
                + follow
        };
        self.burst_gain = libm::exp2f(gain_db / DB_PER_HALF);
        self.after_stop_next = stop.burst > 0;
        stop.asp
    }
    fn set_exit_markers(&mut self) {
        if self.is_first {
            self.marker_BA = share_of(self.pdr_c, self.C_B_src);
            self.is_first = false;
            self.load_registers();
        } else {
            self.update_B_to_Next();
            self.marker_BA = share_of(self.pdr_c, self.C_B_src);
        }
        let exit_floor = samples(VOWEL_EXIT_MS).min((VOWEL_EXIT_SHARE * self.pdr_c as f32) as i32);
        if self.pft_c & VOWEL != 0 && self.marker_BA < exit_floor {
            // a vowel with a small tail share still carries a tail into the next phone
            self.marker_B -= exit_floor - self.marker_BA;
            self.marker_BA = exit_floor;
        }
        if self.pft_c & VOWEL != 0 && self.marker_BA > samples(VOWEL_EXIT_MS) {
            // a long vowel's tail keeps the same length
            self.marker_B += self.marker_BA - samples(VOWEL_EXIT_MS);
            self.marker_BA = samples(VOWEL_EXIT_MS);
        }
        if self.phn_c == PAU {
            // no transition carried into the next phone, so the pause keeps its length
            self.marker_BA = 0;
        }
    }
    fn carry_stop_aspiration(&mut self, stop_asp: i32) {
        self.marker_BA = stop_asp;
        if stop_asp > 0 {
            let mut level = ASP_DB;
            // softer before a front, close vowel, or one quiet above F2
            let front = if self.pft_r1 & VOWEL != 0 {
                let [f1, f2, _] = self.next_vowel_formants();
                asp_front_cut(f1, f2)
            } else {
                0.0
            };
            level -= front.max(if self.phn_c == T && self.pft_r1 & VOWEL == 0 {
                0.0
            } else {
                ASP_FOLLOW * self.quiet_next_db()
            });
            if schwa_t(self.phn_c, self.pwi_c, self.phn_r1, self.pst_r1) {
                level -= SCHWA_T_ASP_DB;
            }
            self.asp_db_next = level.max(1.0);
            self.asp_seg_next = self.seg_c;
        }
    }
    fn set_amp_len(&mut self) {
        // sources switch quickly at obstruent edges; formants keep their own transition
        self.amp_len = if obstruent(self.pft_c) || obstruent(self.pft_l1) {
            self.marker_A.min(fifteen_ms)
        } else {
            self.marker_A
        };
        if self.after_stop {
            // voicing builds up quickly after a release
            self.amp_len = self.amp_len.min(samples(VOICE_ONSET_MS));
        }
        if self.pft_c & NASAL != 0 || self.pft_l1 & NASAL != 0 {
            // a nasal's closure and release are quick
            self.amp_len = samples(NASAL_EDGE_MS);
        }
        if self.phn_c == HH || self.phn_l1 == HH {
            self.amp_len = samples(H_EDGE_MS);
        }
    }
    fn set_dips(&mut self) {
        // a dip in the sources between two fricatives, two nasals, or vowels across a word boundary
        self.dip_half = 0;
        // h is breath noise too: without the dip a fricative runs into it as one hiss
        if hiss(self.phn_c) && self.pft_l1 & FRICATIVE != 0 && self.phn_c != self.phn_l1 {
            self.dip_mid = self.amp_len / 2;
            self.dip_half = samples(FRIC_DIP_MS / 2.0).min(self.dip_mid - self.counter);
            self.dip_db = FRIC_DIP_DB;
        }
        if self.pft_c & NASAL != 0 && self.pft_l1 & NASAL != 0 && self.phn_c != self.phn_l1 {
            // centred on the join, or starting at this phone's first sample when less of the last one carries over
            let half = samples(NASAL_DIP_MS / 2.0);
            self.dip_mid = (self.counter + half).max(0);
            self.dip_half = half;
            self.dip_db = NASAL_DIP_DB;
        }
        if self.word_catch
            && self.pft_c & VOWEL != 0
            && self.pwi_c
            && self.pft_l1 & VOWEL != 0
            && !quiet(self.phn_l1)
            && !is_plain_vowel(self.phn_c)
            && (self.pst_c || !matches!(self.phn_l1, AXR | ER))
        {
            self.dip_mid = 0;
            self.dip_half = samples(GLOTTAL_DIP_MS / 2.0).min(-self.counter);
            self.dip_db = if self.pst_c {
                GLOTTAL_DIP_DB
            } else {
                GLOTTAL_DIP_UNSTRESSED_DB
            };
        }
    }
    fn set_fricative_edges(&mut self) {
        // a word-final voiced fricative before a voiceless obstruent devoices ("thieves fished")
        self.devoice_len = if self.pft_c & FRICATIVE != 0
            && self.pft_c & VOICED != 0
            && self.pwi_r1
            && self.pft_r1 & VOICED == 0
            && self.pft_r1 & (FRICATIVE | STOP) != 0
        {
            self.pdr_c
        } else {
            0
        };
        self.gap = if self.pft_l1 & NASAL != 0
            && self.pft_c & FRICATIVE != 0
            && self.pft_c & VOICED == 0
        {
            samples(NASAL_GAP_MS)
        } else {
            0
        };
        if (self.pft_c & FRICATIVE != 0 && sonorant(self.pft_l1))
            || (self.pft_l1 & FRICATIVE != 0 && sonorant(self.pft_c))
        {
            // a fricative fades in and out across its boundary, as far as the carried-over region allows
            let half = samples(FRIC_FADE_MS / 2.0);
            self.amp_start = (-half).max(self.counter);
            self.amp_len = half - self.amp_start;
            let hv = samples(VOICE_SWITCH_MS / 2.0);
            self.voice_start = (-hv).max(self.counter);
            self.voice_len = hv - self.voice_start;
        } else if (self.pft_c & FRICATIVE != 0 && quiet(self.phn_l1))
            || (self.pft_l1 & FRICATIVE != 0 && quiet(self.phn_c))
        {
            // out of and into silence, fricative noise rises and falls slowly
            self.amp_len = samples(FRIC_SILENCE_MS);
        }
    }
    fn start_carried_aspiration(&mut self) {
        if self.asp_db > 0.0 {
            // aspiration: no voicing or frication until this phone's own part starts
            self.AF_reg_src = 0.0;
            self.AV_reg_src = 0.0;
            self.AH_reg_src = db_gain(self.asp_db);
            self.asp_start = self.counter;
            self.seg_start = 0;
        }
        self.asp_fade = samples(ASP_OVERLAP_MS);
        if self.asp_db > 0.0 && matches!(self.phn_c, L | R) && !self.pwi_c {
            let span = (LIQUID_DEVOICE * self.marker_B as f32) as i32;
            if span > 0 {
                self.voice_start = 0;
                self.voice_len = span;
                self.asp_fade = span.max(self.asp_fade);
            }
        }
    }
    pub fn segment(&self) -> usize {
        // the aspiration still belongs to the stop
        if self.asp_db > 0.0 && self.counter < 0 {
            self.asp_seg
        } else {
            self.seg_c
        }
    }
    pub fn position(&self) -> (usize, f32) {
        // the playing segment and how far through it we are (0..1)
        // the aspiration still belongs to the stop
        if self.asp_db > 0.0 && self.counter < 0 {
            return (self.asp_seg, 1.0);
        }
        let len = self.marker_B - self.seg_start;
        let frac = if len > 0 {
            (self.counter - self.seg_start) as f32 / len as f32
        } else {
            1.0
        };
        (self.seg_c, frac.clamp(0.0, 1.0))
    }
    // the control steps this sample takes
    fn clock_steps(&mut self) -> i32 {
        self.steps_due += self.speed_c;
        let steps = self.steps_due as i32;
        self.steps_due -= steps as f32;
        steps
    }
    fn step(&mut self, frame: bool) {
        // the registers are only worked out for a frame, or for an event that reads them
        let steps = self.clock_steps();
        self.counter += steps;
        if frame {
            self.update_amp_registers();
        }
        if self.counter >= 0 && self.counter < self.marker_A {
            // the glottalizer lowers the voicing into a voiceless phone
            if self.pft_c & VOICED == 0 && self.GL_V > 0.75 {
                self.GL_V -= glot_time * steps as f32;
            }
        } else if self.counter > self.marker_A && self.counter < self.marker_B {
            // and brings it back in a voiced one
            if self.pft_c & VOICED != 0 && self.GL_V < 1.0 {
                self.GL_V = (self.GL_V + glot_time * steps as f32).min(1.0);
            }
            if !matches!(self.phn_c, AXP | IXP) && self.master_fade < 1.0 {
                self.master_fade = (self.master_fade + optime * steps as f32).min(1.0);
            }
        }
        if matches!(self.phn_c, AXP | IXP) {
            // the phrase-end release dies away by the end of its part: the pause after it moves the formants
            // to the next phrase, and breath still sounding would ring through them
            let left = (self.marker_B - self.counter) as f32 * end_time;
            self.master_fade = self.master_fade.min(left.clamp(0.0, 1.0));
        }
        if frame {
            self.update_registers();
        }
        self.update_lip_hold(steps);
    }
    pub fn wants_frame(&self) -> bool {
        self.vtm_eng.wants_frame()
    }
    pub fn sample(&mut self, f0: f32) -> f32 {
        self.sample_fed(f0, Outside::default())
    }
    pub fn sample_fed(&mut self, f0: f32, outside: Outside) -> f32 {
        let frame = self.vtm_eng.wants_frame();
        self.step(frame);
        if frame {
            self.set_vtm_inputs(f0);
        }
        self.vtm_eng.step(outside)
    }
    fn update_lip_hold(&mut self, steps: i32) {
        // a lip release: low and falling whatever the vowel
        let ramp = samples(LIP_RAMP_MS);
        let lips = self.stop_on
            && self.stop_labial
            && self.burst_len > 0
            && self.counter >= self.marker_A - ramp;
        if !lips && self.lip_hold == 0.0 {
            return;
        }
        let change = if lips { steps } else { -steps };
        self.lip_hold = (self.lip_hold + change as f32 / ramp as f32).clamp(0.0, 1.0);
    }
    // whisper: the voicing's breath through the tract; a voiced closure stays silent rather than hiss
    fn whisper_breath(&self, av: f32) -> f32 {
        if !self.whisper || (self.stop_on && self.stop_bar && self.counter >= 0) {
            return 0.0;
        }
        let cut = asp_front_cut(self.F1_reg, self.F2_reg);
        // no floor: an r or a vowel's onset sits under aspiration's 0 dB, yet is heard like its voicing
        av * libm::powf(0.5, (WHISPER_BELOW_DB + cut) / DB_PER_HALF)
    }
    fn set_vtm_inputs(&mut self, f0: f32) {
        let av = fade(self.AV_reg, self.GL_V);
        let breath_ah = self.whisper_breath(av);

        // aspiration: the open glottis damps F1 and F2, less so as voicing takes over
        let damp = if self.asp_db <= 0.0 {
            0.0
        } else if self.counter < 0 {
            1.0
        } else {
            (1.0 - self.counter as f32 / self.asp_fade.max(1) as f32).max(0.0)
        };
        let damp = if breath_ah > 0.0 { 1.0 } else { damp };

        // as the voice dies away at a phrase end it gets breathier and laxer
        let breath = if matches!(self.phn_c, AXP | IXP) {
            ((self.counter - self.seg_start) as f32 / samples(BREATH_RAMP_MS) as f32)
                .clamp(0.0, 1.0)
        } else {
            0.0
        };
        let bar =
            if self.stop_on && self.stop_bar && self.counter >= 0 && self.counter < self.marker_A {
                (self.counter as f32 / ten_ms as f32).min(1.0)
            } else {
                0.0
            };

        let neutral_f2 = self.tbl[AX as usize * ROW_LEN + 6] as f32;
        let (f1, f2) = relaxed(
            self.F1_reg,
            self.F2_reg,
            neutral_f2,
            self.voice().lax,
            self.vowel_reg,
        );

        self.vtm_eng.F0 = f0;
        self.vtm_eng.F1 = f1;
        self.vtm_eng.B1 = self.B1_reg + damp * ASP_B1_WIDEN;
        self.vtm_eng.B2 = self.B2_reg + damp * ASP_B2_WIDEN + self.lip_hold * LABIAL_BURST_WIDEN;
        self.vtm_eng.B3 = self.B3_reg + self.lip_hold * LABIAL_BURST_WIDEN;
        if self.pft_c & VOWEL != 0 {
            self.vtm_eng.B1 *= self.vowel_bw_scale;
            self.vtm_eng.B2 *= self.vowel_bw_scale;
            self.vtm_eng.B3 *= self.vowel_bw_scale;
            self.vtm_eng.B2 = self.vtm_eng.B2.max(self.vowel_min_b2);
        }
        self.vtm_eng.F2 = f2 + self.lip_hold * (f2.min(LABIAL_BURST_F2) - f2);
        self.vtm_eng.F3 =
            self.F3_reg + self.lip_hold * (self.F3_reg.min(LABIAL_BURST_F3) - self.F3_reg);
        self.vtm_eng.RD = self.RD_reg + BREATH_END_RD * breath + VOICE_BAR_RD * bar;
        self.vtm_eng.BR = BREATH_DB + BREATH_END_DB * breath;
        self.vtm_eng.NC = self.NZP_reg;
        self.vtm_eng.A2 = self.A2_reg;
        self.vtm_eng.A3 = self.A3_reg;
        self.vtm_eng.A4 = self.A4_reg;
        self.vtm_eng.A5 = self.A5_reg;
        self.vtm_eng.A6 = self.A6_reg;
        self.vtm_eng.A7 = self.A7_reg;
        self.vtm_eng.A8 = self.A8_reg;
        self.vtm_eng.A9 = self.A9_reg;
        self.vtm_eng.A10 = self.A10_reg;
        self.vtm_eng.AB = self.AB_reg;
        self.vtm_eng.AF = self.AF_reg;
        self.vtm_eng.AH = self.AH_reg.max(breath_ah);
        self.vtm_eng.AV = if self.whisper { 0.0 } else { av };
    }
}

#[cfg(test)]
mod tests {
    use super::samples as ms;
    use super::*;

    // convert a register's gain back to dB for the checks
    fn db(g: f32) -> f32 {
        if g <= 0.0 {
            0.0
        } else {
            G_MAX + DB_PER_HALF * g.log2()
        }
    }

    // one sample at 120 Hz, then the registers and the synthesizer's inputs worked out for it, for the checks to
    // read (the engine only works them out once a frame)
    fn play(e: &mut engine) -> f32 {
        let y = e.sample(120.0);
        e.refresh();
        e.set_vtm_inputs(120.0);
        y
    }

    // an engine whose long vowels keep their table targets: the formant rules are checked against the table
    fn on_table() -> engine {
        let mut e = engine::new();
        e.vowel_min_reduction = 0.0;
        e
    }

    // render phones (id, ms, stressed) as segments 0, 1, ... and pass the engine and each sample to `each`
    fn drive(phones: &[(u8, i32, bool)], each: impl FnMut(&engine, f32)) {
        drive_on(on_table(), phones, each);
    }

    // the same on a given engine
    fn drive_on(mut e: engine, phones: &[(u8, i32, bool)], mut each: impl FnMut(&engine, f32)) {
        for (seg, &(p, d, st)) in phones.iter().enumerate() {
            if e.load(p, d, st, seg, true) {
                while e.is_running() {
                    let y = play(&mut e);
                    each(&e, y);
                }
            }
        }
    }

    // render phones (id, ms, stressed) up to phone `at` and return the engine as that one loads
    fn loaded(phones: &[(u8, i32, bool)], at: u8) -> engine {
        let mut e = on_table();
        for &(p, d, st) in phones {
            if e.load(p, d, st, 0, true) {
                if e.phn_c == at {
                    break;
                }
                while e.is_running() {
                    play(&mut e);
                }
            }
        }
        e
    }

    // render phones (id, ms) the way lib.rs drives the engine
    fn render(phones: &[(u8, i32)]) -> Vec<f32> {
        let mut e = on_table();
        let mut out: Vec<f32> = Vec::new();
        for &(p, d) in phones {
            if e.load(p, d, true, 0, true) {
                while e.is_running() {
                    out.push(play(&mut e));
                }
            }
        }
        let mut first = true;
        while e.is_not_last() {
            let ready = if first {
                first = false;
                e.load(48, 100, false, 0, true)
            } else {
                e.load(0, 50, false, 0, true)
            };
            if ready {
                while e.is_running() {
                    out.push(play(&mut e));
                }
            }
        }
        out
    }

    // formant targets (F1-F3 at A) of phone p lasting d ms, between two AA's
    fn targets_for(p: u8, d: i32) -> [f32; 3] {
        let e = loaded(&[(1, 150, true), (p, d, true), (1, 150, true)], p);
        [e.F1_A_src, e.F2_A_src, e.F3_A_src]
    }

    #[test]
    fn a_lax_voice_closes_open_vowels_and_centers_the_tongue() {
        let (f1, f2) = relaxed(750.0, 1160.0, 1450.0, 100.0, 1.0);
        assert!(
            (f1 - 435.0).abs() < 0.1 && (f2 - 1276.0).abs() < 0.1,
            "{} {}",
            f1,
            f2
        );
        // a vowel with a shut mouth already doesn't open
        let (f1, f2) = relaxed(280.0, 2300.0, 1450.0, 100.0, 1.0);
        assert!(f1 == 280.0 && f2 < 2300.0, "{} {}", f1, f2);
    }

    #[test]
    fn a_consonant_or_a_voice_that_is_not_lax_stays_put() {
        assert_eq!(relaxed(500.0, 1900.0, 1450.0, 100.0, 0.0), (500.0, 1900.0));
        assert_eq!(relaxed(750.0, 1160.0, 1450.0, 0.0, 1.0), (750.0, 1160.0));
    }

    #[test]
    fn a_faster_clock_moves_the_formants_through_the_same_track() {
        // F2 at each step of "t ay": twice the speed passes the same values at the same steps, in half the samples
        let track = |speed: f32| {
            let mut e = engine::new();
            e.set_speed(speed);
            let mut f2: Vec<(u8, i32, f32)> = Vec::new();
            for (p, ms) in [(PAU, 80), (T, 100), (AY, 160), (PAU, 100), (SIL, 50)] {
                if !e.load(p, ms, true, 0, true) {
                    continue;
                }
                while e.is_running() {
                    let frame = e.wants_frame();
                    e.sample(120.0);
                    if frame {
                        f2.push((e.phn_c, e.counter, e.F2_reg));
                    }
                }
            }
            f2
        };
        let (normal, fast) = (track(1.0), track(2.0));
        assert!((normal.len() as f32 / fast.len() as f32 - 2.0).abs() < 0.05);
        for &(phone, at, f2) in fast.iter().filter(|x| x.0 == AY) {
            let near = normal
                .iter()
                .filter(|x| x.0 == phone)
                .min_by_key(|x| (x.1 - at).abs())
                .unwrap();
            assert!(
                (near.2 - f2).abs() < 40.0,
                "F2 {} at step {}, {} at normal speed",
                f2,
                at,
                near.2
            );
        }
    }

    #[test]
    fn reduce_k_grows() {
        assert!((reduce_k(60.0) - 0.632).abs() < 0.001);
        assert!((reduce_k(90.0) - 0.777).abs() < 0.001);
        assert!((reduce_k(195.0) - 0.961).abs() < 0.001);
        assert!(reduce_k(50.0) < reduce_k(51.0));
    }

    #[test]
    fn long_vowel_keeps_target() {
        let long = targets_for(1, 1000);
        let norm = targets_for(1, 150);
        for k in 0..3 {
            assert!(
                (norm[k] - long[k]).abs() <= 0.05 * long[k],
                "F{} {} vs {}",
                k + 1,
                norm[k],
                long[k]
            );
        }
    }

    #[test]
    fn short_vowel_moves_to_neutral() {
        let long = targets_for(21, 1000);
        let short = targets_for(21, 50);
        let n_f2 = formant_tbl[AX as usize * ROW_LEN + 6] as f32;
        assert!(
            short[1] < long[1] && short[1] > n_f2,
            "IY F2 {} not between {} and {}",
            short[1],
            n_f2,
            long[1]
        );
    }

    #[test]
    fn position_advances() {
        // the reported segment follows the loaded order, and each runs to its end
        let mut e = engine::new();
        let mut seen: Vec<(usize, f32)> = Vec::new();
        for &(p, d, seg) in &[
            (1u8, 150, 7usize),
            (21, 150, 8),
            (1, 150, 9),
            (48, 100, 10),
            (0, 50, 11),
        ] {
            if e.load(p, d, false, seg, true) {
                while e.is_running() {
                    play(&mut e);
                    seen.push(e.position());
                }
            }
        }
        let mut order: Vec<usize> = seen.iter().map(|x| x.0).collect();
        order.dedup();
        assert_eq!(order, vec![7, 8, 9, 10]);
        for w in seen.windows(2) {
            if w[0].0 == w[1].0 {
                assert!(w[1].1 >= w[0].1);
            } else {
                assert!(w[0].1 >= 0.95, "seg {} ended at {}", w[0].0, w[0].1);
            }
        }
    }

    #[test]
    fn faders_scale_linear_gain() {
        // a fader of 0.5 halves the gain (-6 dB), it does not halve the dB value
        let fade_db = |a, m| db(fade(db_gain(a), m));
        assert!((fade_db(60.0, 0.5) - 54.0).abs() < 0.01);
        assert!((fade_db(60.0, 1.0) - 60.0).abs() < 0.01);
        assert_eq!(fade_db(60.0, 0.0), 0.0);
        assert_eq!(fade_db(0.0, 0.5), 0.0);
        assert_eq!(fade_db(3.0, 0.01), 0.0);
    }

    #[test]
    fn amp_ramp_is_linear_in_gain() {
        // halfway from silence to 60 dB is half the gain (54 dB), not 30 dB
        let lerp_db_gain = |a, b, y| db(lerp_gain(db_gain(a), db_gain(b), y));
        assert!((lerp_db_gain(0.0, 60.0, 0.5) - 54.0).abs() < 0.01);
        assert_eq!(lerp_db_gain(0.0, 60.0, 0.0), 0.0);
        assert!((lerp_db_gain(0.0, 60.0, 1.0) - 60.0).abs() < 0.01);
        assert!((lerp_db_gain(50.0, 50.0, 0.3) - 50.0).abs() < 0.01);
    }

    #[test]
    fn pause_first_is_finite() {
        // a pause as the very first phone has no formants to hold yet
        let out = render(&[(PAU, 50), (1, 150)]);
        assert!(out.iter().all(|x| x.is_finite()));
    }

    #[test]
    fn pause_plays_its_duration() {
        let plain = render(&[(1, 150), (1, 150)]);
        let paused = render(&[(1, 150), (PAU, 300), (1, 150)]);
        let diff = paused.len() as i64 - plain.len() as i64;
        assert!(
            (diff - ms(300.0) as i64).abs() <= ms(25.0) as i64,
            "pause added {} samples",
            diff
        );

        // the pause is a run of silence
        let mut run = 0;
        let mut best = 0;
        for x in &paused {
            if x.abs() < 1e-3 {
                run += 1;
                if run > best {
                    best = run;
                }
            } else {
                run = 0;
            }
        }
        assert!(best >= ms(250.0), "longest silent run {} samples", best);
    }

    #[test]
    fn stop_timeline_fits() {
        for &p in &[31u8, 36, 23] {
            for &d in &[60.0, 88.0, 101.0, 103.0, 150.0] {
                let pdr = ms(d);
                let t = stop_timeline(p, pdr, 1, 1, true, true, false);
                assert!(
                    (t.closure + t.burst + t.asp - pdr).abs() <= 1,
                    "{} at {} ms: {:?}",
                    p,
                    d,
                    t
                );
                assert!(
                    t.closure >= min_closure,
                    "{} at {} ms: closure {}",
                    p,
                    d,
                    t.closure
                );
            }
        }
        // too short for the full release: burst and aspiration shrink together
        let short = stop_timeline(23, ms(60.0), 1, 1, true, true, false);
        let full = stop_timeline(23, ms(150.0), 1, 1, true, true, false);
        assert!(short.burst < full.burst && short.asp < full.asp);
        assert!(
            (short.burst as f32 / short.asp as f32 - full.burst as f32 / full.asp as f32).abs()
                < 0.02
        );
    }

    #[test]
    fn pp_tt_kk_have_no_aspiration() {
        // long enough for the whole release
        for (plain, english) in [(PP, P), (TT, T), (KK, K)] {
            let t = |p: u8| stop_timeline(p, ms(150.0), A, A, true, true, false);
            assert_eq!(
                (t(plain).asp, t(plain).burst),
                (0, t(english).burst),
                "stop {}",
                plain
            );
            assert!(t(english).asp > 0);
        }
    }

    #[test]
    fn a_spanish_vowel_keeps_its_quality_when_short() {
        // between two h's, which leave a vowel's targets alone
        let targets = |p: u8, d: i32| {
            let e = loaded(&[(HH, 80, true), (p, d, true), (HH, 80, true)], p);
            [e.F1_A_src, e.F2_A_src, e.F3_A_src]
        };
        for v in [A, E, I, O, U] {
            assert_eq!(targets(v, 50), targets(v, 400), "vowel {}", v);
            // and so does the edge the sound before it aims for
            let edge = |d: i32| {
                let phones = [
                    (PAU, 50, false),
                    (M, 80, false),
                    (v, d, true),
                    (HH, 80, true),
                ];
                loaded(&phones, M).next_start_targets()
            };
            assert_eq!(edge(50), edge(400), "into vowel {}", v);
        }
        assert_ne!(targets(EH, 50), targets(EH, 400));
    }

    #[test]
    fn a_spanish_word_after_a_vowel_starts_without_a_catch() {
        let dip = |v: u8| {
            loaded(
                &[
                    (PAU, 50, false),
                    (A, 150, true),
                    (v, 151, true),
                    (SIL, 50, false),
                ],
                v,
            )
            .dip_half
        };
        assert_eq!(dip(E), 0);
        assert!(dip(EH) > 0);
    }

    #[test]
    fn aspiration_by_context() {
        let pdr = ms(101.0);
        let t = |prev: u8, next: u8, stressed: bool, w: bool| {
            stop_timeline(36, pdr, prev, next, stressed, w, false)
        };
        let base = t(1, 1, true, true);
        assert!((base.asp - ms(55.0)).abs() <= 1);
        assert_eq!(t(34, 1, true, false).asp, 0, "after s in the word");
        assert_eq!(t(35, 1, true, false).asp, 0, "after sh in the word");
        assert!(
            (t(34, 1, true, true).asp - ms(55.0)).abs() <= 1,
            "after s across a word start"
        );
        assert!(
            (t(1, 1, false, true).asp - ms(33.0)).abs() <= 1,
            "before an unstressed vowel"
        );
        assert!(
            (t(3, 6, false, false).asp - ms(33.0 * SCHWA_T_ASP)).abs() <= 1,
            "inside a word before a schwa"
        );
        assert!(
            (t(1, 6, false, true).asp - ms(33.0)).abs() <= 1,
            "starting a word before a schwa"
        );
        assert!(
            (t(1, 24, true, true).asp - ms(55.0 * ASP_BEFORE_SONORANT)).abs() <= 1,
            "before l"
        );
        assert_eq!(t(1, 34, true, true).asp, 0, "before s");
        assert_eq!(t(1, 48, false, true).asp, 0, "phrase-final");
        for &n in &[36u8, 27] {
            let s = t(1, n, true, true);
            // unreleased, and its closure merges with the next one
            assert_eq!(
                (s.closure, s.burst, s.asp),
                ((pdr as f32 * UNRELEASED_SHARE) as i32, 0, 0),
                "unreleased before {}",
                n
            );
        }
        // a word-final t before a consonant is unreleased ("not that"), but not before a vowel or at a phrase end
        let unreleased = (pdr as f32 * UNRELEASED_SHARE) as i32;
        assert_eq!(
            stop_timeline(36, pdr, 1, 12, true, false, true).burst,
            0,
            "not that"
        );
        assert_eq!(
            stop_timeline(36, pdr, 1, 12, true, false, true).closure,
            unreleased
        );
        assert!(
            stop_timeline(36, pdr, 1, 1, true, false, true).burst > 0,
            "before a vowel"
        );
        assert!(
            stop_timeline(36, pdr, 1, 49, false, false, true).burst > 0,
            "phrase-final"
        );
        // a lip stop, k or g before a word starting with th or dh is released without aspiration;
        // t and d are unreleased
        let keep_the = stop_timeline(31, pdr, 21, 12, true, false, true);
        assert!(
            keep_the.burst > 0 && keep_the.asp == 0,
            "keep the: {:?}",
            keep_the
        );
        let take_thick = stop_timeline(23, pdr, 15, 37, true, false, true);
        assert!(
            take_thick.burst > 0 && take_thick.asp == 0,
            "take thick: {:?}",
            take_thick
        );
        assert_eq!(
            stop_timeline(11, pdr, 1, 37, true, false, true).burst,
            0,
            "had thick"
        );
        // k and g keep that burst before a word starting with a nasal, not inside a word or before another stop
        let unique_new = stop_timeline(23, pdr, 21, 27, true, false, true);
        assert!(
            unique_new.burst > 0 && unique_new.asp == 0,
            "unique New: {:?}",
            unique_new
        );
        assert_eq!(
            stop_timeline(23, pdr, 2, 27, false, false, false).burst,
            0,
            "acne"
        );
        assert_eq!(
            stop_timeline(23, pdr, 21, 36, true, false, true).burst,
            0,
            "unique town"
        );
        assert!(
            stop_timeline(31, pdr, 21, 34, true, false, true).burst > 0,
            "keep sitting"
        );
        assert!(
            stop_timeline(31, pdr, 21, 12, true, false, false).burst > 0,
            "inside a word"
        );
        // a shorter aspiration gives its time to the closure: the stop keeps its length
        for &(prev, next, st, w) in &[
            (34u8, 1u8, true, false),
            (35, 1, true, false),
            (1, 1, false, true),
            (1, 24, true, true),
            (1, 34, true, true),
            (1, 48, false, true),
        ] {
            let s = t(prev, next, st, w);
            assert_eq!(s.closure, base.closure + base.asp - s.asp);
        }
    }

    #[test]
    fn back_vowels_keep_their_f2_before_a_velar() {
        let f2 = |v: u8, c: u8| {
            loaded(
                &[
                    (PAU, 50, false),
                    (18, 80, false),
                    (v, 200, true),
                    (c, 80, false),
                    (6, 100, false),
                ],
                v,
            )
            .F2_B_src
        };
        assert!(
            (f2(1, 23) - f2(1, 18)).abs() < 1.0,
            "aa ends at F2 {} before k, {} before h",
            f2(1, 23),
            f2(1, 18)
        );
        assert!(
            f2(21, 23) > f2(21, 18) + 10.0,
            "iy ends at F2 {} before k, {} before h",
            f2(21, 23),
            f2(21, 18)
        );
    }

    #[test]
    fn a_voiced_stop_keeps_its_release_before_a_liquid() {
        let gain = |s: u8, n: u8| {
            loaded(
                &[
                    (PAU, 50, false),
                    (6, 100, false),
                    (s, 80, false),
                    (n, 200, true),
                    (6, 100, false),
                ],
                s,
            )
            .burst_gain
        };
        assert!(
            (gain(17, 24) - gain(17, 1)).abs() < 1e-4,
            "g: {} before l, {} before aa",
            gain(17, 24),
            gain(17, 1)
        );
        assert!(
            gain(23, 24) < gain(23, 1) * 0.9,
            "k: {} before l, {} before aa",
            gain(23, 24),
            gain(23, 1)
        );
    }

    #[test]
    fn f2_falls_toward_a_lip_consonant() {
        for p in [9u8, 31, 26] {
            let f2 = &_locus::loci(p, false).unwrap()[_locus::F2];
            for v in [900.0, 1250.0, 2300.0] {
                assert!(
                    _locus::edge_value(f2, v) < v,
                    "phone {} next to F2 {}",
                    p,
                    v
                );
            }
        }
    }

    // per-sample (phone, counter, AF, AH, AV, reported position) while rendering (phone, ms, seg)
    fn trace_regs(
        phones: &[(u8, i32, usize)],
    ) -> (
        Vec<(u8, i32, f32, f32, f32, (usize, f32))>,
        Vec<(i32, i32, f32)>,
    ) {
        trace_regs_st(phones, &[])
    }

    // as trace_regs, with the segments listed in `unstressed` loaded unstressed
    fn trace_regs_st(
        phones: &[(u8, i32, usize)],
        unstressed: &[usize],
    ) -> (
        Vec<(u8, i32, f32, f32, f32, (usize, f32))>,
        Vec<(i32, i32, f32)>,
    ) {
        let mut e = on_table();
        let mut out = Vec::new();
        let mut marks = Vec::new(); // (marker_A, marker_B, AF_src) of each phone
        for &(p, d, seg) in phones {
            if e.load(p, d, !unstressed.contains(&seg), seg, true) {
                marks.push((e.marker_A, e.marker_B, e.AF_src));
                while e.is_running() {
                    let pos = e.position();
                    play(&mut e);
                    out.push((
                        e.phn_c,
                        e.counter,
                        db(e.AF_reg),
                        db(e.AH_reg),
                        db(e.AV_reg),
                        pos,
                    ));
                }
            }
        }
        (out, marks)
    }

    #[test]
    fn burst_onset_is_sharp() {
        let (out, marks) = trace_regs(&[
            (PAU, 50, 0),
            (1, 150, 1),
            (36, 101, 2),
            (1, 150, 3),
            (48, 100, 4),
            (0, 50, 5),
        ]);
        let (a, b, level) = marks[2];
        let t: Vec<_> = out.iter().filter(|x| x.0 == 36 && x.1 >= 0).collect();
        for x in t.iter().filter(|x| x.1 < a) {
            assert_eq!(x.2, 0.0, "AF in the closure at {}", x.1);
        }
        let first = t.iter().find(|x| x.1 == a).unwrap();
        let level = level + BURST_GAIN_DB;
        assert!(
            (first.2 - level).abs() < 0.5,
            "burst starts at {} not {}",
            first.2,
            level
        );
        let last = t.iter().find(|x| x.1 == b).unwrap();
        assert!(
            (last.2 - (level - BURST_DECAY_DB)).abs() < 0.5,
            "burst ends at {} not {}",
            last.2,
            level - BURST_DECAY_DB
        );
    }

    #[test]
    fn aspiration_reports_stop_segment() {
        let (out, _) = trace_regs(&[
            (PAU, 50, 0),
            (1, 150, 1),
            (36, 101, 2),
            (1, 150, 3),
            (48, 100, 4),
            (0, 50, 5),
        ]);
        let asp: Vec<_> = out
            .iter()
            .filter(|x| x.0 == 1 && x.1 < 0 && x.5.0 != 1)
            .collect();
        assert!(
            asp.len() as i32 >= ms(50.0),
            "aspiration {} samples",
            asp.len()
        );
        for x in &asp {
            assert_eq!(x.5, (2, 1.0), "aspiration reports {:?}", x.5);
            assert_eq!(x.4, 0.0, "voicing during aspiration");
        }
        assert!(
            asp.iter().skip(ms(2.0) as usize).all(|x| x.3 > 0.0),
            "aspiration is silent"
        );
        let first = out.iter().find(|x| x.5.0 == 3).unwrap();
        assert_eq!(first.5.1, 0.0, "vowel starts at frac {}", first.5.1);
    }

    #[test]
    fn voicing_onset_overlaps_aspiration() {
        // aspiration fades out under the first voicing pulses, and voicing builds up over them
        let (out, _) = trace_regs(&[
            (PAU, 50, 0),
            (1, 150, 1),
            (36, 101, 2),
            (1, 150, 3),
            (48, 100, 4),
            (0, 50, 5),
        ]);
        let v: Vec<_> = out.iter().filter(|x| x.5.0 == 3).collect();
        let at = |m: f32| v.iter().find(|x| x.1 == ms(m)).unwrap();
        assert!(at(10.0).3 > 0.0, "aspiration gone 10 ms into voicing");
        assert!(
            at(VOICE_ONSET_MS + 2.0).4 > at(2.0).4 + 3.0,
            "voicing at full level within 2 ms"
        );
    }

    #[test]
    fn voiced_closure_is_quiet() {
        for &(prev, bar) in &[(1u8, true), (34u8, false)] {
            let (out, marks) = trace_regs(&[
                (PAU, 50, 0),
                (prev, 150, 1),
                (11, 80, 2),
                (1, 150, 3),
                (48, 100, 4),
                (0, 50, 5),
            ]);
            let (a, b, _) = marks[2];
            let cl: Vec<_> = out
                .iter()
                .filter(|x| x.0 == 11 && x.1 >= ms(5.0) && x.1 < a)
                .collect();
            assert!(cl.len() as i32 > ms(40.0), "closure {} samples", cl.len());
            for x in &cl {
                assert_eq!(x.2, 0.0, "AF in the closure after {}", prev);
            }
            let (first, last) = (cl.first().unwrap().4, cl.last().unwrap().4);
            if bar {
                // a voice bar after a vowel, fading over the closure
                assert!(
                    first > 0.0 && last > 0.0 && first - last > 4.0,
                    "voice bar {} -> {}",
                    first,
                    last
                );
            } else {
                assert!(
                    cl.iter().all(|x| x.4 == 0.0),
                    "voicing in the closure after {}",
                    prev
                );
            }
            // a burst, then voicing builds up in the vowel
            assert!(
                out.iter()
                    .any(|x| x.0 == 11 && x.1 >= a && x.1 <= b && x.2 > 0.0),
                "no burst after {}",
                prev
            );
            let v: Vec<_> = out.iter().filter(|x| x.5.0 == 3).collect();
            let full = v.iter().find(|x| x.1 == ms(40.0)).unwrap().4;
            let at = v
                .iter()
                .find(|x| x.1 == ms(VOICE_ONSET_MS + 2.0))
                .unwrap()
                .4;
            assert!(
                full - at < 3.0,
                "voicing {} at onset+12 ms vs {} later",
                at,
                full
            );
        }
    }

    #[test]
    fn formants_start_and_stop_moving_gently() {
        // a formant that starts or stops at full speed in one sample clicks (worst on the big F3 sweeps around an r),
        // so its speed may change only a little from one sample to the next
        for seq in [
            [(4u8, 132), (33, 122)],
            [(1, 150), (32, 90)],
            [(14, 140), (36, 100)],
        ] {
            let (mut last, mut speed, mut worst) = (None::<[f32; 3]>, [0.0f32; 3], 0.0f32);
            let phones: Vec<_> = [(PAU, 50)]
                .iter()
                .chain(seq.iter())
                .chain([(1, 150), (48, 100), (0, 50)].iter())
                .map(|&(p, d)| (p, d, true))
                .collect();
            drive(&phones, |e, _| {
                let f = [e.F1_reg, e.F2_reg, e.F3_reg];
                if let Some(l) = last {
                    for k in 0..3 {
                        let s = f[k] - l[k];
                        worst = worst.max((s - speed[k]).abs());
                        speed[k] = s;
                    }
                }
                last = Some(f);
            });
            assert!(
                worst < 0.1,
                "{:?}: a formant's speed changes {} Hz per sample in one sample",
                seq,
                worst
            );
        }
    }

    #[test]
    fn formants_do_not_jump_at_a_lip_release() {
        // a formant step in one sample clicks the resonator, so the lip release's low F2 and F3 come and go
        // smoothly, even far from the stop's own (b after ay and before r)
        for &(prev, stop, next) in &[(8u8, 9u8, 32u8), (21, 9, 21), (8, 31, 32), (26, 9, 24)] {
            let (mut f2, mut f3, mut worst) = (None::<f32>, 0.0f32, 0.0f32);
            drive(
                &[
                    (PAU, 50, true),
                    (prev, 120, true),
                    (stop, 90, true),
                    (next, 150, true),
                    (48, 100, true),
                    (0, 50, true),
                ],
                |e, _| {
                    let (a, b) = (e.vtm_eng.F2, e.vtm_eng.F3);
                    if let Some(last) = f2 {
                        worst = worst.max((a - last).abs()).max((b - f3).abs());
                    }
                    (f2, f3) = (Some(a), b);
                },
            );
            assert!(
                worst < 50.0,
                "{}-{}-{}: F2/F3 jump {} Hz in one sample",
                prev,
                stop,
                next,
                worst
            );
        }
    }

    #[test]
    fn a_lip_release_has_no_compact_peak() {
        let mut widest = 0.0f32;
        drive(
            &[
                (PAU, 50, true),
                (21, 120, true),
                (31, 90, true),
                (19, 150, true),
                (48, 100, true),
                (0, 50, true),
            ],
            |e, _| {
                widest = widest.max(e.vtm_eng.B3 - e.B3_reg);
            },
        );
        assert!(
            (widest - LABIAL_BURST_WIDEN).abs() < 1.0,
            "B3 widened by {} Hz at most",
            widest
        );
    }

    #[test]
    fn voice_bar_is_muffled() {
        // the voice's Rd rises by VOICE_BAR_RD in a voiced closure and is back to the stop's own at the burst
        let mut rd = Vec::new();
        drive(
            &[
                (PAU, 50, true),
                (1, 150, true),
                (11, 80, true),
                (1, 150, true),
                (48, 100, true),
                (0, 50, true),
            ],
            |e, _| {
                if e.phn_c == 11 && e.counter >= 0 {
                    rd.push((e.counter, e.marker_A, e.vtm_eng.RD - e.RD_reg));
                }
            },
        );
        let at = |c: i32| rd.iter().find(|x| x.0 == c).unwrap();
        assert!(
            (at(ms(15.0)).2 - VOICE_BAR_RD).abs() < 1e-4,
            "Rd +{} 15 ms into the closure",
            at(ms(15.0)).2
        );
        let burst = at(ms(15.0)).1;
        assert_eq!(at(burst).2, 0.0, "Rd still raised at the burst");
    }

    #[test]
    fn affricate_has_closure_then_frication() {
        for &(p, d, fric) in &[(10u8, 100, 55.0), (22u8, 90, 40.0)] {
            // released even before a nasal, with no aspiration
            for &next in &[1u8, 27] {
                let t = stop_timeline(p, ms(d as f32), 1, next, true, true, false);
                assert!(
                    (t.burst - ms(fric)).abs() <= 1
                        && t.asp == 0
                        && t.closure + t.burst == ms(d as f32),
                    "{} before {}: {:?}",
                    p,
                    next,
                    t
                );
            }
            let (out, marks) = trace_regs(&[
                (PAU, 50, 0),
                (1, 150, 1),
                (p, d, 2),
                (1, 150, 3),
                (48, 100, 4),
                (0, 50, 5),
            ]);
            let (a, b, _) = marks[2];
            let seg: Vec<_> = out.iter().filter(|x| x.0 == p && x.1 >= 0).collect();
            assert!(
                seg.iter().filter(|x| x.1 < a).all(|x| x.2 == 0.0),
                "frication in the closure of {}",
                p
            );
            assert!(
                seg.iter()
                    .filter(|x| x.1 >= a && x.1 <= b)
                    .all(|x| x.2 > 0.0),
                "frication gaps in {}",
                p
            );
        }
    }

    #[test]
    fn nasal_is_softer_after_unstressed_vowel() {
        // AA-N-AA: the N's voicing drops NASAL_AFTER_UNSTRESSED_DB after an unstressed AA,
        // unless the N starts a word ("the moon")
        let av = |stressed: bool, word_start: bool| {
            let mut e = engine::new();
            let mut v = 0.0;
            for &(p, d, st, w) in &[
                (PAU, 50, true, true),
                (1, 150, stressed, true),
                (27, 100, true, word_start),
                (1, 150, true, false),
                (48, 100, true, true),
                (0, 50, true, true),
            ] {
                if e.load(p, d, st, 0, w) {
                    while e.is_running() {
                        play(&mut e);
                        if e.phn_c == 27 && e.counter == ms(50.0) {
                            v = db(e.AV_reg);
                        }
                    }
                }
            }
            v
        };
        let (st, un) = (av(true, false), av(false, false));
        assert!(
            (st - un - NASAL_AFTER_UNSTRESSED_DB).abs() < 0.5,
            "after stressed {} unstressed {}",
            st,
            un
        );
        let (st, un) = (av(true, true), av(false, true));
        assert!(
            (st - un).abs() < 0.5,
            "a word's first nasal: after stressed {} unstressed {}",
            st,
            un
        );
    }

    #[test]
    fn burst_is_softer_before_unstressed_vowel() {
        let onset = |unstressed: &[usize]| {
            let (out, marks) = trace_regs_st(
                &[
                    (PAU, 50, 0),
                    (1, 150, 1),
                    (36, 101, 2),
                    (6, 80, 3),
                    (48, 100, 4),
                    (0, 50, 5),
                ],
                unstressed,
            );
            let a = marks[2].0;
            out.iter().find(|x| x.0 == 36 && x.1 == a).unwrap().2
        };
        let (st, un) = (onset(&[]), onset(&[3]));
        assert!(
            (st - un + BURST_UNSTRESSED_DB).abs() < 0.5,
            "stressed {} unstressed {}",
            st,
            un
        );
    }

    // AF at the burst onset of the T in phones (T at segment 2)
    fn t_burst_af(phones: &[(u8, i32, usize)]) -> f32 {
        let (out, marks) = trace_regs(phones);
        let a = marks[2].0;
        out.iter().find(|x| x.0 == 36 && x.1 == a).unwrap().2
    }

    #[test]
    fn burst_is_softer_next_to_sibilant() {
        let tail = [(48u8, 100, 4usize), (0, 50, 5)];
        let with = |a: u8, b: u8| -> Vec<(u8, i32, usize)> {
            [(PAU, 50, 0), (a, 150, 1), (36, 101, 2), (b, 150, 3)]
                .iter()
                .chain(tail.iter())
                .cloned()
                .collect()
        };
        let plain = t_burst_af(&with(1, 1));
        let after = t_burst_af(&with(34, 1));
        let before = t_burst_af(&with(1, 34));
        assert!(
            (plain - after + BURST_SIBILANT_DB).abs() < 0.5,
            "after s: {} vs {}",
            after,
            plain
        );
        // before s: no aspiration either way, the burst only drops by the sibilant cut
        assert!(
            (plain - before + BURST_SIBILANT_DB).abs() < 0.5,
            "before s: {} vs {}",
            before,
            plain
        );
    }

    #[test]
    fn fricative_ramps_are_centered() {
        // frication fades in across the vowel-to-fricative boundary and out across the fricative-to-vowel one,
        // each over FRIC_FADE_MS
        for &(f, entry, exit) in &[
            (34u8, FRIC_FADE_MS, FRIC_FADE_MS),
            (16, FRIC_FADE_MS, FRIC_FADE_MS),
        ] {
            let (out, _) = trace_regs(&[
                (PAU, 50, 0),
                (1, 150, 1),
                (f, 150, 2),
                (1, 150, 3),
                (48, 100, 4),
                (0, 50, 5),
            ]);
            let (half, half_out) = (ms(entry / 2.0), ms(exit / 2.0));
            let af = |p: u8, c: i32| out.iter().find(|x| x.0 == p && x.1 == c).unwrap().2;
            let full = af(f, half + ms(10.0));
            assert_eq!(
                af(f, -half - ms(2.0)),
                0.0,
                "{}: frication before the ramp",
                f
            );
            // the level is in dB, so a quiet fricative only clears 0 dB a few ms into the smooth ramp
            assert!(
                af(f, -half + ms(5.0)) > 0.0,
                "{}: frication not started {} ms before the boundary",
                f,
                entry / 2.0 - 5.0
            );
            let mid = af(f, 0);
            assert!(
                mid > 0.0 && mid < full - 3.0,
                "{}: frication at the boundary {} (full {})",
                f,
                mid,
                full
            );
            assert!(
                (af(f, half) - full).abs() < 0.5,
                "{}: frication not full {} ms after the boundary",
                f,
                entry / 2.0
            );
            assert!(
                (af(1, -half_out - ms(2.0)) - full).abs() < 0.5,
                "{}: frication fades before the exit ramp",
                f
            );
            let out_mid = af(1, 0);
            assert!(
                out_mid > 0.0 && out_mid < full - 3.0,
                "{}: frication at the exit boundary {}",
                f,
                out_mid
            );
            // the voicing holds until just before each boundary and switches within VOICE_SWITCH_MS
            let av = |p: u8, c: i32| {
                out.iter()
                    .filter(|x| x.0 == p && x.1 == c)
                    .last()
                    .unwrap()
                    .4
            };
            let sw = ms(VOICE_SWITCH_MS);
            assert_eq!(
                av(f, -sw),
                av(f, -half - ms(2.0)),
                "{}: voicing fades before the switch",
                f
            );
            assert_eq!(
                av(f, sw),
                0.0,
                "{}: voicing {} ms into the fricative",
                f,
                VOICE_SWITCH_MS
            );
            assert_eq!(
                av(1, -sw),
                0.0,
                "{}: voicing before the switch into the vowel",
                f
            );
            assert_eq!(
                af(1, half_out + ms(1.0)),
                0.0,
                "{}: frication after the exit ramp",
                f
            );
        }
    }

    #[test]
    fn different_fricatives_dip_between() {
        // S-SH dips at the switch so the two don't run into one hiss; S-S runs on as one.
        // measure the dip against the frication either side, which glides from one fricative's level to the other's
        for &(b, dips) in &[(35u8, true), (34, false)] {
            let (out, _) = trace_regs(&[
                (PAU, 50, 0),
                (1, 150, 1),
                (34, 120, 2),
                (b, 120, 3),
                (1, 150, 4),
                (48, 100, 5),
                (0, 50, 6),
            ]);
            let k = (0..out.len())
                .filter(|&i| out[i].5.0 == 3 && out[i].1 < ms(30.0))
                .min_by(|&i, &j| out[i].2.partial_cmp(&out[j].2).unwrap())
                .unwrap();
            let w = ms(20.0) as usize;
            let (dip, before, after) = (out[k].2, out[k - w].2, out[k + w].2);
            let around = (before + after) / 2.0;
            if dips {
                // FRIC_DIP_DB below the glide, and a dip: well below both sides
                assert!(
                    dip < around - FRIC_DIP_DB + 1.0 && dip < before.min(after) - FRIC_DIP_DB / 2.0,
                    "S-SH dips to {} ({} before, {} after)",
                    dip,
                    before,
                    after
                );
            } else {
                assert!(dip > around - 0.5, "S-S dips to {} ({})", dip, around);
            }
        }
    }

    #[test]
    fn sibilant_next_to_a_fricative_keeps_its_level() {
        // a short z after an unstressed vowel takes the short and unstressed cuts before m,
        // not before f ("thieves fished")
        let af = |r: u8| {
            loaded(
                &[
                    (PAU, 50, false),
                    (6, 100, false),
                    (43, 70, false),
                    (r, 70, false),
                    (1, 150, true),
                ],
                43,
            )
            .AF_src
        };
        assert_eq!(
            af(16) - af(26),
            6.0,
            "z before f {} dB, before m {} dB",
            af(16),
            af(26)
        );
    }

    #[test]
    fn word_final_voiced_fricative_devoices_before_a_voiceless_one() {
        // IY-Z | F-AA ("these fish"): the z's voice fades out across it; before a vowel, or inside a word, it keeps it
        let av = |next: u8, next_word: bool| {
            let mut e = engine::new();
            let mut v = 0.0;
            for &(p, d, w) in &[
                (PAU, 50, true),
                (21, 150, true),
                (43, 90, false),
                (next, 100, next_word),
                (1, 150, false),
                (48, 100, true),
                (0, 50, true),
            ] {
                if e.load(p, d, true, 0, w) {
                    while e.is_running() {
                        play(&mut e);
                        if e.phn_c == 43 && e.counter == ms(55.0) {
                            v = db(e.AV_reg);
                        }
                    }
                }
            }
            v
        };
        let (devoiced, in_word, vowel) = (av(16, true), av(16, false), av(1, true));
        assert!(
            devoiced < in_word - 6.0,
            "z before a word's f: voice {} dB, inside a word {} dB",
            devoiced,
            in_word
        );
        assert!(
            (vowel - in_word).abs() < 3.0,
            "z before a vowel {} dB, inside a word {} dB",
            vowel,
            in_word
        );
    }

    #[test]
    fn different_nasals_dip_between() {
        // N-M dips NASAL_DIP_DB at the switch so the two don't run together into one hum; N-N runs on as one
        for &(b, dips) in &[(26u8, true), (27, false)] {
            let (out, _) = trace_regs(&[
                (PAU, 50, 0),
                (1, 150, 1),
                (27, 100, 2),
                (b, 100, 3),
                (1, 150, 4),
                (48, 100, 5),
                (0, 50, 6),
            ]);
            let low = out
                .iter()
                .filter(|x| x.5.0 == 3 && x.1 < ms(40.0))
                .map(|x| x.4)
                .fold(f32::MAX, f32::min);
            let full = out
                .iter()
                .find(|x| x.5.0 == 3 && x.1 == ms(60.0))
                .unwrap()
                .4;
            if dips {
                assert!(
                    (full - low - NASAL_DIP_DB).abs() < 1.0,
                    "N-M dips to {} from {}",
                    low,
                    full
                );
            } else {
                assert!(full - low < 0.5, "N-N dips to {} from {}", low, full);
            }
        }
    }

    #[test]
    fn voiceless_fricative_after_nasal_starts_closed() {
        // AA-N-S-AA: no noise for the first NASAL_GAP_MS of the S, then it comes in; AA-N-Z-AA runs straight on
        for &(f, closed) in &[(34u8, true), (43, false)] {
            let (out, _) = trace_regs(&[
                (PAU, 50, 0),
                (1, 150, 1),
                (27, 100, 2),
                (f, 150, 3),
                (1, 150, 4),
                (48, 100, 5),
                (0, 50, 6),
            ]);
            let af = |c: i32| out.iter().find(|x| x.0 == f && x.1 == c).unwrap().2;
            let gap = ms(NASAL_GAP_MS);
            if closed {
                for c in 0..gap {
                    assert_eq!(
                        af(c),
                        0.0,
                        "noise {} ms into the closure",
                        c as f32 / ms(1.0) as f32
                    );
                }
                assert!(af(gap + ms(3.0)) > 0.0, "no noise after the closure");
                // and it rises over NASAL_GAP_RISE_MS, not at once: 5 ms in it is still well under full
                let (early, full) = (af(gap + ms(5.0)), af(gap + ms(NASAL_GAP_RISE_MS + 5.0)));
                assert!(
                    early < full - 6.0,
                    "noise at {} 5 ms after the closure, {} once risen",
                    early,
                    full
                );
            } else {
                assert!(af(gap / 2) > 0.0, "N-Z has a closure");
            }
        }
    }

    #[test]
    fn unreleased_stop_stays_silent() {
        // AA-K-T-AA: no frication anywhere in the K or in the T's closure
        let (out, marks) = trace_regs(&[
            (PAU, 50, 0),
            (1, 150, 1),
            (23, 103, 2),
            (36, 101, 3),
            (1, 150, 4),
            (48, 100, 5),
            (0, 50, 6),
        ]);
        let t_closure = marks[3].0;
        for x in out
            .iter()
            .filter(|x| (x.0 == 23 && x.1 >= 0) || (x.0 == 36 && x.1 >= 0 && x.1 < t_closure))
        {
            assert_eq!(x.2, 0.0, "AF {} in phone {} at {}", x.2, x.0, x.1);
        }
    }

    // mean power (dB) of x around f (+-100 Hz), Hann-windowed
    fn band_db(x: &[f32], f: f32) -> f32 {
        let n = x.len();
        let mut sum = 0.0f64;
        let mut k = 0;
        let mut g = f - 100.0;
        while g <= f + 100.0 {
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for (i, v) in x.iter().enumerate() {
                let w = 0.5 - 0.5 * (2.0 * PI64 * i as f64 / n as f64).cos();
                let ph = 2.0 * PI64 * g as f64 * i as f64 / m_sr as f64;
                re += *v as f64 * w * ph.cos();
                im -= *v as f64 * w * ph.sin();
            }
            sum += re * re + im * im;
            k += 1;
            g += 10.0;
        }
        (10.0 * (sum / k as f64).log10()) as f32
    }
    const PI64: f64 = std::f64::consts::PI;

    #[test]
    fn nasal_murmur_keeps_its_upper_formants() {
        // AA-M-AA: the murmur's F2 region is not buried under a doubled low resonance
        let mut m: Vec<f32> = Vec::new();
        drive(
            &[
                (PAU, 50, true),
                (1, 150, true),
                (26, 120, true),
                (1, 150, true),
                (48, 100, true),
                (0, 50, true),
            ],
            |e, y| {
                if e.phn_c == 26 && e.counter >= ms(40.0) && e.counter < ms(100.0) {
                    m.push(y);
                }
            },
        );
        let low = band_db(&m, 250.0);
        let f2 = band_db(&m, 1100.0);
        assert!(
            f2 - low > -35.0,
            "murmur F2 region {} dB under its low peak",
            low - f2
        );
    }

    #[test]
    fn a_consonant_before_a_pause_sees_the_silent_row() {
        // not row PAU, which is past the end of the table
        let e = loaded(&[(PAU, 100, true), (34, 80, false), (PAU, 100, true)], 34);
        assert_eq!(
            e.next_vowel_formants(),
            [
                formant_tbl[5] as f32,
                formant_tbl[6] as f32,
                formant_tbl[7] as f32
            ]
        );
    }

    #[test]
    fn a_nasal_after_a_pause_keeps_its_entry_glide() {
        // the pause takes the n's start, so the n is on its own F2 from the start
        let mut at_35ms = None;
        drive(
            &[
                (PAU, 100, true),
                (27, 100, true),
                (2, 150, true),
                (48, 100, true),
                (0, 50, true),
            ],
            |e, _| {
                if e.phn_c == 27 && e.counter == samples(35.0) {
                    at_35ms = Some((e.F2_reg, e.F2_A_src));
                }
            },
        );
        let (f2, target) = at_35ms.unwrap();
        assert!(
            (f2 - target).abs() < 1.0,
            "n's F2 {} by 35 ms, target {}",
            f2,
            target
        );
    }

    #[test]
    fn a_held_vowel_glides_only_at_its_end() {
        // a long ay with the glide capped: on its first target through the middle, on its second at the end
        let mut e = engine::new();
        e.vowel_glide_ms = Some(150.0);
        let mut f2: Vec<(i32, f32, f32, f32)> = Vec::new(); // (counter, F2, first target, second target)
        let mut tail_end = 0.0; // F2 at the end of the tail the pause carries
        for (seg, &(p, d)) in [(PAU, 50), (AY, 800), (PAU, 100), (SIL, 50)]
            .iter()
            .enumerate()
        {
            if e.load(p, d, true, seg, true) {
                while e.is_running() {
                    play(&mut e);
                    if e.phn_c == AY {
                        f2.push((e.counter, e.F2_reg, e.F2_A_src, e.F2_B_src));
                    }
                    if e.phn_c == PAU && e.counter <= 0 {
                        tail_end = e.F2_reg;
                    }
                }
            }
        }
        let mid = f2[f2.len() / 2];
        let second = f2[f2.len() - 1].3;
        assert!(
            (mid.1 - mid.2).abs() < 20.0,
            "F2 {} in the middle, first target {}",
            mid.1,
            mid.2
        );
        assert!(
            (tail_end - second).abs() < 20.0,
            "F2 {} at the end, second target {}",
            tail_end,
            second
        );
    }

    #[test]
    fn vowel_bandwidths_follow_their_scale() {
        // the bandwidths the tract gets in the middle of a held aa
        let mid_bw = |scale: f32| {
            let mut e = engine::new();
            e.vowel_bw_scale = scale;
            let mut bw: Vec<[f32; 3]> = Vec::new();
            for (seg, &(p, d)) in [(PAU, 50), (AA, 400), (PAU, 100), (SIL, 50)]
                .iter()
                .enumerate()
            {
                if e.load(p, d, true, seg, true) {
                    while e.is_running() {
                        play(&mut e);
                        if e.phn_c == AA {
                            bw.push([e.vtm_eng.B1, e.vtm_eng.B2, e.vtm_eng.B3]);
                        }
                    }
                }
            }
            bw[bw.len() / 2]
        };
        let (plain, wide) = (mid_bw(1.0), mid_bw(1.3));
        for k in 0..3 {
            assert!(
                (wide[k] / plain[k] - 1.3).abs() < 0.01,
                "B{} {} against {}",
                k + 1,
                wide[k],
                plain[k]
            );
        }
    }

    #[test]
    fn a_vowels_f2_bandwidth_keeps_to_its_floor() {
        // the F2 bandwidth the tract gets in the middle of a held vowel
        let mid_b2 = |v: u8, floor: f32| {
            let mut e = engine::new();
            e.vowel_glide_ms = Some(150.0);
            e.vowel_min_b2 = floor;
            let mut b2: Vec<f32> = Vec::new();
            for (seg, &(p, d)) in [(PAU, 50), (v, 800), (PAU, 100), (SIL, 50)]
                .iter()
                .enumerate()
            {
                if e.load(p, d, true, seg, true) {
                    while e.is_running() {
                        play(&mut e);
                        if e.phn_c == v {
                            b2.push(e.vtm_eng.B2);
                        }
                    }
                }
            }
            b2[b2.len() / 2]
        };
        // ao's first target is narrow, so it rises to the floor; ae's is wider and keeps its own
        assert!(
            mid_b2(AO, 0.0) < 100.0 && (mid_b2(AO, 130.0) - 130.0).abs() < 0.01,
            "ao {}",
            mid_b2(AO, 130.0)
        );
        assert_eq!(mid_b2(AE, 130.0), mid_b2(AE, 0.0));
    }

    #[test]
    fn a_long_vowel_still_moves_its_floor_toward_ax() {
        // a long aa's targets with a floor of a quarter: a quarter of the way to ax's, where without one it keeps its own
        let targets = |floor: f32| {
            let mut e = engine::new();
            e.vowel_min_reduction = floor;
            let mut f = [0.0f32; 3];
            for (seg, &(p, d)) in [(PAU, 50), (AA, 1000), (PAU, 100), (SIL, 50)]
                .iter()
                .enumerate()
            {
                if e.load(p, d, true, seg, true) && e.phn_c == AA {
                    f = [e.F1_A_src, e.F2_A_src, e.F3_A_src];
                }
            }
            f
        };
        let ax = |i: usize| formant_tbl[AX as usize * ROW_LEN + 5 + i] as f32;
        let (own, floored) = (targets(0.0), targets(0.25));
        for i in 0..3 {
            let want = own[i] + 0.25 * (ax(i) - own[i]);
            assert!(
                (floored[i] - want).abs() < 2.0,
                "F{} {} for {}",
                i + 1,
                floored[i],
                want
            );
        }
    }

    #[test]
    fn diphthongs_stay_oral_next_to_a_nasal() {
        // the most nasal coupling a vowel gets while it plays before an N: some for AA, none for OY ("joined")
        let most = |v: u8| {
            let mut k = 0.0f32;
            drive(
                &[
                    (PAU, 50, true),
                    (22, 80, true),
                    (v, 250, true),
                    (27, 100, true),
                    (48, 100, true),
                    (0, 50, true),
                ],
                |e, _| {
                    if e.phn_c == v {
                        k = k.max(e.vtm_eng.NC);
                    }
                },
            );
            k
        };
        assert!(most(1) > NASAL_VOWEL_K / 2.0, "AA before N: {}", most(1));
        assert_eq!(most(30), 0.0, "OY before N");
    }

    #[test]
    fn nasal_edges_are_fast() {
        // AA-M-AA: the nasal coupling and the voicing level switch within NASAL_EDGE_MS of each boundary
        let mut tr: Vec<(u8, i32, f32, f32)> = Vec::new(); // (phone, counter, coupling, AV)
        let mut f1: Vec<(u8, i32, f32, f32)> = Vec::new(); // (phone, counter, F1, the phone's F1 target)
        drive(
            &[
                (PAU, 50, true),
                (1, 150, true),
                (26, 120, true),
                (1, 150, true),
                (48, 100, true),
                (0, 50, true),
            ],
            |e, _| {
                tr.push((e.phn_c, e.counter, e.vtm_eng.NC, db(e.AV_reg)));
                f1.push((e.phn_c, e.counter, e.F1_reg, e.F1_A_src));
            },
        );
        let at = |p: u8, c: i32| *tr.iter().find(|x| x.0 == p && x.1 == c).unwrap();
        let edge = ms(NASAL_EDGE_MS);
        assert!(
            at(26, edge).2 > 0.99,
            "coupling {} at {} ms into the nasal",
            at(26, edge).2,
            NASAL_EDGE_MS
        );
        // the vowel after the nasal: the later of the two AA samples at each counter value
        let at_v = |c: i32| *tr.iter().filter(|x| x.0 == 1 && x.1 == c).last().unwrap();
        assert!(
            at_v(edge).2 <= NASAL_VOWEL_K,
            "coupling {} at {} ms into the vowel",
            at_v(edge).2,
            NASAL_EDGE_MS
        );
        assert!(
            at_v(ms(NASAL_CARRY_MS)).2 < 0.01,
            "coupling {} at {} ms into the vowel",
            at_v(ms(NASAL_CARRY_MS)).2,
            NASAL_CARRY_MS
        );
        assert!(
            (at_v(ms(40.0)).3 - at_v(edge).3).abs() < 1.0,
            "voicing {} at {} ms vs {} later",
            at_v(edge).3,
            NASAL_EDGE_MS,
            at_v(ms(40.0)).3
        );
        // the formants reach the nasal within its edge, and the vowel's once m's F1 ramp out (30 ms) is over
        let m0 = f1.iter().find(|x| x.0 == 26 && x.1 == edge).unwrap();
        assert!(
            (m0.2 - m0.3).abs() < 10.0,
            "F1 {} {} ms into the nasal, its own {}",
            m0.2,
            NASAL_EDGE_MS,
            m0.3
        );
        let v = f1
            .iter()
            .filter(|x| x.0 == 1 && x.1 == ms(30.0))
            .last()
            .unwrap();
        assert!(
            (v.2 - v.3).abs() < 10.0,
            "F1 {} 30 ms after the release, vowel's {}",
            v.2,
            v.3
        );
    }

    // (F2 at A, F2 at B, F1 at A) of phone c between vowels v1 and v2, all long
    fn cons_targets(v1: u8, c: u8, v2: u8) -> (f32, f32, f32) {
        let e = loaded(
            &[
                (PAU, 50, true),
                (v1, 1000, true),
                (c, 90, true),
                (v2, 1000, true),
            ],
            c,
        );
        (e.F2_A_src, e.F2_B_src, e.F1_A_src)
    }

    #[test]
    fn h_takes_the_next_vowels_formants() {
        for &v in &[21u8, 1, 39] {
            let (a, b, f1) = cons_targets(6, 18, v);
            let row = v as usize * ROW_LEN;
            let (tf1, tf2) = (formant_tbl[row + 5] as f32, formant_tbl[row + 6] as f32);
            assert!(
                (a - tf2).abs() < 0.03 * tf2 && (b - tf2).abs() < 0.03 * tf2,
                "h before {}: F2 {} {} vs {}",
                v,
                a,
                b,
                tf2
            );
            assert!(
                (f1 - tf1).abs() < 0.05 * tf1,
                "h before {}: F1 {} vs {}",
                v,
                f1,
                tf1
            );
        }
    }

    // the burst samples (and AF/AH during them) of stop c, sentence-initially before vowel v
    fn burst_of(c: u8, v: u8) -> (Vec<f32>, Vec<(f32, f32)>) {
        let (mut x, mut amps) = (Vec::new(), Vec::new());
        drive(
            &[
                (PAU, 50, true),
                (c, 100, true),
                (v, 200, true),
                (48, 100, true),
                (0, 50, true),
            ],
            |e, y| {
                if e.phn_c == c && e.counter >= e.marker_A {
                    x.push(y);
                    amps.push((db(e.AF_reg), db(e.AH_reg)));
                }
            },
        );
        (x, amps)
    }

    #[test]
    fn th_hiss_is_flat_like_f() {
        // th is duller than f (about 12 dB more 1.7 kHz against 5.5 kHz, so fin and thin differ),
        // but has no strong low resonance: within 15 dB of f (a 1.7 kHz resonance of its own puts it 20 dB over)
        let mid = |c: u8| {
            let mut x = Vec::new();
            drive(
                &[
                    (PAU, 50, true),
                    (1, 150, true),
                    (c, 150, true),
                    (1, 150, true),
                    (48, 100, true),
                    (0, 50, true),
                ],
                |e, y| {
                    if e.phn_c == c && e.counter > ms(50.0) && e.counter < ms(100.0) {
                        x.push(y);
                    }
                },
            );
            x
        };
        let tilt = |x: &[f32]| band_db(x, 1700.0) - band_db(x, 5500.0);
        let (th, f) = (tilt(&mid(37)), tilt(&mid(16)));
        assert!(
            th < f + 15.0,
            "th 1.7 kHz over 5.5 kHz by {} dB, f by {}",
            th,
            f
        );
    }

    // targets around consonant c between two of vowel v: the first vowel's end (F2, F3),
    // c's start and end (F2, F3, F2, F3), and the second vowel's start (F2, F3)
    fn edges(v: u8, c: u8) -> ((f32, f32), (f32, f32, f32, f32), (f32, f32)) {
        let (mut before, mut cons, mut after) = (None, None, None);
        let seq = [
            (PAU, 50, true),
            (v, 150, true),
            (c, 100, true),
            (v, 150, true),
            (AXP, 100, true),
            (SIL, 50, true),
        ];
        drive(&seq, |e, _| {
            if e.phn_c == v && cons.is_none() {
                before = Some((e.F2_B_src, e.F3_B_src));
            }
            if e.phn_c == c && e.counter == 0 {
                cons = Some((e.F2_A_src, e.F3_A_src, e.F2_B_src, e.F3_B_src));
            }
            if e.phn_c == v && cons.is_some() && after.is_none() {
                after = Some((e.F2_A_src, e.F3_A_src));
            }
        });
        (before.unwrap(), cons.unwrap(), after.unwrap())
    }

    #[test]
    fn s_pulls_f2_down_by_a_front_vowel() {
        // "miss", "niece": F2 falls into s, where t, d and n land on the vowel's F2
        let ((iy_f2, _), (s_f2, _, _, _), _) = edges(IY, S);
        let ((_, _), (t_f2, _, _, _), _) = edges(IY, T);
        assert!(
            iy_f2 - s_f2 > 200.0 && t_f2 - s_f2 > 100.0,
            "s's F2 {} Hz after iy's {} Hz (t's {})",
            s_f2,
            iy_f2,
            t_f2
        );
    }

    #[test]
    fn th_and_f_hold_their_f2_where_no_vowel_is() {
        // "breath.": th keeps its way in to the end; "fee" after a pause: f starts where it leaves for the vowel
        let e = loaded(
            &[
                (PAU, 50, false),
                (EH, 150, true),
                (TH, 100, false),
                (PAU, 100, false),
                (SIL, 50, false),
            ],
            TH,
        );
        assert_eq!(
            e.F2_A_src, e.F2_B_src,
            "phrase-final th moves from {} to {} Hz",
            e.F2_A_src, e.F2_B_src
        );
        let e = loaded(
            &[
                (PAU, 50, false),
                (F, 100, false),
                (IY, 150, true),
                (PAU, 100, false),
            ],
            F,
        );
        assert_eq!(
            e.F2_A_src, e.F2_B_src,
            "f after a pause moves from {} to {} Hz",
            e.F2_A_src, e.F2_B_src
        );
    }

    #[test]
    fn th_starts_a_front_vowel_low() {
        // "theme": the vowel starts well under its own F2 and rises out of th
        let (_, (_, _, th_f2, _), (iy_f2, _)) = edges(IY, TH);
        assert!(
            iy_f2 - th_f2 > 450.0,
            "th's F2 {} Hz is only {} Hz under iy's",
            th_f2,
            iy_f2 - th_f2
        );
    }

    #[test]
    fn z_and_dh_pull_f2_down_by_a_front_vowel_and_little_up_by_a_back_one() {
        // "ease", "breathe": F2 falls into them after iy; "was", "father": it hardly rises after a back vowel
        for (c, below) in [(Z, 300.0), (DH, 400.0)] {
            let ((iy_f2, _), (f2, _, _, _), _) = edges(IY, c);
            assert!(
                iy_f2 - f2 > below,
                "{}: F2 {} Hz is only {} Hz under iy's",
                c,
                f2,
                iy_f2 - f2
            );
            let ((ao_f2, _), (f2, _, _, _), _) = edges(AO, c);
            assert!(
                f2 - ao_f2 < 400.0,
                "{}: F2 {} Hz is {} Hz over ao's",
                c,
                f2,
                f2 - ao_f2
            );
        }
    }

    #[test]
    fn labial_burst_is_vocal_tract_noise() {
        for &c in &[31u8, 9] {
            let (x, amps) = burst_of(c, 1);
            assert!(!x.is_empty());
            assert!(
                amps.iter().all(|a| a.0 == 0.0),
                "frication noise in the labial burst of {}",
                c
            );
            assert!(amps.iter().any(|a| a.1 > 0.0), "no burst noise for {}", c);
            // low and falling: more energy near 1 kHz than near 3 kHz
            assert!(
                band_db(&x, 1000.0) > band_db(&x, 3000.0),
                "burst of {} is not falling",
                c
            );
        }
    }

    #[test]
    fn velar_burst_follows_the_vowel() {
        // the burst's energy sits near the velar F2: high before iy, mid before aa. one burst is a few ms of noise
        // whose peaks wander by 500 Hz, so take the centre of its spectrum averaged over 8 takes, each starting the
        // noise somewhere else
        let centre = |c: u8, v: u8| {
            let takes: Vec<Vec<f32>> = (5..13)
                .map(|pause| {
                    let mut x = Vec::new();
                    drive(
                        &[
                            (PAU, pause * 10, true),
                            (c, 100, true),
                            (v, 200, true),
                            (48, 100, true),
                            (0, 50, true),
                        ],
                        |e, y| {
                            if e.phn_c == c && e.counter >= e.marker_A {
                                x.push(y);
                            }
                        },
                    );
                    x
                })
                .collect();
            let (mut weighted, mut total) = (0.0, 0.0);
            for k in 20..=70 {
                let hz = k as f32 * 50.0;
                let power: f32 = takes
                    .iter()
                    .map(|x| libm::powf(10.0, band_db(x, hz) / 10.0))
                    .sum();
                weighted += power * hz;
                total += power;
            }
            weighted / total
        };
        for &c in &[23u8, 17] {
            let (front, back) = (centre(c, 21), centre(c, 1));
            assert!(
                front > 2200.0 && front > back + 100.0,
                "{} centred at {} Hz before iy, {} before aa",
                c,
                front,
                back
            );
        }
    }

    #[test]
    fn labial_burst_leaves_no_transient() {
        // the lip release stays weak next to the vowel, and the vowel peaks no higher in its first 40 ms
        // than once it has settled
        let (mut release, mut onset, mut settled) = (0.0f32, 0.0f32, 0.0f32);
        drive(
            &[
                (PAU, 50, true),
                (B, 90, true),
                (AY, 250, true),
                (AXP, 100, true),
                (SIL, 50, true),
            ],
            |e, y| {
                let y = y.abs();
                if e.phn_c == B {
                    release = release.max(y);
                } else if e.phn_c == AY && e.counter < ms(40.0) {
                    onset = onset.max(y);
                } else if e.phn_c == AY && e.counter >= ms(80.0) && e.counter < ms(200.0) {
                    settled = settled.max(y);
                }
            },
        );
        assert!(
            release < 0.1 * settled,
            "release peak {}, vowel {}",
            release,
            settled
        );
        assert!(
            onset < 1.05 * settled,
            "vowel peak {} in its first 40 ms, {} once settled",
            onset,
            settled
        );
    }

    #[test]
    fn b_release_is_no_louder_than_p() {
        // b's lip-release noise stays level with p's (within 1 dB), not well over it
        let noise = |c: u8| {
            let mut m = 0.0f32;
            drive(
                &[
                    (PAU, 50, true),
                    (1, 150, true),
                    (c, 90, true),
                    (8, 250, true),
                    (48, 100, true),
                    (0, 50, true),
                ],
                |e, _| {
                    if e.phn_c == c && e.counter >= e.marker_A {
                        m = m.max(e.AH_reg);
                    }
                },
            );
            m
        };
        let (b, p) = (noise(9), noise(31));
        assert!(
            b > 0.0 && db(b) <= db(p) + 1.01,
            "release noise {} dB for b, {} dB for p",
            db(b),
            db(p)
        );
    }

    #[test]
    fn aspiration_damps_f1() {
        // the open glottis damps F1 (and a little F2) during aspiration; the vowel's own part is back to normal
        let (mut asp, mut voiced) = (Vec::new(), Vec::new());
        drive(
            &[
                (PAU, 50, true),
                (23, 100, true),
                (1, 200, true),
                (48, 100, true),
                (0, 50, true),
            ],
            |e, _| {
                let wide = (e.vtm_eng.B1 - e.B1_reg, e.vtm_eng.B2 - e.B2_reg);
                if e.phn_c == 1 && e.counter < 0 {
                    asp.push(wide);
                }
                if e.phn_c == 1 && e.counter > ms(ASP_OVERLAP_MS + 5.0) {
                    voiced.push(wide);
                }
            },
        );
        assert!(!asp.is_empty());
        assert!(
            asp.iter()
                .all(|w| w.0 >= ASP_B1_WIDEN - 30.0 && w.1 >= ASP_B2_WIDEN - 20.0),
            "aspiration not damped: {:?}",
            asp[0]
        );
        assert!(
            voiced.iter().all(|w| w.0 < ASP_B1_WIDEN / 2.0),
            "voiced vowel still damped: {:?}",
            voiced[0]
        );
    }

    // per sample (phone, counter, AF gain, AH dB) through phones
    fn noise_track(phones: &[(u8, i32)]) -> Vec<(u8, i32, f32, f32)> {
        let phones: Vec<_> = phones
            .iter()
            .chain([(48u8, 100), (0, 50)].iter())
            .map(|&(p, d)| (p, d, true))
            .collect();
        let mut out = Vec::new();
        drive(&phones, |e, _| {
            out.push((e.phn_c, e.counter, e.AF_reg, db(e.AH_reg)))
        });
        out
    }

    // 10-90 % rise time (ms) of the AF gain into phone c, against its peak
    fn af_rise_ms(t: &[(u8, i32, f32, f32)], c: u8) -> f32 {
        let idx: Vec<usize> = t
            .iter()
            .enumerate()
            .filter(|x| x.1.0 == c)
            .map(|x| x.0)
            .collect();
        let hi = idx.iter().map(|&i| t[i].2).fold(0.0, f32::max);
        let top = idx.iter().cloned().find(|&i| t[i].2 >= 0.9 * hi).unwrap();
        let v: Vec<f32> = t[..=top].iter().map(|x| x.2).collect();
        let a = v.iter().rposition(|x| *x < 0.1 * hi).unwrap_or(0);
        (top - a) as f32 * 1000.0 / m_sr as f32
    }

    #[test]
    fn fricative_edges_are_gradual() {
        let th = noise_track(&[(PAU, 50), (1, 150), (37, 100), (1, 150)]);
        // FRIC_FADE_MS gives about 15 ms from 10 to 90 %; a splice would rise within a few
        assert!(
            af_rise_ms(&th, 37) >= 12.0,
            "th rises in {} ms",
            af_rise_ms(&th, 37)
        );
        let s = noise_track(&[(PAU, 100), (34, 110), (1, 150)]);
        assert!(
            af_rise_ms(&s, 34) >= 30.0,
            "s after silence rises in {} ms",
            af_rise_ms(&s, 34)
        );
    }

    #[test]
    fn voiceless_fricative_breathes_into_its_vowels() {
        // use th: f is brighter, so its own breath is too faint to show
        let t = noise_track(&[(PAU, 50), (1, 150), (37, 110), (1, 150)]);
        // the TH's carried-over region is the first vowel's tail; the second vowel starts breathy
        assert!(
            t.iter().any(|x| x.0 == 37 && x.1 < 0 && x.3 > 0.0),
            "no breath at the vowel's end"
        );
        let after: Vec<_> = t.iter().filter(|x| x.0 == 1).collect();
        let start = after.iter().filter(|x| x.1 == ms(2.0)).last().unwrap();
        assert!(start.3 > 0.0, "no breath at the next vowel's start");
    }

    #[test]
    fn aspiration_is_softer_before_front_vowels() {
        // the aspiration a stop leaves for the next vowel drops with how front that vowel is
        let asp_before = |v: u8| {
            loaded(
                &[
                    (PAU, 50, true),
                    (6, 100, true),
                    (36, 101, true),
                    (v, 1000, true),
                ],
                36,
            )
            .asp_db_next
        };
        let gap = |v: u8| {
            formant_tbl[v as usize * ROW_LEN + 6] as f32
                - formant_tbl[v as usize * ROW_LEN + 5] as f32
        };
        let want = ASP_FRONT_DB_PER_KHZ * (gap(21) - ASP_FRONT_FROM_HZ) / 1000.0;
        assert!(want > 3.0);
        assert!(
            ((asp_before(1) - asp_before(21)) - want).abs() < 0.3,
            "cut {} before iy, want {}",
            asp_before(1) - asp_before(21),
            want
        );
        assert_eq!(asp_before(1), ASP_DB, "aspiration before aa changed");
    }

    #[test]
    fn a_release_keeps_its_level_before_a_back_vowel() {
        // the vowel's own formants already quieten the release through the cascade ("two", "coo")
        for &c in &[T, K, P] {
            let at = |v: u8| {
                loaded(
                    &[
                        (PAU, 50, true),
                        (AX, 100, true),
                        (c, 101, true),
                        (v, 1000, true),
                    ],
                    c,
                )
            };
            let (aa, uw) = (at(AA), at(UW));
            assert_eq!(
                uw.asp_db_next, aa.asp_db_next,
                "phone {}: aspiration before uw",
                c
            );
            assert_eq!(uw.burst_gain, aa.burst_gain, "phone {}: burst before uw", c);
        }
    }

    // (F1 at A, F2 at A, F2 at B) of stressed vowel v between consonants c1 and c2
    fn vowel_targets(c1: u8, v: u8, c2: u8) -> (f32, f32, f32) {
        let e = loaded(
            &[
                (PAU, 50, false),
                (6, 100, false),
                (c1, 80, false),
                (v, 200, true),
                (c2, 80, false),
                (6, 100, false),
            ],
            v,
        );
        (e.F1_A_src, e.F2_A_src, e.F2_B_src)
    }

    #[test]
    fn velars_do_not_lower_front_vowels() {
        // eh keeps its height after a velar, so it stays apart from ae
        let (f1_b, _, _) = vowel_targets(9, 13, 9);
        let (f1_g, _, _) = vowel_targets(17, 13, 17);
        assert!(
            (f1_g - f1_b).abs() < 5.0,
            "eh F1 {} after g, {} after b",
            f1_g,
            f1_b
        );
    }

    #[test]
    fn a_velar_fronts_through_an_l_before_a_front_vowel() {
        // k's F2 target in "clean" is up on its "claw" one, as the lookahead the speaker gives shows the vowel
        let k_f2 = |vowel: u8| {
            let phones = [PAU, K, L, vowel, PAU];
            let mut e = on_table();
            for (i, &p) in phones.iter().enumerate() {
                if let Some(&next) = phones.get(i + 1) {
                    e.look_ahead(next);
                }
                if e.load(p, 80, true, i, true) {
                    if e.phn_c == K {
                        return e.F2_A_src;
                    }
                    while e.is_running() {
                        play(&mut e);
                    }
                }
            }
            panic!("k never loaded");
        };
        let (front, back) = (k_f2(IY), k_f2(AO));
        assert!(
            front > back + 700.0,
            "k F2 {} before l-iy, {} before l-ao",
            front,
            back
        );
    }

    #[test]
    fn alveolars_front_uw_and_uh() {
        // d and an r before the vowel front uw and uh; b doesn't, nor does a dark l after the vowel,
        // which would make F2 rise and fall back into it ("full")
        for v in [39u8, 38] {
            let (_, a_b, b_b) = vowel_targets(9, v, 9);
            for &(l, r) in &[(11u8, 11u8), (32, 11)] {
                let (_, a, b) = vowel_targets(l, v, r);
                assert!(
                    a > a_b + 100.0 && a + b > a_b + b_b + 200.0,
                    "{} not fronted next to {}/{}: {} {} vs {} {}",
                    v,
                    l,
                    r,
                    a,
                    b,
                    a_b,
                    b_b
                );
            }
            // an l before the vowel fronts it too, but less than d does
            let ((_, a_l, _), (_, a_d, _)) = (vowel_targets(24, v, 9), vowel_targets(11, v, 9));
            assert!(
                a_l > a_b && a_l < a_d,
                "{} after l starts at F2 {}, after b {}, after d {}",
                v,
                a_l,
                a_b,
                a_d
            );
            let (_, a, b) = vowel_targets(16, v, 25);
            assert!(b <= a, "{} rises into lx: {} -> {}", v, a, b);
        }
    }

    #[test]
    fn h_breathes_like_aspiration() {
        // h's breath is no louder than a stop's aspiration, and softer before a front vowel
        let mid = |v: u8| {
            let t = noise_track(&[(PAU, 50), (18, 90), (v, 150)]);
            t.iter()
                .filter(|x| x.0 == 18 && x.1 == ms(60.0))
                .last()
                .unwrap()
                .3
        };
        let (iy, uw) = (mid(21), mid(39));
        assert!(uw <= ASP_DB + 1.0, "h before uw at {} dB", uw);
        assert!(uw - iy > 5.0, "h before iy {} vs uw {}", iy, uw);
    }

    #[test]
    fn h_breath_ends_early_in_its_vowel() {
        let t = noise_track(&[(PAU, 50), (18, 90), (2, 150)]);
        let ah = t
            .iter()
            .filter(|x| x.0 == 2 && x.1 == ms(H_EDGE_MS + 5.0))
            .last()
            .unwrap()
            .3;
        assert!(
            ah <= 0.0,
            "breath {} dB at {} ms into the vowel",
            ah,
            H_EDGE_MS + 5.0
        );
    }

    #[test]
    fn s_has_no_vowel_coloured_breath() {
        // breath through the cascade takes the vowels' formants and smears s; sh keeps it
        let ah = |c: u8| {
            let t = noise_track(&[(PAU, 50), (1, 150), (c, 110), (1, 150)]);
            t.iter()
                .filter(|x| x.0 == c && x.1 == ms(50.0))
                .last()
                .unwrap()
                .3
        };
        assert!(ah(34) <= 0.0, "s breath {} dB", ah(34));
        assert!(ah(35) > 0.0, "sh lost its breath");
    }

    #[test]
    fn a_diphthong_starts_its_glide_a_quarter_in() {
        // a long ay is already on its way to its second target a third of the way through
        let mut moved = 0.0;
        drive(
            &[
                (PAU, 50, true),
                (AY, 300, true),
                (PAU, 100, true),
                (SIL, 50, true),
            ],
            |e, _| {
                if e.phn_c == AY && e.counter == ms(100.0) {
                    moved = (e.F2_reg - e.F2_A_src) / (e.F2_B_src - e.F2_A_src);
                }
            },
        );
        assert!(
            moved > 0.05,
            "ay F2 {:.2} of the way to its second target at 100 ms",
            moved
        );
    }

    #[test]
    fn gliding_back_vowel_starts_its_glide_on_time() {
        // ow's own glide out of d keeps the timing it has out of b
        let f1 = |c: u8| {
            let mut f = 0.0;
            drive(
                &[
                    (PAU, 50, true),
                    (6, 100, true),
                    (c, 80, true),
                    (29, 250, true),
                    (48, 100, true),
                    (0, 50, true),
                ],
                |e, _| {
                    if e.phn_c == 29 && e.counter == ms(90.0) {
                        f = e.F1_reg;
                    }
                },
            );
            f
        };
        let (b, d) = (f1(9), f1(11));
        assert!(
            (b - d).abs() < 15.0,
            "ow F1 at 90 ms: {} after b, {} after d",
            b,
            d
        );
    }

    #[test]
    fn a_liquid_after_an_aspirated_stop_starts_voiceless() {
        // p l ey: in one word the l's voice comes in late; "stop | lay" keeps a voiced l
        let av = |word_start: bool| {
            let mut e = engine::new();
            let mut out = Vec::new();
            for &(p, d, w) in &[
                (PAU, 50, true),
                (31, 90, true),
                (24, 80, word_start),
                (15, 150, false),
                (PAU, 50, true),
            ] {
                if e.load(p, d, true, 0, w) {
                    while e.is_running() {
                        play(&mut e);
                        if e.phn_c == 24 && e.counter >= 0 {
                            out.push(db(e.AV_reg));
                        }
                    }
                }
            }
            (out[out.len() / 5], out[out.len() - 1])
        };
        let (early, late) = av(false);
        assert!(
            early < late - 10.0,
            "l after p in its word: AV {} early, {} late",
            early,
            late
        );
        let (early, late) = av(true);
        assert!(
            early > late - 3.0,
            "l starting a word: AV {} early, {} late",
            early,
            late
        );
    }

    #[test]
    fn vowels_are_not_pressed() {
        // vowel Rd is set by ear to about 0.6: tense enough for clear vowel colour, no more
        for &v in &[1u8, 2, 3, 4, 5, 6, 7, 8, 13, 14, 15, 19, 20, 21, 29, 30, 39] {
            let o = v as usize * ROW_LEN;
            let (a, b) = (formant_tbl[o + 2], formant_tbl[o + 3]);
            assert!(a >= 55 && b >= 55, "vowel {} Rd {} / {}", v, a, b);
        }
    }

    #[test]
    fn r_colors_a_vowel_from_its_start_and_more_at_its_end() {
        // before r a vowel's F3 starts its BEFORE_R share lower than before t (none for iy), and ends RHOTIC_F3
        // lower still, stressed or not
        let f3 = |v: u8, c2: u8, st: bool| {
            let e = loaded(
                &[
                    (PAU, 50, false),
                    (6, 100, false),
                    (23, 80, false),
                    (v, 200, st),
                    (c2, 80, false),
                    (6, 100, false),
                ],
                v,
            );
            (e.F3_A_src, e.F3_B_src)
        };
        for &v in &[1u8, 13, 21, 4] {
            let down = BEFORE_R.iter().find(|x| x.0 == v).map_or(0.0, |x| x.5);
            for &st in &[true, false] {
                let ((ra, rb), (ta, tb)) = (f3(v, 33, st), f3(v, 36, st));
                // reduction toward the neutral vowel scales the shifts a little
                let k = reduce_k(200.0);
                assert!(
                    (ta - ra - down * k).abs() < 1.0,
                    "vowel {} starts at F3 {} before r, {} before t",
                    v,
                    ra,
                    ta
                );
                assert!(
                    (tb - rb - (down + RHOTIC_F3) * k).abs() < 1.0,
                    "vowel {} ends at F3 {} before r, {} before t",
                    v,
                    rb,
                    tb
                );
            }
        }
    }

    #[test]
    fn vowel_glide_does_not_turn_away_from_the_next_consonant() {
        // ae glides down in F2, an alveolar is higher: ae holds its F2 before t, ay keeps its glide
        let f2 = |v: u8| {
            let e = loaded(
                &[
                    (PAU, 50, false),
                    (26, 100, false),
                    (v, 150, true),
                    (36, 80, false),
                    (6, 100, false),
                ],
                v,
            );
            (e.F2_A_src, e.F2_B_src)
        };
        let (a, b) = f2(2);
        assert_eq!(a, b, "ae before t glides from {} to {}", a, b);
        let (a, b) = f2(8);
        assert!(b - a > 500.0, "ay before t glides from {} to {}", a, b);
    }

    #[test]
    fn vowel_f3_does_not_dip_before_l() {
        // the vowel ends at the same F3 before l as before t ("feel")
        let f3 = |c2: u8| {
            loaded(
                &[
                    (PAU, 50, false),
                    (16, 100, false),
                    (21, 150, true),
                    (c2, 80, false),
                    (6, 100, false),
                ],
                21,
            )
            .F3_B_src
        };
        for l in [24u8, 25] {
            assert!(
                (f3(l) - f3(36)).abs() < 1.0,
                "iy ends at F3 {} before {}, {} before t",
                f3(l),
                l,
                f3(36)
            );
        }
    }

    #[test]
    fn only_low_f3_neighbours_lower_a_vowels_f3() {
        // l and y have a high F3, so a vowel next to them keeps its own ("lee", "you"); after r and w it starts lower
        let start = |c: u8| {
            loaded(
                &[
                    (PAU, 50, false),
                    (6, 100, false),
                    (c, 80, false),
                    (21, 150, true),
                    (36, 80, false),
                    (6, 100, false),
                ],
                21,
            )
        };
        let f3 = |c: u8| start(c).F3_A_src;
        for c in [24u8, 42] {
            assert!(
                (f3(c) - f3(11)).abs() < 1.0,
                "iy starts at F3 {} after {}, {} after d",
                f3(c),
                c,
                f3(11)
            );
        }
        for c in [32u8, 41] {
            assert!(
                f3(c) < f3(11) - 100.0,
                "iy starts at F3 {} after {}, {} after d",
                f3(c),
                c,
                f3(11)
            );
        }
        let end = |c: u8| {
            loaded(
                &[
                    (PAU, 50, false),
                    (16, 100, false),
                    (21, 150, true),
                    (c, 80, false),
                    (6, 100, false),
                ],
                21,
            )
            .F3_B_src
        };
        assert!(
            (end(42) - end(36)).abs() < 1.0,
            "iy ends at F3 {} before y, {} before t",
            end(42),
            end(36)
        );
        // w is labial-velar, but no velar: it gets the lip rounding and no velar pinch
        assert!(
            (start(41).F2_A_src - start(9).F2_A_src).abs() < 1.0,
            "iy F2 {} after w, {} after b",
            start(41).F2_A_src,
            start(9).F2_A_src
        );
    }

    #[test]
    fn a_vowel_after_a_voiceless_stop_is_damped_only_by_the_aspiration() {
        // the open glottis is modelled while it is open (aspiration); the vowel's own targets are those after d
        let b = |c: u8| {
            let e = loaded(
                &[
                    (PAU, 50, false),
                    (6, 100, false),
                    (c, 80, false),
                    (1, 150, true),
                    (36, 80, false),
                    (6, 100, false),
                ],
                1,
            );
            (e.B1_A_src, e.B2_A_src)
        };
        assert_eq!(b(36), b(11));
    }

    #[test]
    fn vowels_have_their_own_place_before_r() {
        // eh higher and further front, the back vowels higher and further back; uw is not fronted by the t or the r
        let (eh_r, eh_t) = (vowel_targets(9, 13, 33), vowel_targets(9, 13, 36));
        assert!(
            eh_r.0 < eh_t.0 - 80.0 && eh_r.1 > eh_t.1 + 150.0,
            "eh before r {:?}, before t {:?}",
            eh_r,
            eh_t
        );
        let (ao_r, ao_t) = (vowel_targets(9, 4, 33), vowel_targets(9, 4, 36));
        assert!(
            ao_r.0 < ao_t.0 - 80.0 && ao_r.1 < ao_t.1 - 100.0,
            "ao before r {:?}, before t {:?}",
            ao_r,
            ao_t
        );
        let (_, a, b) = vowel_targets(36, 38, 33);
        assert!(a < 1100.0 && b < 1100.0, "uh in tour glides {} -> {}", a, b);
        // aa barely moves ("march" is not "morch")
        let (aa_r, aa_t) = (vowel_targets(9, 1, 33), vowel_targets(9, 1, 36));
        assert!(
            aa_r.0 > aa_t.0 - 80.0 && (aa_r.1 - aa_t.1).abs() < 100.0,
            "aa before r {:?}, before t {:?}",
            aa_r,
            aa_t
        );
        // ih closer and further front, toward ee ("near" is not "nit-r")
        let (ih_r, ih_t) = (vowel_targets(27, 19, 33), vowel_targets(27, 19, 36));
        assert!(
            ih_r.0 < ih_t.0 - 60.0 && ih_r.1 > ih_t.1 + 200.0,
            "ih before r {:?}, before t {:?}",
            ih_r,
            ih_t
        );
    }

    #[test]
    fn vowel_f2_does_not_rise_before_r() {
        // uh glides up in F2 before t, not before r
        let f2 = |c2: u8| {
            let e = loaded(
                &[
                    (PAU, 50, false),
                    (36, 100, false),
                    (38, 150, true),
                    (c2, 80, false),
                    (6, 100, false),
                ],
                38,
            );
            (e.F2_A_src, e.F2_B_src)
        };
        let ((ra, rb), (ta, tb)) = (f2(33), f2(36));
        assert!(tb > ta, "uh before t ends at F2 {} from {}", tb, ta);
        assert!(rb <= ra, "uh before r ends at F2 {} from {}", rb, ra);
    }

    // per sample (phone, F3, AV, the phone's own F3 A target) while rendering (phone, ms, stressed)
    fn trace_f3(phones: &[(u8, i32, bool)]) -> Vec<(u8, f32, f32, f32)> {
        let mut out = Vec::new();
        drive(phones, |e, _| {
            out.push((e.phn_c, e.F3_reg, db(e.AV_reg), e.F3_A_src))
        });
        out
    }

    // ms the biggest formant move from phone a's target to phone b's (the 3rd and 4th of these) takes from 10% to
    // 90% of the way
    fn move_ms(phones: &[(u8, i32)]) -> f32 {
        let (a, b) = (phones[2].0, phones[3].0);
        let mut e = on_table();
        let mut tr: Vec<(u8, [f32; 3], [f32; 3])> = Vec::new(); // (phone, formants, its own A targets)
        for (seg, &(p, d)) in phones.iter().enumerate() {
            if e.load(p, d, true, seg, seg == 1) {
                while e.is_running() {
                    play(&mut e);
                    tr.push((
                        e.phn_c,
                        [e.F1_reg, e.F2_reg, e.F3_reg],
                        [e.F1_A_src, e.F2_A_src, e.F3_A_src],
                    ));
                }
            }
        }
        let first = |p: u8| (0..tr.len()).find(|&i| tr[i].0 == p).unwrap();
        let (ia, ib) = (first(a), first(b));
        let (from, to) = (tr[ia].2, tr[ib].2);
        let k = (0..3)
            .max_by(|&x, &y| {
                (to[x] - from[x])
                    .abs()
                    .partial_cmp(&(to[y] - from[y]).abs())
                    .unwrap()
            })
            .unwrap();
        let share = |i: usize| (tr[i].1[k] - from[k]) / (to[k] - from[k]);
        // once a is near its own target, from the last time it holds there to the first time b's is nearly reached
        let held = (ia..tr.len()).find(|&i| share(i) < 0.1).unwrap();
        let t90 = (held..tr.len()).find(|&i| share(i) >= 0.9).unwrap();
        let t10 = (held..t90).rev().find(|&i| share(i) < 0.1).unwrap();
        (t90 - t10) as f32 * 1000.0 / m_sr as f32
    }

    #[test]
    fn a_vowel_glides_slowly_out_of_l_r_w_and_y() {
        // "law", "reed", "we", "you": the move into the vowel takes its time, or l, r, w and y sound like stops
        for c in [L, R, W, Y] {
            for v in [AA, IY, UW] {
                let ms = move_ms(&[
                    (PAU, 80),
                    (AX, 60),
                    (c, 70),
                    (v, 160),
                    (PAU, 100),
                    (SIL, 50),
                ]);
                assert!(ms >= 45.0, "{} into {}: {} ms", c, v, ms);
            }
        }
    }

    #[test]
    fn a_vowel_glides_into_an_r_over_its_last_50_ms() {
        // "four", "car", "air": the move into an r starts about 50 ms inside the vowel, so it glides into the r
        for &v in &[AO, AA, EH, IY] {
            let mut start = None;
            let seq = [
                (PAU, 50, false),
                (SH, 90, false),
                (v, 200, true),
                (RX, 110, false),
                (AXP, 80, false),
                (SIL, 50, false),
            ];
            drive(&seq, |e, _| {
                if e.phn_c == RX && start.is_none() {
                    start = Some(e.counter)
                }
            });
            let early_ms = -start.unwrap() as f32 * 1000.0 / m_sr as f32;
            assert!(
                (45.0..=55.0).contains(&early_ms),
                "{}: the move into r starts {} ms early",
                v,
                early_ms
            );
        }
    }

    #[test]
    fn r_holds_its_formants_through_the_final_release() {
        // at the end of a phrase the voice dies on the r's F3, not on the release's
        for &(r, d) in &[(33u8, 120), (14, 200)] {
            let mut seq = vec![(PAU, 50, false), (23, 90, false)];
            if r == 33 {
                seq.push((4, 150, true));
            }
            seq.extend([(r, d, r == 14), (48, 80, false), (0, 50, false)]);
            let out = trace_f3(&seq);
            // the release holds the r's end target, so the r's own glide ends there
            let release: Vec<_> = out.iter().filter(|x| x.0 == 48 && x.2 > 0.0).collect();
            let top = release.iter().map(|x| x.1).fold(0.0f32, f32::max);
            assert!(
                top - release[0].3 < 50.0,
                "r {} holds F3 {}, its release rises to {}",
                r,
                release[0].3,
                top
            );
        }
        // other phones still release toward the neutral vowel
        let out = trace_f3(&[
            (PAU, 50, false),
            (23, 90, false),
            (21, 150, true),
            (48, 80, false),
            (0, 50, false),
        ]);
        let end = out.iter().filter(|x| x.0 == 21).last().unwrap().1;
        let low = out
            .iter()
            .filter(|x| x.0 == 48 && x.2 > 0.0)
            .map(|x| x.1)
            .fold(9999.0f32, f32::min);
        assert!(
            end - low > 200.0,
            "iy's release stays at F3 {} from {}",
            low,
            end
        );
    }

    #[test]
    fn a_word_after_a_vowel_starts_with_a_catch() {
        // V-AA (the AA starting a word): the voice dips GLOTTAL_DIP_DB at the join,
        // GLOTTAL_DIP_UNSTRESSED_DB when the AA is unstressed; after AXR an unstressed AA runs on, linked by the r
        let av = |first: u8, unstressed: &[usize]| {
            let (out, _) = trace_regs_st(
                &[
                    (PAU, 50, 0),
                    (first, 150, 1),
                    (1, 150, 2),
                    (48, 100, 3),
                    (0, 50, 4),
                ],
                unstressed,
            );
            let at = |c: i32| out.iter().find(|x| x.5.0 == 2 && x.1 == c).unwrap().4;
            (at(0), at(ms(40.0)))
        };
        let (dip, full) = av(1, &[]);
        assert!(
            (full - dip - GLOTTAL_DIP_DB).abs() < 1.0,
            "catch dips to {} from {}",
            dip,
            full
        );
        let (dip, full) = av(1, &[2]);
        assert!(
            (full - dip - GLOTTAL_DIP_UNSTRESSED_DB).abs() < 1.0,
            "unstressed catch dips to {} from {}",
            dip,
            full
        );
        let (run_on, full) = av(7, &[2]);
        assert!(
            run_on > full - 3.0,
            "unstressed AA after AXR dips to {} from {}",
            run_on,
            full
        );
    }

    #[test]
    fn without_the_catch_a_word_after_a_vowel_runs_on() {
        // AA-AA (the second starting a word) with word_catch off: the voice holds through the join
        let mut e = on_table();
        e.word_catch = false;
        let mut av: Vec<(usize, i32, f32)> = Vec::new(); // (segment, counter, AV)
        for (seg, &(p, d)) in [(PAU, 50), (AA, 150), (AA, 150), (AXP, 100), (SIL, 50)]
            .iter()
            .enumerate()
        {
            if e.load(p, d, true, seg, true) {
                while e.is_running() {
                    let (s, _) = e.position();
                    play(&mut e);
                    av.push((s, e.counter, db(e.AV_reg)));
                }
            }
        }
        let at = |c: i32| av.iter().find(|x| x.0 == 2 && x.1 == c).unwrap().2;
        assert!(
            (at(0) - at(ms(40.0))).abs() < 1.0,
            "the join dips to {} from {}",
            at(0),
            at(ms(40.0))
        );
    }

    #[test]
    fn a_final_nasal_hums_away() {
        // after an N the phrase-end release is the N's voice dying away, with no breath of an open vowel;
        // after AA it breathes
        let breath = |p: u8| {
            let (out, _) = trace_regs(&[
                (PAU, 50, 0),
                (1, 150, 1),
                (p, 100, 2),
                (48, 100, 3),
                (0, 50, 4),
            ]);
            let r: Vec<_> = out.iter().filter(|x| x.0 == 48 && x.1 >= 0).collect();
            (r.iter().map(|x| x.3).fold(0.0f32, f32::max), r[0].4)
        };
        let ((n_ah, n_av), (a_ah, _)) = (breath(27), breath(1));
        assert_eq!(n_ah, 0.0, "breath in the release after N");
        assert!(a_ah > 0.0, "no breath in the release after AA");
        assert!(n_av > 0.0, "the N's voice stops at the release");
    }

    #[test]
    fn a_final_nasal_stays_nasal_as_it_dies_away() {
        // the release keeps the nasal's coupling, formants and bandwidths ("come in.", "mine.", "sing.")
        for n in [27u8, 26, 28] {
            let mut at: Vec<(u8, [f32; 5])> = Vec::new();
            drive(
                &[
                    (PAU, 50, false),
                    (1, 150, true),
                    (n, 100, false),
                    (48, 150, false),
                    (0, 50, false),
                ],
                |e, _| at.push((e.phn_c, [e.NZP_reg, e.F2_reg, e.F3_reg, e.B1_reg, e.B2_reg])),
            );
            let end_of = |p: u8| at.iter().filter(|x| x.0 == p).last().unwrap().1;
            let (nasal, release) = (end_of(n), end_of(48));
            for k in 0..5 {
                assert!(
                    (nasal[k] - release[k]).abs() <= 0.01 * nasal[k].abs() + 1e-3,
                    "{}: {:?} -> {:?}",
                    n,
                    nasal,
                    release
                );
            }
        }
    }

    #[test]
    fn a_long_vowel_moves_into_the_next_phone_in_set_time() {
        // ah carries over half its length into the next phone; a long one holds that to VOWEL_EXIT_MS
        let carried = |d: i32| {
            let mut out = Vec::new(); // (phone, counter) per sample
            drive(
                &[
                    (PAU, 50, false),
                    (23, 90, false),
                    (3, d, true),
                    (36, 90, false),
                    (6, 100, false),
                    (48, 80, false),
                    (0, 50, false),
                ],
                |e, _| out.push((e.phn_c, e.counter)),
            );
            // the counter has stepped once by the first sample
            (1 - out.iter().find(|x| x.0 == 36).unwrap().1, out.len())
        };
        let (long, n_long) = carried(200);
        assert_eq!(
            long,
            samples(VOWEL_EXIT_MS),
            "carried {} ms",
            long as f32 * 1000.0 / m_sr as f32
        );
        let (short, n_short) = carried(60);
        assert!(
            short < samples(VOWEL_EXIT_MS) && short > samples(25.0),
            "short ah carries {} samples",
            short
        );
        // the vowel's length does not change
        assert!(
            (n_long as i32 - n_short as i32 - samples(140.0)).abs() <= 1,
            "{} samples apart",
            n_long - n_short
        );
    }

    // per sample (phone, breath noise level, Rd) as the tract gets them, rendering (phone, ms, stressed)
    fn trace_breath(phones: &[(u8, i32, bool)]) -> Vec<(u8, f32, f32)> {
        let mut out = Vec::new();
        drive(phones, |e, _| {
            out.push((e.phn_c, e.vtm_eng.BR, e.vtm_eng.RD))
        });
        out
    }

    #[test]
    fn the_voice_gets_breathy_as_a_phrase_ends() {
        let out = trace_breath(&[
            (PAU, 50, false),
            (23, 90, false),
            (1, 200, true),
            (48, 80, false),
            (0, 50, false),
        ]);
        let vowel: Vec<_> = out.iter().filter(|x| x.0 == 1).collect();
        let release: Vec<_> = out.iter().filter(|x| x.0 == 48).collect();
        let rd = vowel.last().unwrap().2;
        // the vowel itself is unchanged
        assert!(
            vowel.iter().all(|x| x.1 == BREATH_DB),
            "breath in the vowel"
        );
        // rising through the start of the release, then held
        let k = ms(BREATH_RAMP_MS) as usize;
        assert!(
            release.windows(2).take(k).all(|w| w[1].1 >= w[0].1),
            "breath rises"
        );
        let held = release[k + 1];
        assert!(
            (held.1 - BREATH_DB - BREATH_END_DB).abs() < 0.01,
            "breath {} at the release",
            held.1
        );
        assert!(
            (held.2 - rd - BREATH_END_RD).abs() < 0.02,
            "Rd {} at the release, {} at the vowel's end",
            held.2,
            rd
        );
        // no breathier voice inside a phrase
        let out = trace_breath(&[
            (PAU, 50, false),
            (23, 90, false),
            (1, 200, true),
            (36, 90, false),
            (1, 150, false),
            (48, 80, false),
            (0, 50, false),
        ]);
        assert!(
            out.iter()
                .filter(|x| x.0 != 48 && x.0 != 0)
                .all(|x| x.1 == BREATH_DB),
            "breath inside the phrase"
        );
    }

    #[test]
    fn the_release_keeps_the_voice_rd() {
        // the phrase-end release is the vowel's voice dying away, not a tenser one
        let mut out = Vec::new();
        drive(
            &[
                (PAU, 50, false),
                (23, 90, false),
                (1, 200, true),
                (48, 80, false),
                (0, 50, false),
            ],
            |e, _| out.push((e.phn_c, e.RD_reg)),
        );
        let end = out.iter().filter(|x| x.0 == 1).last().unwrap().1;
        assert!(
            out.iter()
                .filter(|x| x.0 == 48)
                .all(|x| (x.1 - end).abs() < 0.02),
            "Rd falls from {} in the release",
            end
        );
    }

    #[test]
    fn an_unstressed_vowel_has_a_laxer_source() {
        // m aa m: the aa's Rd at its middle is UNSTRESSED_RD higher unstressed
        let mid_rd = |stressed: bool| {
            let mut out = Vec::new();
            drive(
                &[
                    (PAU, 50, false),
                    (M, 80, false),
                    (AA, 200, stressed),
                    (M, 80, false),
                    (PAU, 50, false),
                ],
                |e, _| {
                    if e.phn_c == AA {
                        out.push(e.RD_reg)
                    }
                },
            );
            out[out.len() / 2]
        };
        let (st, un) = (mid_rd(true), mid_rd(false));
        assert!(
            (un - st - UNSTRESSED_RD).abs() < 0.01,
            "stressed {} unstressed {}",
            st,
            un
        );
    }

    #[test]
    fn the_pause_after_a_release_is_silent() {
        // the pause moves the formants to the next phrase's first phone: no breath may be left to ring through them
        for last in [T, S, SH, K, AE] {
            let release = if last == T { IXP } else { AXP };
            let mut loudest = 0.0f32;
            drive(
                &[
                    (PAU, 50, false),
                    (AE, 222, true),
                    (last, 151, false),
                    (release, 80, false),
                    (PAU, 386, false),
                    (Y, 82, false),
                    (EH, 170, true),
                ],
                |e, y| {
                    if e.phn_c == PAU && e.phn_l1 == release && e.counter >= 0 {
                        loudest = loudest.max(y.abs());
                    }
                },
            );
            assert!(
                loudest < 1e-4,
                "{} after phone {}: pause peaks at {}",
                release,
                last,
                loudest
            );
        }
    }

    #[test]
    fn formants_do_not_stop_dead() {
        // "follower": a move into its short w cut off at full speed clicks when it lands on a voicing pulse
        let mut e = engine::new();
        let mut f: Vec<[f32; 3]> = Vec::new();
        for (seg, &(p, d)) in [
            (PAU, 50),
            (16, 102),
            (1, 139),
            (25, 104),
            (29, 106),
            (41, 53),
            (7, 114),
            (48, 80),
            (PAU, 50),
        ]
        .iter()
        .enumerate()
        {
            if e.load(p, d, p == 1, seg, seg == 1) {
                while e.is_running() {
                    play(&mut e);
                    f.push([e.F1_reg, e.F2_reg, e.F3_reg]);
                }
            }
        }
        let jump = |w: &[[f32; 3]], k: usize| (w[2][k] - 2.0 * w[1][k] + w[0][k]).abs();
        let worst = f
            .windows(3)
            .map(|w| jump(w, 0).max(jump(w, 1)).max(jump(w, 2)))
            .fold(0.0, f32::max);
        assert!(
            worst < 0.1,
            "a formant changed speed by {} Hz per sample in one sample",
            worst
        );
    }

    // a whispering engine on the table's targets
    fn whispering() -> engine {
        let mut e = on_table();
        e.whisper = true;
        e
    }

    #[test]
    fn whisper_breathes_vowels_without_voicing() {
        let (mut vowel, mut breathed) = (0, 0);
        drive_on(
            whispering(),
            &[
                (PAU, 50, false),
                (AA, 200, true),
                (AA, 200, true),
                (PAU, 50, false),
            ],
            |e, _| {
                assert_eq!(e.vtm_eng.AV, 0.0, "voicing in a whisper");
                if e.phn_c == AA {
                    vowel += 1;
                    if e.vtm_eng.AH > 0.0 {
                        breathed += 1;
                    }
                }
            },
        );
        assert!(
            breathed as f32 > 0.8 * vowel as f32,
            "{} of {} vowel samples breathed",
            breathed,
            vowel
        );
    }

    #[test]
    fn whisper_breathes_an_r_voiced_under_aspirations_floor() {
        // "brown": the r's voicing turns into breath under aspiration's 0 dB, which must not cut it off
        let (mut r, mut breathed) = (0, 0);
        drive_on(
            whispering(),
            &[
                (PAU, 50, false),
                (B, 70, false),
                (R, 71, false),
                (AW, 166, true),
                (N, 76, false),
                (PAU, 50, false),
            ],
            |e, _| {
                if e.phn_c == R {
                    r += 1;
                    if e.vtm_eng.AH > 0.0 {
                        breathed += 1;
                    }
                }
            },
        );
        assert!(
            r > 0 && breathed == r,
            "{} of {} r samples breathed",
            breathed,
            r
        );
    }

    #[test]
    fn whisper_keeps_a_voiced_closure_silent() {
        let mut seen = 0;
        drive_on(
            whispering(),
            &[
                (PAU, 50, false),
                (AA, 150, true),
                (B, 80, false),
                (AA, 150, true),
                (PAU, 50, false),
            ],
            |e, _| {
                if e.phn_c == B && e.counter >= five_ms && e.counter < e.marker_A {
                    seen += 1;
                    assert_eq!(e.vtm_eng.AH, 0.0, "breath in b's closure");
                }
            },
        );
        assert!(seen > 0, "b's closure never played");
    }

    #[test]
    fn whisper_carries_a_vowel_into_the_next_stop() {
        // the vowel still sounds as the stop's segment starts: its breath goes on with it
        let mut carried = 0;
        drive_on(
            whispering(),
            &[
                (PAU, 50, false),
                (AA, 150, true),
                (K, 80, false),
                (AA, 150, true),
                (PAU, 50, false),
            ],
            |e, _| {
                if e.phn_c == K && e.counter < 0 && e.vtm_eng.AH > 0.0 {
                    carried += 1;
                }
            },
        );
        assert!(
            carried > 0,
            "the vowel's breath stops where k's segment starts"
        );
    }
}
