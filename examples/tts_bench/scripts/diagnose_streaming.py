#!/usr/bin/env python3
"""
Diagnostic script to analyze TTS streaming pipeline behavior.

This script helps determine if the issue is in the ring buffer or the audio hardware timing.
"""

import subprocess
import sys

def run_rom_test(rom_path, test_name):
    """Run a ROM and capture its output."""
    print(f"\n{'='*60}")
    print(f"Testing: {test_name}")
    print(f"ROM: {rom_path}")
    print('='*60)
    
    result = subprocess.run(
        ["timeout", "-k", "5", "10", "mgba-test-runner", rom_path],
        capture_output=True,
        text=True,
        timeout=30
    )
    
    output = result.stdout
    
    # Look for key indicators
    lines = output.split('\n')
    
    print("\nKey log lines:")
    for line in lines:
        if any(keyword in line for keyword in [
            "feed:", "starting playback", "PASS", "FAIL",
            "DEBUG pull", "staging[", "non-zero", "samples"
        ]):
            print(f"  {line}")
    
    # Check for specific issues
    print("\nAnalysis:")
    
    if "feed:" in output:
        feed_line = [l for l in lines if "feed:" in l][0]
        print(f"  ✓ Feed detected: {feed_line}")
    
    if "starting playback" in output:
        playback_line = [l for l in lines if "starting playback" in l][0]
        print(f"  ✓ Playback started: {playback_line}")
    
    # Count DEBUG pull lines
    debug_pulls = [l for l in lines if "DEBUG pull" in l]
    print(f"  Debug pulls: {len(debug_pulls)}")
    
    # Check sample values
    staging_lines = [l for l in lines if "staging[" in l]
    if staging_lines:
        print(f"  Sample values shown: {len(staging_lines)}")
        
        # Extract sample values
        values = []
        for line in staging_lines[:20]:  # First 20 samples
            if "=" in line:
                try:
                    val = int(line.split("=")[1].split()[0])
                    values.append(val)
                except:
                    pass
        
        if values:
            non_zero = sum(1 for v in values if v != 0)
            print(f"    Non-zero samples: {non_zero}/{len(values)}")
            
            if non_zero == 0:
                print("    ⚠ WARNING: All samples are zero (silence)!")
            elif non_zero < len(values) / 2:
                print("    ⚠ WARNING: Most samples are zero")
            else:
                print("    ✓ Good audio content detected")
    
    if "PASS" in output:
        print("  ✓ Test PASSED")
    elif "FAIL" in output:
        print("  ✗ Test FAILED")
    
    return output

def main():
    print("TTS Streaming Pipeline Diagnostic")
    print("="*60)
    
    # Test Hello ROM
    hello_output = run_rom_test(
        "/home/pi/gba-sound-player/tts-bench.gba",
        "Hello fixture"
    )
    
    # Test corpus ROM  
    corpus_output = run_rom_test(
        "/home/pi/gba-sound-player/tts-bench-corpus.gba",
        "Moby Dick corpus"
    )
    
    print("\n" + "="*60)
    print("CONCLUSION")
    print("="*60)
    print("""
If both ROMs show:
  - Non-zero sample values in debug output
  - PASS verdict
  - Reasonable number of samples

Then the ring buffer and synthesis pipeline are working correctly.
The issue is likely in the audio hardware timing or DMA configuration.

If samples are all zero or very few non-zero samples:
  - The synthesis or buffer management has a bug
  - Samples are being lost or not generated properly
""")

if __name__ == "__main__":
    main()
