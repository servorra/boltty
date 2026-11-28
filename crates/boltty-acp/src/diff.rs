//! Line diffs for the edits an agent reports: the agent sends a file's old and new text, and the transcript shows
//! the changed lines with their counts.

/// The most cells the longest-common-subsequence table may use. Past it (two very different texts of thousands of
/// lines each) every middle line counts as removed and added, which is what a reader sees anyway.
const MAX_CELLS: usize = 4_000_000;

/// The diff of `old` against `new` as lines prefixed with ' ', '-' or '+', with the counts of added and removed
/// lines.
pub(crate) fn unified(old: &str, new: &str) -> (Vec<String>, u32, u32) {
    let old: Vec<&str> = old.lines().collect();
    let new: Vec<&str> = new.lines().collect();
    let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let (a, b) = (
        &old[prefix..old.len() - suffix],
        &new[prefix..new.len() - suffix],
    );

    let mut lines: Vec<String> = old[..prefix]
        .iter()
        .map(|line| format!(" {line}"))
        .collect();
    let (mut added, mut removed) = (0u32, 0u32);
    let mut push = |sign: char, line: &str| {
        match sign {
            '+' => added += 1,
            '-' => removed += 1,
            _ => {}
        }
        lines.push(format!("{sign}{line}"));
    };
    if a.is_empty() || b.is_empty() || (a.len() + 1).saturating_mul(b.len() + 1) > MAX_CELLS {
        a.iter().for_each(|line| push('-', line));
        b.iter().for_each(|line| push('+', line));
    } else {
        // table[i][j]: length of the longest common subsequence of a[i..] and b[j..].
        let width = b.len() + 1;
        let mut table = vec![0u32; (a.len() + 1) * width];
        for i in (0..a.len()).rev() {
            for j in (0..b.len()).rev() {
                table[i * width + j] = if a[i] == b[j] {
                    table[(i + 1) * width + j + 1] + 1
                } else {
                    table[(i + 1) * width + j].max(table[i * width + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < a.len() || j < b.len() {
            if i < a.len() && j < b.len() && a[i] == b[j] {
                push(' ', a[i]);
                i += 1;
                j += 1;
            } else if i < a.len()
                && (j == b.len() || table[(i + 1) * width + j] >= table[i * width + j + 1])
            {
                push('-', a[i]);
                i += 1;
            } else {
                push('+', b[j]);
                j += 1;
            }
        }
    }
    lines.extend(
        old[old.len() - suffix..]
            .iter()
            .map(|line| format!(" {line}")),
    );
    (lines, added, removed)
}

#[cfg(test)]
mod tests {
    use super::unified;

    #[test]
    fn a_changed_line_and_five_new_ones_count_six_added_one_removed() {
        let old = "keep\nold\nend\n";
        let new = "keep\na\nb\nc\nd\ne\nf\nend\n";
        let (lines, added, removed) = unified(old, new);
        assert_eq!((added, removed), (6, 1));
        assert_eq!(
            lines,
            [" keep", "-old", "+a", "+b", "+c", "+d", "+e", "+f", " end"]
        );
    }
}
