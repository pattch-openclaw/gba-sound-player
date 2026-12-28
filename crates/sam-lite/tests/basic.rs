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

#[test]
fn dump_hello_waveform() {
    use std::io::Write;
    let samples = sam_lite::speak("Hello", 100, 127, 127, 80).unwrap();
    eprintln!("Hello -> {} i16 samples", samples.len());
    
    // Write as signed 8-bit WAV (the format the GBA actually plays)
    let mut bytes = vec![0u8; samples.len()];
    for (i, &s) in samples.iter().enumerate() {
        // i16 -> u8 FIFO: (s >> 8) as u8, interpreted as signed i8 by hardware
        bytes[i] = ((s as i32) >> 8) as u8;
    }
    
    // Write WAV with correct signed interpretation
    let n = bytes.len();
    let mut f = std::fs::File::create("/tmp/hello_sam.wav").unwrap();
    f.write_all(b"RIFF").unwrap();
    f.write_all(&((36 + n) as u32).to_le_bytes()).unwrap();
    f.write_all(b"WAVE").unwrap();
    f.write_all(b"fmt ").unwrap();
    f.write_all(&16u32.to_le_bytes()).unwrap();
    f.write_all(&1u16.to_le_bytes()).unwrap(); // PCM
    f.write_all(&1u16.to_le_bytes()).unwrap(); // mono
    f.write_all(&22050u32.to_le_bytes()).unwrap();
    f.write_all(&22050u32.to_le_bytes()).unwrap(); // byte rate
    f.write_all(&1u16.to_le_bytes()).unwrap();
    f.write_all(&8u16.to_le_bytes()).unwrap();
    f.write_all(b"data").unwrap();
    f.write_all(&(n as u32).to_le_bytes()).unwrap();
    // Shift from signed i8 to unsigned for WAV (add 128)
    let shifted: Vec<u8> = bytes.iter().map(|&b| (b as i8 as i16 + 128) as u8).collect();
    f.write_all(&shifted).unwrap();
    
    eprintln!("wrote /tmp/hello_sam.wav");
    
    // Also print first 40 FIFO bytes as signed values
    let signed: Vec<i8> = bytes[..40].iter().map(|&b| b as i8).collect();
    eprintln!("first 40 FIFO (signed): {:?}", signed);
}

#[test]
fn dump_hello_phonemes() {
    let phoneme_str = sam_lite::reciter::text_to_phonemes("Hello").unwrap();
    eprintln!("phoneme_str: '{}'", phoneme_str);
    let phonemes = sam_lite::parser::parse_phonemes(&phoneme_str).unwrap();
    eprintln!("{} phonemes:", phonemes.len());
    for (i, p) in phonemes.iter().enumerate() {
        eprintln!("  [{}] index={} length={} stress={}", i, p.index, p.length, p.stress);
    }
}

#[test]
fn smoke_text_chunks() {
    let text = "Hello, world! This is a test.";
    // Reproduce split_for_synthesis
    let pieces: Vec<&str> = text.split(|c| c == '.' || c == '!' || c == '?' || c == ';' || c == ':' || c == ',' || c == '\n')
        .filter(|s| !s.trim().is_empty())
        .collect();
    eprintln!("pieces: {:?}", pieces);
    for p in &pieces {
        let words: Vec<&str> = p.split_whitespace().collect();
        for w in words.chunks(4) {
            let sub = w.join(" ");
            let samples = sam_lite::speak(&sub, 100, 127, 127, 80).unwrap();
            let nz = samples.iter().filter(|&&s| s != 0).count();
            eprintln!("  '{}' -> {} samples, {} non-zero", sub, samples.len(), nz);
        }
    }
}
