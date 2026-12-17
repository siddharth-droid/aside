//! Fast native local neural text-to-speech powered by Piper (`piper.exe`, C++ ONNX Runtime).
//!
//! Downloads `piper_windows_amd64.zip` (~21 MB) and the chosen voice (~60 MB) once into
//! `%APPDATA%\com.sidha.aside\tts\piper\`, then keeps a single hidden `piper.exe --json-input`
//! process warm in memory so sentences synthesize in ~150-350ms on CPU and stream directly to
//! Aside's native `cpal` audio output.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

const PIPER_ZIP_URL: &str =
    "https://github.com/rhasspy/piper/releases/download/2023.11.14-2/piper_windows_amd64.zip";
const VOICE_URL_BASE: &str = "https://huggingface.co/rhasspy/piper-voices/resolve/main";

pub const DEFAULT_VOICE_ID: &str = "en_US-lessac-medium";

#[derive(Clone, Copy)]
pub struct VoiceSpec {
    pub id: &'static str,
    pub label: &'static str,
    /// Relative path inside `rhasspy/piper-voices`, without `.onnx` / `.onnx.json`.
    pub repo_path: &'static str,
}

pub const VOICES: &[VoiceSpec] = &[
    VoiceSpec {
        id: "en_US-lessac-medium",
        label: "Lessac",
        repo_path: "en/en_US/lessac/medium/en_US-lessac-medium",
    },
    VoiceSpec {
        id: "en_US-amy-medium",
        label: "Amy",
        repo_path: "en/en_US/amy/medium/en_US-amy-medium",
    },
    VoiceSpec {
        id: "en_US-ryan-medium",
        label: "Ryan",
        repo_path: "en/en_US/ryan/medium/en_US-ryan-medium",
    },
    VoiceSpec {
        id: "en_US-kristin-medium",
        label: "Kristin",
        repo_path: "en/en_US/kristin/medium/en_US-kristin-medium",
    },
    VoiceSpec {
        id: "en_GB-alba-medium",
        label: "Alba",
        repo_path: "en/en_GB/alba/medium/en_GB-alba-medium",
    },
    VoiceSpec {
        id: "en_GB-cori-medium",
        label: "Cori",
        repo_path: "en/en_GB/cori/medium/en_GB-cori-medium",
    },
];

pub fn resolve_voice(id: &str) -> &'static VoiceSpec {
    let trimmed = id.trim();
    VOICES
        .iter()
        .find(|v| v.id == trimmed)
        .unwrap_or(&VOICES[0])
}

#[derive(Clone, Serialize)]
pub struct LocalTtsStatus {
    pub engine_ready: bool,
    pub downloaded_voices: Vec<String>,
    pub active_voice_ready: bool,
}

#[derive(Clone, Serialize)]
struct TtsStatePayload<'a> {
    state: &'a str,
    progress: Option<f32>,
    voice: &'a str,
    error: Option<String>,
}

fn emit_state(app: &AppHandle, state: &str, progress: Option<f32>, voice: &str, error: Option<String>) {
    let _ = app.emit(
        "tts-state",
        TtsStatePayload {
            state,
            progress,
            voice,
            error,
        },
    );
}

struct PiperProcess {
    voice_id: String,
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl PiperProcess {
    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for PiperProcess {
    fn drop(&mut self) {
        self.kill();
    }
}

static PROCESS: OnceLock<Mutex<Option<PiperProcess>>> = OnceLock::new();
static DOWNLOAD_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

fn process_slot() -> &'static Mutex<Option<PiperProcess>> {
    PROCESS.get_or_init(|| Mutex::new(None))
}

fn download_lock() -> &'static Mutex<()> {
    DOWNLOAD_LOCK.get_or_init(|| Mutex::new(()))
}

/// Kills any running persistent `piper.exe` process on app exit.
pub fn shutdown() {
    if let Some(slot) = PROCESS.get() {
        if let Ok(mut guard) = slot.lock() {
            *guard = None;
        }
    }
}

fn tts_root(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|d| d.join("tts").join("piper"))
        .map_err(|_| "The app data folder could not be found.".to_string())
}

