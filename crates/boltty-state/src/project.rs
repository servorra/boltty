//! Projects for grouping per project (`tab_groups` project): a project is the git work tree a folder belongs to,
//! keyed by its top folder's canonical path, so two repositories that share a name stay two projects. Each project is
//! shown by a label: its folder name, with as many parent folders added as it takes to tell it from the other
//! projects of that name.
//!
//! Labels come from folder names, which may hold any character; the window escapes them before drawing or recording.

use std::path::{Component, Path, PathBuf};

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

/// One label per root, in the same order: the root's folder name, and where roots share it, as many parent folders
/// added (joined by "/") as it takes to tell them apart. Two roots that only differ in folders beyond the first
/// component keep the longest label they have.
pub fn labels(roots: &[PathBuf]) -> Vec<String> {
    let parts: Vec<Vec<String>> = roots.iter().map(|root| names(root)).collect();
    // How many trailing names each label holds; grown for every label that still equals another one.
    let mut take: Vec<usize> = parts.iter().map(|names| names.len().min(1)).collect();
    loop {
        let shown: Vec<String> = parts
            .iter()
            .zip(&take)
            .map(|(names, &count)| tail(names, count))
            .collect();
        let mut grew = false;
        for (index, label) in shown.iter().enumerate() {
            let shared = shown
                .iter()
                .enumerate()
                .any(|(other, text)| other != index && text == label);
            if shared && take[index] < parts[index].len() {
                take[index] += 1;
                grew = true;
            }
        }
        if !grew {
            return shown;
        }
    }
}

/// The names of a path's normal components, in order; "/" for the root folder alone.
fn names(path: &Path) -> Vec<String> {
    let names: Vec<String> = path
        .components()
        .filter_map(|component| match component {
            Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    if names.is_empty() {
        vec!["/".to_owned()]
    } else {
        names
    }
}

/// The last `count` names joined by "/".
fn tail(names: &[String], count: usize) -> String {
    names[names.len() - count..].join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_path_twice_keeps_its_whole_path_and_stops() {
        let roots = [PathBuf::from("/a/app"), PathBuf::from("/a/app")];
        assert_eq!(labels(&roots), ["a/app", "a/app"]);
        assert_eq!(labels(&[PathBuf::from("/")]), ["/"]);
        assert!(labels(&[]).is_empty());
    }
}
