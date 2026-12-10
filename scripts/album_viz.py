#!/usr/bin/env python3
"""Album PCM → `ALVZ1`, the visualiser's timeline (ALBUM-PLAYER.md §8, `crates/gba-viz/README.md`).

The analysis is offline: loudness and onsets are computed once per album, at bake time, on the
album's own sample clock, and the ROM only reads the table. This tool owns the analysis and the
bytes. `album_bake.py` owns which tracks, in which order, at which clock, and whether `[viz]` asked
for anything at all — an album that did not opt in never imports this module, so it pays no bake
time.

Input is the bake's own prepared tracks (16-bit stereo WAV at the album clock), each with the
sample count `ALBM1` gives it. A track shorter than its count (the ULI2 bake pads every track to
whole periods) is padded with silence here too, so the timeline is `ALBM1`'s exactly.

    album_viz.py --rate 32768 --streams loud,beat --track a.wav:1572864 --track b.wav:96000 --out x.bin
    album_viz.py --self-test
"""
from __future__ import annotations

import argparse
import math
import struct
import sys
import tempfile
import wave
from pathlib import Path

MAGIC = b"ALVZ"
VERSION = 1
HEADER_BYTES = 32
TICK_HZ = 32
STREAM_BITS = {"loud": 1 << 0, "beat": 1 << 1}
STREAMS_RESERVED = {"bands": "PV-8: twelve log-spaced bands, ~243 KB per 45 min, refused until a visualiser reads it"}

# `loud`: 15 steps over the 24 dB below the album's own reference; instant attack, 20 dB/s release.
LOUD_RANGE_DB = 24.0
LOUD_REFERENCE_PERCENTILE = 99.5
LOUD_RELEASE_DB_PER_S = 20.0
SILENCE_RMS = 1e-5  # below about -100 dBFS a tick is digital silence, not a level

# `beat`: spectral flux, peak-picked against a local median, gated in near-silence.
BEAT_MEDIAN_TICKS = 8        # the local median spans ±8 ticks (~0.5 s)
BEAT_PEAK_TICKS = 2          # a peak is the largest flux within ±2 ticks
BEAT_RATIO = 1.5             # and at least 1.5× its local median
BEAT_REFRACTORY_TICKS = 7    # ~0.2 s between onsets
BEAT_GATE_DB = 40.0          # no onset in a tick 40 dB under the reference


class Refusal(Exception):
    def __init__(self, rule: str, detail: str) -> None:
        super().__init__(f"{rule}: {detail}")
        self.rule = rule
        self.detail = detail


def fnv1a32(data: bytes) -> int:
    value = 0x811C9DC5
    for byte in data:
        value = ((value ^ byte) * 0x01000193) & 0xFFFFFFFF
    return value


def tick_shift_for(rate_hz: int) -> int:
    """A tick is 1/32 s, and it must be a power of two of samples, so the ROM shifts instead of dividing."""
    per_tick = rate_hz // TICK_HZ
    if rate_hz % TICK_HZ or per_tick & (per_tick - 1) or not 6 <= per_tick.bit_length() - 1 <= 14:
        raise Refusal(
            "viz-tick-not-shift",
            f"a {rate_hz} Hz clock does not give a power-of-two tick of 1/{TICK_HZ} s; ALVZ1 maps a "
            "sample to a tick with a shift (§6), so this clock needs its own tick rule before it can carry viz",
        )
    return per_tick.bit_length() - 1


def check_streams(streams: list[str]) -> list[str]:
    """The names, validated and in bit order. A reserved stream is refused by name, never ignored."""
    for name in streams:
        if name in STREAMS_RESERVED:
            raise Refusal("viz-stream-not-built", f"[viz] stream {name!r} is not built — {STREAMS_RESERVED[name]}")
        if name not in STREAM_BITS:
            raise Refusal(
                "viz-stream-unknown",
                f"[viz] stream {name!r} is not one of {', '.join(STREAM_BITS)} (crates/gba-viz/README.md)",
            )
    if len(set(streams)) != len(streams):
        raise Refusal("viz-stream-unknown", f"[viz] streams {streams} names a stream twice")
    return sorted(streams, key=lambda name: STREAM_BITS[name])


