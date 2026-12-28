//! The history panel's list (Ctrl+R): which commands it shows for a search, a scope and its three switches, each
//! command once with its latest run and how often it ran.
//!
//! The runs come from the saved history file and from the server's memory of this window's own commands, both
//! masked by the server and carrying who ran them. A run in both (a command this window ran while history was
//! saved) counts once. Commands the masker changed are never listed, only counted. Matching keeps every row in time
//! order: a row never moves because it matches better.
use boltty_core::history::SavedRun;
use std::collections::{HashMap, HashSet};

/// Where the listed runs were made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    Everywhere,
    /// The pane's repository, its worktrees included.
    Repository,
    /// The pane's folder alone.
    Folder,
}

impl Scope {
    /// The scope Alt+S moves to: Everywhere, This repository, This folder, and round again. A pane outside any
    /// repository skips This repository.
    pub fn next(self, in_repository: bool) -> Self {
        match self {
            Scope::Everywhere if in_repository => Scope::Repository,
            Scope::Everywhere | Scope::Repository => Scope::Folder,
            Scope::Folder => Scope::Everywhere,
        }
    }
    /// Every scope, in the order Alt+S takes them and the panel's switcher shows them.
    pub const ALL: [Self; 3] = [Scope::Everywhere, Scope::Repository, Scope::Folder];
    /// Where a search in this scope looks, after "No command matches".
    fn place(self) -> &'static str {
        match self {
            Scope::Everywhere => "",
            Scope::Repository => " in this repository",
            Scope::Folder => " in this folder",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Scope::Everywhere => "Everywhere",
            Scope::Repository => "This repository",
            Scope::Folder => "This folder",
        }
    }
}

/// What the list is asked for.
#[derive(Clone, Debug, Default)]
pub struct Query {
    /// The search field's text: words, each of which must match.
    pub text: String,
    pub scope: Scope,
    /// Alt+F: hide commands whose latest run (in the scope) failed.
    pub hide_failed: bool,
    /// Alt+A: list agents' runs too.
    pub agents: bool,
    /// Alt+V: only the runs made on this server. The others count for nothing: not for a command's latest run, its
    /// number of runs or the hidden secrets.
    pub server: Option<String>,
    /// The pane's folder.
    pub folder: Option<String>,
    /// The pane's repository: the main folder of its repository, the same for every worktree of it.
    pub repository: Option<String>,
    /// Planted faults of the history panel gate.
    pub faults: ListFaults,
}

/// The history panel gate's planted faults that change the list (the window turns them on from its fault name).
#[derive(Clone, Copy, Debug, Default)]
pub struct ListFaults {
    /// Masked commands are listed.
    pub lists_secrets: bool,
    /// Commands are hidden by "****" in their text instead of by the masked flag.
    pub hides_by_stars: bool,
    /// Commands holding the search unbroken come first.
    pub ranks_matches: bool,
}

/// One listed command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The command as saved (masked by the server; it may hold control characters, shown as marks).
    pub command: String,
    /// Its latest run in the scope.
    pub latest: SavedRun,
    /// How many runs of it are in the scope.
    pub count: usize,
    /// The agent that ran it, when only agents did (listed with Alt+A).
    pub agent: Option<String>,
}

/// The list for one query.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    /// Newest first.
    pub rows: Vec<Row>,
    /// Distinct commands in the scope that hold a hidden secret, which are not listed. The search words and Alt+F
    /// do not change it.
    pub hidden_secrets: usize,
}

/// Whether some of `runs` were made on another server than `own`: only then is there anything to tell apart, and the
/// panel offers Alt+V and names servers.
pub fn several_servers(runs: &[SavedRun], own: &str) -> bool {
    runs.iter().any(|run| run.instance != own)
}

/// Whether any saved run of `command` was made on another server than `own`, so a delete reaches past this one.
pub fn ran_elsewhere(runs: &[SavedRun], command: &str, own: &str) -> bool {
    runs.iter().any(|run| run.command == command && run.instance != own)
}

