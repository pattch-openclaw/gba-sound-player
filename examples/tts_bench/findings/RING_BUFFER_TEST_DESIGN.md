# Ring Buffer Drain Test - Design Document

## Objective

Make direct assertions about the **internal ring buffer state** at two critical points:
1. During synthesis: assert non-zero audio content exists
2. After synthesizing silence: assert ring buffer is properly drained/empty

## The Problem We're Testing For

The user reports that corpus audio "eventually does produce sound, it's just badly glitchy." This suggests:
- Audio IS being synthesized (not all silence)
- But something is wrong with how it's being played back
- Possible causes: samples lost during drain, timing issues, buffer corruption

## Test Strategy

### Phase 1: Synthesize and Verify Content
```rust
source.feed("Hello").unwrap();

// Pull samples and ASSERT they're non-zero
loop {
    let n = source.pull_frame(&mut staging)?;
    
    // ASSERTION: Ring buffer has audio content
    assert!(staging[..n].iter().any(|&s| s != 0),
            "Ring buffer should contain non-zero audio!");
}
```

**What this proves**: Synthesis is producing real audio, not just silence.

### Phase 2: Synthesize Silence and Drain
```rust
// Now synthesize silence (or let synthesis complete)
// Keep pulling until source.is_finished()

loop {
    match source.pull_frame(&mut staging) {
        Ok(0) => break,  // No more samples
        Ok(n) => {
            // Collect these samples for analysis
            drain_samples.extend_from_slice(&staging[..n]);
        }
        Err(_) => break,
    }
}

// ASSERTION: Source is finished
assert!(source.is_finished());

// ASSERTION: Final pull returns 0 or all zeros
match source.pull_frame(&mut staging) {
    Ok(0) => {} // Good
    Ok(n) => {
        // ASSERTION: All samples are zero (silence)
        assert!(staging[..n].iter().all(|&s| s == 0),
                "Ring buffer should be empty after drain!");
    }
    Err(_) => {} // Also OK
}
```

**What this proves**: The drain mechanism properly empties the ring buffer.

## Expected Outcomes

### If Test PASSES ✅
- Ring buffer contains audio during synthesis
- Ring buffer is properly drained after synthesis completes
- **Conclusion**: Data pipeline is working correctly
- **Next step**: Investigate audio hardware timing/DMA issues

### If Phase 1 FAILS ❌
- Ring buffer is all zeros during synthesis
- **Conclusion**: Synthesis or buffer management has a bug
- **Next step**: Debug why samples aren't reaching the ring buffer

### If Phase 2 FAILS ❌
- Ring buffer still has content after drain should be complete
- **Conclusion**: Drain mechanism isn't working properly
- **Possible causes**:
  - Samples being lost/corrupted during drain
  - Buffer position tracking is wrong
  - pending_samples not being cleared properly

## Why This Matters

The current diagnostics only check the "first chunk" of the ring buffer, which for longer texts might be silence (leading silence issue). This test checks the **entire lifecycle**:

1. Content exists during synthesis ✓/✗
2. Content is properly removed after drain ✓/✗

This will tell us definitively whether:
- The problem is in data generation (Phase 1 fails)
- The problem is in data consumption/draining (Phase 2 fails)  
- The problem is elsewhere (both phases pass, but audio still glitches)

## Implementation Notes

Due to GBA target limitations, we can't run standard Rust tests. Options:

1. **Add self-test to ROM**: Run the test logic inside main.rs and print results
2. **Host-side simulation**: Mock the TTS source and test buffer management logic
3. **Instrumented ROM**: Add detailed logging throughout the pipeline and analyze logs

Option 1 is most direct - add a diagnostic mode to the ROM that runs this test automatically.
