//! Settings Boltty had and removed. A config file, or a theme file of the user's own, may still hold one: nothing is
//! said about it, and the file is rewritten without it when Boltty loads it, every other byte kept (comments, order,
//! spacing). A key Boltty never had is another matter: it is named ([`crate::unknown_keys`]) or refused, and stays.
use std::{fs::OpenOptions, ops::Range, path::Path};

/// Names Boltty removed; empty it at a major version. Each is the path of an element in config.xml, or of a key in a
/// JSON file: a setting, or a setting and a name inside it.
const NAMES: &[&[&str]] = &[
    &["startup_animation"],
    &["colors", "robot_paint"],
    // AI help sends the whole conversation and compacts it near the model's context window, so these two limits
    // on earlier turns no longer apply.
    &["ai_history_turns"],
    &["ai_history_kib"],
];

/// Whether `path` is a name Boltty removed.
pub(crate) fn is_retired(path: &[&str]) -> bool {
    NAMES.contains(&path)
}

/// Rewrites the config file at `path` without the removed settings it holds, and returns the new text. Nothing is
/// written, and None returned, when there is none to take out, when the file does not load, when it is not a plain
/// file the user may write, or when it changes meanwhile. Nothing is reported: the settings are ignored either way.
pub(crate) fn remove_from_file(path: &Path) -> Option<String> {
    let json = crate::config::is_json_path(path);
    rewrite(path, json, |text| {
        if json {
            crate::config::Config::window_from_json_soft(text).is_ok()
        } else {
            crate::config_xml::load_soft(text).is_ok()
        }
    })
}

/// As [`remove_from_file`], for a theme file of the user's own.
pub(crate) fn remove_from_theme(path: &Path) {
    rewrite(path, true, |text| {
        crate::themes::Theme::from_json(text).is_ok()
    });
}

/// The rewrite both kinds of file share; `loads` says whether Boltty reads a text of this kind.
fn rewrite(path: &Path, json: bool, loads: impl Fn(&str) -> bool) -> Option<String> {
    // The planted fault `retired-key-kept-in-file` leaves the file as it is.
    if crate::faults::planted("retired-key-kept-in-file") {
        return None;
    }
    let old = crate::settings::read_optional(path).ok()??;
    let text = std::str::from_utf8(&old).ok()?;
    let new = without_retired(text, json)?;
    // A file with another fault in it is left for the user to mend. The new file is renamed over the old one, which
    // would also replace a file the user made read-only, so that is asked first.
    if !loads(text) || !loads(&new) || OpenOptions::new().write(true).open(path).is_err() {
        return None;
    }
    // The planted fault `file-reformatted` writes the whole file anew instead of cutting the settings out.
    let new = if crate::faults::planted("file-reformatted") {
        reformatted(&new, json)?
    } else {
        new
    };
    crate::settings::atomic_write(path, new.as_bytes(), Some(&old)).ok()?;
    Some(new)
}

fn reformatted(text: &str, json: bool) -> Option<String> {
    if json {
        let value: serde_json::Value = serde_json::from_str(text).ok()?;
        Some(format!("{}\n", serde_json::to_string_pretty(&value).ok()?))
    } else {
        let entries = crate::config_xml::parse(text).ok()?;
        Some(crate::config_xml::write(&crate::config_xml::document(
            &entries,
        )))
    }
}

/// `text` with the removed settings cut out; None when it holds none, or does not parse.
fn without_retired(text: &str, json: bool) -> Option<String> {
    let cuts = if json {
        json_cuts(text)?
    } else {
        xml_cuts(text)?
    };
    if cuts.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut kept_from = 0;
    for cut in cuts {
        out.push_str(&text[kept_from..cut.start]);
        kept_from = cut.end;
    }
    out.push_str(&text[kept_from..]);
    Some(out)
}

/// The byte ranges to take out of a config.xml text, in order and apart.
fn xml_cuts(text: &str) -> Option<Vec<Range<usize>>> {
    let document = roxmltree::Document::parse(text).ok()?;
    let mut cuts = Vec::new();
    for setting in document
        .root_element()
        .children()
        .filter(roxmltree::Node::is_element)
    {
        let name = setting.tag_name().name();
        if is_retired(&[name]) {
            cuts.push(with_its_line(text, setting.range()));
            continue;
        }
        for inner in setting.children().filter(roxmltree::Node::is_element) {
            if is_retired(&[name, inner.tag_name().name()]) {
                cuts.push(with_its_line(text, inner.range()));
            }
        }
    }
    Some(cuts)
}

