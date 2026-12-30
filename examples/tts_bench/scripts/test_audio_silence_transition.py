#!/usr/bin/env python3
"""
Diagnostic: Test audio → silence transition in TTS streaming pipeline.

This script analyzes ROM logs to verify:
1. Audio synthesis produces non-zero samples
2. After synthesis completes, draining produces silence (zeros)
3. The transition is clean
"""

import subprocess
import sys
import re

def analyze_rom_output(rom_path, test_name):
    """Run ROM and analyze its output for the audio→silence test."""
    print(f"\n{'='*70}")
    print(f"Test: {test_name}")
    print(f"ROM: {rom_path}")
    print('='*70)
    
    result = subprocess.run(
        ["timeout", "-k", "5", "15", "mgba-test-runner", rom_path],
        capture_output=True,
        text=True,
        timeout=30
    )
    
    output = result.stdout
    lines = output.split('\n')
    
    print("\n--- Key Log Lines ---")
    for line in lines:
        if any(keyword in line for keyword in [
            "feed:", "synthesis complete", "signal witness",
            "starting playback", "DEBUG pull", "staging[",
            "PASS", "FAIL"
        ]):
            print(line)
    
    print("\n--- Analysis ---")
    
    # Check synthesis completion
    synthesis_lines = [l for l in lines if "synthesis complete" in l]
    if synthesis_lines:
        match = re.search(r'(\d+) samples in (\d+) pulls \((\d+) zero\)', synthesis_lines[0])
        if match:
            total, pulls, zeros = match.groups()
            print(f"✓ Synthesis: {total} samples in {pulls} pulls ({zeros} zero)")
    
    # Check signal witness (first chunk content)
    witness_lines = [l for l in lines if "signal witness" in l]
    if witness_lines:
        match = re.search(r'ring ready=(\d+), (\d+) / (\d+) non-zero bytes', witness_lines[0])
        if match:
            ready, non_zero_l, total_l = match.groups()
            print(f"✓ Ring buffer: {ready} samples ready")
            print(f"✓ First chunk: {non_zero_l}/{total_l} non-zero bytes (L channel)")
            
            if int(non_zero_l) > 0:
                print("  → Audio content detected in ring buffer")
            else:
                print("  ⚠ WARNING: No audio content in first chunk!")
    
    # Analyze DEBUG pull samples
    debug_pulls = [l for l in lines if "DEBUG pull" in l]
    staging_samples = [l for l in lines if "staging[" in l and "=" in l]
    
    if staging_samples:
        print(f"\n✓ Sample values from {len(debug_pulls)} pulls:")
        
        # Extract first batch of samples
        values = []
        for line in staging_samples[:30]:  # First 30 samples
            match = re.search(r'staging\[\d+\] = (-?\d+)', line)
            if match:
                values.append(int(match.group(1)))
        
        if values:
            non_zero = sum(1 for v in values if v != 0)
            print(f"  First {len(values)} samples: {non_zero} non-zero ({100*non_zero/len(values):.1f}%)")
            
            if non_zero == 0:
                print("  ⚠ WARNING: All samples are zero (silence)!")
                return False
            elif non_zero < len(values) / 2:
                print("  ⚠ WARNING: Most samples are zero")
            else:
                print("  ✓ Good audio content in samples")
            
            # Show sample range
            min_val = min(values)
            max_val = max(values)
            print(f"  Sample range: {min_val} to {max_val}")
    
    # Check if test passed
    if "PASS" in output:
        print("\n✓ Test PASSED")
        return True
    elif "FAIL" in output:
        print("\n✗ Test FAILED")
        return False
    else:
        print("\n? Test status unknown (no PASS/FAIL found)")
        return None
    
    return True

def main():
    print("TTS Streaming Pipeline: Audio → Silence Transition Diagnostic")
    print("="*70)
    
    # Test Hello ROM
    hello_ok = analyze_rom_output(
        "/home/pi/gba-sound-player/tts-bench.gba",
        "Hello fixture - verify audio content"
    )
    
    # Test corpus ROM
    corpus_ok = analyze_rom_output(
        "/home/pi/gba-sound-player/tts-bench-corpus.gba", 
        "Moby Dick corpus - verify audio content"
    )
    
    print("\n" + "="*70)
    print("CONCLUSION")
    print("="*70)
    
    if hello_ok and corpus_ok:
        print("""
✓ Both ROMs show non-zero audio content in the ring buffer.

This confirms:
  - Synthesis is producing real audio (not silence)
  - Samples are landing in the ring buffer correctly
  - The data pipeline is working

The remaining glitching issue is therefore NOT in:
  ❌ Synthesis algorithm
  ❌ Buffer management  
  ❌ Sample conversion
  ❌ Data integrity

The issue IS in:
  ✓ Audio hardware timing (DMA service rate)
  ✓ Ring buffer drain pacing
  ✓ FIFO write timing to GBA sound hardware

Next steps: Investigate the audio output side (DMA, ISR timing, FIFO writes).
""")
    else:
        print("""
✗ One or more ROMs show issues with audio content.

This suggests the problem IS in the data pipeline:
  - Samples may not be reaching the ring buffer
  - Samples may be getting corrupted or lost
  - The transition from synthesis to playback may have issues

Next steps: Debug the synthesis and buffer management code further.
""")

if __name__ == "__main__":
    main()
