use crate::config::{AsmonuxAssisConfig, PerformanceProfile};
use crate::runtime::resolve_binary;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Instant;
use thiserror::Error;
use uuid::Uuid;

/// Arquivos do Parakeet TDT (ONNX int8, exportado pelo sherpa-onnx) dentro de `stt_model_path`.
pub const MODEL_FILES: [&str; 4] = ["encoder.int8.onnx", "decoder.int8.onnx", "joiner.int8.onnx", "tokens.txt"];

#[derive(Debug, Error)]
pub enum SttError {
    #[error("O modelo de voz (Parakeet TDT) ainda não está instalado em '{0}'. Ele é baixado junto com a IA na primeira abertura.")]
    MissingModel(String),
    #[error("Não consegui rodar o reconhecimento de voz (sherpa-onnx): {0}")]
    BinaryUnavailable(String),
    #[error("Falha ao processar áudio WAV: {0}")]
    AudioIo(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SttResult {
    pub text: String,
    pub latency_ms: u64,
    pub engine: String,
}

/// O sherpa-onnx imprime uma linha JSON por arquivo: `{"lang": "", ..., "text": "...", ...}`.
#[derive(Deserialize)]
struct SherpaLine {
    text: String,
}

/// 100% offline Speech-to-Text: NVIDIA Parakeet TDT 0.6B v3 (25 línguas, pt incluído) rodando no
/// `sherpa-onnx-offline` (ONNX Runtime, CPU) sobre WAV 16 kHz mono. A língua é detectada sozinha.
pub fn transcribe_wav_bytes(wav_bytes: &[u8], cfg: &AsmonuxAssisConfig) -> Result<SttResult, SttError> {
    let start = Instant::now();
    let model = &cfg.stt_model_path;
    if let Some(missing) = MODEL_FILES.iter().find(|f| !model.join(f).is_file()) {
        return Err(SttError::MissingModel(model.join(missing).display().to_string()));
    }

    let tmp_wav = std::env::temp_dir().join(format!("asmonux_assis_stt_{}.wav", Uuid::new_v4()));
    fs::write(&tmp_wav, wav_bytes).map_err(|e| SttError::AudioIo(e.to_string()))?;
    let output = Command::new(resolve_binary(&cfg.stt_binary_path))
        .args(sherpa_args(model, &tmp_wav, cfg.performance_profile))
        .output();
    let _ = fs::remove_file(&tmp_wav);

    let out = output.map_err(|e| SttError::BinaryUnavailable(e.to_string()))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let last = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("saída vazia");
        return Err(SttError::BinaryUnavailable(last.trim().to_string()));
    }
    Ok(SttResult {
        text: parse_transcript(&String::from_utf8_lossy(&out.stdout)),
        latency_ms: start.elapsed().as_millis() as u64,
        engine: "parakeet-tdt-0.6b-v3 (sherpa-onnx)".to_string(),
    })
}

/// Limita threads do Parakeet/sherpa-onnx conforme o perfil para manter o app leve em CPU/RAM.
fn stt_threads_for_profile(profile: PerformanceProfile) -> usize {
    let cpus = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);
    match profile {
        PerformanceProfile::Performance => cpus.clamp(1, 3),
        PerformanceProfile::Auto | PerformanceProfile::Balanced => cpus.clamp(2, 4),
        PerformanceProfile::Quality => cpus.clamp(2, 8),
    }
}

fn sherpa_args(model: &Path, wav: &Path, profile: PerformanceProfile) -> Vec<String> {
    let file = |name: &str| model.join(name).display().to_string();
    // `nemo_transducer` carrega o modelo uma vez só (sem ele o sherpa-onnx tenta outros tipos antes).
    let threads = stt_threads_for_profile(profile);
    vec![
        format!("--tokens={}", file("tokens.txt")),
        format!("--encoder={}", file("encoder.int8.onnx")),
        format!("--decoder={}", file("decoder.int8.onnx")),
        format!("--joiner={}", file("joiner.int8.onnx")),
        "--model-type=nemo_transducer".to_string(),
        "--decoding-method=greedy_search".to_string(),
        format!("--num-threads={threads}"),
        wav.display().to_string(),
    ]
}

/// Texto das linhas JSON do sherpa-onnx (ignora logs e linhas que não são JSON).
fn parse_transcript(stdout: &str) -> String {
    stdout
        .lines()
        .filter_map(|line| serde_json::from_str::<SherpaLine>(line.trim()).ok())
        .map(|l| l.text.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn reads_the_text_from_sherpa_json_lines() {
        let out = "num threads: 4\n{\"lang\": \"\", \"emotion\": \"\", \"text\": \"Abra a calculadora, por favor.\", \"timestamps\": [0.00, 0.16]}\n";
        assert_eq!(parse_transcript(out), "Abra a calculadora, por favor.");
        assert_eq!(parse_transcript("{\"text\": \"  \"}\n"), "");
        assert_eq!(parse_transcript(""), "");
    }

    #[test]
    fn passes_the_parakeet_model_files_to_sherpa() {
        let args = sherpa_args(Path::new("/m"), Path::new("/tmp/a.wav"), PerformanceProfile::Performance);
        assert!(args.contains(&"--encoder=/m/encoder.int8.onnx".to_string()));
        assert!(args.contains(&"--tokens=/m/tokens.txt".to_string()));
        assert!(args.contains(&"--model-type=nemo_transducer".to_string()));
        assert_eq!(args.last().unwrap(), "/tmp/a.wav");
        assert!(stt_threads_for_profile(PerformanceProfile::Performance) <= 3);
        assert!(stt_threads_for_profile(PerformanceProfile::Balanced) <= 4);
        assert!(stt_threads_for_profile(PerformanceProfile::Quality) <= 8);
    }

    #[test]
    fn says_which_model_file_is_missing() {
        let dir = tempdir().unwrap();
        let mut cfg = AsmonuxAssisConfig::new_with_base_dir(dir.path());
        cfg.stt_model_path = dir.path().join("parakeet");
        fs::create_dir_all(&cfg.stt_model_path).unwrap();
        fs::write(cfg.stt_model_path.join("encoder.int8.onnx"), b"x").unwrap();
        let err = transcribe_wav_bytes(b"RIFF", &cfg).unwrap_err();
        assert!(matches!(&err, SttError::MissingModel(p) if p.ends_with("decoder.int8.onnx")));
    }
}
