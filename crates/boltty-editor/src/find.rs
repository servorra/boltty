//! Find and replace over a buffer: literal or regular-expression patterns, match case, whole word and within the
//! selection, with the count capped at 10,000 as the find widget shows it.

use regex::{Regex, RegexBuilder};

use crate::faults;

/// The most matches counted; past it the widget shows "10000+".
pub const MAX_COUNT: usize = 10_000;

/// What the find widget searches for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FindQuery {
    pub pattern: String,
    pub regex: bool,
    pub match_case: bool,
    pub whole_word: bool,
    pub in_selection: bool,
}

/// How many matches there are: at most `MAX_COUNT`, with `capped` when there were more.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FindCount {
    pub count: usize,
    pub capped: bool,
}

/// A query compiled for searching.
pub(crate) struct Finder {
    regex: Regex,
    whole_word: bool,
    expand: bool,
}

impl Finder {
    /// Compiles `query`; the error is the text shown under the field.
    pub(crate) fn new(query: &FindQuery) -> Result<Self, String> {
        let source = if query.regex {
            query.pattern.clone()
        } else {
            regex::escape(&query.pattern)
        };
        let ignore_case = !query.match_case || faults::on("find-case-ignored");
        let regex = match RegexBuilder::new(&source)
            .case_insensitive(ignore_case)
            .build()
        {
            Ok(regex) => regex,
            Err(_) if faults::on("regex-panics") => panic!("the pattern does not compile"),
            Err(error) => return Err(message(&error)),
        };
        Ok(Self {
            regex,
            whole_word: query.whole_word,
            expand: query.regex,
        })
    }

    /// The byte ranges of the matches in `text`, in order, at most `limit` of them. An empty match is skipped.
    pub(crate) fn matches(&self, text: &str, limit: usize) -> Vec<(usize, usize)> {
        let mut found = Vec::new();
        let mut at = 0;
        while found.len() < limit && at <= text.len() {
            let Some(m) = self.regex.find_at(text, at) else {
                break;
            };
            if m.is_empty() {
                at = next_boundary(text, m.end());
                continue;
            }
            if self.whole_word
                && !(word_edge_before(text, m.start()) && word_edge_after(text, m.end()))
            {
                // Try again one character on, so a match that overlaps the rejected one is not lost.
                at = next_boundary(text, m.start());
                continue;
            }
            found.push((m.start(), m.end()));
            at = m.end();
        }
        found
    }

    /// The replacement for the match at `range` of `text`: `$1` and `$name` take groups in a regular expression; a
    /// literal pattern's replacement is taken as it is.
    pub(crate) fn replacement(
        &self,
        text: &str,
        range: (usize, usize),
        replacement: &str,
    ) -> String {
        if !self.expand {
            return replacement.to_owned();
        }
        let mut out = String::new();
        if let Some(captures) = self.regex.captures_at(text, range.0) {
            captures.expand(replacement, &mut out);
        }
        out
    }
}

/// The `regex` crate's own words for an error: the last line of a syntax error ("unclosed group").
fn message(error: &regex::Error) -> String {
    match error {
        regex::Error::Syntax(text) => text
            .lines()
            .rev()
            .find_map(|line| line.trim().strip_prefix("error: "))
            .unwrap_or(text)
            .to_owned(),
        other => other.to_string(),
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn word_edge_before(text: &str, at: usize) -> bool {
    !text[..at].chars().next_back().is_some_and(is_word)
}

fn word_edge_after(text: &str, at: usize) -> bool {
    !text[at..].chars().next().is_some_and(is_word)
}

/// The byte offset one character after `at`, or past the end.
fn next_boundary(text: &str, at: usize) -> usize {
    text[at..]
        .chars()
        .next()
        .map_or(text.len() + 1, |c| at + c.len_utf8())
}
