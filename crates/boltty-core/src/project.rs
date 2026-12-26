//! Which git work tree and project a folder belongs to, read from the disk of the machine that holds the folder: the
//! session server answers it for a window on another machine.

use std::path::{Path, PathBuf};

/// How many folders `project_of` looks up through before it gives up.
const MOST_LEVELS: usize = 64;

/// The canonical top folder of the git work tree holding `folder`: the first folder going up (at most 64 levels)
/// that holds `.git`, which is a folder in a repository and a file in a worktree or a submodule. None outside any
/// work tree, and for a folder that does not exist. The Files tree, a language server's root and a path's
/// "outside the project" use this: a worktree's own files.
pub fn worktree_of(folder: &Path) -> Option<PathBuf> {
    let folder = folder.canonicalize().ok()?;
    folder
        .ancestors()
        .take(MOST_LEVELS)
        .find(|candidate| candidate.join(".git").exists())
        .map(Path::to_path_buf)
}

/// The project `folder` belongs to: for a linked worktree, its repository's main folder, so a repository and its
/// worktrees are one project (Marc, Y123 A); else the work tree of [`worktree_of`]. A worktree counts only when its
/// record in the repository names it back: a `.git` file that names another worktree's record (a forged one) leaves
/// the folder a project of its own, and a submodule (its record has no `commondir`) stays one too. The planted fault
/// `worktree-own-project` keeps every worktree its own project, as before.
pub fn project_of(folder: &Path) -> Option<PathBuf> {
    let top = worktree_of(folder)?;
    if crate::faults::planted("worktree-own-project") {
        return Some(top);
    }
    Some(main_of_worktree(&top).unwrap_or(top))
}

/// The main folder of the repository whose linked worktree is `top` (a canonical work tree top), or None when `top`
/// is no linked worktree whose record names it back.
fn main_of_worktree(top: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(top.join(".git")).ok()?;
    let record = top.join(text.trim().strip_prefix("gitdir:")?.trim()).canonicalize().ok()?;
    if !crate::faults::planted("trusts-gitdir-file") {
        let named = std::fs::read_to_string(record.join("gitdir")).ok()?;
        let named = PathBuf::from(named.trim_end_matches(['\n', '\r']));
        if named.parent()?.canonicalize().ok()? != top {
            return None;
        }
    }
    let common = std::fs::read_to_string(record.join("commondir")).ok()?;
    let common = record.join(common.trim()).canonicalize().ok()?;
    (common.file_name()? == ".git").then(|| common.parent().map(Path::to_path_buf)).flatten()
}
