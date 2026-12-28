//! First-run download of the local AI models: the installer ships the app and the runtimes
//! (`llama-server`, `sherpa-onnx-offline`); the models are fetched once, file by file, resumable
//! and SHA-256 verified.

use futures_util::StreamExt;
use reqwest::header::{CONTENT_RANGE, RANGE};
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use thiserror::Error;
use tokio::sync::Mutex;

/// One file of a model, pinned to a repo commit + SHA-256: a changed upstream file is rejected
/// instead of silently installed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModelFile {
    pub file_name: &'static str,
    pub url: &'static str,
    pub size_bytes: u64,
    pub sha256: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModelSpec {
    pub name: &'static str,
    pub license: &'static str,
    pub files: &'static [ModelFile],
}

impl ModelSpec {
    pub fn size_bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size_bytes).sum()
    }
}

/// LLM: Asmonux.Assis SLM (fine-tuned Qwen2.5-1.5B-Instruct Q4_K_M), one GGUF file.
pub const LLM_MODEL: ModelSpec = ModelSpec {
    name: "Asmonux.Assis SLM (Qwen2.5-1.5B)",
    license: "Apache-2.0",
    files: &[ModelFile {
        file_name: "asmonux-assis-typed-q4_k_m.gguf",
        url: "https://huggingface.co/daniel-medeirossp/asmonux-assis-slm-q4_k_m/resolve/00341bbca29624b6e912426ec3429e4ee928b400/asmonux-assis-typed-q4_k_m.gguf",
        size_bytes: 986_054_784,
        sha256: "06459c3b1c4a14e10ce5da172b7e8d887f994154e24f00195eeb9fe5cbcb06eb",
    }],
};

/// STT: NVIDIA Parakeet TDT 0.6B v3 (25 línguas, pt incluído), convertido para ONNX int8 pelo
/// projeto sherpa-onnx. CC-BY-4.0: exige atribuição (THIRD_PARTY_NOTICES.md).
pub const STT_MODEL: ModelSpec = ModelSpec {
    name: "NVIDIA Parakeet TDT 0.6B v3",
    license: "CC-BY-4.0",
    files: &[
        ModelFile {
            file_name: "encoder.int8.onnx",
            url: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/resolve/ed5d745623472f97cfc2e6c2916ee248798fc5a8/encoder.int8.onnx",
            size_bytes: 652_282_294,
            sha256: "1afbe69c1ffdabee94755f42e4daf1d93549131a3da11356bda84fcef0f2c479",
        },
        ModelFile {
            file_name: "decoder.int8.onnx",
            url: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/resolve/ed5d745623472f97cfc2e6c2916ee248798fc5a8/decoder.int8.onnx",
            size_bytes: 11_845_274,
            sha256: "0222a86147299d4dee90edf95b6d13827edb42ad8b7c9cf0b2582f030937c0b5",
        },
        ModelFile {
            file_name: "joiner.int8.onnx",
            url: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/resolve/ed5d745623472f97cfc2e6c2916ee248798fc5a8/joiner.int8.onnx",
            size_bytes: 6_355_277,
            sha256: "cbd02f3696e9944970111fb439d9c3fd365a80374565f13f2b9c7007d253fc98",
        },
        ModelFile {
            file_name: "tokens.txt",
            url: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/resolve/ed5d745623472f97cfc2e6c2916ee248798fc5a8/tokens.txt",
            size_bytes: 93_939,
            sha256: "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d",
        },
    ],
};

/// A model and the folder its files go into.
#[derive(Debug, Clone, PartialEq)]
pub struct InstallJob {
    pub spec: ModelSpec,
    pub dir: PathBuf,
}

impl InstallJob {
    pub fn is_installed(&self) -> bool {
        self.spec.files.iter().all(|f| is_file_installed(f, &self.dir))
    }

    /// Bytes still to download (complete files and partial downloads already count).
    pub fn remaining_bytes(&self) -> u64 {
        self.spec
            .files
            .iter()
            .filter(|f| !is_file_installed(f, &self.dir))
            .map(|f| {
                let have = fs::metadata(partial_path(&self.dir.join(f.file_name))).map(|m| m.len()).unwrap_or(0);
                f.size_bytes.saturating_sub(have)
            })
            .sum()
    }
}