/// An element's range, widened to its whole lines when only spaces share them with it.
fn with_its_line(text: &str, element: Range<usize>) -> Range<usize> {
    let line_start = text[..element.start].rfind('\n').map_or(0, |at| at + 1);
    let line_end = text[element.end..]
        .find('\n')
        .map_or(text.len(), |at| element.end + at + 1);
    let blank = |part: &str| part.chars().all(|c| matches!(c, ' ' | '\t' | '\r' | '\n'));
    if blank(&text[line_start..element.start]) && blank(&text[element.end..line_end]) {
        line_start..line_end
    } else {
        element
    }
}

/// A member of a JSON object: its key, and where it and its value stand in the text.
struct Member {
    key: String,
    start: usize,
    value: usize,
    end: usize,
}

/// The byte ranges to take out of a JSON config's text, in order and apart.
fn json_cuts(text: &str) -> Option<Vec<Range<usize>>> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    value.as_object()?;
    let open = skip_space(text, 0);
    let top = members(text, open)?;
    let mut cuts = member_cuts(text, open, &top, |key| is_retired(&[key]));
    for member in top
        .iter()
        .filter(|m| !is_retired(&[&m.key]) && text[m.value..].starts_with('{'))
    {
        let inner = members(text, member.value)?;
        cuts.extend(member_cuts(text, member.value, &inner, |key| {
            is_retired(&[&member.key, key])
        }));
    }
    cuts.sort_by_key(|cut| cut.start);
    Some(cuts)
}

/// The cuts that take the `retired` members out of the object whose `{` is at `open`: each run of them goes with the
/// comma and spacing that would be left over, so the members that stay keep their own lines.
fn member_cuts(
    text: &str,
    open: usize,
    members: &[Member],
    retired: impl Fn(&str) -> bool,
) -> Vec<Range<usize>> {
    let mut cuts = Vec::new();
    let mut at = 0;
    while at < members.len() {
        if !retired(&members[at].key) {
            at += 1;
            continue;
        }
        let first = at;
        while at < members.len() && retired(&members[at].key) {
            at += 1;
        }
        cuts.push(match (members.get(at), first.checked_sub(1)) {
            // Another member follows: it takes the run's place.
            (Some(next), _) => members[first].start..next.start,
            // The run ends the object: the comma before it goes too.
            (None, Some(before)) => members[before].end..members[at - 1].end,
            // Nothing stays: the braces close on each other.
            (None, None) => {
                let last = members[at - 1].end;
                open + 1..skip_space(text, last)
            }
        });
    }
    cuts
}

/// The members of the object whose `{` is at `open`, in a text that has already parsed.
fn members(text: &str, open: usize) -> Option<Vec<Member>> {
    let mut members = Vec::new();
    let mut at = skip_space(text, open + 1);
    while !text[at..].starts_with('}') {
        let (key, key_end) = value_at(text, at)?;
        // Past the colon.
        let value = skip_space(text, skip_space(text, key_end) + 1);
        let (_, end) = value_at(text, value)?;
        members.push(Member {
            key: key.as_str()?.to_owned(),
            start: at,
            value,
            end,
        });
        at = skip_space(text, end);
        if text[at..].starts_with(',') {
            at = skip_space(text, at + 1);
        }
    }
    Some(members)
}

/// The JSON value that starts at `at`, and where it ends.
fn value_at(text: &str, at: usize) -> Option<(serde_json::Value, usize)> {
    let mut values =
        serde_json::Deserializer::from_str(text.get(at..)?).into_iter::<serde_json::Value>();
    let value = values.next()?.ok()?;
    Some((value, at + values.byte_offset()))
}

