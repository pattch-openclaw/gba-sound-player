/*

LOCUS TRANSITIONS

every phone boundary gets one value per track and a ramp on each side of it. next to a consonant with a locus
the value is locus + k (vowel - locus); otherwise it is a weighted mean of the two targets, by class pair.
inside a phone a track ramps from its left boundary value to its target, holds (or glides to its second target),
then ramps to its right boundary value. each ramp runs at a steady speed, so a release moves at once, where the
place cue is, with only its first and last few ms rounded: a formant that starts or stops in one sample clicks

*/

use crate::_phone::*;
use crate::_synth::samples;

// the tracks a path carries, in this order: F1, F2, F3, B1, B2, B3, Rd and how much of a vowel it is
pub const TRACKS: usize = 8;
pub const F2: usize = 1;
const F3: usize = 2;
pub const VOWEL_SHARE: usize = 7;

// how long a ramp takes to reach its steady speed, and to come off it
const CORNER_MS: f32 = 3.0;

// the quickest glide from a phone's first target to its second: a short phone stops part way, as a speaker's does
const GLIDE_MIN_MS: f32 = 60.0;

#[derive(Clone, Copy)]
pub enum Class {
    Silence,
    Vowel,
    Sonorant,
    Obstruent,
}

// one formant's locus equation, and its ramps (ms) inside the vowel before, the vowel after and the consonant
#[derive(Clone, Copy)]
pub struct Locus {
    at: f32, // Hz where the fitted line meets the diagonal (outside any formant's range for some)
    k: f32,  // share of the vowel's distance from the locus left at the boundary
    ms_in: f32, // ramp inside a vowel before the consonant
    ms_out: f32, // ramp inside a vowel after it
    ms_c: f32, // ramp inside the consonant
}

const fn l(at: f32, k: f32, ms_in: f32, ms_out: f32, ms_c: f32) -> Locus {
    Locus {
        at,
        k,
        ms_in,
        ms_out,
        ms_c,
    }
}

// F1-F3 loci, fitted to a recorded speaker, except the F2 of s, z and zh: halfway from the fit to t's, d's and sh's,
// chosen by ear
const LOCI: [(u8, [Locus; 3]); 19] = [
    (
        P,
        [
            l(92.8, 0.787, 60.0, 15.0, 20.0),
            l(-65.5, 0.848, 80.0, 40.0, 20.0),
            l(2041.4, 0.663, 80.0, 40.0, 20.0),
        ],
    ),
    (
        B,
        [
            l(244.6, 0.542, 30.0, 30.0, 10.0),
            l(-79.1, 0.900, 40.0, 60.0, 20.0),
            l(2141.5, 0.522, 40.0, 20.0, 20.0),
        ],
    ),
    (
        T,
        [
            l(218.3, 0.615, 45.0, 45.0, 20.0),
            l(2153.5, 0.735, 40.0, 20.0, 20.0),
            l(2827.1, 0.608, 20.0, 20.0, 20.0),
        ],
    ),
    (
        D,
        [
            l(283.4, 0.490, 45.0, 45.0, 10.0),
            l(2176.1, 0.642, 40.0, 20.0, 20.0),
            l(2829.2, 0.545, 20.0, 20.0, 20.0),
        ],
    ),
    (
        K,
        [
            l(170.0, 0.554, 45.0, 15.0, 20.0),
            l(3592.0, 0.900, 20.0, 20.0, 20.0),
            l(2122.8, 0.461, 20.0, 20.0, 20.0),
        ],
    ),
    (
        G,
        [
            l(226.4, 0.409, 45.0, 30.0, 20.0),
            l(5848.6, 0.900, 40.0, 20.0, 20.0),
            l(2301.1, 0.492, 20.0, 80.0, 20.0),
        ],
    ),
    (
        CH,
        [
            l(207.2, 0.095, 45.0, 30.0, 20.0),
            l(2056.1, 0.556, 40.0, 60.0, 20.0),
            l(2408.6, 0.413, 20.0, 40.0, 20.0),
        ],
    ),
    (
        JH,
        [
            l(251.3, 0.201, 30.0, 45.0, 20.0),
            l(2269.8, 0.510, 60.0, 60.0, 10.0),
            l(2543.0, 0.447, 20.0, 20.0, 20.0),
        ],
    ),
    (
        F,
        [
            l(239.9, 0.576, 30.0, 30.0, 20.0),
            l(-902.9, 0.899, 40.0, 80.0, 20.0),
            l(2023.2, 0.552, 40.0, 40.0, 20.0),
        ],
    ),
    (
        V,
        [
            l(345.3, 0.544, 30.0, 45.0, 5.0),
            l(643.6, 0.779, 40.0, 60.0, 20.0),
            l(2172.1, 0.556, 30.0, 20.0, 20.0),
        ],
    ),
    (
        TH,
        [
            l(336.6, 0.431, 30.0, 30.0, 20.0),
            l(1328.9, 0.449, 20.0, 20.0, 20.0),
            l(2734.5, 0.475, 80.0, 40.0, 10.0),
        ],
    ),
    (
        DH,
        [
            l(409.4, 0.473, 30.0, 22.5, 10.0),
            l(1511.6, 0.553, 40.0, 20.0, 20.0),
            l(2840.2, 0.412, 80.0, 80.0, 5.0),
        ],
    ),
    (
        S,
        [
            l(256.5, 0.293, 30.0, 45.0, 10.0),
            l(1606.5, 0.550, 30.0, 40.0, 20.0),
            l(2780.2, 0.431, 30.0, 60.0, 20.0),
        ],
    ),
    (
        Z,
        [
            l(278.0, 0.094, 45.0, 45.0, 20.0),
            l(1728.7, 0.534, 60.0, 30.0, 20.0),
            l(2963.9, 0.507, 80.0, 40.0, 20.0),
        ],
    ),
    (
        SH,
        [
            l(241.7, 0.309, 30.0, 45.0, 20.0),
            l(1892.6, 0.414, 30.0, 60.0, 20.0),
            l(2365.9, 0.430, 40.0, 40.0, 20.0),
        ],
    ),
    (
        ZH,
        [
            l(261.7, 0.351, 45.0, 60.0, 20.0),
            l(2181.2, 0.534, 80.0, 60.0, 10.0),
            l(2806.5, 0.509, 60.0, 40.0, 20.0),
        ],
    ),
    (
        M,
        [
            l(503.3, 0.452, 60.0, 30.0, 5.0),
            l(-49.2, 0.873, 40.0, 80.0, 20.0),
            l(3291.5, 0.714, 20.0, 20.0, 10.0),
        ],
    ),
    (
        N,
        [
            l(450.6, 0.451, 60.0, 30.0, 10.0),
            l(2154.5, 0.740, 20.0, 80.0, 20.0),
            l(3432.5, 0.722, 80.0, 40.0, 10.0),
        ],
    ),
    (
        NG,
        [
            l(455.0, 0.330, 60.0, 15.0, 5.0),
            l(5166.9, 0.900, 80.0, 20.0, 20.0),
            l(2998.9, 0.576, 80.0, 40.0, 5.0),
        ],
    ),
];

