//! Reads answers aloud: fast native local neural voices (Piper) by default, instant Windows
//! SAPI voices as a zero-download fallback, or cloud voices via OpenAI TTS / ElevenLabs.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use base64::Engine;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::popup::POPUP_LABEL;
use crate::settings::{SettingsState, TtsProvider};

const OPENAI_TTS_URL: &str = "https://api.openai.com/v1/audio/speech";
const OPENAI_TTS_MODEL: &str = "gpt-4o-mini-tts";
const OPENAI_TTS_VOICE: &str = "alloy";

const ELEVENLABS_TTS_MODEL: &str = "eleven_flash_v2_5";
const ELEVENLABS_TTS_VOICE: &str = "21m00Tcm4TlvDq8ikWAM";

enum Command {
    Speak(String),
    Stop,
}

static SPEAKER: OnceLock<Mutex<Option<Sender<Command>>>> = OnceLock::new();
static PCM_PLAYER: OnceLock<Mutex<Option<Sender<PcmCommand>>>> = OnceLock::new();
static SPEECH_GEN: AtomicU64 = AtomicU64::new(0);

enum PcmCommand {
    Chunk {
        app: AppHandle,
        generation: u64,
        samples: Vec<f32>,
        sample_rate: u32,
    },
    Finish {
        app: AppHandle,
        generation: u64,
    },
    Stop,
}

#[derive(Clone, Serialize)]
struct AudioPayload {
    mime: &'static str,
    audio: String,
}

fn sender() -> Option<Sender<Command>> {
    let slot = SPEAKER.get_or_init(|| Mutex::new(start()));
    slot.lock().ok()?.clone()
}

/// Starts the speech thread: SAPI's voice object lives on it, created once.
fn start() -> Option<Sender<Command>> {
    let (tx, rx) = mpsc::channel::<Command>();
    std::thread::Builder::new()
        .name("aside-speech".into())
        .spawn(move || platform::run(rx))
        .ok()?;
    Some(tx)
}

pub fn speak_sapi(text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    if let Some(tx) = sender() {
        let _ = tx.send(Command::Speak(text.to_string()));
    }
}

pub fn current_generation() -> u64 {
    SPEECH_GEN.load(Ordering::SeqCst)
}

pub fn stop() {
    SPEECH_GEN.fetch_add(1, Ordering::SeqCst);
    // Don't start the speech thread just to stop it.
    if let Some(Ok(slot)) = SPEAKER.get().map(|s| s.lock()) {
        if let Some(tx) = slot.as_ref() {
            let _ = tx.send(Command::Stop);
        }
    }
    if let Some(Ok(slot)) = PCM_PLAYER.get().map(|s| s.lock()) {
        if let Some(tx) = slot.as_ref() {
            let _ = tx.send(PcmCommand::Stop);
        }
    }
}

/// Stops both local SAPI/PCM speech and any active or pending audio playback.
pub fn stop_all(app: &AppHandle) {
    stop();
    let _ = app.emit_to(POPUP_LABEL, "speech-stop", ());
    let _ = app.emit("speech-done", ());
}

fn pcm_sender() -> Option<Sender<PcmCommand>> {
    let slot = PCM_PLAYER.get_or_init(|| Mutex::new(start_pcm_thread()));
    slot.lock().ok()?.clone()
}

fn start_pcm_thread() -> Option<Sender<PcmCommand>> {
    let (tx, rx) = mpsc::channel::<PcmCommand>();
    std::thread::Builder::new()
        .name("aside-pcm".into())
        .spawn(move || run_pcm_player(rx))
        .ok()?;
    Some(tx)
}

struct ActivePcm {
    app: AppHandle,
    generation: u64,
    out_rate: u32,
    queue: Arc<Mutex<VecDeque<f32>>>,
    finished: bool,
    _stream: cpal::Stream,
}

