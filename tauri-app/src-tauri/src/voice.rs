//! Voice (PRODUCT.md v4): hybrid speech-to-text for push-to-talk and the panel's mic button.
//!
//! By default, speech becomes text locally with Whisper (whisper.cpp, multilingual base model,
//! quantized to about 57 MB and downloaded on first use). Users can also switch to OpenAI, Groq,
//! or ElevenLabs in Settings -> Voice using their own API keys in Windows Credential Manager.
//! Audio is only recorded while listening and is never kept.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

use crate::popup::POPUP_LABEL;
use crate::settings::{SettingsState, SttProvider};

const MODEL_FILE: &str = "ggml-base-q5_1.bin";
const MODEL_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base-q5_1.bin";
const OPENAI_STT_URL: &str = "https://api.openai.com/v1/audio/transcriptions";
const OPENAI_STT_MODEL: &str = "gpt-4o-mini-transcribe";
const GROQ_STT_URL: &str = "https://api.groq.com/openai/v1/audio/transcriptions";
const GROQ_STT_MODEL: &str = "whisper-large-v3-turbo";
const ELEVENLABS_STT_URL: &str = "https://api.elevenlabs.io/v1/speech-to-text";
const ELEVENLABS_STT_MODEL: &str = "scribe_v1";

/// A hold shorter than this is a tap: it just opens Aside.
pub const HOLD_TO_TALK: Duration = Duration::from_millis(400);
const MAX_RECORDING: Duration = Duration::from_secs(60);
const MIN_SPEECH_SECS: f32 = 0.35;
const WHISPER_RATE: u32 = 16_000;
/// Below this loudness (RMS) nothing was said, or the microphone is muted.
const SILENCE_RMS: f32 = 0.003;

type Recorded = Result<(Vec<f32>, u32), String>;

#[derive(Default)]
pub struct VoiceState {
    /// Whether the shortcut is still held, and which press it is (to tell a tap from a hold).
    pub held: AtomicBool,
    pub press: AtomicU64,
    stop: Mutex<Option<Sender<()>>>,
    result: Mutex<Option<Receiver<Recorded>>>,
    /// Transcribing or downloading: a new recording waits for it.
    busy: AtomicBool,
    model: Mutex<Option<Arc<WhisperContext>>>,
}

#[derive(Clone, Serialize)]
struct StatePayload {
    /// listening | transcribing | downloading | idle
    state: &'static str,
    /// Download progress, 0..1.
    progress: Option<f32>,
}

#[derive(Clone, Serialize)]
struct TextPayload {
    text: String,
}

#[derive(Clone, Serialize)]
struct MessagePayload {
    message: String,
}

const VOICE_STATE: &str = "voice-state";

fn emit_state(app: &AppHandle, state: &'static str, progress: Option<f32>) {
    let _ = app.emit(VOICE_STATE, StatePayload { state, progress });
}

fn emit_error(app: &AppHandle, message: impl Into<String>) {
    let message = message.into();
    crate::diag::warn(format!("voice: {message}"));
    emit_state(app, "idle", None);
    let _ = app.emit_to(POPUP_LABEL, "voice-error", MessagePayload { message });
}

fn key_for(provider: &str, env_var: &str) -> Option<String> {
    crate::credentials::read_provider_key(provider).or_else(|| crate::ai::env_key(env_var))
}

fn pick_model(configured: &str, fallback: &str) -> String {
    let trimmed = configured.trim();
    if trimmed.is_empty() { fallback.to_string() } else { trimmed.to_string() }
}

/// Starts listening (from hold-to-talk or the panel's mic button).
pub fn start(app: &AppHandle) {
    let state = app.state::<VoiceState>();
    if state.busy.load(Ordering::SeqCst) || state.stop.lock().unwrap().is_some() {
        return;
    }
    crate::speech::stop_all(app);
    let (stop_tx, stop_rx) = mpsc::channel::<()>();
    let (result_tx, result_rx) = mpsc::channel::<Recorded>();
    *state.stop.lock().unwrap() = Some(stop_tx);
    *state.result.lock().unwrap() = Some(result_rx);

    let app = app.clone();
    std::thread::spawn(move || {
        let recorded = record(&app, stop_rx);
        if let Err(ref message) = recorded {
            // If setup failed before stop was called, surface the error right away.
            let state = app.state::<VoiceState>();
            let was_active = state.stop.lock().unwrap().take().is_some();
            if was_active {
                *state.result.lock().unwrap() = None;
                emit_error(&app, message.clone());
                return;
            }
        }
        let _ = result_tx.send(recorded);
    });
}