fn find_piper_exe(root: &Path) -> Option<PathBuf> {
    let nested = root.join("piper").join("piper.exe");
    if nested.is_file() {
        return Some(nested);
    }
    let direct = root.join("piper.exe");
    if direct.is_file() {
        return Some(direct);
    }
    None
}

fn voice_paths(root: &Path, voice: &VoiceSpec) -> (PathBuf, PathBuf) {
    let dir = root.join("voices");
    (
        dir.join(format!("{}.onnx", voice.id)),
        dir.join(format!("{}.onnx.json", voice.id)),
    )
}

fn voice_is_ready(root: &Path, voice: &VoiceSpec) -> bool {
    let (onnx, cfg) = voice_paths(root, voice);
    onnx.is_file() && cfg.is_file()
}

#[tauri::command]
pub fn get_local_tts_status(app: AppHandle, voice: Option<String>) -> LocalTtsStatus {
    let Ok(root) = tts_root(&app) else {
        return LocalTtsStatus {
            engine_ready: false,
            downloaded_voices: Vec::new(),
            active_voice_ready: false,
        };
    };
    let engine_ready = find_piper_exe(&root).is_some();
    let downloaded_voices: Vec<String> = VOICES
        .iter()
        .filter(|v| voice_is_ready(&root, v))
        .map(|v| v.id.to_string())
        .collect();
    let spec = resolve_voice(voice.as_deref().unwrap_or(DEFAULT_VOICE_ID));
    let active_voice_ready = engine_ready && voice_is_ready(&root, spec);
    LocalTtsStatus {
        engine_ready,
        downloaded_voices,
        active_voice_ready,
    }
}

fn download_file(
    app: &AppHandle,
    url: &str,
    dest: &Path,
    voice_id: &str,
    progress_offset: f32,
    progress_span: f32,
    label: &str,
) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("Couldn't create folder for {label}: {err}"))?;
    }
    let part = dest.with_extension("part");
    let result: Result<(), String> = tauri::async_runtime::block_on(async {
        let client = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(20))
            .build()
            .unwrap_or_default();
        let mut resp = client
            .get(url)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|err| format!("Couldn't download {label}: {err}"))?;
        let total = resp.content_length().unwrap_or(0) as f32;
        let mut file =
            std::fs::File::create(&part).map_err(|err| format!("Couldn't save {label}: {err}"))?;
        let mut done = 0f32;
        let mut last = Instant::now();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|err| format!("Download interrupted for {label}: {err}"))?
        {
            file.write_all(&chunk)
                .map_err(|err| format!("Couldn't write {label}: {err}"))?;
            done += chunk.len() as f32;
            if total > 0.0 && last.elapsed() >= std::time::Duration::from_millis(120) {
                let frac = (progress_offset + (done / total).min(1.0) * progress_span).min(0.99);
                emit_state(app, "downloading", Some(frac), voice_id, None);
                last = Instant::now();
            }
        }
        Ok(())
    });

    if let Err(err) = result {
        let _ = std::fs::remove_file(&part);
        return Err(err);
    }
    if dest.exists() {
        let _ = std::fs::remove_file(dest);
    }
    std::fs::rename(&part, dest).map_err(|err| format!("Couldn't finalize {label}: {err}"))
}

fn extract_zip(zip_path: &Path, dest_dir: &Path) -> Result<(), String> {
    let mut cmd = Command::new("tar");
    cmd.arg("-xf")
        .arg(zip_path)
        .arg("-C")
        .arg(dest_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd
        .output()
        .map_err(|err| format!("Couldn't unpack local voice engine: {err}"))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if detail.is_empty() {
            "Couldn't unpack local voice engine.".into()
        } else {
            format!("Couldn't unpack local voice engine: {detail}")
        });
    }
    Ok(())
}

