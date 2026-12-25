// command line demo for trying the synthesizer by hand: reads the options, plays the speech or saves it as a WAV
//   cargo run --release --example tts_demo -- "text to speak."
use std::env;
use std::fs::File;
use std::future::Future;
use std::io::{BufWriter, Cursor, Seek, Write};
use std::pin::pin;
#[cfg(not(windows))]
use std::process::{Command, Stdio};
use std::task::{Context, Poll, Waker};
use glottis::{
	Language, Singer, SpeechSink, Style, Speaker, SAMPLE_RATE, VOICES, normalize_in, parse_score, phone_token, to_i16,
};
use glottis::{TABLE_LEN, TOKEN_CW, TOKEN_PERIOD};

// WAV format: mono at the synth's rate, 16-bit int or 32-bit float samples
fn wav_spec(pcm16: bool) -> hound::WavSpec {
	let (bits, format) = if pcm16 { (16, hound::SampleFormat::Int) } else { (32, hound::SampleFormat::Float) };
	hound::WavSpec { channels: 1, sample_rate: SAMPLE_RATE, bits_per_sample: bits, sample_format: format }
}

const HELP: &str = "\
usage: glottis-tts [options] \"text to speak.\"

Speaks the text on the default output device, or saves it with --wav.

options:
    --wav FILE        save the speech to a WAV file instead of playing it
    --voice N         voice 0 to 7: 0 male, 1 large head, 2 female, 3 child,
                      4 giant, 5 deep voice tiny head, 6 pulled apart, 7 shaky
    --whisper         whisper instead of voicing (also with --sing)
    --rate R          speaking rate, 0.5 to 4.0 (default 1.0)
    --lang L          language of the text or song: en (default) or es, Spanish
    --16bit           with --wav, 16-bit samples instead of 32-bit float
    --text            print the normalized text instead of speaking
    --trace           print each word's and segment's plan
    --seg-dump FILE   write the segment index of every sample (32-bit)
    --phone N         say one phone, by its number in the guide's phone list
    --table FILE      use a formant table file instead of the built-in one
    --sing SCORE      sing notes instead of speaking: key:ms:lyric for a note,
                      r:ms for a rest, separated by spaces (key 60 is middle C)
    --rap             with --sing, rap the notes instead of singing them
    --humanize H      with --sing, how human the drift: 0 exact, 1 natural
                      (default), up to 4
    --expression X    with --sing, how much the voice swells and shapes each note:
                      0 not at all, 1 natural (default), up to 2
    --seed N          with --sing, the take the drift follows (default 1)
    -h, --help        print this help

the text may hold inline commands: [[pause 300]], [[rate 1.5]], [[voice 2]],
[[f1 110]] to [[f4 90]], [[spell NASA]], [[ph hh ax0 l ow1]] (see GUIDE.md)

examples:
    glottis-tts \"this is an example sentence.\"
    glottis-tts --voice 2 --rate 1.2 --wav hello.wav \"Hello, world.\"
    glottis-tts --voice 2 --sing \"67:300:happy 67:150:- 69:450:birthday 67:450:- 72:450:to 71:900:you\"
";

// command line options
struct Opts {
	text:  String,
	rate:  f32,
	language: Language,
	trace: bool,
	text_only: bool,	// print the normalized text instead of speaking
	seg_dump: Option<String>,	// file for the playing segment index of every sample
	pcm16: bool,	// write 16-bit integer samples instead of 32-bit float
	wav:   Option<String>,	// file to save the speech to instead of playing it
	voice: usize,	// voice profile number
	whisper: bool,	// breathe instead of voicing
	phone: Option<u8>,	// token of a single phone to say instead of the text
	table: Option<String>,	// formant table file to use instead of the built-in one
	sing:  Option<String>,	// a score to sing instead of the text
	rap:   bool,	// rap the notes instead of singing them
	humanize: f32,	// how human the singing drifts: 0 exact, 1 natural
	expression: f32,	// how much it swells and shapes each note: 0 not at all, 1 natural
	seed:  u32,		// the take the drift follows
}