/// Cancels an active recording without transcribing.
pub fn cancel(app: &AppHandle) {
    let state = app.state::<VoiceState>();
    state.held.store(false, Ordering::SeqCst);
    let stop = state.stop.lock().unwrap().take();
    *state.result.lock().unwrap() = None;
    if let Some(stop) = stop {
        let _ = stop.send(());
        emit_state(app, "idle", None);
    }
}

/// Records from the default microphone until told to stop (or the time limit), mixed to mono.
fn record(app: &AppHandle, stop: Receiver<()>) -> Recorded {
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or("No microphone found. Plug one in or choose one in Windows sound settings.")?;
    let supported = device
        .default_input_config()
        .map_err(|err| format!("Couldn't open the microphone: {err}"))?;
    let format = supported.sample_format();
    let config = supported.config();
    let channels = config.channels.max(1) as usize;
    let rate = config.sample_rate;

    let samples = Arc::new(Mutex::new(Vec::<f32>::with_capacity(rate as usize * 10)));
    let level = Arc::new(AtomicU32::new(0));

    fn push<T: Copy>(data: &[T], channels: usize, to_f32: fn(T) -> f32, samples: &Mutex<Vec<f32>>, level: &AtomicU32) {
        let mut sum = 0.0;
        let mut out = samples.lock().unwrap();
        for frame in data.chunks(channels) {
            let v = frame.iter().map(|&s| to_f32(s)).sum::<f32>() / channels as f32;
            sum += v * v;
            out.push(v);
        }
        let frames = (data.len() / channels).max(1);
        level.store(((sum / frames as f32).sqrt()).to_bits(), Ordering::Relaxed);
    }

    let on_error = |err| crate::diag::error(format!("voice: microphone stream error: {err}"));
    let stream = {
        let (s, l) = (Arc::clone(&samples), Arc::clone(&level));
        match format {
            cpal::SampleFormat::F32 => device.build_input_stream::<f32, _, _>(
                config,
                move |data, _| push(data, channels, |v| v, &s, &l),
                on_error,
                None,
            ),
            cpal::SampleFormat::I16 => device.build_input_stream::<i16, _, _>(
                config,
                move |data, _| push(data, channels, |v| v as f32 / 32_768.0, &s, &l),
                on_error,
                None,
            ),
            cpal::SampleFormat::U16 => device.build_input_stream::<u16, _, _>(
                config,
                move |data, _| push(data, channels, |v| (v as f32 - 32_768.0) / 32_768.0, &s, &l),
                on_error,
                None,
            ),
            other => return Err(format!("The microphone's format ({other:?}) isn't supported.")),
        }
    }
    .map_err(|err| {
        format!("Couldn't use the microphone ({err}). Check Windows Settings -> Privacy & security -> Microphone.")
    })?;
    stream.play().map_err(|err| format!("Couldn't start the microphone: {err}"))?;

    crate::diag::info(format!("voice: listening ({rate} Hz, {channels} ch, {format:?})"));
    emit_state(app, "listening", None);
    let started = Instant::now();
    loop {
        match stop.recv_timeout(Duration::from_millis(70)) {
            Ok(()) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {
                let _ = app.emit_to(POPUP_LABEL, "voice-level", f32::from_bits(level.load(Ordering::Relaxed)));
                if started.elapsed() > MAX_RECORDING {
                    break;
                }
            }
        }
    }
    drop(stream);
    let samples = std::mem::take(&mut *samples.lock().unwrap());
    Ok((samples, rate))
}