/// The most characters of a server's name a row shows.
const SERVER_CHARS: usize = 12;

/// A server's name as a row shows it: on one line, a long one cut with an ellipsis.
pub fn server_shown(name: &str) -> String {
    start_of(&one_line(name), SERVER_CHARS)
}

/// The text of an empty list: what found nothing, and the key that widens the search. `only_server`: the runs of other
/// servers would match, so Alt+V alone is the reason.
pub fn empty_text(scope: Scope, only_server: bool) -> String {
    let place = scope.place();
    match scope {
        _ if only_server => format!("No command matches{place} on this server.\nAlt+V searches every server."),
        Scope::Everywhere => "No command matches\nErase a word to see more.".to_owned(),
        _ => format!("No command matches{place}.\nAlt+S searches more widely."),
    }
}

/// The question before a command's saved runs are deleted. `elsewhere`: some of them were made on another server.
pub fn delete_question(count: usize, elsewhere: bool) -> String {
    if count == 1 {
        return "Delete the 1 saved run of this command? Shift+Delete again deletes; any other key keeps it.".to_owned();
    }
    let place = if elsewhere { ", on every server" } else { "" };
    format!("Delete all {count} saved runs of this command{place}? Shift+Delete again deletes; any other key keeps them.")
}

/// The repository a folder belongs to, as the panel's This repository scope groups runs: the main folder of its
/// repository, which a worktree shares with it (its `.git` file names its git folder, whose `commondir` leads to the
/// main repository's `.git`). A submodule is its own repository. None outside any repository and for a folder that
/// no longer exists.
pub fn repository_of(folder: &str) -> Option<String> {
    crate::project::project_of(std::path::Path::new(folder)).map(|main| main.display().to_string())
}

/// How long ago `at` was at `now` (both Unix ms), as a row shows it: minutes under an hour, hours under a day, then
/// days; "now" under a minute.
pub fn ago(now: i64, at: i64) -> String {
    let minutes = (now - at).max(0) / 60_000;
    match minutes {
        0 => "now".into(),
        1..=59 => format!("{minutes}m"),
        60..=1439 => format!("{}h", minutes / 60),
        _ => format!("{}d", minutes / 1440),
    }
}

/// A folder as a row shows it: under the home folder as "~/...", else its whole path; "?" when unknown.
pub fn folder_shown(folder: Option<&str>, home: Option<&str>) -> String {
    let Some(folder) = folder else { return "?".into() };
    match home.filter(|home| !home.is_empty()) {
        Some(home) if folder == home => "~".into(),
        Some(home) => folder
            .strip_prefix(home)
            .filter(|rest| rest.starts_with('/'))
            .map_or_else(|| folder.to_owned(), |rest| format!("~{rest}")),
        None => folder.to_owned(),
    }
}

/// The runs of both sources, oldest first, each run once. A run is the same in both when its command, folder,
/// actor and start time are.
/// The planted fault `history-counts-twice` (`twice`) keeps both copies.
pub fn merge(saved: Vec<SavedRun>, window: Vec<SavedRun>, twice: bool) -> Vec<SavedRun> {
    let key = |run: &SavedRun| (run.command.clone(), run.cwd.clone(), run.actor.clone(), run.started_at);
    let known: HashSet<_> = saved.iter().map(key).collect();
    let mut runs = saved;
    runs.extend(window.into_iter().filter(|run| twice || !known.contains(&key(run))));
    runs.sort_by_key(|run| run.started_at);
    runs
}

/// The longest folder a host may name, as long as a path can be.
pub const HOST_FOLDER: usize = 4096;
/// The longest name of who ran a command, or of the server that ran it, a host may send.
const HOST_NAME: usize = 256;

/// How much of a host's saved history a window takes. The host chooses what it sends, so its list ends here and never
/// at this computer's memory. A new one leaves room for about three years of 100 commands a day.
pub struct HostBudget {
    runs: usize,
    bytes: usize,
}

