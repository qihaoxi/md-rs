use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

/// Line numbers added or modified relative to git HEAD, for bat-style gutters.
/// Returns an empty set outside a work tree or when git is unavailable.
pub fn changed_lines(path: &Path) -> Vec<usize> {
    let Some(parent) = path.parent() else {
        return Vec::new();
    };
    let Ok(output) = Command::new("git")
        .args(["--no-pager", "diff", "--no-color", "--unified=0", "--"])
        .arg(path)
        .current_dir(parent)
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    parse_hunks(&String::from_utf8_lossy(&output.stdout))
}

fn parse_hunks(diff: &str) -> Vec<usize> {
    let mut lines = BTreeSet::new();
    for line in diff.lines() {
        let Some(rest) = line.strip_prefix("@@ -") else {
            continue;
        };
        let Some((_, new)) = rest.split_once(" +") else {
            continue;
        };
        let range = new.split_whitespace().next().unwrap_or("");
        let (start, count) = match range.split_once(',') {
            Some((start, count)) => (start, count),
            None => (range, "1"),
        };
        let (Ok(start), Ok(count)) = (start.parse::<usize>(), count.parse::<usize>()) else {
            continue;
        };
        if count == 0 {
            continue;
        }
        for number in start..start.saturating_add(count) {
            lines.insert(number);
        }
    }
    lines.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_added_line_ranges_from_hunks() {
        let diff = "@@ -1,2 +1,3 @@\n old\n+new\n+more\n@@ -10 +11,2 @@\n+x\n+y\n";
        assert_eq!(parse_hunks(diff), vec![1, 2, 3, 11, 12]);
    }

    #[test]
    fn ignores_deletions_and_malformed_hunks() {
        let diff = "@@ -5,3 +0,0 @@\n@@ -x +y @@\n@@ -1 +7 @@\n";
        assert_eq!(parse_hunks(diff), vec![7]);
    }
}