fn parse_args() -> Result<Opts, String> {
	let mut opts = Opts {
		text: String::new(), rate: 1.0, language: Language::English, trace: false, text_only: false, seg_dump: None,
		pcm16: false, wav: None,
		voice: 0, whisper: false, phone: None, table: None, sing: None, rap: false, humanize: 1.0, expression: 1.0,
		seed: 1
	};
	let mut have_text = false;
	let mut args = env::args().skip(1);
	while let Some(arg) = args.next() {
		if arg == "--trace" {
			opts.trace = true;
		} else if arg == "--16bit" {
			opts.pcm16 = true;
		} else if arg == "--text" {
			opts.text_only = true;
		} else if arg == "--wav" {
			opts.wav = Some(args.next().ok_or("--wav needs a file name")?);
		} else if arg == "--seg-dump" {
			opts.seg_dump = Some(args.next().ok_or("--seg-dump needs a file name")?);
		} else if arg == "--humanize" {
			let h: f32 = args.next().and_then(|v| v.parse().ok()).unwrap_or(-1.0);
			if !(0.0..=4.0).contains(&h) { return Err("humanize must be between 0 and 4".to_string()); }
			opts.humanize = h;
		} else if arg == "--expression" {
			let x: f32 = args.next().and_then(|v| v.parse().ok()).unwrap_or(-1.0);
			if !(0.0..=2.0).contains(&x) { return Err("expression must be between 0 and 2".to_string()); }
			opts.expression = x;
		} else if arg == "--seed" {
			opts.seed = args.next().and_then(|v| v.parse().ok()).ok_or("--seed needs a whole number")?;
		} else if arg == "--whisper" {
			opts.whisper = true;
		} else if arg == "--rap" {
			opts.rap = true;
		} else if arg == "--sing" {
			let score = args.next().ok_or("--sing needs a score")?;
			// read it now so a bad score is reported like the other bad options
			parse_score(&score)?;
			opts.sing = Some(score);
		} else if arg == "--table" {
			opts.table = Some(args.next().ok_or("--table needs a file name")?);
		} else if arg == "--phone" {
			let p = args.next().and_then(|v| v.parse().ok()).unwrap_or(0);
			opts.phone = Some(phone_token(p).ok_or(format!("phone {} can't be said on its own", p))?);
		} else if arg == "--voice" {
			let n = args.next().and_then(|v| v.parse().ok()).unwrap_or(usize::MAX);
			if n >= VOICES.len() {
				return Err(format!("voice must be between 0 and {}", VOICES.len() - 1));
			}
			opts.voice = n;
		} else if arg == "--lang" {
			opts.language = match args.next().as_deref() {
				Some("en") => Language::English,
				Some("es") => Language::Spanish,
				_ => return Err("--lang needs en or es".to_string()),
			};
		} else if arg == "--rate" {
			let r: f32 = args.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
			if !(0.5..=4.0).contains(&r) { return Err("rate must be between 0.5 and 4.0".to_string()); }
			opts.rate = r;
		} else if !have_text {
			opts.text = arg;
			have_text = true;
		}
	}
	if !have_text && opts.phone.is_none() && opts.sing.is_none() {
		return Err("please enter text! (--help lists the options)".to_string());
	}
	Ok(opts)
}

// writes the WAV and the segment dump, prints the trace
struct WavOut<W: Write + Seek> {
	writer: hound::WavWriter<W>,
	dump:   Option<BufWriter<File>>,	// the playing segment index of every sample
}

impl<W: Write + Seek> SpeechSink for WavOut<W> {
	type Error = hound::Error;

	async fn sample(&mut self, x: f32, seg: usize) -> Result<(), hound::Error> {
		if self.writer.spec().sample_format == hound::SampleFormat::Int {
			self.writer.write_sample(to_i16(x))?;
		} else {
			self.writer.write_sample(x)?;
		}
		if let Some(d) = self.dump.as_mut() { d.write_all(&(seg as u32).to_le_bytes())?; }
		Ok(())
	}
	fn trace(&mut self, line: &str) { eprintln!("{}", line); }
}

// run the synthesis to its end; nothing here makes it wait, so this never spins
fn block_on<F: Future>(f: F) -> F::Output {
	let mut f = pin!(f);
	let mut cx = Context::from_waker(Waker::noop());
	loop {
		if let Poll::Ready(r) = f.as_mut().poll(&mut cx) { return r; }
	}
}

fn read_table(path: &str) -> Result<&'static [u16; TABLE_LEN], String> {
	// read the formant table's numbers in order, skipping anything between them
	let text = std::fs::read_to_string(path).map_err(|e| format!("can't read {path}: {e}"))?;
	let vals = text.split(|c: char| !c.is_ascii_digit()).filter(|t| !t.is_empty())
		.map(|t| t.parse().map_err(|_| format!("{path}: {t} is out of range"))).collect::<Result<Vec<u16>, _>>()?;
	let tbl: [u16; TABLE_LEN] = vals.try_into()
		.map_err(|v: Vec<u16>| format!("{path} has {} numbers, expected {TABLE_LEN}", v.len()))?;
	Ok(Box::leak(Box::new(tbl)))
}

