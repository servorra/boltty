//! Quoting a word for the shell that will read it, so it reaches a program as exactly one argument and nothing in it
//! runs: an agent's task typed behind its command, and a path in a command an error message suggests.
//!
//! bash, sh, dash and zsh take POSIX single quotes, in which nothing is special and a single quote is written as
//! `'\''`. fish's single quotes treat `\\` and `\'` as escapes, so a backslash is doubled there. Any other shell's
//! rules are not known here, and nothing is quoted for it.

use std::path::Path;

/// The quoting rules a shell follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rules {
    Posix,
    Fish,
}

/// The rules of the shell `program` (a name or a path; a login shell's leading "-" is allowed), or None for a shell
/// whose rules are not known.
pub fn rules_of(program: &str) -> Option<Rules> {
    let name = Path::new(program.trim_start_matches('-')).file_name()?.to_str()?;
    match name {
        "bash" | "sh" | "dash" | "zsh" => Some(Rules::Posix),
        "fish" => Some(Rules::Fish),
        _ => None,
    }
}

/// `word` as one single-quoted word under `rules`.
pub fn quote(rules: Rules, word: &str) -> String {
    match rules {
        Rules::Posix => format!("'{}'", word.replace('\'', "'\\''")),
        Rules::Fish => format!("'{}'", word.replace('\\', "\\\\").replace('\'', "\\'")),
    }
}

/// `word` as the user's own shell ($SHELL) takes it, for a command a message suggests: as it is when it holds only
/// plain characters, else quoted by that shell's rules (POSIX for a shell whose rules are not known).
pub fn for_users_shell(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-+,:@%=".contains(c);
    if !word.is_empty() && word.chars().all(plain) {
        return word.to_owned();
    }
    let shell = std::env::var("SHELL").unwrap_or_default();
    quote(rules_of(&shell).unwrap_or(Rules::Posix), word)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_shell_gets_its_own_quotes() {
        assert_eq!(rules_of("/usr/bin/fish"), Some(Rules::Fish));
        assert_eq!(rules_of("-bash"), Some(Rules::Posix));
        assert_eq!(rules_of("nu"), None);
        assert_eq!(quote(Rules::Posix, "x\\' ; echo"), "'x\\'\\'' ; echo'");
        assert_eq!(quote(Rules::Fish, "x\\' ; echo"), "'x\\\\\\' ; echo'");
        assert_eq!(quote(Rules::Fish, "path\\"), "'path\\\\'");
    }
}