/// Free space kept on top of the models, so the download never fills the disk.
const DISK_MARGIN_BYTES: u64 = 512 * 1024 * 1024;
const PROGRESS_EVERY: Duration = Duration::from_millis(250);
const MAX_ATTEMPTS: u32 = 4;

#[derive(Debug, Error)]
pub enum InstallError {
    #[error("Sem espaço em disco: a IA precisa de {need_mb} MB livres e há {free_mb} MB.")]
    NoSpace { need_mb: u64, free_mb: u64 },
    #[error("Sem conexão para baixar a IA: {0}")]
    Network(String),
    #[error("O servidor respondeu {0} ao baixar a IA.")]
    Http(u16),
    #[error("O arquivo baixado ({0}) não confere (SHA-256 diferente). Ele foi descartado; tente de novo.")]
    Checksum(String),
    #[error("Download cancelado.")]
    Cancelled,
    #[error("Erro ao gravar a IA: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallPhase {
    Idle,
    Downloading,
    Verifying,
    Done,
    Failed,
    Cancelled,
}

/// What the UI shows while the models are fetched (`model-install-progress` event); the byte
/// counts cover every file of every job, so the bar goes 0 → 100% once.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallProgress {
    pub phase: InstallPhase,
    pub current_file: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub bytes_per_sec: u64,
    pub error: Option<String>,
}

/// One download at a time; `cancel` stops it at the next chunk and keeps the partial file to resume.
#[derive(Clone, Default)]
pub struct ModelInstaller {
    running: Arc<Mutex<bool>>,
    cancel: Arc<AtomicBool>,
    last: Arc<std::sync::Mutex<Option<InstallProgress>>>,
}

/// Running totals of one `install` call.
struct Tally {
    total: u64,
    done: u64,
    current: String,
}

impl Tally {
    fn progress(&self, phase: InstallPhase, extra: u64) -> InstallProgress {
        InstallProgress {
            phase,
            current_file: self.current.clone(),
            downloaded_bytes: (self.done + extra).min(self.total),
            total_bytes: self.total,
            bytes_per_sec: 0,
            error: None,
        }
    }
}

impl ModelInstaller {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn last_progress(&self) -> Option<InstallProgress> {
        self.last.lock().ok().and_then(|p| p.clone())
    }

    /// Downloads every missing file of `jobs`. Calls `on_progress` a few times per second.
    pub async fn install(&self, jobs: &[InstallJob], on_progress: impl Fn(&InstallProgress)) -> Result<(), InstallError> {
        let mut running = self.running.lock().await;
        if *running {
            return Ok(());
        }
        *running = true;
        drop(running);
        self.cancel.store(false, Ordering::Relaxed);

        let report = |p: InstallProgress| {
            if let Ok(mut last) = self.last.lock() {
                *last = Some(p.clone());
            }
            on_progress(&p);
        };
        let mut tally = Tally {
            total: jobs.iter().map(|j| j.spec.size_bytes()).sum(),
            done: 0,
            current: String::new(),
        };
        let result = self.install_jobs(jobs, &mut tally, &report).await;
        match &result {
            Ok(()) => report(Tally { done: tally.total, ..tally }.progress(InstallPhase::Done, 0)),
            Err(InstallError::Cancelled) => report(tally.progress(InstallPhase::Cancelled, 0)),
            Err(e) => report(InstallProgress {
                error: Some(e.to_string()),
                ..tally.progress(InstallPhase::Failed, 0)
            }),
        }
        *self.running.lock().await = false;
        result
    }