// k and g before a front vowel
const K_FRONT: [Locus; 3] = [
    l(236.6, 0.311, 60.0, 30.0, 20.0),
    l(2996.7, 0.691, 20.0, 60.0, 20.0),
    l(2643.1, 0.464, 20.0, 20.0, 20.0),
];
const G_FRONT: [Locus; 3] = [
    l(220.3, 0.352, 45.0, 45.0, 20.0),
    l(3586.1, 0.705, 40.0, 80.0, 5.0),
    l(3004.7, 0.527, 20.0, 80.0, 10.0),
];

// (weight of the left target, ramp inside the left phone ms, inside the right phone ms) by [left][right] class
const BLEND: [[(f32, f32, f32); 4]; 4] = [
    [
        (0.5, 0.0, 0.0),
        (0.5, 0.0, 20.0),
        (0.5, 0.0, 60.0),
        (0.5, 0.0, 10.0),
    ], // silence
    [
        (0.7, 20.0, 10.0),
        (0.5, 20.0, 60.0),
        (0.4, 60.0, 30.0),
        (0.7, 20.0, 20.0),
    ], // vowel
    [
        (0.5, 15.0, 0.0),
        (0.5, 15.0, 60.0),
        (0.5, 60.0, 15.0),
        (0.7, 15.0, 20.0),
    ], // sonorant
    [
        (0.5, 10.0, 0.0),
        (0.5, 10.0, 20.0),
        (0.3, 20.0, 15.0),
        (0.5, 10.0, 10.0),
    ], // obstruent
];

// the F1-F3 loci of a phone; front_next picks k and g's front row. a flap takes d's, a soft b or g and a stop
// without aspiration the plain stop's
pub fn loci(phone: u8, front_next: bool) -> Option<&'static [Locus; 3]> {
    match phone {
        K if front_next => Some(&K_FRONT),
        G if front_next => Some(&G_FRONT),
        DX => loci(D, false),
        PP => loci(P, false),
        TT => loci(T, false),
        KK => loci(K, front_next),
        BH => loci(B, false),
        GH => loci(G, front_next),
        _ => LOCI.iter().find(|row| row.0 == phone).map(|row| &row.1),
    }
}