impl Default for HostBudget {
    fn default() -> Self {
        Self { runs: 100_000, bytes: 16 * 1024 * 1024 }
    }
}

impl HostBudget {
    /// The room for the commands the inputs offer, which are read without being asked for.
    pub fn for_recall() -> Self {
        Self { runs: 20_000, bytes: 4 * 1024 * 1024 }
    }

    /// Moves runs from `from`, in its order, to `to` while there is room. False when one was left out: there was no
    /// room, or a folder or a name in it is longer than any real one.
    pub fn take(&mut self, from: Vec<SavedRun>, to: &mut Vec<SavedRun>) -> bool {
        let mut whole = true;
        for run in from {
            let folder = run.cwd.as_ref().map_or(0, String::len);
            if folder > HOST_FOLDER || run.actor.len() > HOST_NAME || run.instance.len() > HOST_NAME {
                whole = false;
                continue;
            }
            let bytes = run.command.len() + folder + run.actor.len() + run.instance.len();
            if self.runs == 0 || bytes > self.bytes {
                return false;
            }
            self.runs -= 1;
            self.bytes -= bytes;
            to.push(run);
        }
        whole
    }
}

/// The first `most` characters of `text`, with an ellipsis when it goes on: a row or a preview has no room for more,
/// and laying out a very long command would hold up the window.
pub fn start_of(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((end, _)) => format!("{}\u{2026}", &text[..end]),
        None => text.to_owned(),
    }
}

/// The command as the input takes it: control characters other than tab and newline left out, so a saved command
/// can never press keys.
pub fn input_text(command: &str) -> String {
    command.chars().filter(|c| !c.is_control() || *c == '\t' || *c == '\n').collect()
}

/// The command as a row draws it: control characters other than tab and newline shown as marks (the Control
/// Pictures block, U+2400 to U+2421, and U+FFFD for the C1 controls), so none is drawn raw.
pub fn shown_text(command: &str) -> String {
    command
        .chars()
        .map(|c| match c {
            '\t' | '\n' => c,
            '\u{0}'..='\u{1f}' => char::from_u32(0x2400 + c as u32).unwrap_or('\u{fffd}'),
            '\u{7f}' => '\u{2421}',
            c if c.is_control() => '\u{fffd}',
            c => c,
        })
        .collect()
}

/// The command on one line, as a row draws it: its lines (control characters as marks) joined by " ⏎ ", each
/// line's leading and trailing blanks left out.
pub fn one_line(command: &str) -> String {
    shown_text(command).split('\n').map(str::trim).collect::<Vec<_>>().join(" \u{23ce} ")
}

/// Whether every word of `text` is in `command`: its letters in order, others allowed between them. A word with a
/// capital letter matches case; one without does not.
pub fn matches(command: &str, text: &str) -> bool {
    let command = input_text(command);
    text.split_whitespace().all(|word| {
        let exact = word.chars().any(char::is_uppercase);
        let mut letters = command.chars();
        word.chars().all(|wanted| {
            letters.any(|c| if exact { c == wanted } else { c.to_lowercase().eq(wanted.to_lowercase()) })
        })
    })
}

