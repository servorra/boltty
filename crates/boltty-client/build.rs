//! Names the build for `boltty --version`: the last version tag plus the commit, as `git describe` gives it
//! (`1.7.0` on a tagged commit, `1.7.0-3-g675a980` three commits later). A source tarball has no git history, so
//! its packaging script writes that name into `BUILD-VERSION`; without either, the Cargo version is used.
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = root.canonicalize().unwrap_or(root);
    println!("cargo:rerun-if-env-changed=BOLTTY_DESCRIBE");
    println!("cargo:rerun-if-changed={}", root.join("BUILD-VERSION").display());
    let name = std::env::var("BOLTTY_DESCRIBE")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| from_git(&root))
        .or_else(|| {
            std::fs::read_to_string(root.join("BUILD-VERSION")).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| std::env::var("CARGO_PKG_VERSION").unwrap_or_default());
    let name = name.trim_start_matches('v');
    println!("cargo:rustc-env=BOLTTY_BUILD_VERSION={name}");
    println!("cargo:rustc-env=BOLTTY_RELEASE_VERSION={}", release(&root, name));
}

/// Whether `version` is a release's number, `X.Y.Z` in digits.
fn is_release(version: &str) -> bool {
    let parts: Vec<&str> = version.split('.').collect();
    parts.len() == 3 && parts.iter().all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

/// The release a build of `name` is or builds on: `name` itself when it is one, else the newest release tag
/// reachable from the commit, else (no git) `name` cut at its first `-`.
fn release(root: &Path, name: &str) -> String {
    if is_release(name) {
        return name.to_string();
    }
    let tag = from_git_root(root).and_then(|_| {
        git(root, &["describe", "--tags", "--abbrev=0", "--match", "v[0-9]*", "--exclude", "*-*"])
    });
    match tag {
        Some(tag) if is_release(tag.trim_start_matches('v')) => tag.trim_start_matches('v').to_string(),
        _ => name.split('-').next().unwrap_or(name).to_string(),
    }
}

/// `root` when it is the top of its own git checkout (not a tarball unpacked inside another one).
fn from_git_root(root: &Path) -> Option<()> {
    let top = PathBuf::from(git(root, &["rev-parse", "--show-toplevel"])?);
    (top.canonicalize().ok()? == root).then_some(())
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git").arg("-C").arg(root).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn from_git(root: &Path) -> Option<String> {
    // Only this project's own repository: a tarball unpacked inside some other checkout must not take its tags.
    let top = PathBuf::from(git(root, &["rev-parse", "--show-toplevel"])?);
    if top.canonicalize().ok()? != root {
        return None;
    }
    let git_dir = PathBuf::from(git(root, &["rev-parse", "--absolute-git-dir"])?);
    let common = PathBuf::from(git(root, &["rev-parse", "--path-format=absolute", "--git-common-dir"])?);
    // Build again when the commit or the tags move.
    println!("cargo:rerun-if-changed={}", git_dir.join("HEAD").display());
    println!("cargo:rerun-if-changed={}", common.join("packed-refs").display());
    println!("cargo:rerun-if-changed={}", common.join("refs/tags").display());
    if let Some(head) = git(root, &["symbolic-ref", "-q", "HEAD"]) {
        println!("cargo:rerun-if-changed={}", common.join(head).display());
    }
    git(root, &["describe", "--tags", "--match", "v[0-9]*"])
}