fn open_pcm_stream(
    app: AppHandle,
    generation: u64,
) -> Result<ActivePcm, String> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or("No audio output device found.")?;
    let supported = device
        .default_output_config()
        .map_err(|err| format!("Couldn't open audio output: {err}"))?;
    let format = supported.sample_format();
    let config = supported.config();
    let channels = config.channels.max(1) as usize;
    let out_rate = config.sample_rate;

    let queue = Arc::new(Mutex::new(VecDeque::<f32>::new()));
    let q_ref = Arc::clone(&queue);
    let on_err = |err| crate::diag::error(format!("speech: audio output error: {err}"));

    fn fill<T: Copy>(
        data: &mut [T],
        channels: usize,
        generation: u64,
        queue: &Mutex<VecDeque<f32>>,
        convert: fn(f32) -> T,
    ) {
        let active = SPEECH_GEN.load(Ordering::SeqCst) == generation;
        let mut q = queue.lock().unwrap();
        if !active {
            q.clear();
            let zero = convert(0.0);
            for sample in data.iter_mut() {
                *sample = zero;
            }
            return;
        }
        for frame in data.chunks_mut(channels) {
            let s = q.pop_front().unwrap_or(0.0);
            let out = convert(s);
            for slot in frame.iter_mut() {
                *slot = out;
            }
        }
    }

    let stream = match format {
        cpal::SampleFormat::F32 => device.build_output_stream::<f32, _, _>(
            config,
            move |data, _| fill(data, channels, generation, &q_ref, |s| s.clamp(-1.0, 1.0)),
            on_err,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_output_stream::<i16, _, _>(
            config,
            move |data, _| {
                fill(data, channels, generation, &q_ref, |s| {
                    (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16
                })
            },
            on_err,
            None,
        ),
        cpal::SampleFormat::U16 => device.build_output_stream::<u16, _, _>(
            config,
            move |data, _| {
                fill(data, channels, generation, &q_ref, |s| {
                    ((s.clamp(-1.0, 1.0) * 0.5 + 0.5) * u16::MAX as f32) as u16
                })
            },
            on_err,
            None,
        ),
        other => return Err(format!("Audio output format ({other:?}) isn't supported.")),
    }
    .map_err(|err| format!("Couldn't start audio output: {err}"))?;

    stream
        .play()
        .map_err(|err| format!("Couldn't play audio output: {err}"))?;

    crate::diag::info(format!(
        "speech: native audio output started ({out_rate} Hz, {channels} ch, {format:?})"
    ));

    Ok(ActivePcm {
        app,
        generation,
        out_rate,
        queue,
        finished: false,
        _stream: stream,
    })
}

fn resample_mono(input: &[f32], from_rate: u32, to_rate: u32) -> Vec<f32> {
    if input.is_empty() || from_rate == 0 || to_rate == 0 || from_rate == to_rate {
        return input.to_vec();
    }
    let ratio = from_rate as f64 / to_rate as f64;
    let out_len = ((input.len() as f64) / ratio).round().max(1.0) as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * ratio;
        let idx = pos as usize;
        let frac = (pos - idx as f64) as f32;
        let a = input[idx.min(input.len() - 1)];
        let b = input[(idx + 1).min(input.len() - 1)];
        out.push(a + (b - a) * frac);
    }
    out
}

pub fn push_pcm_samples(
    app: &AppHandle,
    generation: u64,
    samples: Vec<f32>,
    sample_rate: u32,
) -> Result<(), String> {
    if generation != SPEECH_GEN.load(Ordering::SeqCst) || samples.is_empty() {
        return Ok(());
    }
    let tx = pcm_sender().ok_or("Audio playback thread couldn't start.")?;
    tx.send(PcmCommand::Chunk {
        app: app.clone(),
        generation,
        samples,
        sample_rate,
    })
    .map_err(|_| "Audio playback thread stopped.".to_string())
}

pub fn finish_pcm_generation(app: &AppHandle, generation: u64) {
    if let Some(tx) = pcm_sender() {
        let _ = tx.send(PcmCommand::Finish {
            app: app.clone(),
            generation,
        });
    }
}