fn skip_space(text: &str, at: usize) -> usize {
    text.len() - text[at..].trim_start_matches([' ', '\t', '\r', '\n']).len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn xml(text: &str) -> Option<String> {
        without_retired(text, false)
    }

    fn json(text: &str) -> Option<String> {
        without_retired(text, true)
    }

    #[test]
    fn an_element_alone_on_its_lines_goes_with_them() {
        let old = "<boltty version=\"1\">\n  <!-- mine -->\n  <startup_animation>false</startup_animation>\n\n  <colors>\n    \
                   <robot_paint>#112233</robot_paint>\n    <background>#010203</background>\n  </colors>\n</boltty>\n";
        let new = "<boltty version=\"1\">\n  <!-- mine -->\n\n  <colors>\n    <background>#010203</background>\n  \
                   </colors>\n</boltty>\n";
        assert_eq!(xml(old).as_deref(), Some(new));
        // Windows line ends, a byte order mark, an element over two lines, and one written twice.
        let old = "\u{feff}<boltty>\r\n\t<startup_animation>\r\nfalse</startup_animation> \r\n\t<rows>30</rows>\r\n\t\
                   <startup_animation/>\r\n</boltty>";
        assert_eq!(
            xml(old).as_deref(),
            Some("\u{feff}<boltty>\r\n\t<rows>30</rows>\r\n</boltty>")
        );
    }

    #[test]
    fn an_element_that_shares_its_line_goes_alone() {
        let old = "<boltty><startup_animation>true</startup_animation> <!-- old -->\n<colors><robot_paint/></colors></boltty>";
        assert_eq!(
            xml(old).as_deref(),
            Some("<boltty> <!-- old -->\n<colors></colors></boltty>")
        );
    }

    #[test]
    fn nothing_removed_means_no_new_text() {
        assert_eq!(
            xml("<boltty><startup_animatio/><robot_paint/><colors.robot_paint/></boltty>"),
            None
        );
        assert_eq!(
            json(r#"{"robot_paint":1,"colors.robot_paint":2,"agents":[{"startup_animation":1}]}"#),
            None
        );
        assert_eq!(xml("<boltty><startup_animation></boltty>"), None);
        assert_eq!(json(r#"["startup_animation"]"#), None);
    }

    #[test]
    fn a_json_member_goes_with_its_comma() {
        let old =
            "{\n  \"theme\": \"light\",\n  \"startup_animation\": false,\n  \"rows\": 30\n}\n";
        assert_eq!(
            json(old).as_deref(),
            Some("{\n  \"theme\": \"light\",\n  \"rows\": 30\n}\n")
        );
        let old = "{\n  \"colors\": {\n    \"background\": \"#010203\",\n    \"robot_paint\": \"a,}\\\"\"\n  },\n  \
                   \"startup_animation\": {\"x\": [1, 2]}\n}";
        assert_eq!(
            json(old).as_deref(),
            Some("{\n  \"colors\": {\n    \"background\": \"#010203\"\n  }\n}")
        );
        assert_eq!(
            json(r#"{"a":1, "startup_animation":true, "b":2}"#).as_deref(),
            Some(r#"{"a":1, "b":2}"#)
        );
        assert_eq!(
            json(r#"{ "startup_animation": 1, "startup\u005fanimation": 2 }"#).as_deref(),
            Some("{}")
        );
        assert_eq!(
            json(r#"{"colors":{"robot_paint":"x"}}"#).as_deref(),
            Some(r#"{"colors":{}}"#)
        );
    }

    #[cfg(unix)]
    #[test]
    fn only_a_plain_writable_file_that_loads_is_rewritten() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("boltty-retired-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("config.xml");
        let old =
            "<boltty version=\"1\">\n  <startup_animation>false</startup_animation>\n</boltty>\n";
        let read = || std::fs::read_to_string(&path).unwrap();
        let mode =
            |bits| std::fs::set_permissions(&path, std::fs::Permissions::from_mode(bits)).unwrap();

        std::fs::write(&path, old).unwrap();
        mode(0o444);
        assert_eq!(remove_from_file(&path), None);
        assert_eq!(read(), old);

        mode(0o640);
        let link = root.join("link.xml");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert_eq!(remove_from_file(&link), None);
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(read(), old);

        let broken = old.replace("</boltty>", "  <rows>none</rows>\n</boltty>");
        std::fs::write(&path, &broken).unwrap();
        assert_eq!(remove_from_file(&path), None);
        assert_eq!(read(), broken);

        std::fs::write(&path, old).unwrap();
        let new = "<boltty version=\"1\">\n</boltty>\n";
        assert_eq!(remove_from_file(&path).as_deref(), Some(new));
        assert_eq!(read(), new);
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o640
        );
        assert_eq!(remove_from_file(&path), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_theme_file_of_the_users_loses_a_removed_colour_and_nothing_else() {
        let root =
            std::env::temp_dir().join(format!("boltty-retired-theme-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("mine.json");
        let clean = crate::themes::builtin(crate::themes::BUILTINS[0].id)
            .unwrap()
            .to_json()
            .unwrap();
        let old = clean.replacen(
            "\"colors\": {",
            "\"colors\": {\n    \"robot_paint\": \"#112233\",",
            1,
        );
        assert_ne!(old, clean);
        std::fs::write(&path, &old).unwrap();
        remove_from_theme(&path);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), clean);
        // A theme that does not load for another reason is not touched.
        let broken = old.replacen(
            "\"colors\": {",
            "\"colors\": {\n    \"paint_x\": \"#112233\",",
            1,
        );
        std::fs::write(&path, &broken).unwrap();
        remove_from_theme(&path);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
