//! Gate J1, its core part (editor-plan.md 13.2, step J): projects keyed by their repository's main folder, labelled
//! by folder name with the parent added where two share a name. `scripts/side-tabs/gate_projects.py` runs it and adds the
//! window's part.
//!
//! The contract these tests set for `boltty_state::project`:
//!
//! - `worktree_of(folder: &Path) -> Option<PathBuf>`: the canonical top folder of the git work tree holding `folder`
//!   (the first folder going up, at most 64 levels, that holds `.git`, a folder or a worktree's or submodule's file),
//!   None outside any.
//! - `project_of(folder: &Path) -> Option<PathBuf>`: the project `folder` belongs to: for a worktree, the main
//!   folder of its repository, so a repository and its worktrees are one project (Marc, Y123 A); else the same as
//!   `worktree_of`.
//! - `labels(roots: &[PathBuf]) -> Vec<String>`: one label per root, in the same order: its folder name, with as many
//!   parent folders added (joined by "/") as it takes to tell apart roots that share a name.
//!
//! Expected values, fixed before the run: under a scratch folder S, with git repositories at S/work/app, S/forks/app
//! and S/tools, a worktree of tools at S/wt (`git worktree add`), and a plain folder S/plain:
//! - project_of(S/work/app/src) is S/work/app, canonical; of S/forks/app, S/forks/app; of S/wt, S/tools; of
//!   S/plain, None.
//! - worktree_of(S/wt) is S/wt; of S/work/app/src, S/work/app; of S/plain, None.
//! - labels([S/work/app, S/forks/app, S/tools]) is ["work/app", "forks/app", "tools"].
//! - labels([S/a/x/app, S/b/x/app]) is ["a/x/app", "b/x/app"] (two parents needed).

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use boltty_state::project::{labels, project_of, worktree_of};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = env::temp_dir().join(format!("boltty-project-gate-{}-{stamp}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(fs::canonicalize(path).unwrap())
    }

    fn repo(&self, relative: &str) -> PathBuf {
        let path = self.0.join(relative);
        fs::create_dir_all(path.join("src")).unwrap();
        fs::write(path.join("README"), "x\n").unwrap();
        git(&path, &["init", "-q"]);
        git(&path, &["add", "-A"]);
        git(&path, &["commit", "-q", "-m", "start"]);
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn git(folder: &Path, args: &[&str]) {
    let done = Command::new("git")
        .args(args)
        .current_dir(folder)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Fixture Author")
        .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
        .env("GIT_COMMITTER_NAME", "Fixture Author")
        .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid")
        .status()
        .unwrap();
    assert!(done.success(), "git {args:?} in {}", folder.display());
}

#[test]
fn j1_projects_by_path() {
    let s = Scratch::new();
    let work = s.repo("work/app");
    let forks = s.repo("forks/app");
    let tools = s.repo("tools");
    git(&tools, &["worktree", "add", "-q", "../wt"]);
    let wt = s.0.join("wt");
    let plain = s.0.join("plain");
    fs::create_dir_all(&plain).unwrap();

    assert_eq!(project_of(&work.join("src")), Some(work.clone()), "J1: work/app/src");
    assert_eq!(project_of(&forks), Some(forks.clone()), "J1: forks/app");
    assert_eq!(project_of(&wt), Some(tools.clone()), "J1: a worktree belongs to its repository's project");
    assert_eq!(project_of(&plain), None, "J1: a plain folder is in no project");
    assert_eq!(worktree_of(&wt), Some(wt.clone()), "J1: the worktree is a work tree of its own");
    assert_eq!(worktree_of(&work.join("src")), Some(work.clone()), "J1: the work tree of work/app/src");
    assert_eq!(worktree_of(&plain), None, "J1: a plain folder is in no work tree");
    assert_eq!(
        labels(&[work, forks, tools]),
        vec!["work/app", "forks/app", "tools"],
        "J1: labels, the parent added where two share a name"
    );
    assert_eq!(
        labels(&[s.0.join("a/x/app"), s.0.join("b/x/app")]),
        vec!["a/x/app", "b/x/app"],
        "J1: as many parents as it takes"
    );
}