/// The list for `query` over `runs` (oldest first). `repository_of` gives a folder's repository (the main folder,
/// the same for its worktrees), None outside any.
pub fn list(runs: &[SavedRun], query: &Query, repository_of: &dyn Fn(&str) -> Option<String>) -> Listing {
    let mut repositories: HashMap<String, Option<String>> = HashMap::new();
    let mut in_scope = |run: &SavedRun| -> bool {
        match query.scope {
            Scope::Everywhere => true,
            Scope::Folder => query.folder.is_some() && run.cwd == query.folder,
            Scope::Repository => {
                let (Some(want), Some(folder)) = (&query.repository, &run.cwd) else { return false };
                repositories.entry(folder.clone()).or_insert_with(|| repository_of(folder)).as_ref() == Some(want)
            }
        }
    };
    let mut groups: HashMap<&str, (usize, &SavedRun, bool)> = HashMap::new();
    let mut secrets: HashSet<&str> = HashSet::new();
    for run in runs {
        let here = query.server.as_ref().is_none_or(|server| run.instance == *server);
        if !here || !(query.agents || run.actor == "you") || !in_scope(run) {
            continue;
        }
        let secret = if query.faults.hides_by_stars { run.command.contains("****") } else { run.masked };
        if secret && !query.faults.lists_secrets {
            secrets.insert(&run.command);
            continue;
        }
        let entry = groups.entry(&run.command).or_insert((0, run, false));
        entry.0 += 1;
        if run.started_at >= entry.1.started_at {
            entry.1 = run;
        }
        entry.2 |= run.actor == "you";
    }
    let mut rows: Vec<Row> = groups
        .into_iter()
        .filter(|(_, (_, latest, _))| !(query.hide_failed && latest.exit_code.is_some_and(|code| code != 0)))
        .filter(|(command, _)| matches(command, &query.text))
        .map(|(command, (count, latest, by_you))| Row {
            command: command.to_owned(),
            latest: latest.clone(),
            count,
            agent: (!by_you).then(|| latest.actor.clone()),
        })
        .collect();
    rows.sort_by(|a, b| b.latest.started_at.cmp(&a.latest.started_at).then_with(|| a.command.cmp(&b.command)));
    if query.faults.ranks_matches {
        let needle = query.text.trim().to_lowercase();
        rows.sort_by_key(|row| !row.command.to_lowercase().contains(&needle));
    }
    Listing { rows, hidden_secrets: secrets.len() }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: i64 = 60_000;
    const NOW: i64 = 1_000_000_000_000;

    fn run(command: &str, folder: &str, ago: i64, exit: i32, actor: &str, masked: bool) -> SavedRun {
        SavedRun {
            command: command.into(),
            cwd: Some(folder.into()),
            actor: actor.into(),
            started_at: NOW - ago,
            exit_code: Some(exit),
            masked,
            instance: "main".into(),
        }
    }

    #[test]
    fn a_hosts_history_ends_at_the_budget() {
        // "ls", "/R", "you" and "main" are 11 bytes a run.
        let runs = |count: usize| vec![run("ls", "/R", MIN, 0, "you", false); count];
        let taken = |mut budget: HostBudget, from: Vec<SavedRun>| {
            let mut to = Vec::new();
            let whole = budget.take(from, &mut to);
            (whole, to.len())
        };
        assert_eq!(taken(HostBudget { runs: 3, bytes: 1000 }, runs(3)), (true, 3));
        assert_eq!(taken(HostBudget { runs: 3, bytes: 1000 }, runs(4)), (false, 3));
        assert_eq!(taken(HostBudget { runs: 9, bytes: 22 }, runs(3)), (false, 2));
        let long = run("ls", &"x".repeat(4097), MIN, 0, "you", false);
        let mixed = vec![long, run("ls", "/R", MIN, 0, "you", false)];
        assert_eq!(taken(HostBudget::default(), mixed), (false, 1));
        assert_eq!(start_of("a\u{e9}b", 2), "a\u{e9}\u{2026}");
        assert_eq!(start_of("a\u{e9}b", 3), "a\u{e9}b");
    }

    /// The history panel gate's fixture rows h1 to h15.
    fn fixture() -> Vec<SavedRun> {
        let test = "cargo test -p boltty-state";
        let mut runs = vec![
            run("grep Cargo.toml", "/R", 3 * 1440 * MIN, 0, "you", false),
            run("journalctl --user -n 200", "/O", 2 * 1440 * MIN, 0, "you", false),
            run("cargo tree -i gix", "/R", 1440 * MIN, 0, "you", false),
            run("cargo watch -x check", "/R/sub", 300 * MIN, 130, "you", false),
            run("cargo build --release", "/W", 180 * MIN, 0, "you", false),
            run(test, "/R", 120 * MIN, 0, "you", false),
            run("python3 gate-controls.py", "/R", 90 * MIN, 1, "you", false),
            run("for f in *.json; do\n  jq . \"$f\"\ndone", "/R", 60 * MIN, 0, "you", false),
            run(test, "/O", 30 * MIN, 0, "you", false),
            run(test, "/R", 20 * MIN, 0, "Claude Code", false),
            run("cargo clippy --release", "/R", 11 * MIN, 0, "Claude Code", false),
            run("export API_TOKEN=********************", "/R", 10 * MIN, 0, "you", true),
            run("curl -H 'Authorization: Bearer ****************' localhost", "/O", 6 * MIN, 0, "you", true),
            run("git status --short", "/R", 4 * MIN, 0, "you", false),
            run(test, "/R", 2 * MIN, 101, "you", false),
        ];
        runs.sort_by_key(|run| run.started_at);
        runs
    }

    fn repository_of(folder: &str) -> Option<String> {
        (folder == "/W" || folder == "/R" || folder.starts_with("/R/")).then(|| "/R".into())
    }

    fn names(query: &Query) -> (Vec<String>, usize) {
        let listing = list(&fixture(), query, &repository_of);
        let rows = listing
            .rows
            .iter()
            .map(|row| {
                let word = row.command.split_whitespace().nth(1).unwrap_or("").trim_end_matches(';');
                let name = if row.command.starts_with("cargo") { word } else { row.command.split(' ').next().unwrap() };
                format!("{name}{}", if row.count > 1 { format!(" x{}", row.count) } else { String::new() })
            })
            .collect();
        (rows, listing.hidden_secrets)
    }

    fn query(text: &str) -> Query {
        Query { text: text.into(), folder: Some("/R".into()), repository: Some("/R".into()), ..Query::default() }
    }

    #[test]
    fn hp1_cargo_everywhere_hides_secrets_and_agents() {
        assert_eq!(names(&query("cargo")), (vec!["test x3".into(), "build".into(), "watch".into(), "tree".into(), "grep".into()], 2));
    }

    #[test]
    fn hp2_empty_search_lists_nine() {
        let (rows, _) = names(&query(""));
        assert_eq!(rows, ["test x3", "git", "for", "python3", "build", "watch", "tree", "journalctl", "grep"]);
    }

    #[test]
    fn hp3_words_case_and_letters_between() {
        assert_eq!(names(&query("Cargo")).0, ["grep"]);
        assert_eq!(names(&query("gix cargo")).0, ["tree"]);
        assert_eq!(names(&query("crgbd")).0, ["build"]);
        assert_eq!(names(&query("ct")).0, ["test x3", "python3", "watch", "tree", "journalctl", "grep"]);
    }

    #[test]
    fn hp5_scopes() {
        let mut q = query("cargo");
        q.scope = Scope::Repository;
        assert_eq!(names(&q).0, ["test x2", "build", "watch", "tree", "grep"]);
        q.scope = Scope::Folder;
        assert_eq!(names(&q).0, ["test x2", "tree", "grep"]);
        let mut outside = query("cargo");
        outside.folder = Some("/O".into());
        outside.repository = None;
        outside.scope = Scope::Folder;
        let listing = list(&fixture(), &outside, &repository_of);
        assert_eq!(listing.rows.len(), 1);
        assert_eq!((listing.rows[0].count, listing.rows[0].latest.exit_code), (1, Some(0)));
        assert_eq!(Scope::Everywhere.next(true), Scope::Repository);
        assert_eq!(Scope::Repository.next(true), Scope::Folder);
        assert_eq!(Scope::Folder.next(true), Scope::Everywhere);
        assert_eq!(Scope::Everywhere.next(false), Scope::Folder);
    }

    #[test]
    fn hp6_failed_and_agents() {
        let mut q = query("cargo");
        q.hide_failed = true;
        assert_eq!(names(&q).0, ["build", "tree", "grep"]);
        let mut q = query("cargo");
        q.agents = true;
        let listing = list(&fixture(), &q, &repository_of);
        let clippy = listing.rows.iter().find(|row| row.command.contains("clippy")).unwrap();
        assert_eq!(clippy.agent.as_deref(), Some("Claude Code"));
        assert_eq!(listing.rows[0].count, 4);
        assert_eq!(listing.rows[0].agent, None);
    }

    #[test]
    fn hw1_a_run_in_both_sources_counts_once() {
        let saved = vec![run("make", "/R", 5 * MIN, 0, "you", false)];
        let window = vec![run("make", "/R", 5 * MIN, 0, "you", false), run("make", "/R", MIN, 0, "you", false)];
        let runs = merge(saved, window, false);
        assert_eq!(list(&runs, &query("make"), &repository_of).rows[0].count, 2);
    }

    #[test]
    fn this_server_only_leaves_the_other_servers_runs_out() {
        let on = |server: &str, ago, exit, masked| SavedRun {
            instance: server.into(),
            ..run("make", "/R", ago, exit, "you", masked)
        };
        let secret = SavedRun { command: "export K=****".into(), ..on("work", MIN, 0, true) };
        let runs = vec![on("main", 9 * MIN, 1, false), on("main", 5 * MIN, 0, false), on("work", MIN, 2, false), secret];
        let all = list(&runs, &query("make"), &repository_of);
        assert_eq!((all.rows[0].count, all.rows[0].latest.exit_code, all.hidden_secrets), (3, Some(2), 1));
        let here = list(&runs, &Query { server: Some("main".into()), ..query("make") }, &repository_of);
        assert_eq!((here.rows[0].count, here.rows[0].latest.exit_code, here.hidden_secrets), (2, Some(0), 0));
        // Alt+F judges the latest run on this server.
        let good = Query { server: Some("main".into()), hide_failed: true, ..query("make") };
        assert_eq!(list(&runs, &good, &repository_of).rows.len(), 1);
        assert!(several_servers(&runs, "main") && !several_servers(&runs[..2], "main"));
        assert!(ran_elsewhere(&runs, "make", "main") && !ran_elsewhere(&runs[..2], "make", "main"));
    }

    #[test]
    fn the_texts_name_servers_only_when_they_are_the_reason() {
        assert_eq!(server_shown("build-runner"), "build-runner");
        assert_eq!(server_shown("build-runner-nightly"), "build-runner\u{2026}");
        assert_eq!(
            empty_text(Scope::Everywhere, true),
            "No command matches on this server.\nAlt+V searches every server."
        );
        assert_eq!(
            empty_text(Scope::Repository, true),
            "No command matches in this repository on this server.\nAlt+V searches every server."
        );
        assert_eq!(empty_text(Scope::Folder, false), "No command matches in this folder.\nAlt+S searches more widely.");
        assert_eq!(
            delete_question(3, true),
            "Delete all 3 saved runs of this command, on every server? Shift+Delete again deletes; any other key keeps \
             them."
        );
        assert!(!delete_question(1, true).contains("server"));
    }

    #[test]
    fn ago_and_folders_as_rows_show_them() {
        assert_eq!(ago(NOW, NOW - 2 * MIN), "2m");
        assert_eq!(ago(NOW, NOW - 300 * MIN), "5h");
        assert_eq!(ago(NOW, NOW - 3 * 1440 * MIN), "3d");
        assert_eq!(folder_shown(Some("/home/u/R"), Some("/home/u")), "~/R");
        assert_eq!(folder_shown(Some("/home/uR"), Some("/home/u")), "/home/uR");
    }

    #[test]
    fn hc_controls_never_reach_the_input() {
        let hostile = "echo A\u{1b}[201~\u{3}\rtouch PWNED\u{7f}\u{9b}31m\u{8}B";
        assert_eq!(input_text(hostile), "echo A[201~touch PWNED31mB");
        assert!(!shown_text(hostile).chars().any(|c| c.is_control()));
    }
}
