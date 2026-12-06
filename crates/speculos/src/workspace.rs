//! Locating, loading and saving the model file.

use anyhow::{Context, Result};
use speculos_core::{format, Model};
use std::path::{Path, PathBuf};

pub const DEFAULT_FILE: &str = "speculos.yaml";

/// `--file` if given, else the nearest `speculos.yaml` in this or a parent
/// directory, else `./speculos.yaml`.
pub fn locate(explicit: Option<&Path>) -> PathBuf {
    if let Some(p) = explicit {
        return p.to_path_buf();
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut dir = Some(cwd.as_path());
    while let Some(d) = dir {
        let candidate = d.join(DEFAULT_FILE);
        if candidate.is_file() {
            return candidate;
        }
        dir = d.parent();
    }
    cwd.join(DEFAULT_FILE)
}

pub fn canonical(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| {
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            std::env::current_dir().unwrap().join(p)
        }
    })
}

pub fn load(path: &Path) -> Result<Model> {
    let src = std::fs::read_to_string(path).with_context(|| format!("cannot read {} (run `speculos init` first?)", path.display()))?;
    format::parse_any(&src).with_context(|| format!("invalid model in {}", path.display()))
}

pub fn default_name(path: &Path) -> String {
    canonical(path)
        .parent()
        .and_then(|d| d.file_name())
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "Architecture".into())
}

/// Write atomically (temp file + rename) and return what was written.
pub fn save(path: &Path, model: &Model) -> Result<String> {
    let text = format::to_yaml(model);
    let tmp = path.with_extension("yaml.tmp");
    std::fs::write(&tmp, &text).with_context(|| format!("cannot write {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("cannot write {}", path.display()))?;
    Ok(text)
}

/// Directory for runtime data (transcripts) next to the model file.
pub fn data_dir(path: &Path) -> PathBuf {
    canonical(path)
        .parent()
        .map(|p| p.join(".speculos"))
        .unwrap_or_else(|| PathBuf::from(".speculos"))
}