/// Stops listening, then turns the speech into text and sends it to the panel.
pub fn finish(app: &AppHandle) {
    let state = app.state::<VoiceState>();
    let Some(stop) = state.stop.lock().unwrap().take() else {
        return;
    };
    let _ = stop.send(());
    let Some(result) = state.result.lock().unwrap().take() else {
        return;
    };
    state.busy.store(true, Ordering::SeqCst);
    let app = app.clone();
    std::thread::spawn(move || {
        let outcome = result
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "The microphone didn't stop in time.".to_string())
            .and_then(|recorded| recorded)
            .and_then(|(samples, rate)| transcribe_recording(&app, samples, rate));
        app.state::<VoiceState>().busy.store(false, Ordering::SeqCst);
        match outcome {
            Ok(text) => {
                emit_state(&app, "idle", None);
                let _ = app.emit_to(POPUP_LABEL, "voice-text", TextPayload { text });
            }
            Err(message) => emit_error(&app, message),
        }
    });
}

fn transcribe_recording(app: &AppHandle, samples: Vec<f32>, rate: u32) -> Result<String, String> {
    let seconds = samples.len() as f32 / rate as f32;
    if seconds < MIN_SPEECH_SECS {
        return Err("Speak for a moment before stopping.".into());
    }
    let rms = (samples.iter().map(|v| v * v).sum::<f32>() / samples.len() as f32).sqrt();
    if rms < SILENCE_RMS {
        return Err("Nothing was heard. Check that your microphone is on and not muted.".into());
    }
    let audio = resample(&samples, rate, WHISPER_RATE);
    let config = app.state::<SettingsState>().voice_config();
    let started = Instant::now();

    let text = match config.stt_provider {
        SttProvider::Local => {
            let model = load_model(app)?;
            emit_state(app, "transcribing", None);
            run_whisper(&model, &audio)?
        }
        SttProvider::Openai => {
            let key = key_for("openai", "OPENAI_API_KEY")
                .ok_or("Add your OpenAI API key in Settings to use OpenAI voice transcription.")?;
            let model = pick_model(&config.stt_model, OPENAI_STT_MODEL);
            emit_state(app, "transcribing", None);
            transcribe_openai_compat("OpenAI", OPENAI_STT_URL, &key, &model, &audio)?
        }
        SttProvider::Groq => {
            let key = key_for("groq", "GROQ_API_KEY")
                .ok_or("Add your Groq API key in Settings -> Voice.")?;
            let model = pick_model(&config.stt_model, GROQ_STT_MODEL);
            emit_state(app, "transcribing", None);
            transcribe_openai_compat("Groq", GROQ_STT_URL, &key, &model, &audio)?
        }
        SttProvider::Elevenlabs => {
            let key = key_for("elevenlabs", "ELEVENLABS_API_KEY")
                .ok_or("Add your ElevenLabs API key in Settings -> Voice.")?;
            let model = pick_model(&config.stt_model, ELEVENLABS_STT_MODEL);
            emit_state(app, "transcribing", None);
            transcribe_elevenlabs(&key, &model, &audio)?
        }
    };

    crate::diag::info(format!(
        "voice: {seconds:.1}s transcribed via {:?} in {:.1}s ({} chars)",
        config.stt_provider,
        started.elapsed().as_secs_f32(),
        text.chars().count()
    ));
    if text.is_empty() {
        return Err("No words came through. Try again a little closer to the microphone.".into());
    }
    Ok(text)
}

fn transcribe_openai_compat(
    name: &str,
    url: &str,
    key: &str,
    model: &str,
    audio: &[f32],
) -> Result<String, String> {
    let wav = encode_wav(audio, WHISPER_RATE);
    let (content_type, body) = build_multipart(&[("model", model)], "file", "audio.wav", "audio/wav", &wav);
    tauri::async_runtime::block_on(async {
        let client = reqwest::Client::new();
        let resp = client
            .post(url)
            .bearer_auth(key)
            .header("Content-Type", content_type)
            .body(body)
            .send()
            .await
            .map_err(|err| format!("{name} transcription failed: {err}"))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(format_api_error(name, status.as_u16(), &text));
        }
        parse_transcript(&text, name)
    })
}

fn transcribe_elevenlabs(key: &str, model: &str, audio: &[f32]) -> Result<String, String> {
    let wav = encode_wav(audio, WHISPER_RATE);
    let (content_type, body) = build_multipart(&[("model_id", model)], "file", "audio.wav", "audio/wav", &wav);
    tauri::async_runtime::block_on(async {
        let client = reqwest::Client::new();
        let resp = client
            .post(ELEVENLABS_STT_URL)
            .header("xi-api-key", key)
            .header("Content-Type", content_type)
            .body(body)
            .send()
            .await
            .map_err(|err| format!("ElevenLabs transcription failed: {err}"))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(format_api_error("ElevenLabs", status.as_u16(), &text));
        }
        parse_transcript(&text, "ElevenLabs")
    })
}

