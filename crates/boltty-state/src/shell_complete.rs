//! Completions from the pane's own shell, for Tab in the command input: the same candidates the shell's prompt would
//! offer, its completion scripts included (fish's `complete` rules, bash-completion). The shell is asked in a process
//! of its own, started for the one question, so the pane's shell and its line are never touched.

use std::{path::Path, process::Command, time::Duration};

use crate::command_input::{self, Candidate, Kind};

/// How long a shell may take to answer before Tab falls back to Boltty's own completer.
pub const LIMIT: Duration = Duration::from_millis(1000);

/// Separates whatever the shell's startup files print from the answer (bash reads ~/.bashrc, which may print).
const MARK: &str = "\u{1f}boltty-completions";

/// The bash side: complete the command's last word as bash's programmable completion would, with the function the
/// command's `complete -F` spec names (loaded on demand through the default spec, as bash-completion sets it up), and
/// print the candidates one per line after MARK. `$1` is the line up to the caret.
const BASH_SCRIPT: &str = r#"
unset HISTFILE
COMP_LINE=$1
COMP_POINT=${#COMP_LINE}
read -ra COMP_WORDS <<< "$COMP_LINE"
[[ $COMP_LINE == *[[:space:]] || ${#COMP_WORDS[@]} -eq 0 ]] && COMP_WORDS+=('')
COMP_CWORD=$(( ${#COMP_WORDS[@]} - 1 ))
cmd=${COMP_WORDS[0]}
cur=${COMP_WORDS[COMP_CWORD]}
prev=${COMP_WORDS[COMP_CWORD-1]}
function_of() { local spec; spec=$(complete -p "$@" 2>/dev/null) || return; [[ $spec =~ \ -F\ ([^ ]+) ]] && printf '%s' "${BASH_REMATCH[1]}"; }
f=$(function_of -- "$cmd")
if [[ -z $f ]]; then
    d=$(function_of -D)
    [[ -n $d ]] && "$d" "$cmd" "$cur" "$prev" >/dev/null 2>&1
    f=$(function_of -- "$cmd")
fi
[[ -n $f ]] || exit 1
COMPREPLY=()
"$f" "$cmd" "$cur" "$prev" >/dev/null 2>&1
printf '%s\n' "$MARK"
printf '%s\n' "${COMPREPLY[@]}"
"#;

/// A shell Boltty can ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shell {
    Fish,
    Bash,
}

impl Shell {
    /// The shell a pane runs, from its program's path.
    pub fn of(exe: &str) -> Option<Self> {
        match Path::new(exe).file_name()?.to_str()? {
            "fish" => Some(Self::Fish),
            "bash" => Some(Self::Bash),
            _ => None,
        }
    }
}

/// The shell's completions for the last word of `line` (the input's text up to the caret), run by `exe` in `cwd`, in
/// the shell's order, without repeats. Empty when the shell offers none, fails or is too slow.
pub fn ask(shell: Shell, exe: &Path, line: &str, cwd: &Path) -> Vec<String> {
    let mut command = Command::new(exe);
    command.current_dir(cwd);
    match shell {
        // fish reads config.fish (and its completions folder) for -c too; the answer is "candidate<TAB>description".
        Shell::Fish => {
            command.args([
                "-c",
                "printf '%s\\n' $argv[1]; complete --do-complete=$argv[2]",
                "--",
                MARK,
                line,
            ]);
        }
        // An interactive bash reads /etc/bash.bashrc and ~/.bashrc, where bash-completion is loaded.
        Shell::Bash => {
            command
                .env("MARK", MARK)
                .args(["-i", "-c", BASH_SCRIPT, "boltty-complete", line]);
        }
    }
    let Some(out) = crate::platform::output_within(command, LIMIT) else {
        return Vec::new();
    };
    let out = String::from_utf8_lossy(&out);
    let Some((_, answer)) = out.split_once(&format!("{MARK}\n")) else {
        return Vec::new();
    };
    let mut seen = std::collections::HashSet::new();
    answer
        .lines()
        .map(|line| line.split('\t').next().unwrap_or_default().trim_end())
        .filter(|candidate| !candidate.is_empty() && seen.insert(candidate.to_owned()))
        .map(str::to_owned)
        .take(200)
        .collect()
}

/// The shell's candidates as the input's list shows and inserts them: escaped for the shell, a folder with its slash,
/// an option that takes a value (ending in "=") or a folder with nothing after it, anything else with a space.
pub fn candidates(found: &[String], cwd: &Path) -> Vec<Candidate> {
    let mut items: Vec<Candidate> = found
        .iter()
        .map(|word| {
            let folder = word.ends_with('/') || (!word.starts_with('-') && cwd.join(word).is_dir());
            let shown = if folder && !word.ends_with('/') {
                format!("{word}/")
            } else {
                word.clone()
            };
            let insert = if word.ends_with('=') || shown.ends_with('/') {
                quote(&shown)
            } else {
                format!("{} ", quote(word))
            };
            let kind = if folder { Kind::Folder } else { Kind::File };
            Candidate {
                shown,
                insert,
                kind,
            }
        })
        .collect();
    // In name order, as readline lists them and as Boltty's own completer does: bash's compgen gives files in the
    // order the folder holds them.
    items.sort_by(|a, b| a.shown.cmp(&b.shown));
    items.dedup_by(|a, b| a.shown == b.shown);
    items
}

/// A word escaped for the shell as the input's own completer escapes it, except "=": options such as `--color=`
/// read as the shell writes them.
fn quote(word: &str) -> String {
    command_input::escape(word).replace("\\=", "=")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shells_candidates_are_listed_in_name_order() {
        let found: Vec<String> = ["scripts/gate-mouse.sh", "scripts/gate-menu.sh", "scripts/gate-mouse.sh"]
            .map(str::to_owned)
            .to_vec();
        let shown: Vec<String> = candidates(&found, Path::new("/nonexistent")).into_iter().map(|c| c.shown).collect();
        assert_eq!(shown, ["scripts/gate-menu.sh", "scripts/gate-mouse.sh"]);
    }

    #[test]
    fn the_shell_is_known_by_its_program() {
        assert_eq!(Shell::of("/usr/bin/fish"), Some(Shell::Fish));
        assert_eq!(Shell::of("/bin/bash"), Some(Shell::Bash));
        assert_eq!(Shell::of("/usr/bin/zsh"), None);
    }

    /// Worked out by hand: an option ending in "=" takes its value right after it; another option gets a space; a
    /// folder (here the test's own folder, ".") gets its slash and no space; a name with a space is escaped.
    #[test]
    fn candidates_insert_as_the_shell_would() {
        let found = [
            "--color".to_owned(),
            "--color=".to_owned(),
            ".".to_owned(),
            "a b".to_owned(),
        ];
        let inserted: Vec<String> = candidates(&found, Path::new("."))
            .into_iter()
            .map(|c| c.insert)
            .collect();
        assert_eq!(inserted, ["--color ", "--color=", "./", "a\\ b "]);
    }
}
