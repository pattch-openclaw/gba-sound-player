#!/usr/bin/env python3
"""
Validate GBA ROM audio output against reference WAV files.

This script:
1. Runs a TTS ROM on mGBA with audio capture enabled
2. Extracts the audio output
3. Compares it to the reference WAV file
4. Reports match/mismatch with detailed metrics

Usage:
    python3 validate_rom_audio.py <rom_path> <reference_wav> [--tolerance N]
    
Example:
    python3 validate_rom_audio.py tts-bench-hello.gba reference_hello.wav
"""

import argparse
import hashlib
import subprocess
import sys
import wave
from pathlib import Path
import numpy as np

def compute_sha256(filepath: Path) -> str:
    """Compute SHA256 hash of a file."""
    sha256_hash = hashlib.sha256()
    with open(filepath, "rb") as f:
        for byte_block in iter(lambda: f.read(4096), b""):
            sha256_hash.update(byte_block)
    return sha256_hash.hexdigest()

def run_rom_with_audio_capture(rom_path: Path, output_wav: Path) -> bool:
    """Run ROM on mGBA and capture audio output."""
    # This is a placeholder - actual implementation depends on mGBA's audio capture API
    # For now, we'll assume the ROM can be configured to dump audio to a file
    
    print(f"Running {rom_path.name} with audio capture...")
    
    # TODO: Implement actual mGBA audio capture
    # Options:
    # 1. Use mGBA's Lua scripting API to capture audio buffer
    # 2. Modify the ROM to write audio samples to a file via mGBA's IO interface
    # 3. Use mGBA's debugger to extract audio memory
    
    print("  ⚠ Audio capture not yet implemented")
    print("  This requires mGBA integration or ROM modification")
    
    return False

def compare_wav_files(ref_path: Path, test_path: Path, tolerance: float = 0.1) -> dict:
    """Compare two WAV files and return comparison metrics."""
    
    with wave.open(str(ref_path), 'rb') as ref_wav, wave.open(str(test_path), 'rb') as test_wav:
        # Check basic properties
        if ref_wav.getnchannels() != test_wav.getnchannels():
            return {"error": f"Channel count mismatch: {ref_wav.getnchannels()} vs {test_wav.getnchannels()}"}
        
        if ref_wav.getframerate() != test_wav.getframerate():
            return {"error": f"Sample rate mismatch: {ref_wav.getframerate()} vs {test_wav.getframerate()}"}
        
        if ref_wav.getsampwidth() != test_wav.getsampwidth():
            return {"error": f"Sample width mismatch: {ref_wav.getsampwidth()} vs {test_wav.getsampwidth()}"}
        
        # Read samples
        ref_frames = ref_wav.readframes(ref_wav.getnframes())
        test_frames = test_wav.readframes(test_wav.getnframes())
        
        # Convert to numpy arrays for analysis
        ref_samples = np.frombuffer(ref_frames, dtype=np.int16)
        test_samples = np.frombuffer(test_frames, dtype=np.int16)
        
        # Check length match (allow small differences due to timing)
        len_diff = abs(len(ref_samples) - len(test_samples))
        len_tolerance = int(len(ref_samples) * 0.05)  # 5% tolerance
        
        if len_diff > len_tolerance:
            return {
                "error": f"Length mismatch: {len(ref_samples)} vs {len(test_samples)} (diff: {len_diff})"
            }
        
        # Align lengths for comparison
        min_len = min(len(ref_samples), len(test_samples))
        ref_aligned = ref_samples[:min_len]
        test_aligned = test_samples[:min_len]
        
        # Compute metrics
        mse = np.mean((ref_aligned.astype(float) - test_aligned.astype(float)) ** 2)
        rmse = np.sqrt(mse)
        
        # Normalized RMS difference
        ref_rms = np.sqrt(np.mean(ref_aligned.astype(float) ** 2))
        test_rms = np.sqrt(np.mean(test_aligned.astype(float) ** 2))
        rms_diff = abs(ref_rms - test_rms) / max(ref_rms, 1e-6)
        
        # Correlation
        correlation = np.corrcoef(ref_aligned, test_aligned)[0, 1]
        
        return {
            "length_match": len_diff <= len_tolerance,
            "rmse": float(rmse),
            "rms_difference_percent": float(rms_diff * 100),
            "correlation": float(correlation),
            "pass": correlation > (1.0 - tolerance) and rms_diff < tolerance
        }

def main():
    parser = argparse.ArgumentParser(description="Validate ROM audio against reference")
    parser.add_argument("rom", type=Path, help="Path to GBA ROM file")
    parser.add_argument("reference", type=Path, help="Path to reference WAV file")
    parser.add_argument("--tolerance", type=float, default=0.1, 
                        help="Tolerance for comparison (default: 0.1 = 10%%)")
    
    args = parser.parse_args()
    
    print(f"=== ROM Audio Validation ===\n")
    print(f"ROM:       {args.rom}")
    print(f"Reference: {args.reference}")
    print(f"Tolerance: {args.tolerance * 100:.1f}%\n")
    
    # Check reference file exists and get its hash
    if not args.reference.exists():
        print(f"❌ Reference file not found: {args.reference}")
        sys.exit(1)
    
    ref_hash = compute_sha256(args.reference)
    print(f"Reference SHA256: {ref_hash}\n")
    
    # TODO: Implement actual ROM audio capture and comparison
    print("⚠ ROM audio capture not yet implemented")
    print("\nThis requires one of:")
    print("  1. mGBA Lua scripting API for audio buffer extraction")
    print("  2. ROM modification to dump audio samples via mGBA IO")
    print("  3. Debugger-based memory extraction from running ROM")
    print("\nFor now, manual listening comparison is the validation method.")

if __name__ == "__main__":
    main()