fn parse_transcript(body: &str, provider: &str) -> Result<String, String> {
    let value: serde_json::Value = serde_json::from_str(body)
        .map_err(|_| format!("{provider} returned an unexpected transcription response."))?;
    let text = value.get("text").and_then(|v| v.as_str()).unwrap_or_default();
    Ok(clean(text))
}

fn format_api_error(provider: &str, status: u16, body: &str) -> String {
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
            return format!("{provider} transcription failed: {msg}");
        }
    }
    format!("{provider} transcription failed (HTTP {status}).")
}

/// Encodes mono f32 samples (-1..1) as a standard 16-bit PCM WAV file.
fn encode_wav(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // byte rate
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &sample in samples {
        let clamped = sample.clamp(-1.0, 1.0);
        let pcm = (clamped * i16::MAX as f32).round() as i16;
        out.extend_from_slice(&pcm.to_le_bytes());
    }
    out
}

/// Builds a `multipart/form-data` request body without extra crate dependencies.
fn build_multipart(
    fields: &[(&str, &str)],
    file_field: &str,
    filename: &str,
    mime: &str,
    data: &[u8],
) -> (String, Vec<u8>) {
    let boundary = "----AsideVoiceBoundary7f9c2a4b";
    let mut body = Vec::with_capacity(data.len() + 512);
    for (name, value) in fields {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes());
        body.extend_from_slice(value.as_bytes());
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!("Content-Disposition: form-data; name=\"{file_field}\"; filename=\"{filename}\"\r\n").as_bytes(),
    );
    body.extend_from_slice(format!("Content-Type: {mime}\r\n\r\n").as_bytes());
    body.extend_from_slice(data);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

/// Linear resampling to Whisper's 16 kHz. Plenty for speech.
fn resample(samples: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || samples.is_empty() {
        return samples.to_vec();
    }
    let ratio = from as f64 / to as f64;
    let len = (samples.len() as f64 / ratio) as usize;
    (0..len)
        .map(|i| {
            let pos = i as f64 * ratio;
            let j = pos as usize;
            let frac = (pos - j as f64) as f32;
            let a = samples[j];
            let b = samples.get(j + 1).copied().unwrap_or(a);
            a + (b - a) * frac
        })
        .collect()
}

fn run_whisper(model: &WhisperContext, audio: &[f32]) -> Result<String, String> {
    let mut state = model.create_state().map_err(|err| format!("Speech recognition failed: {err}"))?;
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    params.set_language(Some("auto"));
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8);
    params.set_n_threads(threads as i32);
    params.set_no_context(true);
    params.set_no_timestamps(true);
    params.set_suppress_blank(true);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_special(false);
    params.set_print_timestamps(false);
    state.full(params, audio).map_err(|err| format!("Speech recognition failed: {err}"))?;

    let mut text = String::new();
    for i in 0..state.full_n_segments() {
        if let Some(segment) = state.get_segment(i) {
            if let Ok(part) = segment.to_str_lossy() {
                text.push_str(&part);
            }
        }
    }
    Ok(clean(&text))
}