    async fn install_jobs(
        &self,
        jobs: &[InstallJob],
        tally: &mut Tally,
        report: &impl Fn(InstallProgress),
    ) -> Result<(), InstallError> {
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| InstallError::Network(e.to_string()))?;
        for job in jobs {
            fs::create_dir_all(&job.dir)?;
            ensure_space(&job.dir, job.remaining_bytes() + DISK_MARGIN_BYTES)?;
            for file in job.spec.files {
                let dest = job.dir.join(file.file_name);
                tally.current = file.file_name.to_string();
                if !is_file_installed(file, &dest.parent().unwrap_or(&job.dir).to_path_buf()) {
                    self.install_file(&http, file, &dest, tally, report).await?;
                }
                tally.done += file.size_bytes;
            }
        }
        Ok(())
    }

    async fn install_file(
        &self,
        http: &Client,
        file: &ModelFile,
        dest: &Path,
        tally: &Tally,
        report: &impl Fn(InstallProgress),
    ) -> Result<(), InstallError> {
        let part = partial_path(dest);
        let mut attempt = 0;
        loop {
            attempt += 1;
            match self.fetch(http, file, &part, tally, report).await {
                Ok(()) => break,
                Err(InstallError::Network(e)) if attempt < MAX_ATTEMPTS => {
                    if self.cancel.load(Ordering::Relaxed) {
                        return Err(InstallError::Cancelled);
                    }
                    eprintln!("[asmonux.assis] retomando download de {} (tentativa {attempt}): {e}", file.file_name);
                    tokio::time::sleep(Duration::from_secs(2 * attempt as u64)).await;
                }
                Err(e) => return Err(e),
            }
        }

        report(tally.progress(InstallPhase::Verifying, file.size_bytes));
        let part_for_hash = part.clone();
        let digest = tokio::task::spawn_blocking(move || sha256_file(&part_for_hash))
            .await
            .map_err(|e| InstallError::Io(std::io::Error::other(e.to_string())))??;
        if !digest.eq_ignore_ascii_case(file.sha256) {
            let _ = fs::remove_file(&part);
            return Err(InstallError::Checksum(file.file_name.to_string()));
        }
        fs::rename(&part, dest)?;
        Ok(())
    }

    /// Streams the rest of the file into `part`, resuming from its current size with an HTTP Range.
    async fn fetch(
        &self,
        http: &Client,
        file: &ModelFile,
        part: &Path,
        tally: &Tally,
        report: &impl Fn(InstallProgress),
    ) -> Result<(), InstallError> {
        let mut have = fs::metadata(part).map(|m| m.len()).unwrap_or(0);
        if have >= file.size_bytes {
            return Ok(());
        }
        let mut req = http.get(file.url);
        if have > 0 {
            req = req.header(RANGE, format!("bytes={have}-"));
        }
        let resp = req.send().await.map_err(|e| InstallError::Network(e.to_string()))?;
        let status = resp.status();
        let resumed = status == StatusCode::PARTIAL_CONTENT && resp.headers().contains_key(CONTENT_RANGE);
        if !(status.is_success() || resumed) {
            return Err(InstallError::Http(status.as_u16()));
        }
        // O servidor ignorou o Range: começa do zero em vez de colar o arquivo duas vezes.
        let mut out = if resumed {
            OpenOptions::new().append(true).open(part)?
        } else {
            have = 0;
            File::create(part)?
        };

        let started = Instant::now();
        let start_bytes = have;
        let mut last_tick = Instant::now() - PROGRESS_EVERY;
        let mut stream = resp.bytes_stream();
        while let Some(chunk) = stream.next().await {
            if self.cancel.load(Ordering::Relaxed) {
                out.flush()?;
                return Err(InstallError::Cancelled);
            }
            let chunk = chunk.map_err(|e| InstallError::Network(e.to_string()))?;
            out.write_all(&chunk)?;
            have += chunk.len() as u64;
            if last_tick.elapsed() >= PROGRESS_EVERY {
                last_tick = Instant::now();
                let secs = started.elapsed().as_secs_f64().max(0.001);
                report(InstallProgress {
                    bytes_per_sec: ((have - start_bytes) as f64 / secs) as u64,
                    ..tally.progress(InstallPhase::Downloading, have)
                });
            }
        }
        out.flush()?;
        if have < file.size_bytes {
            return Err(InstallError::Network("conexão encerrada antes do fim do arquivo".to_string()));
        }
        Ok(())
    }
}

