//! Q22's host gate: the clock and the chain shape are **separate declarations**, and only a
//! pairing that has been measured links. Under `--features shape-uli2,clock-c32768` this binary
//! pairs the ULI2 chain with the `c32768` profile — the one pairing of the four that is admissible
//! for that shape. The default build remains the FLAC chain at `c16384`, and there is no
//! `backend-uli2` module yet (W3.3). The FLAC-asset suites (`album_pack_host`, `album_seam_host`)
//! are gated off here because they read the FLAC-baked `ALBM1` at the other clock.
#![cfg(all(feature = "shape-uli2", feature = "clock-c32768"))]

use album_player::{clock_profiles, geometry, meta, nodiv};

#[test]
fn the_build_pairs_the_uli2_shape_with_the_c32768_profile() {
    // The pairing, stated as a pairing: a shape and a clock, each named.
    assert_eq!(geometry::ACTIVE_SHAPE, geometry::ULI2_SHAPE);
    assert_eq!(clock_profiles::ACTIVE.name, "c32768");
    assert_eq!(geometry::ACTIVE, geometry::ULI2);
    assert_eq!(
        geometry::ACTIVE,
        geometry::ULI2_SHAPE.at(clock_profiles::ACTIVE)
    );
    assert_eq!(geometry::RATE_HZ, clock_profiles::C32768.rate_hz);
    assert_eq!(geometry::RATE_HZ, 32_768);
    assert_eq!(geometry::RATE_LOG2, 15);
    assert_eq!(geometry::CHUNK_SAMPLES, 512);
    assert_eq!(geometry::FRAME_SAMPLES, 512);
    assert_eq!(geometry::TICKS_PER_SAMPLE, 512);
    assert_eq!(geometry::PERIOD_CYCLES, 262_144);
    assert_eq!(geometry::DMA_WORDS, 128);
    assert_eq!(geometry::RING_CHUNKS, 16);
    assert_eq!(geometry::RING_SAMPLES, 8_192);
    assert_eq!(geometry::PREFILL_CHUNKS, 8);
    assert_eq!(geometry::PREFILL_SAMPLES, 4_096);
    assert_eq!(geometry::PREFILL_FRAMES, 8);
}

#[test]
fn a_chain_shape_states_no_clock_and_admits_only_measured_ones() {
    // The half of Q22 that lives in `geometry.rs`: a `ChainShape` has no rate field to get wrong,
    // and the clocks it names are exactly the ones its figures were taken at. Both lists have one
    // member today; that is a statement about what has been measured, not a permanent limit — see
    // `every_chain_shape_admits_only_declared_clocks_and_at_least_one` in the register suite, which
    // deliberately does not pin the cardinality of the profile table.
    assert_eq!(geometry::ULI2_SHAPE.admissible_clocks.len(), 1);
    assert_eq!(geometry::FLAC_SHAPE.admissible_clocks.len(), 1);
    assert!(geometry::ULI2_SHAPE.admits(&clock_profiles::C32768));
    assert!(!geometry::ULI2_SHAPE.admits(&clock_profiles::C16384));
    assert!(geometry::FLAC_SHAPE.admits(&clock_profiles::C16384));
    assert!(!geometry::FLAC_SHAPE.admits(&clock_profiles::C32768));
    // Deriving the unmeasured pairing is arithmetically legal and product-wise unmeasured: the
    // refusal is the `admits` set, not an impossibility in the arithmetic. What is asserted here is
    // that the derivation *runs* and that its answer is a different set of figures from the
    // measured one's — a re-measurement, which is exactly why the set exists.
    let unmeasured = geometry::ULI2_SHAPE.at(&clock_profiles::C16384);
    assert_eq!(unmeasured.ticks_per_sample, 1_024);
    assert_eq!(unmeasured.period_cycles, 512 * 1_024);
    assert_ne!(unmeasured.ring_chunks, geometry::ULI2.ring_chunks);
    assert_ne!(unmeasured.prefill_chunks, geometry::ULI2.prefill_chunks);
    assert_ne!(unmeasured.ring_samples, geometry::ULI2.ring_samples);
}

#[test]
fn the_two_shapes_differ_only_in_the_facts_a_shape_owns() {
    // A shape's facts are its period, its frame and its two depths — never its clock, and never a
    // hardware constant. `derive` is shared code; if a shape ever carried a rate this comparison
    // would have nothing to say.
    for shape in [geometry::FLAC_SHAPE, geometry::ULI2_SHAPE] {
        for clock in clock_profiles::ALL {
            let g = shape.at(clock);
            assert_eq!(g.rate_hz, clock.rate_hz);
            assert_eq!(g.ticks_per_sample, clock.ticks_per_sample().unwrap());
            assert_eq!(
                g.period_cycles,
                shape.chunk_samples * clock.ticks_per_sample().unwrap()
            );
            assert_eq!(g.ring_samples, g.ring_chunks * shape.chunk_samples);
            assert_eq!(g.prefill_samples, g.prefill_chunks * shape.chunk_samples);
        }
    }
}

#[test]
fn the_uli2_shape_holds_the_same_invariants_as_flac() {
    for arm in [geometry::FLAC, geometry::ULI2] {
        assert!(arm.ring_samples > arm.prefill_samples + arm.frame_samples);
        assert!(arm.ring_samples >= arm.frame_samples + arm.chunk_samples);
        assert_eq!(arm.chunk_samples % 4, 0);
        assert_eq!(arm.dma_words * 4, arm.chunk_samples);
        assert_eq!(arm.period_cycles, arm.chunk_samples * arm.ticks_per_sample);
        assert_eq!(
            (arm.prefill_samples + arm.frame_samples - 1) / arm.frame_samples,
            if arm == geometry::FLAC { 5 } else { 8 }
        );
    }
}

#[test]
fn flac_is_still_the_shipped_configuration_and_its_figures_did_not_move() {
    assert_eq!(geometry::FLAC.rate_hz, 16_384);
    assert_eq!(geometry::FLAC.ticks_per_sample, 1_024);
    assert_eq!(geometry::FLAC.period_cycles, 573_440);
    assert_eq!(geometry::FLAC.ring_chunks, 36);
    assert_eq!(geometry::FLAC.prefill_chunks, 16);
}

#[test]
fn the_manifest_clock_is_the_selected_clock_profile() {
    assert_eq!(meta::PRODUCT_RATE_HZ, geometry::RATE_HZ);
    assert_eq!(meta::PRODUCT_RATE_HZ, clock_profiles::ACTIVE.rate_hz);
    assert_eq!(meta::PRODUCT_RATE_HZ, 32_768);
    assert_eq!(meta::PRODUCT_RATE_HZ, 1 << geometry::RATE_LOG2);
}

#[test]
fn the_rate_contract_is_identity_or_refusal_for_the_selected_clock() {
    assert_eq!(geometry::playback_rate_for_stream(32_768), Some(32_768));
    assert_eq!(geometry::playback_rate_for_stream(16_384), None);
    assert_eq!(geometry::playback_rate_for_stream(0), None);
}

#[test]
fn nodiv_carries_both_clock_shifts_and_the_uli2_one_is_15() {
    assert_eq!(nodiv::RATE_LOG2_16K, 14);
    assert_eq!(nodiv::RATE_LOG2_32K, 15);
    assert_eq!(nodiv::seconds_at(32_768, nodiv::RATE_LOG2_32K), 1);
    assert_eq!(nodiv::label_at(32_768, nodiv::RATE_LOG2_32K), (0, 1));
}
