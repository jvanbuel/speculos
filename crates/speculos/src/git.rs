//! Git access by shelling out to the `git` binary.
//!
//! Read side: the history of the model file and its content at a revision.
//! Write side (remote mode only): clone a repository, then commit, pull and
//! push the model file. These functions block; call them from
//! `spawn_blocking`, never while holding the session lock.

use anyhow::{anyhow, bail, Context, Result};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;

/// One commit that touched the model file.
#[derive(Debug, Clone, Serialize)]
pub struct Commit {
    pub rev: String,
    pub short: String,
    pub author: String,
    /// ISO 8601 author date.
    pub date: String,
    pub subject: String,
}

fn run(dir: &Path, args: &[&str]) -> Result<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        // A credential prompt would hang the server.
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .context("cannot run git (is it installed?)")?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        bail!("git {}: {}", args.first().unwrap_or(&""), err.trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Directory and `./name` path of the model file, as git wants them.
fn split(file: &Path) -> (&Path, String) {
    if file.is_dir() {
        return (file, ".".into());
    }
    let dir = file.parent().unwrap_or(Path::new("."));
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    (dir, format!("./{name}"))
}

/// Up to `limit` commits that touched `file`, newest first.
///
/// Returns an empty list when the file is not in a git repository.
pub fn log(file: &Path, limit: usize) -> Vec<Commit> {
    let (dir, name) = split(file);
    let n = limit.to_string();
    let format = "--format=%H%x1f%h%x1f%an%x1f%aI%x1f%s";
    // `--follow` works for one file only.
    let args: Vec<&str> = if file.is_dir() {
        vec!["log", "-n", &n, format, "--", &name]
    } else {
        vec!["log", "-n", &n, "--follow", format, "--", &name]
    };
    let Ok(out) = run(dir, &args) else {
        return vec![];
    };
    out.lines()
        .filter_map(|l| {
            let mut p = l.split('\x1f');
            Some(Commit {
                rev: p.next()?.into(),
                short: p.next()?.into(),
                author: p.next()?.into(),
                date: p.next()?.into(),
                subject: p.next()?.into(),
            })
        })
        .collect()
}

/// The content of `file` at revision `rev`.
///
/// # Errors
///
/// Fails when `rev` is not a commit or the file did not exist at that commit.
pub fn show(file: &Path, rev: &str) -> Result<String> {
    // `rev` comes from HTTP: never let it be read as an option.
    if rev.is_empty() || rev.starts_with('-') {
        bail!("invalid revision `{rev}`");
    }
    let (dir, name) = split(file);
    let sha =
        run(dir, &["rev-parse", "--verify", "--quiet", &format!("{rev}^{{commit}}")]).map_err(|_| anyhow!("unknown revision `{rev}`"))?;
    run(dir, &["show", &format!("{}:{name}", sha.trim())])
}

/// The LikeC4 files and `likec4.config.json` under the folder `dir` at
/// revision `rev`, as `(path relative to dir, text)`. Empty when the folder
/// did not exist then.
///
/// # Errors
///
/// Fails when `rev` is not a commit.
pub fn show_tree(dir: &Path, rev: &str) -> Result<Vec<(String, String)>> {
    if rev.is_empty() || rev.starts_with('-') {
        bail!("invalid revision `{rev}`");
    }
    let sha =
        run(dir, &["rev-parse", "--verify", "--quiet", &format!("{rev}^{{commit}}")]).map_err(|_| anyhow!("unknown revision `{rev}`"))?;
    let sha = sha.trim();
    // Paths come back relative to `dir` because git runs there.
    let names = run(dir, &["ls-tree", "-r", "--name-only", sha, "--", "."])?;
    let mut files = vec![];
    for n in names
        .lines()
        .filter(|n| speculos_core::likec4::is_source(n) || *n == speculos_core::likec4::CONFIG)
    {
        files.push((n.to_string(), run(dir, &["show", &format!("{sha}:./{n}")])?));
    }
    Ok(files)
}

/// Where `serve --repo` keeps its clone by default.
pub fn default_checkout(url: &str) -> PathBuf {
    let slug: String = url
        .trim_end_matches(".git")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("speculos").join(slug.trim_matches('-'))
}

/// Clones `url` into `dest`, or pulls if `dest` already holds a clone.
///
/// # Errors
///
/// Fails when cloning or pulling fails (no access, no network, conflicts).
pub fn checkout(url: &str, branch: Option<&str>, dest: &Path) -> Result<()> {
    if dest.join(".git").exists() {
        // Never push to a different repository or branch than asked for.
        let origin = run(dest, &["remote", "get-url", "origin"])?;
        if origin.trim() != url {
            bail!(
                "{} is a clone of {}, not {url}; pick another --checkout",
                dest.display(),
                origin.trim()
            );
        }
        if let Some(b) = branch {
            let head = run(dest, &["rev-parse", "--abbrev-ref", "HEAD"])?;
            if head.trim() != b {
                bail!("{} is on branch {}, not {b}; pick another --checkout", dest.display(), head.trim());
            }
        }
        if has_upstream(dest) {
            run(dest, &["pull", "--rebase", "--autostash"])?;
        }
        return Ok(());
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut args = vec!["clone"];
    if let Some(b) = branch {
        args.extend(["--branch", b]);
    }
    let dest_s = dest.to_string_lossy();
    args.extend(["--", url, &dest_s]);
    run(Path::new("."), &args).map(|_| ())
}

/// False for a fresh clone of an empty repository.
fn has_upstream(dir: &Path) -> bool {
    run(dir, &["rev-parse", "--abbrev-ref", "@{u}"]).is_ok()
}

/// What one sync did.
#[derive(Debug, Default)]
pub struct Synced {
    /// Short hash of the new local commit, if there was something to commit.
    pub committed: Option<String>,
    pub pushed: bool,
}

/// Commits `file` (only that file), pulls with rebase and pushes.
///
/// # Errors
///
/// Fails on a rebase conflict (the rebase is aborted, the local commit
/// stays) or when the push is rejected. Never force-pushes.
pub fn sync(file: &Path, message: Option<&str>) -> Result<Synced> {
    let (dir, name) = split(file);
    let mut done = Synced::default();
    if let Some(msg) = message {
        run(dir, &["add", "--", &name])?;
        // Exit code 1 means there are staged changes.
        if run(dir, &["diff", "--cached", "--quiet", "--", &name]).is_err() {
            run(dir, &["commit", "-m", msg, "--", &name])?;
            done.committed = Some(run(dir, &["rev-parse", "--short", "HEAD"])?.trim().to_string());
        }
    }
    if !has_upstream(dir) {
        // Empty remote: the first push creates the branch.
        if done.committed.is_some() {
            run(dir, &["push", "-u", "origin", "HEAD"])?;
            done.pushed = true;
        }
        return Ok(done);
    }
    if let Err(e) = run(dir, &["pull", "--rebase", "--autostash"]) {
        let _ = run(dir, &["rebase", "--abort"]);
        return Err(e.context("pull failed; resolve the conflict in the checkout"));
    }
    let ahead = run(dir, &["rev-list", "--count", "@{u}..HEAD"]).unwrap_or_default();
    if ahead.trim().parse::<u32>().unwrap_or(0) > 0 {
        run(dir, &["push"])?;
        done.pushed = true;
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(dir: &Path) {
        run(dir, &["init", "-q", "-b", "main"]).unwrap();
        run(dir, &["config", "user.email", "t@t"]).unwrap();
        run(dir, &["config", "user.name", "t"]).unwrap();
    }

    #[test]
    fn history_show_and_sync_round_trip() {
        let tmp = std::env::temp_dir().join(format!("speculos-git-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let (origin, a) = (tmp.join("origin"), tmp.join("a"));
        std::fs::create_dir_all(&origin).unwrap();
        run(&origin, &["init", "-q", "--bare", "-b", "main"]).unwrap();
        std::fs::create_dir_all(&a).unwrap();
        repo(&a);
        run(&a, &["remote", "add", "origin", origin.to_str().unwrap()]).unwrap();
        let sub = a.join("arch");
        std::fs::create_dir_all(&sub).unwrap();
        let file = sub.join("speculos.yaml");

        std::fs::write(&file, "name: one\n").unwrap();
        run(&a, &["add", "."]).unwrap();
        run(&a, &["commit", "-qm", "first"]).unwrap();
        run(&a, &["push", "-q", "-u", "origin", "main"]).unwrap();

        std::fs::write(&file, "name: two\n").unwrap();
        std::fs::write(sub.join("other.txt"), "x").unwrap();
        let s = sync(&file, Some("second")).unwrap();
        assert!(s.committed.is_some() && s.pushed);

        let h = log(&file, 10);
        assert_eq!(h.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(), ["second", "first"]);
        assert_eq!(show(&file, &h[1].rev).unwrap(), "name: one\n");
        assert_eq!(show(&file, "HEAD").unwrap(), "name: two\n");
        assert!(show(&file, "--output=/tmp/x").is_err());
        // Only the model file is committed.
        assert!(run(&a, &["status", "--porcelain"]).unwrap().contains("other.txt"));
        assert!(log(&std::env::temp_dir().join("nope.yaml"), 5).is_empty());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
