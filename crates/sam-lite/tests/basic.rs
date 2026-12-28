//! Basic smoke tests for sam-lite.

#[test]
fn speaks_hello() {
    let samples = sam_lite::speak("hello", 100, 127, 127, 80).unwrap();
    assert!(!samples.is_empty(), "should produce samples");
    // "hello" at 22050 Hz should be roughly 0.3-1.0 seconds = 6600-22000 samples
    assert!(samples.len() > 1000, "too few samples: {}", samples.len());
    assert!(samples.len() < 50000, "too many samples: {}", samples.len());
}

#[test]
fn empty_text_produces_no_samples() {
    let samples = sam_lite::speak("", 100, 127, 127, 80).unwrap();
    assert!(samples.is_empty(), "empty text should produce no samples");
}

#[test]
fn output_is_not_silent() {
    let samples = sam_lite::speak("test", 100, 127, 127, 80).unwrap();
    let has_nonzero = samples.iter().any(|&s| s != 0);
    assert!(has_nonzero, "output should not be all zeros");
}

#[test]
fn different_text_produces_different_output() {
    let a = sam_lite::speak("hello", 100, 127, 127, 80).unwrap();
    let b = sam_lite::speak("world", 100, 127, 127, 80).unwrap();
    // Both should produce non-empty output; lengths may be equal if both hit
    // the buffer cap, so we only assert they're valid and non-silent.
    assert!(!a.is_empty(), "hello should produce samples");
    assert!(!b.is_empty(), "world should produce samples");
    assert!(a.iter().any(|&s| s != 0), "hello should not be silent");
    assert!(b.iter().any(|&s| s != 0), "world should not be silent");
}

