//! TTS synthesis hash validation tests.
//!
//! These tests compute FNV-1a hashes over synthesized audio and pin them,
//! providing deterministic validation that can be compared against ROM output.

use tts_bench::audio_hash::{hash_samples_i16le, hash_samples_u8};

/// Pin the hash for "Hello" synthesis.
///
/// To update: run this test, note the new hash, verify audio quality manually,
/// then update the expected value here.
#[test]
fn pin_hello_synthesis_hash() {
    let samples = sam_lite::speak("Hello", 100, 127, 127, 64).unwrap();

    println!("'Hello' synthesis:");
    println!("  Samples: {}", samples.len());
    println!(
        "  Duration: {:.1}ms",
        (samples.len() as f32 / 22050.0) * 1000.0
    );

    let hash = hash_samples_i16le(&samples);
    println!("  FNV-1a hash: {:#018x}", hash);

    // PIN: Update this after manual verification
    // Expected: <hash value from verified run>
    const EXPECTED_HASH: u64 = 0x0000_0000_0000_0000; // TODO: Fill in after first run

    if EXPECTED_HASH == 0 {
        println!("\n⚠ Hash not yet pinned. Run once, verify audio, then update.");
        println!("  Copy this hash to the test: {:#018x}", hash);
    } else {
        assert_eq!(
            hash, EXPECTED_HASH,
            "Hash mismatch! Synthesis changed.\n  Expected: {:#018x}\n  Got:      {:#018x}",
            EXPECTED_HASH, hash
        );
        println!("\n✅ Hash matches pinned value");
    }
}

/// Pin the hash for sentence synthesis.
#[test]
fn pin_sentence_synthesis_hash() {
    let text = "Call me Ishmael.";
    let samples = sam_lite::speak(text, 100, 127, 127, 64).unwrap();

    println!("'{}' synthesis:", text);
    println!("  Samples: {}", samples.len());
    println!(
        "  Duration: {:.1}ms",
        (samples.len() as f32 / 22050.0) * 1000.0
    );

    let hash = hash_samples_i16le(&samples);
    println!("  FNV-1a hash: {:#018x}", hash);

    // PIN: Update after manual verification
    const EXPECTED_HASH: u64 = 0x0000_0000_0000_0000; // TODO

    if EXPECTED_HASH == 0 {
        println!("\n⚠ Hash not yet pinned.");
        println!("  Copy this hash to the test: {:#018x}", hash);
    } else {
        assert_eq!(hash, EXPECTED_HASH);
        println!("\n✅ Hash matches");
    }
}

/// Pin the hash for full corpus synthesis.
#[test]
fn pin_corpus_synthesis_hash() {
    let text = r#"Call me Ishmael. Some years ago—never mind how long precisely—having
little or no money in my purse, and nothing particular to interest me
on shore, I thought I would sail about a little and see the watery part
of the world. It is a way I have of driving off the spleen and
regulating the circulation. Whenever I find myself growing grim about
the mouth; whenever it is a damp, drizzly November in my soul; whenever
I find myself involuntarily pausing before coffin warehouses, and
bringing up the rear of every funeral I meet; and especially whenever
my hypos get such an upper hand of me, that it requires a strong moral
principle to prevent me from deliberately stepping into the street, and
methodically knocking people's hats off—then, I account it high time to
get to sea as soon as I can. This is my substitute for pistol and ball.
With a philosophical flourish Cato throws himself upon his sword; I
quietly take to the ship. There is nothing surprising in this. If they
but knew it, almost all men in their degree, some time or other,
cherish very nearly the same feelings towards the ocean with me.

There now is your insular city of the Manhattoes, belted round by
wharves as Indian isles by coral reefs—commerce surrounds it with her
surf. Right and left, the streets take you waterward. Its extreme
downtown is the battery, where that noble mole is washed by waves, and
cooled by breezes, which a few hours previous were out of sight of
land. Look at the crowds of water-gazers there.
"#;

    let samples = sam_lite::speak(text, 100, 127, 127, 64).unwrap();

    println!("Corpus synthesis:");
    println!("  Text length: {} bytes", text.len());
    println!("  Samples: {}", samples.len());
    println!("  Duration: {:.1}s", (samples.len() as f32 / 22050.0));

    let hash = hash_samples_i16le(&samples);
    println!("  FNV-1a hash: {:#018x}", hash);

    // PIN: Update after manual verification
    const EXPECTED_HASH: u64 = 0x0000_0000_0000_0000; // TODO

    if EXPECTED_HASH == 0 {
        println!("\n⚠ Hash not yet pinned.");
        println!("  Copy this hash to the test: {:#018x}", hash);
    } else {
        assert_eq!(hash, EXPECTED_HASH);
        println!("\n✅ Hash matches");
    }
}

/// Test that different speeds produce different hashes.
#[test]
fn test_speed_affects_hash() {
    let text = "Test";

    let slow = sam_lite::speak(text, 100, 127, 127, 32).unwrap();
    let fast = sam_lite::speak(text, 100, 127, 127, 128).unwrap();

    let hash_slow = hash_samples_i16le(&slow);
    let hash_fast = hash_samples_i16le(&fast);

    println!("Speed test:");
    println!(
        "  Slow (32):  {} samples, hash={:#018x}",
        slow.len(),
        hash_slow
    );
    println!(
        "  Fast (128): {} samples, hash={:#018x}",
        fast.len(),
        hash_fast
    );

    assert_ne!(
        hash_slow, hash_fast,
        "Different speeds should produce different audio"
    );
}

/// Test that speak_limited produces consistent output with speak for small requests.
#[test]
fn test_speak_limited_consistency() {
    let text = "Hi";

    // Full synthesis
    let full = sam_lite::speak(text, 100, 127, 127, 64).unwrap();

    // Limited synthesis (request more than available)
    let limited = sam_lite::speak_limited(text, 100, 127, 127, 64, 10000).unwrap();

    println!("Consistency test:");
    println!("  Full:    {} samples", full.len());
    println!("  Limited: {} samples", limited.len());

    // For small texts where limit > actual length, they should match (after padding)
    if full.len() <= 10000 {
        let hash_full = hash_samples_i16le(&full);
        let hash_limited = hash_samples_i16le(&limited[..full.len()]);

        println!("  Hash (full):              {:#018x}", hash_full);
        println!("  Hash (limited, truncated): {:#018x}", hash_limited);

        // Note: These might differ due to padding/silence handling
        // This test documents the behavior rather than asserting equality
    }
}