fn run_pcm_player(rx: mpsc::Receiver<PcmCommand>) {
    let mut active: Option<ActivePcm> = None;

    loop {
        let timeout = if active.is_some() {
            Duration::from_millis(40)
        } else {
            Duration::from_secs(60)
        };

        match rx.recv_timeout(timeout) {
            Ok(PcmCommand::Stop) => {
                active = None;
            }
            Ok(PcmCommand::Chunk {
                app,
                generation,
                samples,
                sample_rate,
            }) => {
                if generation != SPEECH_GEN.load(Ordering::SeqCst) {
                    continue;
                }
                let needs_open = active
                    .as_ref()
                    .is_none_or(|a| a.generation != generation);
                if needs_open {
                    active = None;
                    match open_pcm_stream(app.clone(), generation) {
                        Ok(stream) => {
                            let _ = app.emit("speech-playing", ());
                            active = Some(stream);
                        }
                        Err(err) => {
                            crate::diag::error(format!("speech: {err}"));
                            let _ = app.emit("speech-done", ());
                            continue;
                        }
                    }
                }
                if let Some(a) = active.as_ref() {
                    let resampled = resample_mono(&samples, sample_rate, a.out_rate);
                    a.queue.lock().unwrap().extend(resampled);
                }
            }
            Ok(PcmCommand::Finish { app, generation }) => {
                if let Some(a) = active.as_mut().filter(|a| a.generation == generation) {
                    a.finished = true;
                } else if generation == SPEECH_GEN.load(Ordering::SeqCst) {
                    let _ = app.emit("speech-done", ());
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }

        if let Some(a) = active.as_ref() {
            let cancelled = SPEECH_GEN.load(Ordering::SeqCst) != a.generation;
            let drained = a.finished && a.queue.lock().unwrap().is_empty();
            if cancelled {
                active = None;
            } else if drained {
                // Allow the audio device's small hardware buffer to finish playing the final tail.
                std::thread::sleep(Duration::from_millis(90));
                let app = a.app.clone();
                let generation = a.generation;
                active = None;
                if SPEECH_GEN.load(Ordering::SeqCst) == generation {
                    let _ = app.emit("speech-done", ());
                }
            }
        }
    }
}

fn key_for(provider: &str, env_var: &str) -> Option<String> {
    crate::credentials::read_provider_key(provider).or_else(|| crate::ai::env_key(env_var))
}

fn pick_or(configured: &str, fallback: &str) -> String {
    let trimmed = configured.trim();
    if trimmed.is_empty() { fallback.to_string() } else { trimmed.to_string() }
}

/// Strips light Markdown syntax so spoken answers sound natural.
pub fn strip_markdown(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_fence = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let cleaned = trimmed
            .trim_start_matches('#')
            .trim_start_matches(['-', '*', '>'])
            .trim();
        if cleaned.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&strip_inline(cleaned));
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_inline(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        // Convert markdown links [label](url) to just label.
        if chars[i] == '[' {
            if let Some(close_bracket) = chars[i + 1..].iter().position(|&c| c == ']') {
                let b_end = i + 1 + close_bracket;
                if b_end + 1 < chars.len() && chars[b_end + 1] == '(' {
                    if let Some(close_paren) = chars[b_end + 2..].iter().position(|&c| c == ')') {
                        for &c in &chars[i + 1..b_end] {
                            if !matches!(c, '`' | '*' | '_') {
                                out.push(c);
                            }
                        }
                        i = b_end + 2 + close_paren + 1;
                        continue;
                    }
                }
            }
        }
        let c = chars[i];
        if !matches!(c, '`' | '*' | '_') {
            out.push(c);
        }
        i += 1;
    }
    out
}

async fn fetch_openai_audio(key: &str, model: &str, voice: &str, text: &str) -> Result<Vec<u8>, String> {
    let client = reqwest::Client::new();
    let body = serde_json::json!({
        "model": model,
        "voice": voice,
        "input": text,
        "response_format": "mp3",
    });
    let resp = client
        .post(OPENAI_TTS_URL)
        .bearer_auth(key)
        .header("Content-Type", "application/json")
        .body(body.to_string())
        .send()
        .await
        .map_err(|err| format!("OpenAI speech failed: {err}"))?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format_tts_error("OpenAI", status.as_u16(), &body));
    }
    resp.bytes()
        .await
        .map(|b| b.to_vec())
        .map_err(|err| format!("OpenAI speech failed: {err}"))
}

async fn fetch_elevenlabs_audio(key: &str, model: &str, voice_id: &str, text: &str) -> Result<Vec<u8>, String> {
    let safe_voice: String = voice_id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    if safe_voice.is_empty() {
        return Err("Enter a valid ElevenLabs voice ID in Settings -> Voice.".into());
    }
    let url = format!("https://api.elevenlabs.io/v1/text-to-speech/{safe_voice}?output_format=mp3_44100_128");
    let client = reqwest::Client::new();
    let body = serde_json::json!({
        "text": text,
        "model_id": model,
    });
    let resp = client
        .post(url)
        .header("xi-api-key", key)
        .header("Accept", "audio/mpeg")
        .header("Content-Type", "application/json")
        .body(body.to_string())
        .send()
        .await
        .map_err(|err| format!("ElevenLabs speech failed: {err}"))?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format_tts_error("ElevenLabs", status.as_u16(), &body));
    }
    resp.bytes()
        .await
        .map(|b| b.to_vec())
        .map_err(|err| format!("ElevenLabs speech failed: {err}"))
}

fn format_tts_error(provider: &str, status: u16, body: &str) -> String {
    if status == 401 || status == 403 {
        return format!("{provider} rejected your API key. Check it in Settings.");
    }
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(body) {
        let detail = value
            .pointer("/error/message")
            .or_else(|| value.pointer("/detail/message"))
            .or_else(|| value.get("detail"))
            .and_then(|v| v.as_str());
        if let Some(msg) = detail {
            return format!("{provider} speech failed: {msg}");
        }
    }
    format!("{provider} speech failed (HTTP {status}).")
}