/// A file is installed when it exists in `dir` with the expected size (hash checked at download).
pub fn is_file_installed(file: &ModelFile, dir: &Path) -> bool {
    fs::metadata(dir.join(file.file_name)).map(|m| m.len() == file.size_bytes).unwrap_or(false)
}

pub fn partial_path(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".part");
    dest.with_file_name(name)
}

pub fn sha256_file(path: &Path) -> Result<String, std::io::Error> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn ensure_space(dir: &Path, need: u64) -> Result<(), InstallError> {
    let Some(free) = free_space(dir) else {
        return Ok(()); // sem como medir: deixa o próprio download falhar se faltar espaço
    };
    if free < need {
        return Err(InstallError::NoSpace { need_mb: need / (1024 * 1024), free_mb: free / (1024 * 1024) });
    }
    Ok(())
}

/// Free bytes on the disk that holds `dir` (the mount point with the longest matching prefix).
fn free_space(dir: &Path) -> Option<u64> {
    let dir = fs::canonicalize(dir).ok()?;
    let disks = sysinfo::Disks::new_with_refreshed_list();
    disks
        .list()
        .iter()
        .filter(|d| dir.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.available_space())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use tempfile::tempdir;

    const A: &[u8] = b"conteudo-de-teste-do-modelo-gguf-0123456789";
    const B: &[u8] = b"tokens de teste";

    fn leak(s: String) -> &'static str {
        Box::leak(s.into_boxed_str())
    }

    fn hash(body: &[u8]) -> &'static str {
        leak(hex::encode(Sha256::digest(body)))
    }

    /// Minimal HTTP server for `/a` and `/b`: honours `Range`; `cut_first` drops the very first
    /// response after that many bytes. Returns the requests it saw ("/a bytes=10-").
    fn serve(cut_first: Option<usize>, requests: usize) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let bodies: HashMap<&str, &[u8]> = HashMap::from([("/a", A), ("/b", B)]);
            let mut seen = Vec::new();
            for (i, stream) in listener.incoming().take(requests).enumerate() {
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request_line = String::new();
                reader.read_line(&mut request_line).unwrap();
                let route = request_line.split_whitespace().nth(1).unwrap_or("/").to_string();
                let mut start = 0usize;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                        break;
                    }
                    let lower = line.trim().to_lowercase();
                    if let Some(v) = lower.strip_prefix("range: bytes=") {
                        start = v.trim_end_matches('-').parse().unwrap();
                    }
                }
                seen.push(if start > 0 { format!("{route} bytes={start}-") } else { route.clone() });
                let full = bodies[route.as_str()];
                let body = &full[start..];
                let head = if start > 0 {
                    format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nConnection: close\r\n\r\n",
                        body.len(), start, full.len() - 1, full.len()
                    )
                } else {
                    format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len())
                };
                stream.write_all(head.as_bytes()).unwrap();
                match cut_first {
                    Some(cut) if i == 0 => stream.write_all(&body[..cut]).unwrap(),
                    _ => stream.write_all(body).unwrap(),
                }
                let _ = stream.flush();
            }
            seen
        });
        (base, handle)
    }

    fn two_file_spec(base: &str, sha_a: &'static str) -> ModelSpec {
        let files: &'static [ModelFile] = Box::leak(Box::new([
            ModelFile { file_name: "model.onnx", url: leak(format!("{base}/a")), size_bytes: A.len() as u64, sha256: sha_a },
            ModelFile { file_name: "tokens.txt", url: leak(format!("{base}/b")), size_bytes: B.len() as u64, sha256: hash(B) },
        ]));
        ModelSpec { name: "Teste", license: "Apache-2.0", files }
    }

    #[tokio::test]
    async fn downloads_verifies_and_installs_every_file_with_one_progress_bar() {
        let dir = tempdir().unwrap();
        let (base, server) = serve(None, 2);
        let job = InstallJob { spec: two_file_spec(&base, hash(A)), dir: dir.path().join("stt") };
        let seen = std::sync::Mutex::new(Vec::new());
        ModelInstaller::default()
            .install(std::slice::from_ref(&job), |p| seen.lock().unwrap().push(p.clone()))
            .await
            .unwrap();
        assert_eq!(server.join().unwrap(), vec!["/a", "/b"]);
        assert_eq!(fs::read(job.dir.join("model.onnx")).unwrap(), A);
        assert_eq!(fs::read(job.dir.join("tokens.txt")).unwrap(), B);
        assert!(job.is_installed());
        assert_eq!(job.remaining_bytes(), 0);
        let seen = seen.into_inner().unwrap();
        let last = seen.last().unwrap();
        assert_eq!(last.phase, InstallPhase::Done);
        assert_eq!((last.downloaded_bytes, last.total_bytes), ((A.len() + B.len()) as u64, (A.len() + B.len()) as u64));
        assert!(seen.iter().any(|p| p.phase == InstallPhase::Verifying && p.current_file == "tokens.txt"));
    }

    #[tokio::test]
    async fn resumes_with_range_after_the_connection_drops() {
        let dir = tempdir().unwrap();
        let (base, server) = serve(Some(10), 3);
        let job = InstallJob { spec: two_file_spec(&base, hash(A)), dir: dir.path().to_path_buf() };
        ModelInstaller::default().install(std::slice::from_ref(&job), |_| {}).await.unwrap();
        assert_eq!(server.join().unwrap(), vec!["/a", "/a bytes=10-", "/b"]);
        assert_eq!(fs::read(dir.path().join("model.onnx")).unwrap(), A);
    }

    #[tokio::test]
    async fn skips_files_already_installed() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("model.onnx"), A).unwrap();
        let (base, server) = serve(None, 1);
        let job = InstallJob { spec: two_file_spec(&base, hash(A)), dir: dir.path().to_path_buf() };
        assert_eq!(job.remaining_bytes(), B.len() as u64);
        ModelInstaller::default().install(std::slice::from_ref(&job), |_| {}).await.unwrap();
        assert_eq!(server.join().unwrap(), vec!["/b"]);
    }

    #[tokio::test]
    async fn rejects_a_file_whose_hash_does_not_match() {
        let dir = tempdir().unwrap();
        let (base, server) = serve(None, 1);
        let job = InstallJob { spec: two_file_spec(&base, hash(b"outro conteudo")), dir: dir.path().to_path_buf() };
        let err = ModelInstaller::default().install(std::slice::from_ref(&job), |_| {}).await.unwrap_err();
        server.join().unwrap();
        assert!(matches!(&err, InstallError::Checksum(f) if f == "model.onnx"));
        assert!(!dir.path().join("model.onnx").exists());
        assert!(!partial_path(&dir.path().join("model.onnx")).exists(), "arquivo inválido deve ser descartado");
    }

    #[test]
    fn refuses_to_start_without_disk_space() {
        let dir = tempdir().unwrap();
        let err = ensure_space(dir.path(), u64::MAX / 2).unwrap_err();
        assert!(matches!(err, InstallError::NoSpace { .. }));
        assert!(err.to_string().starts_with("Sem espaço em disco"));
    }

    #[test]
    fn shipped_models_are_pinned_and_the_llm_fits_the_2gib_budget() {
        for spec in [LLM_MODEL, STT_MODEL] {
            for f in spec.files {
                let pinned_hf = f.url.contains("/resolve/") && !f.url.contains("/resolve/main/");
                let pinned_gh = f.url.contains("/releases/download/v") && !f.url.contains("/releases/latest/");
                assert!(pinned_hf || pinned_gh, "{} sem versão/commit fixo", f.file_name);
                assert_eq!(f.sha256.len(), 64);
            }
        }
        assert!(LLM_MODEL.size_bytes() <= crate::config::MAX_LLM_MODEL_BYTES);
        let stt: Vec<&str> = STT_MODEL.files.iter().map(|f| f.file_name).collect();
        assert_eq!(stt, crate::voice::stt::MODEL_FILES);
    }
}