// say the text or phone into a WAV writer
fn render<W: Write + Seek>(opts: &Opts, writer: hound::WavWriter<W>) -> Result<(), Box<dyn std::error::Error>> {
	let mut out = WavOut { writer, dump: None };
	if let Some(path) = &opts.seg_dump { out.dump = Some(BufWriter::new(File::create(path)?)); }

	if let Some(score) = &opts.sing {
		let notes = parse_score(score)?;
		let mut singer = Singer::new();
		singer.set_voice(VOICES[opts.voice]);
		singer.set_language(opts.language);
		singer.set_whisper(opts.whisper);
		singer.trace = opts.trace;
		singer.style = if opts.rap { Style::Rap } else { Style::Sing };
		singer.humanize = opts.humanize;
		singer.expression = opts.expression;
		singer.seed = opts.seed;
		block_on(async { singer.sing(&notes, &mut out).await?; singer.finish(&mut out).await })?;
		out.writer.finalize()?;
		return Ok(());
	}

	let mut sp = Speaker::new();
	sp.rate = opts.rate;
	sp.trace = opts.trace;
	sp.set_language(opts.language);
	sp.set_voice(VOICES[opts.voice]);
	sp.set_whisper(opts.whisper);
	if let Some(path) = &opts.table { sp.set_table(read_table(path)?); }

	block_on(async {
		if let Some(tk) = opts.phone {
			// the phone as a word of its own
			sp.sentence(&[TOKEN_CW, tk, TOKEN_PERIOD], &[""], &mut out).await?;
		} else {
			sp.speak(&opts.text, &mut out).await?;
		}
		sp.finish(&mut out).await
	})?;

	out.writer.finalize()?;
	Ok(())
}

// play a WAV held in memory on the default output device, returning when it ends
#[cfg(windows)]
fn play(wav: &[u8]) -> Result<(), String> {
	#[link(name = "winmm")]
	unsafe extern "system" {
		fn PlaySoundW(sound: *const u16, module: *mut std::ffi::c_void, flags: u32) -> i32;
	}
	const SND_NODEFAULT: u32 = 0x0002;	// stay quiet rather than beep if the sound can't play
	const SND_MEMORY: u32 = 0x0004;	// the sound is the WAV in memory, not a file name
	// without SND_ASYNC the call returns once the sound has played
	let played = unsafe { PlaySoundW(wav.as_ptr().cast(), std::ptr::null_mut(), SND_MEMORY | SND_NODEFAULT) };
	if played == 0 {
		return Err("can't play on the output device; use --wav FILE to save the speech".to_string());
	}
	Ok(())
}

#[cfg(not(windows))]
fn play(wav: &[u8]) -> Result<(), String> {
	let failed = |e: std::io::Error| format!("can't play with aplay ({e}); use --wav FILE to save the speech");
	let mut player = Command::new("aplay").args(["-q", "-"]).stdin(Stdio::piped()).spawn().map_err(failed)?;
	// the pipe closes after the write, which tells aplay that this is all
	let sent = player.stdin.take().map_or(Ok(()), |mut pipe| pipe.write_all(wav));
	let ended = player.wait().map_err(failed)?;
	sent.map_err(failed)?;
	if !ended.success() { return Err("aplay can't play; use --wav FILE to save the speech".to_string()); }
	Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {

	if env::args().skip(1).any(|a| a == "--help" || a == "-h") {
		print!("{HELP}");
		return Ok(());
	}

	let opts = match parse_args() {
		Ok(o) => o,
		Err(e) => {
			println!("{}", e);
			std::process::exit(1);
		}
	};

	if opts.text_only {
		println!("{}", normalize_in(opts.language, &opts.text));
		return Ok(());
	}

	if let Some(path) = &opts.wav {
		render(&opts, hound::WavWriter::create(path, wav_spec(opts.pcm16))?)?;
	} else {
		// 16-bit for the speaker: every output device plays it
		let mut wav = Cursor::new(Vec::new());
		render(&opts, hound::WavWriter::new(&mut wav, wav_spec(true))?)?;
		play(wav.get_ref())?;
	}

	Ok(())
}
