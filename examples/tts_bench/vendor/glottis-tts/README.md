![The Glottis Singer plugin window: a list of voices on the left, a piano roll with lyrics on the notes in the middle, vocal tract and voice source controls on the right, and a lyrics box along the bottom](images/singer.png)

# <img src="images/logo.svg" alt="Glottis Singer/TTS">

[Try the TTS out in the browser](https://rommix0.github.io/glottis/)

A formant text-to-speech synthesizer for English and Spanish, written in Rust.

The release section includes the Windows, Linux, NVDA, Android, and VST3/CLAP builds.

It turns plain English or Spanish text into mono, signed 16-bit speech at 22050 Hz, or at 44100 Hz with the `rate-44100` feature for music hosts (the same voice, at twice the DSP work). The library is `#![no_std]` and needs only an allocator, so the same code runs on a desktop or on a microcontroller with an FPU.

```
text -> normalizer -> dictionary / suffix matching / letter-to-sound
     -> utterance -> durations and pitch -> formant synthesizer -> samples
```

## Listen

- [Tour](samples/tour.mp3) (35 s): the standard voice reading numbers, dates and money, questions and a long sentence
- [Voices](samples/voices.mp3) (48 s): voices 1 to 7
- [Speaking rate](samples/rate.mp3) (9 s): fast, slow and normal
- [Happy Birthday](samples/birthday.mp3) (14 s): sung by the standard voice
- [Bingo](samples/bingo.mp3) (40 s): sung, then rapped, by the standard voice

## Features

- Text normalizer for numbers, money, times, abbreviations and symbols
- Pronunciation from a dictionary, stem + suffix matching, and a letter-to-sound tree trained on the included lexicon files
- Pitch contours for statements, yes/no and wh-questions, exclamations and commas
- English and Latin American Spanish, chosen at run time
- 8 voices and an adjustable speaking rate
- Singing and rapping: notes with MIDI keys, on any voice
- Async, streaming output: samples go to your writer as they are made, so it can feed a sound card in any runtime
- Float samples with per-phone segment indices and a trace, for lip sync
- Inline commands in the text for pauses, rate, voice, formants, spelling, and phones with their own lengths and sung notes
- Direct phone input that skips the text front end

There is no SSML.

The library, its command line, the singing plugin, the NVDA add-on and the Android engine speak Spanish. The browser demo speaks English only.

## How it works

- **Text.** A normalizer generated with `re2c` spells out numbers, money, times and abbreviations. Each word comes from a dictionary, from stem + suffix matching, or from a letter-to-sound decision tree trained on the included lexicon.
- **Spanish.** It has its own normalizer, and spelling rules in place of a dictionary, with rules for stress, soft b, d and g, and the trilled r. Its syllables keep nearly even lengths, and it shares the voices, the pitch contours and the synthesizer with English.
- **Prosody.** Each phone has an inherent and a minimum duration, stretched by rules for stress, position in the phrase and neighbouring sounds. Pitch is built from accent peaks, troughs and phrase-end targets, with small offsets after consonants.
- **Voice source.** A glottal pulse model shaped by one tension parameter, with jitter, shimmer, slow flutter, and breath noise that follows the glottal airflow.
- **Vocal tract.** A cascade of formant resonators for voiced sounds and a parallel branch for frication, in fixed-point arithmetic. Formants move between targets from a table with a row per phone along transitions fitted to recordings of real speech; F4 and F5 follow F3 as they do in recorded vowels.
- **Voices.** Each voice scales the male voice's formants, pitch range and source, so all 8 share one set of rules.
- **Tests.** About 350 unit tests, passing at both sample rates.

## Performance

On a desktop PC it synthesizes over 500 times faster than real time: 22.8 s of speech in about 0.045 s, release build.

## Install

```toml
[dependencies]
glottis = "1.3"
```

It needs Rust 1.88 or later. For 44100 Hz output, use `glottis = { version = "1.3", features = ["rate-44100"] }`.

## Quick start

A whole program that speaks into a `Vec`:

```rust
use glottis::{WriteSample, synthesize};
use std::{convert::Infallible, future::Future, pin::pin, task::{Context, Poll, Waker}};

struct Samples(Vec<i16>);

impl WriteSample for Samples {
    type Error = Infallible;
    async fn write_sample(&mut self, s: i16) -> Result<(), Self::Error> {
        self.0.push(s);
        Ok(())
    }
}

// run a future to its end; enough here, since Samples never waits
fn block_on<F: Future>(f: F) -> F::Output {
    let mut f = pin!(f);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(r) = f.as_mut().poll(&mut cx) {
            return r;
        }
    }
}

fn main() {
    let mut out = Samples(Vec::new());
    let Ok(()) = block_on(synthesize("Hello, world.", &mut out));
    // out.0 holds the speech: mono, 16-bit, at glottis::SAMPLE_RATE samples per second
}
```

In an async runtime, `.await` the call instead. A writer may wait, to keep pace with an audio device.

For another voice or rate, use a `Speaker`:

```rust
use glottis::{Speaker, VOICES};

let mut sp = Speaker::new();
sp.rate = 1.2;                  // 0.5 (slow) to 4 (fast)
sp.set_voice(VOICES[2]);        // female
let Ok(()) = block_on(sp.synthesize("Hello again.", &mut out));
```

For Spanish text, set the language:

```rust
use glottis::Language;

sp.set_language(Language::Spanish);
let Ok(()) = block_on(sp.synthesize("Hola, ¿cómo está usted?", &mut out));
```

See [GUIDE.md](GUIDE.md) for the full guide: voices, rate, Spanish, inline commands, float samples and timing, phone input, singing, and running without `std`. The API is documented on [docs.rs](https://docs.rs/glottis).

## Try it

From a clone of the repository, try it from the command line. It speaks on the default output device, on Linux through `aplay` (in `alsa-utils`); add `--wav FILE` to save it instead:

```bash
cargo run --release --example tts_demo -- "this is an example sentence."
cargo run --release --example tts_demo -- --lang es "Hola, ¿cómo está usted?"
```

Options include `--wav FILE`, `--voice N`, `--whisper`, `--rate R`, `--lang L`, `--16bit`, `--text`, `--trace`, `--phone N` and `--sing SCORE`; `--help` lists them all.

There is also a [browser demo](https://rommix0.github.io/glottis/) for speaking, singing and rapping. It is built from the repository's `web/` crate as WebAssembly; `web/src/lib.rs` says how.

## Singing plugin

`singer/` is Glottis Singer, a VST3 and CLAP instrument for 64-bit Windows and Linux with its own piano roll: draw the notes, type a word on each, and it sings along with the DAW's position and tempo. A `-` on a note takes the next syllable of the word before it, or holds its vowel. To start from lyrics, type or paste them in the bar below and press Make notes: each syllable gets a note, and each line or punctuation mark ends a phrase. In the bar a `_` joins words that share a note. The switch beside it sets the song's language, English or Spanish; in Spanish, words joined with `_` run together where their vowels meet, so `te_amo` takes two notes. The right button removes the notes it clicks or is dragged over. The voice's formants, vowel reduction, tilt, breath, level, flutter, jitter and shimmer can be automated, and so can its expression: how much it swells, leans on words and shapes each note. The Sing and Rap buttons, which can be automated too, choose between the notes' pitch and the pitch of speech on the same timing; expression is for singing only. It sings the notes in its own window, not MIDI from the DAW. Zoom the roll with ctrl and the wheel, by dragging sideways with the middle button, or with its - and + buttons; the round button at the top right has the dark and light modes and the color of the controls.

It can also sing through the DAW's audio, like a talkbox. The Voice switch picks what drives the voice: its own glottal pulse, the main input, or the sidechain. The Noise switch puts the sidechain in place of its breath and hiss. Each source is levelled on the way in, so a quiet track sings as loud as a loud one. The notes it sings are sent out as MIDI, so other instruments can play along. Some DAWs, FL Studio among them, give audio only to effects. For those the same file also holds Glottis Singer FX, the same plugin filed as an effect: put it on a mixer track, and that track's audio is its input.

```bash
python tools/build_singer.py
```

This builds the plugin for the system it runs on and puts it in `dist/`, with the licences of what is inside it. On Windows, copy `Glottis Singer.vst3` to `C:\Program Files\Common Files\VST3`, or `Glottis Singer.clap` to `C:\Program Files\Common Files\CLAP`. On Linux, copy them to `~/.vst3` or `~/.clap`; the plugin needs glibc 2.35 or later (Ubuntu 22.04, Debian 12), X11 or XWayland, OpenGL, and `fc-match` from `fontconfig`.

## Android

`android/` makes Glottis a text-to-speech engine for Android 7 or later, so that screen readers, e-book readers and other apps can speak with it. It works offline and asks for no permissions. After installing the APK, choose Glottis TTS as the preferred engine in the system's text-to-speech settings, where the rate and pitch are set too. The app itself has the choice of voice and a box for trying it out.

```bash
python tools/build_android.py
```

This builds an APK for 64-bit and 32-bit ARM and x86-64 and puts it in `dist/`, signed with a debug key for testing. Add `--keystore FILE` to sign a release with your own key. It needs the Android SDK with its NDK, a JDK, and Rust's Android targets; the script says how to add them.

## Tools

The repository's `tools/` folder, which is not part of the crate, holds Python scripts for building and checking the project:

- `build_lexicon.py` builds the letter-to-sound tree and exceptions dictionary from the included lexicon files
- `build_normalizer.py` builds the text normalizer from `normalizer_rules.txt` (needs `re2c`)
- `formant_editor.py` is a Tk GUI for editing the formant table with live preview
- `build_samples.py` renders the samples above (needs `ffmpeg`)
- `compare_rates.py` compares the 22050 Hz and 44100 Hz builds band by band
- `build_dist.py` gathers the release demo, docs and licences into an archive for the system it runs on
- `build_singer.py` builds the singing plugin in `singer/`
- `build_nvda.py` builds the NVDA add-on in `nvda/` (64-bit NVDA 2026.1 or later)
- `build_android.py` builds the Android text-to-speech engine in `android/`

## About

Written by Anthony C. Bartman. Most of the code was written by hand; Claude Opus 5.5 helped with later refinements, including tuning the voice against recorded speech.

## License

Licensed under either of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