def blob_bytes(album_samples: int, rate_hz: int, streams: list[str]) -> int:
    """`build`'s blob size, without the audio: the header, `loud` at a nibble per pair of ticks and
    `beat` at a bit per tick (README.md's table). The bake's pre-encode fit estimate reads it, and
    `build` asserts it, so the two cannot drift."""
    names = check_streams(streams)
    n_ticks = -(-album_samples // (1 << tick_shift_for(rate_hz)))
    return (HEADER_BYTES + (-(-n_ticks // 4) if "loud" in names else 0)
            + (-(-n_ticks // 8) if "beat" in names else 0))


def read_track(path: Path, n_samples: int, rate_hz: int):
    """One prepared track as int16 stereo, padded with silence to `n_samples`."""
    import numpy as np

    with wave.open(str(path), "rb") as w:
        if (w.getframerate(), w.getnchannels(), w.getsampwidth()) != (rate_hz, 2, 2):
            raise Refusal(
                "viz-source",
                f"{path}: {w.getframerate()} Hz / {w.getnchannels()} ch / {8 * w.getsampwidth()} bit, "
                f"the prepared profile is {rate_hz} Hz / 2 ch / 16 bit",
            )
        frames = w.getnframes()
        if frames > n_samples:
            raise Refusal("viz-source", f"{path}: {frames} samples, more than the {n_samples} ALBM1 gives it")
        pcm = np.frombuffer(w.readframes(frames), dtype="<i2").reshape(-1, 2)
    if frames < n_samples:
        pcm = np.concatenate([pcm, np.zeros((n_samples - frames, 2), dtype=np.int16)])
    return pcm


def _loud(blocks, np) -> tuple[bytes, float]:
    """Mono, 16 Hz: per tick and channel RMS → dB with release; each level is the largest of its
    pair of ticks × both channels, quantised to 15 steps under the album's reference and packed two
    levels a byte, low nibble first (README.md)."""
    rms = np.sqrt(np.mean(blocks * blocks, axis=1))  # (n_ticks, 2)
    audible = rms[rms > SILENCE_RMS]
    reference_db = (
        float(20.0 * np.log10(np.percentile(audible, LOUD_REFERENCE_PERCENTILE))) if audible.size else 0.0
    )
    db = 20.0 * np.log10(np.maximum(rms, SILENCE_RMS))
    release = LOUD_RELEASE_DB_PER_S / TICK_HZ
    held = np.empty_like(db)
    held[0] = db[0]
    for i in range(1, len(db)):
        held[i] = np.maximum(db[i], held[i - 1] - release)
    peak = held.max(axis=1)  # the louder channel, per tick
    if len(peak) % 2:
        peak = np.append(peak, peak[-1])
    peak = peak.reshape(-1, 2).max(axis=1)  # the louder tick of each pair: 16 Hz
    steps = np.floor((peak - (reference_db - LOUD_RANGE_DB)) / LOUD_RANGE_DB * 15.0 + 0.5)
    level = np.clip(steps, 0, 15).astype(np.uint8)
    if len(level) % 2:
        level = np.append(level, np.uint8(0))  # the unused trailing nibble is zero
    return (level[0::2] | (level[1::2] << 4)).astype(np.uint8).tobytes(), reference_db


def _beat(blocks, reference_db: float, np) -> tuple[bytes, int]:
    """Spectral flux on the mono mix, one spectrum a tick, peak-picked with a refractory period."""
    n_ticks, per_tick = blocks.shape[0], blocks.shape[1]
    mono = blocks.mean(axis=2)
    window = np.hanning(per_tick).astype(np.float32)
    spectrum = np.log1p(100.0 * np.abs(np.fft.rfft(mono * window, axis=1)))
    flux = np.zeros(n_ticks)
    flux[1:] = np.maximum(spectrum[1:] - spectrum[:-1], 0.0).sum(axis=1)
    padded = np.pad(flux, BEAT_MEDIAN_TICKS, mode="edge")
    windows = np.lib.stride_tricks.sliding_window_view(padded, 2 * BEAT_MEDIAN_TICKS + 1)
    median = np.median(windows, axis=1)
    peak_pad = np.pad(flux, BEAT_PEAK_TICKS, mode="constant")
    local_max = np.lib.stride_tricks.sliding_window_view(peak_pad, 2 * BEAT_PEAK_TICKS + 1).max(axis=1)
    rms_db = 20.0 * np.log10(np.maximum(np.sqrt(np.mean(mono * mono, axis=1)), SILENCE_RMS))
    candidate = (flux > 0) & (flux >= local_max) & (flux > BEAT_RATIO * median) & (
        rms_db > reference_db - BEAT_GATE_DB
    )
    bits = bytearray((n_ticks + 7) // 8)
    last = -BEAT_REFRACTORY_TICKS
    onsets = 0
    for tick in np.flatnonzero(candidate):
        tick = int(tick)
        if tick - last >= BEAT_REFRACTORY_TICKS:
            bits[tick >> 3] |= 1 << (tick & 7)
            last = tick
            onsets += 1
    return bytes(bits), onsets


def build(tracks: list[tuple[Path, int]], rate_hz: int, streams: list[str]) -> tuple[bytes, dict]:
    """The whole album's `ALVZ1` and a report. `tracks` is `(prepared wav, ALBM1 n_samples)` in play order."""
    import numpy as np

    names = check_streams(streams)
    if not names:
        raise Refusal("viz-streams-empty", "build() was asked for no streams; an album without viz ships no blob")
    shift = tick_shift_for(rate_hz)
    per_tick = 1 << shift
    album_samples = sum(n for _, n in tracks)
    if album_samples <= 0 or album_samples > 0xFFFFFFFF:
        raise Refusal("viz-source", f"an album of {album_samples} samples has no u32 timeline")
    n_ticks = -(-album_samples // per_tick)
    album = np.zeros((n_ticks * per_tick, 2), dtype=np.int16)
    cursor = 0
    for path, n_samples in tracks:
        album[cursor:cursor + n_samples] = read_track(path, n_samples, rate_hz)
        cursor += n_samples
    blocks = album.reshape(n_ticks, per_tick, 2).astype(np.float32) / 32768.0

    sections = []
    report = {"rate_hz": rate_hz, "tick_shift": shift, "n_ticks": n_ticks, "album_samples": album_samples,
              "streams": names}
    loud, reference_db = _loud(blocks, np)
    report["reference_dbfs"] = round(reference_db, 2)
    if "loud" in names:
        sections.append(loud)
    if "beat" in names:
        beat, onsets = _beat(blocks, reference_db, np)
        sections.append(beat)
        report["onsets"] = onsets
    body = b"".join(sections)
    mask = sum(STREAM_BITS[name] for name in names)
    header = MAGIC + struct.pack("<7I", VERSION, rate_hz, shift, n_ticks, mask, album_samples, fnv1a32(body))
    blob = header + body
    assert len(blob) == blob_bytes(album_samples, rate_hz, names), "blob_bytes disagrees with build"
    report["bytes"] = len(blob)
    return blob, report


def describe(report: dict) -> str:
    seconds = report["album_samples"] / report["rate_hz"]
    line = (f"ALVZ1 {'+'.join(report['streams'])}: {report['n_ticks']} ticks of {1 << report['tick_shift']} "
            f"samples (1/{TICK_HZ} s) over {seconds:.1f} s, {report['bytes']} B, reference "
            f"{report['reference_dbfs']} dBFS")
    if "onsets" in report:
        line += f", {report['onsets']} onsets ({report['onsets'] / max(seconds, 1e-9):.2f}/s)"
    return line


def _parse(blob: bytes) -> dict:
    """An independent re-read for the self-test: header fields and sections, by README.md's table."""
    magic = blob[:4]
    version, rate, shift, n_ticks, mask, samples, checksum = struct.unpack("<7I", blob[4:32])
    loud_len = -(-n_ticks // 4) if mask & 1 else 0
    beat_len = -(-n_ticks // 8) if mask & 2 else 0
    assert magic == MAGIC and version == VERSION
    assert len(blob) == HEADER_BYTES + loud_len + beat_len
    assert checksum == fnv1a32(blob[HEADER_BYTES:])
    assert n_ticks == -(-samples // (1 << shift))
    loud = blob[HEADER_BYTES:HEADER_BYTES + loud_len]
    beat = blob[HEADER_BYTES + loud_len:]
    # One level per pair of ticks: level j is byte j >> 1's low nibble when j is even, else high.
    levels = [loud[j >> 1] >> (4 * (j & 1)) & 15 for j in range(-(-n_ticks // 2))] if loud_len else []
    return {"rate": rate, "shift": shift, "n_ticks": n_ticks, "mask": mask, "samples": samples,
            "loud": loud, "levels": levels, "beat": [bool(beat[i >> 3] >> (i & 7) & 1) for i in range(n_ticks)] if beat_len else []}


def _write_wav(path: Path, left, right, rate: int) -> None:
    import numpy as np

    frames = np.stack([left, right], axis=1)
    with wave.open(str(path), "wb") as w:
        w.setnchannels(2)
        w.setsampwidth(2)
        w.setframerate(rate)
        w.writeframes(np.clip(frames * 32767.0, -32768, 32767).astype("<i2").tobytes())


def self_test() -> int:
    import numpy as np

    failures = 0

    def check(name: str, fn) -> None:
        nonlocal failures
        try:
            fn()
        except (AssertionError, Refusal, IndexError) as exc:
            failures += 1
            print(f"FAIL {name}: {exc}")
        else:
            print(f"PASS {name}")

    rate = 32768
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        t = np.arange(rate * 4) / rate
        # Track A: a click train at 2 Hz on the left over a quiet hum, silent right. Track B: a
        # loud steady tone on both channels, shorter than its ALBM1 count (the ULI2 padding case).
        clicks = np.zeros_like(t)
        for k in range(8):
            start = int(k * rate / 2)
            clicks[start:start + 256] = np.hanning(256) * 0.9
        hum = 0.01 * np.sin(2 * np.pi * 110 * t)
        a = root / "a.wav"
        _write_wav(a, clicks + hum, np.zeros_like(t), rate)
        tone = 0.5 * np.sin(2 * np.pi * 440 * t[: rate * 2])
        b = root / "b.wav"
        _write_wav(b, tone, tone, rate)
        tracks = [(a, rate * 4), (b, rate * 2 + rate // 2)]

        def round_trip() -> None:
            blob, report = build(tracks, rate, ["beat", "loud"])
            parsed = _parse(blob)
            assert parsed["shift"] == 10 and parsed["mask"] == 3, parsed
            assert parsed["samples"] == rate * 6 + rate // 2
            assert report["streams"] == ["loud", "beat"], "streams are stored in bit order"

        def deterministic() -> None:
            assert build(tracks, rate, ["loud", "beat"])[0] == build(tracks, rate, ["loud", "beat"])[0]

        def loud_is_mono_16hz_and_keeps_the_louder_channel() -> None:
            parsed = _parse(build(tracks, rate, ["loud"])[0])
            n_ticks = parsed["n_ticks"]
            assert len(parsed["loud"]) == -(-n_ticks // 4), "one nibble per pair of ticks"
            levels = parsed["levels"]
            levels_a = 4 * 16  # track A: 4 s at 16 levels a second
            # Track A is loud only on the left: a mono level that averaged or read one channel
            # would lose the clicks; the louder channel keeps them.
            assert max(levels[:levels_a]) >= 8, f"left-only clicks vanished: {max(levels[:levels_a])}"
            tone = levels[levels_a + 2:levels_a + 30]
            assert min(tone) >= 13, f"the loud tone should sit near the top, read {min(tone)}"
            assert levels[-1] < 15, "the padded tail must release, not hold the tone's level"

        def release_is_gradual() -> None:
            levels = _parse(build(tracks, rate, ["loud"])[0])["levels"]
            end_b = (4 * 32 + 64) // 2  # the tone stops at this level; the padding is silent
            fall = levels[end_b - 1] - levels[end_b + 1]
            assert fall <= 2, f"20 dB/s release drops ~0.8 steps a level, read a drop of {fall} in two levels"

        def beats_land_on_the_clicks() -> None:
            parsed = _parse(build(tracks, rate, ["beat"])[0])
            onsets = [i for i, b in enumerate(parsed["beat"]) if b]
            expected = [k * 16 for k in range(1, 8)]  # a click every 16 ticks; the first has no prior tick
            hits = sum(any(abs(o - e) <= 1 for o in onsets) for e in expected)
            assert hits >= 6, f"onsets {onsets[:12]} miss the 2 Hz clicks"
            gaps = [b - a for a, b in zip(onsets, onsets[1:])]
            assert all(gap >= BEAT_REFRACTORY_TICKS for gap in gaps), f"refractory violated: {gaps}"
            steady = [o for o in onsets if 4 * 32 + 4 <= o < 4 * 32 + 60]
            assert not steady, f"a steady tone has no onsets, read {steady}"

        def one_stream_alone() -> None:
            parsed = _parse(build(tracks, rate, ["beat"])[0])
            assert parsed["mask"] == 2 and parsed["loud"] == b""

        def the_16k_clock_ticks_at_512() -> None:
            assert tick_shift_for(16384) == 9 and tick_shift_for(32768) == 10

        def refusals_by_name() -> None:
            for args, rule in (((["bands"],), "viz-stream-not-built"), ((["sparkle"],), "viz-stream-unknown"),
                               ((["loud", "loud"],), "viz-stream-unknown")):
                try:
                    check_streams(*args)
                except Refusal as exc:
                    assert exc.rule == rule, (args, exc.rule)
                else:
                    raise AssertionError(f"{args} accepted")
            try:
                tick_shift_for(44100)
            except Refusal as exc:
                assert exc.rule == "viz-tick-not-shift"
            else:
                raise AssertionError("44,100 Hz has no power-of-two tick and was accepted")

        for name, fn in (("round trip through README.md's layout", round_trip),
                         ("two builds are byte-identical", deterministic),
                         ("loud is mono at 16 Hz and keeps the louder channel", loud_is_mono_16hz_and_keeps_the_louder_channel),
                         ("loud releases at 20 dB/s, not instantly", release_is_gradual),
                         ("beat lands on clicks, respects the refractory, ignores a steady tone",
                          beats_land_on_the_clicks),
                         ("one stream alone", one_stream_alone),
                         ("both admitted clocks give a power-of-two tick", the_16k_clock_ticks_at_512),
                         ("refusals by name", refusals_by_name)):
            check(name, fn)
    print(f"album_viz --self-test: {'PASS' if not failures else f'FAIL ({failures})'}")
    return 1 if failures else 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--rate", type=int)
    parser.add_argument("--streams", default="loud,beat")
    parser.add_argument("--track", action="append", default=[], help="prepared.wav:n_samples, in play order")
    parser.add_argument("--out", type=Path)
    args = parser.parse_args(argv)
    if args.self_test:
        return self_test()
    if not (args.rate and args.track and args.out):
        parser.error("--rate, --track and --out are required")
    tracks = []
    for spec in args.track:
        path, _, count = spec.rpartition(":")
        tracks.append((Path(path), int(count)))
    try:
        blob, report = build(tracks, args.rate, [s for s in args.streams.split(",") if s])
    except Refusal as exc:
        print(f"album_viz: refused — {exc}", file=sys.stderr)
        return 1
    args.out.write_bytes(blob)
    print(describe(report))
    return 0


if __name__ == "__main__":
    sys.exit(main())