/// Drops Whisper's markers for non-speech ("[BLANK_AUDIO]", "(music)") and tidies spacing.
fn clean(text: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in text.chars() {
        match c {
            '[' | '(' => depth += 1,
            ']' | ')' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn model_path(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|dir| dir.join("models").join(MODEL_FILE))
}

fn load_model(app: &AppHandle) -> Result<Arc<WhisperContext>, String> {
    let state = app.state::<VoiceState>();
    if let Some(model) = state.model.lock().unwrap().as_ref() {
        return Ok(Arc::clone(model));
    }
    let path = model_path(app).ok_or("The app data folder could not be found.")?;
    if !path.exists() {
        download_model(app, &path)?;
    }
    let started = Instant::now();
    let model = WhisperContext::new_with_params(&path, WhisperContextParameters::default())
        .map_err(|err| format!("Couldn't load the speech model: {err}"))?;
    crate::diag::info(format!("voice: model loaded in {:.1}s", started.elapsed().as_secs_f32()));
    let model = Arc::new(model);
    *state.model.lock().unwrap() = Some(Arc::clone(&model));
    Ok(model)
}

/// Downloads the speech model once, reporting progress to every window.
fn download_model(app: &AppHandle, path: &PathBuf) -> Result<(), String> {
    use std::io::Write;
    crate::diag::info("voice: downloading the speech model");
    emit_state(app, "downloading", Some(0.0));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|err| format!("Couldn't save the speech model: {err}"))?;
    }
    let part = path.with_extension("part");
    let result: Result<(), String> = tauri::async_runtime::block_on(async {
        let mut response = reqwest::get(MODEL_URL)
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|err| format!("Couldn't download the speech model: {err}"))?;
        let total = response.content_length().unwrap_or(0) as f32;
        let mut file = std::fs::File::create(&part).map_err(|err| format!("Couldn't save the speech model: {err}"))?;
        let mut done = 0f32;
        let mut last = Instant::now();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|err| format!("The speech model download was interrupted: {err}"))?
        {
            file.write_all(&chunk).map_err(|err| format!("Couldn't save the speech model: {err}"))?;
            done += chunk.len() as f32;
            if total > 0.0 && last.elapsed() > Duration::from_millis(150) {
                last = Instant::now();
                emit_state(app, "downloading", Some(done / total));
            }
        }
        Ok(())
    });
    if let Err(err) = result {
        let _ = std::fs::remove_file(&part);
        return Err(err);
    }
    std::fs::rename(&part, path).map_err(|err| format!("Couldn't save the speech model: {err}"))?;
    crate::diag::info("voice: speech model downloaded");
    Ok(())
}

#[derive(Clone, Serialize)]
pub struct VoiceStatus {
    model_ready: bool,
}

#[tauri::command]
pub fn get_voice_status(app: AppHandle) -> VoiceStatus {
    VoiceStatus { model_ready: model_path(&app).is_some_and(|p| p.exists()) }
}

/// Downloads the speech model ahead of time (Settings -> Voice), so the first hold is instant.
#[tauri::command]
pub async fn prepare_voice(app: AppHandle, state: State<'_, VoiceState>) -> Result<(), String> {
    if state.busy.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let handle = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || load_model(&handle).map(|_| ()))
        .await
        .map_err(|err| err.to_string())
        .and_then(|r| r);
    state.busy.store(false, Ordering::SeqCst);
    emit_state(&app, "idle", None);
    result
}

#[tauri::command]
pub fn start_listening(app: AppHandle) {
    start(&app);
}

#[tauri::command]
pub fn stop_listening(app: AppHandle) {
    finish(&app);
}

#[tauri::command]
pub fn cancel_listening(app: AppHandle) {
    cancel(&app);
}

#[cfg(test)]
mod tests {
    use super::{build_multipart, clean, encode_wav, parse_transcript, resample};

    #[test]
    fn drops_non_speech_markers() {
        assert_eq!(clean(" [BLANK_AUDIO] Where is  the export (music) button?"), "Where is the export button?");
    }

    #[test]
    fn resamples_to_the_right_length() {
        let one_second = vec![0.0f32; 48_000];
        assert_eq!(resample(&one_second, 48_000, 16_000).len(), 16_000);
    }

    #[test]
    fn encodes_valid_wav_header() {
        let wav = encode_wav(&[0.0, 0.5, -0.5, 1.0], 16_000);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(wav.len(), 44 + 8);
    }

    #[test]
    fn builds_multipart_body() {
        let (ct, body) = build_multipart(&[("model", "gpt-4o-mini-transcribe")], "file", "audio.wav", "audio/wav", b"WAV");
        assert!(ct.starts_with("multipart/form-data; boundary="));
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("name=\"model\"\r\n\r\ngpt-4o-mini-transcribe"));
        assert!(text.contains("name=\"file\"; filename=\"audio.wav\""));
        assert!(text.contains("Content-Type: audio/wav\r\n\r\nWAV"));
    }

    #[test]
    fn parses_transcript_json() {
        assert_eq!(parse_transcript(r#"{"text":"  How do I export? "}"#, "OpenAI").unwrap(), "How do I export?");
    }
}
