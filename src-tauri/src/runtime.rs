//! Local runtimes the app launches (`llama-server`, `sherpa-onnx-offline`): where to find them.

use std::path::{Path, PathBuf};

/// Finds the binary when the app is opened from Finder/Dock, whose PATH lacks Homebrew and /usr/local.
pub fn resolve_binary(bin: &str) -> PathBuf {
    let path = Path::new(bin);
    if path.components().count() > 1 {
        return path.to_path_buf();
    }
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    if let Some(home) = dirs::home_dir() {
        dirs.push(home.join(".local/bin"));
    }
    let names = if cfg!(windows) { vec![format!("{bin}.exe"), bin.to_string()] } else { vec![bin.to_string()] };
    dirs.iter()
        .flat_map(|d| names.iter().map(move |n| d.join(n)))
        .find(|candidate| candidate.is_file())
        .unwrap_or_else(|| path.to_path_buf())
}

/// Binary shipped inside the installer (`<resources>/<sub>/<name>[.exe]`), when present.
pub fn bundled_binary(resource_dir: &Path, sub: &str, name: &str) -> Option<PathBuf> {
    let exe = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    Some(resource_dir.join(sub).join(exe)).filter(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn finds_bundled_binaries_and_keeps_explicit_paths() {
        let dir = tempdir().unwrap();
        let exe = if cfg!(windows) { "sherpa-onnx-offline.exe" } else { "sherpa-onnx-offline" };
        std::fs::create_dir_all(dir.path().join("sherpa/bin")).unwrap();
        std::fs::write(dir.path().join("sherpa/bin").join(exe), b"").unwrap();
        assert_eq!(
            bundled_binary(dir.path(), "sherpa/bin", "sherpa-onnx-offline"),
            Some(dir.path().join("sherpa/bin").join(exe))
        );
        assert_eq!(bundled_binary(dir.path(), "llama", "llama-server"), None);
        assert_eq!(resolve_binary("/opt/x/llama-server"), PathBuf::from("/opt/x/llama-server"));
    }
}