#[tauri::command]
pub async fn speak_answer(app: AppHandle, text: String) -> Result<(), String> {
    let spoken = strip_markdown(&text);
    if spoken.is_empty() {
        return Ok(());
    }
    let config = app.state::<SettingsState>().voice_config();
    stop();
    let generation = SPEECH_GEN.load(Ordering::SeqCst);
    let _ = app.emit_to(POPUP_LABEL, "speech-stop", ());

    match config.tts_provider {
        TtsProvider::Local => {
            let voice = pick_or(&config.tts_voice, crate::piper::DEFAULT_VOICE_ID);
            crate::diag::info(format!(
                "speech: local Piper ({voice}, {} chars, gen {generation})",
                spoken.chars().count()
            ));
            crate::piper::speak_async(app, generation, voice, spoken);
            Ok(())
        }
        TtsProvider::Windows => {
            speak_sapi(&spoken);
            Ok(())
        }
        TtsProvider::Openai => {
            let key = key_for("openai", "OPENAI_API_KEY")
                .ok_or("Add your OpenAI API key in Settings to use OpenAI speech.")?;
            let model = pick_or(&config.tts_model, OPENAI_TTS_MODEL);
            let voice = pick_or(&config.tts_voice, OPENAI_TTS_VOICE);
            let bytes = fetch_openai_audio(&key, &model, &voice, &spoken).await?;
            if SPEECH_GEN.load(Ordering::SeqCst) != generation {
                return Ok(());
            }
            let audio = base64::engine::general_purpose::STANDARD.encode(bytes);
            let _ = app.emit_to(POPUP_LABEL, "speech-audio", AudioPayload { mime: "audio/mpeg", audio });
            Ok(())
        }
        TtsProvider::Elevenlabs => {
            let key = key_for("elevenlabs", "ELEVENLABS_API_KEY")
                .ok_or("Add your ElevenLabs API key in Settings -> Voice.")?;
            let model = pick_or(&config.tts_model, ELEVENLABS_TTS_MODEL);
            let voice_id = pick_or(&config.tts_voice, ELEVENLABS_TTS_VOICE);
            let bytes = fetch_elevenlabs_audio(&key, &model, &voice_id, &spoken).await?;
            if SPEECH_GEN.load(Ordering::SeqCst) != generation {
                return Ok(());
            }
            let audio = base64::engine::general_purpose::STANDARD.encode(bytes);
            let _ = app.emit_to(POPUP_LABEL, "speech-audio", AudioPayload { mime: "audio/mpeg", audio });
            Ok(())
        }
    }
}

#[tauri::command]
pub fn stop_speaking(app: AppHandle) {
    stop_all(&app);
}

#[cfg(windows)]
mod platform {
    use std::sync::mpsc::Receiver;

    use windows::Win32::Media::Speech::{ISpVoice, SPF_ASYNC, SPF_PURGEBEFORESPEAK, SpVoice};
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
    use windows::core::{HSTRING, PCWSTR};

    use super::Command;

    pub fn run(rx: Receiver<Command>) {
        let voice: ISpVoice = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            match CoCreateInstance(&SpVoice, None, CLSCTX_ALL) {
                Ok(voice) => voice,
                Err(err) => {
                    crate::diag::error(format!("speech: no Windows voice available: {err}"));
                    return;
                }
            }
        };
        let flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32;
        for command in rx {
            let text = match command {
                Command::Speak(text) => HSTRING::from(text),
                Command::Stop => HSTRING::new(),
            };
            unsafe {
                let _ = voice.Speak(PCWSTR(text.as_ptr()), flags, None);
            }
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use std::sync::mpsc::Receiver;

    use super::Command;

    pub fn run(rx: Receiver<Command>) {
        for _ in rx {}
    }
}

#[cfg(test)]
mod tests {
    use super::{resample_mono, strip_markdown};

    #[test]
    fn strips_markdown_and_code_blocks() {
        let input = "## Fix it\nUse `useState([])` so [React](https://react.dev) has an array.\n```ts\nconst x = 1;\n```\n- Done";
        assert_eq!(strip_markdown(input), "Fix it Use useState([]) so React has an array. Done");
    }

    #[test]
    fn resamples_mono_pcm_cleanly() {
        let up = resample_mono(&[0.0, 1.0], 22_050, 44_100);
        assert_eq!(up.len(), 4);
        assert!((up[0] - 0.0).abs() < 1e-4);
        assert!((up[2] - 1.0).abs() < 1e-4);
    }
}