// where a formant meets a vowel at value v: locus + k (v - locus)
pub fn edge_value(locus: &Locus, v: f32) -> f32 {
    locus.at + locus.k * (v - locus.at)
}

// one side of a boundary: the phone's class and its loci
#[derive(Clone, Copy)]
pub struct Side {
    pub class: Class,
    pub loci: Option<&'static [Locus; 3]>,
}

// where two phones meet on one track: the value, and the ramps (samples) inside the left and the right phone
#[derive(Clone, Copy)]
pub struct Edge {
    pub value: f32,
    pub ramp_l: i32,
    pub ramp_r: i32,
}

impl Edge {
    // no boundary to cross: start on the target
    pub fn at(value: f32) -> Edge {
        Edge {
            value,
            ramp_l: 0,
            ramp_r: 0,
        }
    }
}

// tl is the left phone's end target, tr the right phone's start target
pub fn boundary(left: Side, right: Side, track: usize, tl: f32, tr: f32) -> Edge {
    let voiced = |c: Class| matches!(c, Class::Vowel | Class::Sonorant);
    if track <= F3 {
        match (left.loci, right.loci) {
            (Some(ll), None) if voiced(right.class) => {
                let x = &ll[track];
                return Edge {
                    value: edge_value(x, tr),
                    ramp_l: samples(x.ms_c),
                    ramp_r: samples(x.ms_out),
                };
            }
            (None, Some(lr)) if voiced(left.class) => {
                let x = &lr[track];
                return Edge {
                    value: edge_value(x, tl),
                    ramp_l: samples(x.ms_in),
                    ramp_r: samples(x.ms_c),
                };
            }
            _ => {}
        }
    }
    let (w, ms_l, ms_r) = BLEND[left.class as usize][right.class as usize];
    Edge {
        value: w * tl + (1.0 - w) * tr,
        ramp_l: samples(ms_l),
        ramp_r: samples(ms_r),
    }
}

// one phone's tracks over its played length: five anchors each, joined by ramps
#[derive(Clone)]
pub struct Path {
    pub len: i32, // samples
    times: [[i32; 5]; TRACKS],
    values: [[f32; 5]; TRACKS],
}

impl Path {
    pub fn new() -> Path {
        Path {
            len: 0,
            times: [[0; 5]; TRACKS],
            values: [[0.0; 5]; TRACKS],
        }
    }

    // a phone of len samples between edges left and right, with start targets a and end targets b;
    // the glide from a to b starts glide samples in
    pub fn build(
        len: i32,
        left: &[Edge; TRACKS],
        right: &[Edge; TRACKS],
        a: &[f32; TRACKS],
        b: &[f32; TRACKS],
        glide: i32,
    ) -> Path {
        let mut p = Path::new();
        p.len = len;
        for k in 0..TRACKS {
            let (mut rl, mut rr) = (left[k].ramp_r, right[k].ramp_l);
            // ramps that don't fit are scaled down together
            if rl + rr > len {
                let scale = len as f32 / (rl + rr) as f32;
                rl = (rl as f32 * scale) as i32;
                rr = (rr as f32 * scale) as i32;
            }
            // the glide ends on the second target where the exit ramp starts, unless it is too short to get there
            let span = (len - rr - glide).max(samples(GLIDE_MIN_MS));
            let target = |x: i32| {
                if x <= glide || len <= glide {
                    a[k]
                } else {
                    a[k] + (b[k] - a[k]) * ((x - glide) as f32 / span as f32).min(1.0)
                }
            };
            let (x1, x2) = (rl, len - rr);
            let g = glide.clamp(x1, x2);
            p.times[k] = [0, x1, g, x2, len];
            p.values[k] = [
                left[k].value,
                target(x1),
                target(g),
                target(x2),
                right[k].value,
            ];
        }
        p
    }

    // every track t samples in
    pub fn at(&self, t: i32) -> [f32; TRACKS] {
        let mut out = [0.0; TRACKS];
        for k in 0..TRACKS {
            out[k] = ramp_at(&self.times[k], &self.values[k], t);
        }
        out
    }
}

fn ramp_at(times: &[i32; 5], values: &[f32; 5], t: i32) -> f32 {
    for j in 1..5 {
        if t < times[j] {
            if t < times[j - 1] {
                return values[j - 1];
            }
            let share = ramp_share((t - times[j - 1]) as f32, (times[j] - times[j - 1]) as f32);
            return values[j - 1] + (values[j] - values[j - 1]) * share;
        }
    }
    values[4]
}

