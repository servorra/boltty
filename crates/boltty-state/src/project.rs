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
/// that holds `.git`, which is a folder in a repository and a file in a worktree or a submodule, so a worktree is a
/// project of its own. None outside any work tree, and for a folder that does not exist.
pub fn project_of(folder: &Path) -> Option<PathBuf> {
    let folder = folder.canonicalize().ok()?;
    folder
        .ancestors()
        .take(MOST_LEVELS)
        .find(|candidate| candidate.join(".git").exists())
        .map(Path::to_path_buf)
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