/// Ensures the native Piper binary and the selected voice model are downloaded on disk.
pub fn ensure_installed(app: &AppHandle, voice: &VoiceSpec) -> Result<(PathBuf, PathBuf), String> {
    let _guard = download_lock().lock().unwrap();
    let root = tts_root(app)?;
    std::fs::create_dir_all(&root)
        .map_err(|err| format!("Couldn't create local voice folder: {err}"))?;

    let need_engine = find_piper_exe(&root).is_none();
    let (onnx_path, cfg_path) = voice_paths(&root, voice);
    let need_voice = !onnx_path.is_file() || !cfg_path.is_file();

    if need_engine || need_voice {
        emit_state(app, "downloading", Some(0.0), voice.id, None);
    }

    if need_engine {
        crate::diag::info("piper: downloading native Windows TTS engine");
        let zip_path = root.join("piper_windows_amd64.zip");
        let span = if need_voice { 0.30 } else { 0.95 };
        download_file(app, PIPER_ZIP_URL, &zip_path, voice.id, 0.0, span, "local voice engine")?;
        extract_zip(&zip_path, &root)?;
        let _ = std::fs::remove_file(&zip_path);
        crate::diag::info("piper: engine extracted");
    }

    let exe = find_piper_exe(&root)
        .ok_or_else(|| "Local voice engine binary (piper.exe) was not found after extraction.".to_string())?;

    if need_voice {
        let offset = if need_engine { 0.32 } else { 0.0 };
        let span = 0.96 - offset;
        crate::diag::info(format!("piper: downloading voice {}", voice.id));
        let onnx_url = format!("{VOICE_URL_BASE}/{}.onnx", voice.repo_path);
        let cfg_url = format!("{VOICE_URL_BASE}/{}.onnx.json", voice.repo_path);
        download_file(
            app,
            &onnx_url,
            &onnx_path,
            voice.id,
            offset,
            span * 0.96,
            voice.label,
        )?;
        download_file(
            app,
            &cfg_url,
            &cfg_path,
            voice.id,
            offset + span * 0.96,
            span * 0.04,
            voice.label,
        )?;
        crate::diag::info(format!("piper: voice {} downloaded", voice.id));
    }

    Ok((exe, onnx_path))
}

fn spawn_piper(exe: &Path, model: &Path, voice_id: &str) -> Result<PiperProcess, String> {
    let mut cmd = Command::new(exe);
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    cmd.arg("--model")
        .arg(model)
        .arg("--json-input")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd
        .spawn()
        .map_err(|err| format!("Couldn't start local voice engine: {err}"))?;
    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| "Couldn't connect to local voice engine.".to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Couldn't read from local voice engine.".to_string())?;
    crate::diag::info(format!("piper: started persistent worker ({voice_id})"));
    Ok(PiperProcess {
        voice_id: voice_id.to_string(),
        child,
        stdin,
        stdout: BufReader::new(stdout),
    })
}

fn synthesize_sentence(
    exe: &Path,
    model: &Path,
    voice_id: &str,
    sentence: &str,
) -> Result<(Vec<f32>, u32), String> {
    let mut guard = process_slot().lock().unwrap();
    let needs_spawn = match guard.as_mut() {
        Some(proc) => {
            proc.voice_id != voice_id || proc.child.try_wait().ok().flatten().is_some()
        }
        None => true,
    };
    if needs_spawn {
        *guard = None;
        *guard = Some(spawn_piper(exe, model, voice_id)?);
    }

    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let wav_path = std::env::temp_dir().join(format!("aside-piper-{}-{seq}.wav", std::process::id()));
    let payload = serde_json::json!({
        "text": sentence,
        "output_file": wav_path.to_string_lossy(),
    })
    .to_string();

    let attempt = |proc: &mut PiperProcess| -> Result<(Vec<f32>, u32), String> {
        writeln!(proc.stdin, "{payload}")
            .and_then(|_| proc.stdin.flush())
            .map_err(|err| format!("Local voice engine stopped: {err}"))?;
        let mut line = String::new();
        let n = proc
            .stdout
            .read_line(&mut line)
            .map_err(|err| format!("Local voice engine failed to respond: {err}"))?;
        if n == 0 {
            return Err("Local voice engine exited unexpectedly.".into());
        }
        let bytes = std::fs::read(&wav_path)
            .map_err(|err| format!("Local voice engine produced no audio: {err}"))?;
        let _ = std::fs::remove_file(&wav_path);
        parse_wav_pcm(&bytes)
    };

    let result = {
        let proc = guard.as_mut().unwrap();
        attempt(proc)
    };

    if result.is_err() {
        let _ = std::fs::remove_file(&wav_path);
        // Respawn once if the persistent process died between calls.
        *guard = None;
        *guard = Some(spawn_piper(exe, model, voice_id)?);
        let proc = guard.as_mut().unwrap();
        let retry = attempt(proc);
        if retry.is_err() {
            let _ = std::fs::remove_file(&wav_path);
            *guard = None;
        }
        return retry;
    }

    result
}