// how far a ramp of len samples has got at t: its speed builds up over the first corner, holds, and falls off over
// the last; a ramp too short for two corners is all corner
fn ramp_share(t: f32, len: f32) -> f32 {
    let corner = (samples(CORNER_MS) as f32).min(len / 2.0);
    let speed = 1.0 / (len - corner);
    if t < corner {
        speed * t * t / (2.0 * corner)
    } else if t > len - corner {
        1.0 - speed * (len - t) * (len - t) / (2.0 * corner)
    } else {
        speed * (t - corner / 2.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn side(class: Class, phone: u8) -> Side {
        Side {
            class,
            loci: loci(phone, false),
        }
    }

    #[test]
    fn a_consonant_boundary_follows_its_locus_equation() {
        // d before a vowel with F2 1200: 2176.1 + 0.642 (1200 - 2176.1)
        let e = boundary(
            side(Class::Obstruent, D),
            side(Class::Vowel, AA),
            F2,
            1700.0,
            1200.0,
        );
        assert!((e.value - 1549.4).abs() < 0.5, "F2 {}", e.value);
        assert_eq!((e.ramp_l, e.ramp_r), (samples(20.0), samples(20.0)));
    }

    #[test]
    fn two_vowels_blend_their_targets() {
        let e = boundary(
            side(Class::Vowel, AA),
            side(Class::Vowel, IY),
            F2,
            1000.0,
            2000.0,
        );
        assert!((e.value - 1500.0).abs() < 0.01);
    }

    #[test]
    fn a_path_runs_edge_to_target_to_edge() {
        let left = [Edge {
            value: 1000.0,
            ramp_l: 0,
            ramp_r: 100,
        }; TRACKS];
        let right = [Edge {
            value: 3000.0,
            ramp_l: 100,
            ramp_r: 0,
        }; TRACKS];
        let p = Path::build(
            1000,
            &left,
            &right,
            &[2000.0; TRACKS],
            &[2000.0; TRACKS],
            400,
        );
        assert_eq!(p.at(0)[F2], 1000.0);
        assert!((p.at(50)[F2] - 1500.0).abs() < 1.0);
        assert_eq!(p.at(500)[F2], 2000.0);
        assert_eq!(p.at(1000)[F2], 3000.0);
    }

    #[test]
    fn a_glide_reaches_its_second_target_before_the_exit_ramp() {
        let left = [Edge::at(1000.0); TRACKS];
        let right = [Edge {
            value: 1000.0,
            ramp_l: samples(40.0),
            ramp_r: 0,
        }; TRACKS];
        let len = samples(200.0);
        let p = Path::build(
            len,
            &left,
            &right,
            &[1000.0; TRACKS],
            &[2000.0; TRACKS],
            samples(50.0),
        );
        assert!(
            (p.at(len - samples(40.0))[F2] - 2000.0).abs() < 1.0,
            "F2 {}",
            p.at(len - samples(40.0))[F2]
        );
    }

    #[test]
    fn a_glide_too_short_for_its_minimum_stops_part_way() {
        // 30 ms between the glide start and the exit ramp gets half of a 60 ms glide
        let left = [Edge::at(1000.0); TRACKS];
        let right = [Edge {
            value: 1000.0,
            ramp_l: samples(20.0),
            ramp_r: 0,
        }; TRACKS];
        let len = samples(70.0);
        let p = Path::build(
            len,
            &left,
            &right,
            &[1000.0; TRACKS],
            &[2000.0; TRACKS],
            samples(20.0),
        );
        let x = p.at(len - samples(20.0))[F2];
        assert!((x - 1500.0).abs() < 10.0, "F2 {}", x);
    }

    #[test]
    fn a_ramp_one_sample_long_stays_between_its_ends() {
        // the shortest ramp is all corner, and must not overshoot
        for t in [0.0, 0.5, 1.0] {
            let share = ramp_share(t, 1.0);
            assert!((0.0..=1.0).contains(&share), "share {} at {}", share, t);
        }
    }

    #[test]
    fn ramps_that_do_not_fit_share_the_phone() {
        let left = [Edge {
            value: 1000.0,
            ramp_l: 0,
            ramp_r: 300,
        }; TRACKS];
        let right = [Edge {
            value: 1000.0,
            ramp_l: 300,
            ramp_r: 0,
        }; TRACKS];
        let p = Path::build(
            300,
            &left,
            &right,
            &[2000.0; TRACKS],
            &[2000.0; TRACKS],
            120,
        );
        // the target is touched for one instant, halfway
        assert!((p.at(150)[F2] - 2000.0).abs() < 1.0);
        assert!(p.at(100)[F2] < 2000.0 && p.at(200)[F2] < 2000.0);
    }
}
