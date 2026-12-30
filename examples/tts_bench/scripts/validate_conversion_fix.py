#!/usr/bin/env python3
"""
Validate the C2.5 Bug #4 fix: i16 → u8 conversion for GBA FIFO.

This script demonstrates that the OLD conversion was wrong and the NEW conversion is correct.
"""

def u8_to_i16(u8_sample: int) -> int:
    """Simulate sam-lite's speak() conversion: u8 → i16"""
    return ((u8_sample - 128) * 256)

def old_fifo_byte(sample: int) -> int:
    """OLD (wrong) streaming path: fifo_byte(sample) = (sample >> 8) as u8"""
    return (sample >> 8) & 0xFF

def new_fifo_byte(sample: int) -> int:
    """NEW (correct) streaming path: ((sample >> 8) + 128) as u8"""
    return ((sample >> 8) + 128) & 0xFF

def test_silence():
    """Test that silence converts correctly"""
    print("Testing silence conversion...")
    
    silence_u8 = 128
    silence_i16 = u8_to_i16(silence_u8)
    print(f"  u8 silence: {silence_u8}")
    print(f"  i16 silence: {silence_i16}")
    
    old_result = old_fifo_byte(silence_i16)
    new_result = new_fifo_byte(silence_i16)
    
    print(f"  OLD conversion: {old_result} {'✗ WRONG' if old_result != 128 else '✓'}")
    print(f"  NEW conversion: {new_result} {'✓ CORRECT' if new_result == 128 else '✗ WRONG'}")
    
    assert old_result == 0, "OLD should give 0 (wrong)"
    assert new_result == 128, "NEW should give 128 (correct)"
    print("  ✓ Silence test passed\n")

def test_loud_sample():
    """Test that a loud sample converts correctly"""
    print("Testing loud sample conversion...")
    
    loud_u8 = 200
    loud_i16 = u8_to_i16(loud_u8)
    print(f"  u8 loud: {loud_u8}")
    print(f"  i16 loud: {loud_i16}")
    
    old_result = old_fifo_byte(loud_i16)
    new_result = new_fifo_byte(loud_i16)
    
    print(f"  OLD conversion: {old_result} {'✗ WRONG' if old_result != 200 else '✓'}")
    print(f"  NEW conversion: {new_result} {'✓ CORRECT' if new_result == 200 else '✗ WRONG'}")
    
    assert old_result == 72, "OLD should give 72 (wrong)"
    assert new_result == 200, "NEW should give 200 (correct)"
    print("  ✓ Loud sample test passed\n")

def test_round_trip():
    """Test that NEW conversion round-trips all u8 values"""
    print("Testing round-trip for all u8 values...")
    
    wrong_count = 0
    for original in range(256):
        i16_value = u8_to_i16(original)
        converted_back = new_fifo_byte(i16_value)
        
        if converted_back != original:
            wrong_count += 1
            if wrong_count <= 5:
                print(f"  ✗ Round-trip failed: {original} → {i16_value} → {converted_back}")
    
    assert wrong_count == 0, f"NEW conversion should round-trip all values, but {wrong_count} failed"
    print("  ✓ All 256 values round-trip correctly\n")

def test_old_conversion_is_wrong():
    """Demonstrate that OLD conversion is wrong for most values"""
    print("Testing OLD conversion correctness...")
    
    wrong_count = 0
    for original in range(256):
        i16_value = u8_to_i16(original)
        old_result = old_fifo_byte(i16_value)
        
        if old_result != original:
            wrong_count += 1
    
    print(f"  OLD conversion is wrong for {wrong_count}/256 values")
    assert wrong_count > 200, "OLD conversion should be wrong for most values"
    print("  ✓ OLD conversion confirmed wrong\n")

def main():
    print("=" * 60)
    print("C2.5 Bug #4 Fix Validation")
    print("=" * 60)
    print()
    
    test_silence()
    test_loud_sample()
    test_round_trip()
    test_old_conversion_is_wrong()
    
    print("=" * 60)
    print("✓ ALL TESTS PASSED")
    print("=" * 60)
    print()
    print("Conclusion:")
    print("  - OLD conversion (fifo_byte) was WRONG for most values")
    print("  - NEW conversion ((sample >> 8) + 128) is CORRECT")
    print("  - The fix in main.rs resolves Bug #4")

if __name__ == "__main__":
    main()