/// Pre-downloads the engine + selected voice and warms the persistent `piper.exe` process.
#[tauri::command]
pub async fn prepare_local_tts(app: AppHandle, voice: Option<String>) -> Result<LocalTtsStatus, String> {
    let spec = resolve_voice(voice.as_deref().unwrap_or(DEFAULT_VOICE_ID));
    let app_clone = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let (exe, model) = ensure_installed(&app_clone, spec)?;
        emit_state(&app_clone, "ready", None, spec.id, None);
        // Spawn persistent worker in background so the first Test voice click is instant.
        let mut guard = process_slot().lock().unwrap();
        if guard.as_ref().is_none_or(|p| p.voice_id != spec.id) {
            *guard = None;
            if let Ok(proc) = spawn_piper(&exe, &model, spec.id) {
                *guard = Some(proc);
            }
        }
        Ok(())
    })
    .await
    .map_err(|err| format!("Local voice setup failed: {err}"))?;

    if let Err(err) = result {
        emit_state(&app, "error", None, spec.id, Some(err.clone()));
        return Err(err);
    }
    Ok(get_local_tts_status(app, Some(spec.id.to_string())))
}

/// Speaks `text` sentence-by-sentence via persistent native Piper into Aside's `cpal` audio thread.
pub fn speak_async(app: AppHandle, generation: u64, voice_id: String, text: String) {
    let spec = resolve_voice(&voice_id);
    std::thread::Builder::new()
        .name("aside-piper".into())
        .spawn(move || {
            let started = Instant::now();
            let (exe, model) = match ensure_installed(&app, spec) {
                Ok(paths) => paths,
                Err(err) => {
                    crate::diag::error(format!("piper: {err}"));
                    emit_state(&app, "error", None, spec.id, Some(err.clone()));
                    let _ = app.emit("speech-error", err);
                    let _ = app.emit("speech-done", ());
                    return;
                }
            };

            if crate::speech::current_generation() != generation {
                emit_state(&app, "ready", None, spec.id, None);
                return;
            }

            emit_state(&app, "generating", None, spec.id, None);
            let sentences = split_sentences(&text);
            let mut played_any = false;

            for (idx, sentence) in sentences.iter().enumerate() {
                if crate::speech::current_generation() != generation {
                    break;
                }
                let t0 = Instant::now();
                match synthesize_sentence(&exe, &model, spec.id, sentence) {
                    Ok((samples, sample_rate)) => {
                        if crate::speech::current_generation() != generation {
                            break;
                        }
                        if idx == 0 {
                            crate::diag::info(format!(
                                "piper: first audio ({}, {} chars) in {}ms (total {}ms)",
                                spec.id,
                                sentence.chars().count(),
                                t0.elapsed().as_millis(),
                                started.elapsed().as_millis()
                            ));
                        }
                        if let Err(err) =
                            crate::speech::push_pcm_samples(&app, generation, samples, sample_rate)
                        {
                            crate::diag::error(format!("piper: playback error: {err}"));
                            emit_state(&app, "error", None, spec.id, Some(err.clone()));
                            let _ = app.emit("speech-error", err);
                            let _ = app.emit("speech-done", ());
                            return;
                        }
                        played_any = true;
                    }
                    Err(err) => {
                        crate::diag::error(format!("piper: synthesis error: {err}"));
                        emit_state(&app, "error", None, spec.id, Some(err.clone()));
                        let _ = app.emit("speech-error", err);
                        let _ = app.emit("speech-done", ());
                        return;
                    }
                }
            }

            emit_state(&app, "ready", None, spec.id, None);
            if played_any && crate::speech::current_generation() == generation {
                crate::speech::finish_pcm_generation(&app, generation);
            } else if crate::speech::current_generation() == generation {
                let _ = app.emit("speech-done", ());
            }
        })
        .ok();
}

