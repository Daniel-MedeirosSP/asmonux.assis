use crate::config::AsmonuxAssisConfig;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum TtsError {
    #[error("Falha ao sintetizar voz offline: {0}")]
    SynthesisFailed(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TtsResult {
    pub engine: String,
    pub spoke_chars: usize,
}

#[derive(Clone, Default)]
pub struct OfflineTtsEngine {
    active_child: Arc<Mutex<Option<Child>>>,
}

impl OfflineTtsEngine {
    pub fn stop(&self) {
        if let Ok(mut guard) = self.active_child.lock() {
            if let Some(mut child) = guard.take() {
                let _ = child.kill();
            }
        }
    }

    /// Speaks text 100% offline:
    /// 1) Piper ONNX if binary + voice model are present
    /// 2) Native offline OS speech synthesizer fallback (`say` on macOS, SAPI on Windows, `espeak-ng` on Linux)
    pub fn speak(&self, text: &str, cfg: &AsmonuxAssisConfig) -> Result<TtsResult, TtsError> {
        self.stop();
        let cleaned = text.trim();
        if cleaned.is_empty() {
            return Ok(TtsResult {
                engine: "noop".to_string(),
                spoke_chars: 0,
            });
        }

        if cfg.tts_voice_model_path.exists() {
            if let Ok(res) = self.speak_with_piper(cleaned, cfg) {
                return Ok(res);
            }
        }

        self.speak_native_offline(cleaned)
    }

    fn speak_with_piper(&self, text: &str, cfg: &AsmonuxAssisConfig) -> Result<TtsResult, TtsError> {
        let wav_path = std::env::temp_dir().join(format!("asmonux_assis_tts_{}.wav", Uuid::new_v4()));
        let mut child = Command::new(&cfg.tts_binary_path)
            .arg("--model")
            .arg(&cfg.tts_voice_model_path)
            .arg("--output_file")
            .arg(&wav_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| TtsError::SynthesisFailed(e.to_string()))?;

        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        let status = child
            .wait()
            .map_err(|e| TtsError::SynthesisFailed(e.to_string()))?;
        if !status.success() {
            let _ = std::fs::remove_file(&wav_path);
            return Err(TtsError::SynthesisFailed("piper exited non-zero".to_string()));
        }

        let play_child = play_wav_file(&wav_path)?;
        if let Ok(mut guard) = self.active_child.lock() {
            *guard = Some(play_child);
        }
        Ok(TtsResult {
            engine: "piper-onnx".to_string(),
            spoke_chars: text.len(),
        })
    }

    fn speak_native_offline(&self, text: &str) -> Result<TtsResult, TtsError> {
        #[cfg(target_os = "macos")]
        let child = Command::new("say")
            .arg(text)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| TtsError::SynthesisFailed(e.to_string()))?;

        #[cfg(target_os = "windows")]
        let child = {
            let escaped = text.replace('\'', "''");
            let ps_script = format!(
                "Add-Type -AssemblyName System.Speech; $s=New-Object System.Speech.Synthesis.SpeechSynthesizer; $s.Speak('{}');",
                escaped
            );
            Command::new("powershell")
                .args(["-NoProfile", "-Command", &ps_script])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| TtsError::SynthesisFailed(e.to_string()))?
        };

        #[cfg(target_os = "linux")]
        let child = Command::new("espeak-ng")
            .arg(text)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .or_else(|_| {
                Command::new("spd-say")
                    .arg(text)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
            })
            .map_err(|e| TtsError::SynthesisFailed(e.to_string()))?;

        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        return Err(TtsError::SynthesisFailed(
            "TTS nativo ainda não conectado neste dispositivo móvel.".to_string(),
        ));

        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        {
            if let Ok(mut guard) = self.active_child.lock() {
                *guard = Some(child);
            }

            Ok(TtsResult {
                engine: "native-offline-tts".to_string(),
                spoke_chars: text.len(),
            })
        }
    }
}

fn play_wav_file(path: &std::path::Path) -> Result<Child, TtsError> {
    #[cfg(target_os = "macos")]
    {
        Command::new("afplay")
            .arg(path)
            .spawn()
            .map_err(|e| TtsError::SynthesisFailed(e.to_string()))
    }
    #[cfg(target_os = "windows")]
    {
        let p = path.display().to_string().replace('\'', "''");
        let cmd = format!("(New-Object Media.SoundPlayer '{}').PlaySync();", p);
        Command::new("powershell")
            .args(["-NoProfile", "-Command", &cmd])
            .spawn()
            .map_err(|e| TtsError::SynthesisFailed(e.to_string()))
    }
    #[cfg(target_os = "linux")]
    {
        Command::new("pw-play")
            .arg(path)
            .spawn()
            .or_else(|_| Command::new("paplay").arg(path).spawn())
            .or_else(|_| Command::new("aplay").arg(path).spawn())
            .map_err(|e| TtsError::SynthesisFailed(e.to_string()))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = path;
        Err(TtsError::SynthesisFailed(
            "Reprodução WAV ainda não conectada neste dispositivo móvel.".to_string(),
        ))
    }
}