/// Splits text into clean, speakable sentence chunks so audio starts on sentence 1 right away.
pub fn split_sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = text.trim().chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        current.push(c);
        let at_end = i + 1 == chars.len();
        let sentence_break = matches!(c, '.' | '!' | '?')
            && (at_end || chars[i + 1].is_whitespace())
            && current.trim().len() >= 12;
        let line_break = c == '\n';
        if sentence_break || line_break {
            let trimmed = current.trim();
            if !trimmed.is_empty() {
                out.push(trimmed.to_string());
            }
            current.clear();
        }
        i += 1;
    }
    let tail = current.trim();
    if !tail.is_empty() {
        out.push(tail.to_string());
    }
    out
}

/// Parses a standard PCM WAV file (16-bit signed LE) into mono `f32` samples + sample rate.
pub fn parse_wav_pcm(bytes: &[u8]) -> Result<(Vec<f32>, u32), String> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("Invalid WAV audio returned by local voice engine.".into());
    }
    let mut offset = 12usize;
    let mut sample_rate = 22_050u32;
    let mut channels = 1u16;
    let mut bits_per_sample = 16u16;
    let mut data_slice: Option<&[u8]> = None;

    while offset + 8 <= bytes.len() {
        let id = &bytes[offset..offset + 4];
        let size = u32::from_le_bytes([
            bytes[offset + 4],
            bytes[offset + 5],
            bytes[offset + 6],
            bytes[offset + 7],
        ]) as usize;
        offset += 8;
        let end = (offset + size).min(bytes.len());
        if id == b"fmt " && end - offset >= 16 {
            channels = u16::from_le_bytes([bytes[offset + 2], bytes[offset + 3]]).max(1);
            sample_rate = u32::from_le_bytes([
                bytes[offset + 4],
                bytes[offset + 5],
                bytes[offset + 6],
                bytes[offset + 7],
            ]);
            bits_per_sample = u16::from_le_bytes([bytes[offset + 14], bytes[offset + 15]]);
        } else if id == b"data" {
            data_slice = Some(&bytes[offset..end]);
            break;
        }
        offset = end + (size % 2);
    }

    let data = data_slice.ok_or_else(|| "WAV output contained no audio data.".to_string())?;
    if bits_per_sample != 16 {
        return Err(format!("Unsupported WAV bit depth: {bits_per_sample}"));
    }

    let ch = channels as usize;
    let frame_bytes = 2 * ch;
    let mut samples = Vec::with_capacity(data.len() / frame_bytes);
    for frame in data.chunks_exact(frame_bytes) {
        let mut sum = 0.0f32;
        for c in 0..ch {
            let s = i16::from_le_bytes([frame[c * 2], frame[c * 2 + 1]]);
            sum += s as f32 / 32_768.0;
        }
        samples.push(sum / ch as f32);
    }
    Ok((samples, sample_rate))
}

#[cfg(test)]
mod tests {
    use super::{parse_wav_pcm, split_sentences};

    #[test]
    fn splits_multi_sentence_replies_cleanly() {
        let chunks = split_sentences("Aside is ready to answer. Click Speak to hear it! Ready?");
        assert_eq!(chunks, vec!["Aside is ready to answer.", "Click Speak to hear it!", "Ready?"]);
    }

    #[test]
    fn parses_16bit_mono_wav_into_f32_samples() {
        let pcm: [i16; 3] = [0, 16_384, -16_384];
        let data_len = (pcm.len() * 2) as u32;
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_len).to_le_bytes());
        wav.extend_from_slice(b"WAVE");
        wav.extend_from_slice(b"fmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&1u16.to_le_bytes()); // mono
        wav.extend_from_slice(&22_050u32.to_le_bytes());
        wav.extend_from_slice(&(22_050u32 * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_len.to_le_bytes());
        for s in pcm {
            wav.extend_from_slice(&s.to_le_bytes());
        }
        let (samples, rate) = parse_wav_pcm(&wav).unwrap();
        assert_eq!(rate, 22_050);
        assert_eq!(samples.len(), 3);
        assert!(samples[0].abs() < 1e-4);
        assert!((samples[1] - 0.5).abs() < 1e-3);
        assert!((samples[2] + 0.5).abs() < 1e-3);
    }
}
