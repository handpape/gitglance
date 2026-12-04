//! `--check`: TUI 없이 손봐야 할 저장소만 한 줄씩 출력 (SPEC 7장).
//! 대상 상태: error · conflict · dirty · unpushed. behind·idle·stash 는 제외.

use unicode_width::UnicodeWidthStr;

use crate::scan::{
    self,
    repo::RepoInfo,
    status::{self, Status},
};

/// 출력 문자열과 손봐야 할 저장소가 있는지
pub fn report(repos: &[RepoInfo]) -> (String, bool) {
    let mut rows: Vec<(Status, &RepoInfo)> = repos
        .iter()
        .map(|r| (status::status(r, false), r))
        .filter(|(s, _)| needs_attention(*s))
        .collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name)));

    let total = repos.len();
    let mut out = String::new();
    if rows.is_empty() {
        let s = if total == 1 { "" } else { "s" };
        out.push_str(&format!("all {total} repo{s} clean\n"));
        return (out, false);
    }
    let name_w = rows.iter().map(|(_, r)| r.name.width()).max().unwrap_or(0);
    let cells: Vec<(String, String)> = rows
        .iter()
        .map(|(s, r)| (s.label(), detail(*s, r)))
        .collect();
    let detail_w = cells.iter().map(|(_, d)| d.width()).max().unwrap_or(0);
    for ((label, detail), (_, r)) in cells.iter().zip(&rows) {
        let line = format!(
            "{}  {}  {}  {}",
            pad(label, 10),
            pad(&r.name, name_w),
            pad(detail, detail_w),
            scan::display_path(&r.path)
        );
        out.push_str(line.trim_end());
        out.push('\n');
    }
    let n = rows.len();
    let verb = if n == 1 { "needs" } else { "need" };
    let s = if total == 1 { "" } else { "s" };
    out.push_str(&format!("{n} of {total} repo{s} {verb} attention\n"));
    (out, true)
}

fn needs_attention(s: Status) -> bool {
    matches!(
        s,
        Status::Error | Status::Conflict | Status::Dirty | Status::Unpushed
    )
}

/// 상태별 한마디, 예: `3 modified, 1 untracked`, `2 commits not pushed`
fn detail(s: Status, r: &RepoInfo) -> String {
    let plural = |n: usize, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
    match s {
        Status::Error => r
            .error
            .as_deref()
            .and_then(|e| e.lines().next())
            .unwrap_or("cannot read repository")
            .to_string(),
        Status::Conflict => plural(r.conflicted, "conflicted file"),
        Status::Dirty => {
            let mut parts = Vec::new();
            if r.modified > 0 {
                parts.push(format!("{} modified", r.modified));
            }
            if r.untracked > 0 {
                parts.push(format!("{} untracked", r.untracked));
            }
            parts.join(", ")
        }
        Status::Unpushed if r.ahead > 0 => format!("{} not pushed", plural(r.ahead, "commit")),
        Status::Unpushed => format!("{} has no upstream", r.branch),
        _ => String::new(),
    }
}

fn pad(s: &str, w: usize) -> String {
    let fill = w.saturating_sub(s.width());
    format!("{s}{}", " ".repeat(fill))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(name: &str) -> RepoInfo {
        RepoInfo {
            name: name.into(),
            path: format!("/x/{name}").into(),
            branch: "main".into(),
            upstream: Some("origin/main".into()),
            has_remote: true,
            ..Default::default()
        }
    }

    #[test]
    fn all_clean() {
        let mut behind = repo("b");
        behind.behind = 3; // behind 는 대상 아님
        let (out, attention) = report(&[repo("a"), behind]);
        assert_eq!(out, "all 2 repos clean\n");
        assert!(!attention);
    }

    #[test]
    fn lists_problems_by_priority() {
        let mut dirty = repo("keybar");
        dirty.modified = 3;
        dirty.untracked = 1;
        let mut ahead = repo("hanzi");
        ahead.ahead = 2;
        let mut new_branch = repo("trikey");
        new_branch.branch = "feat/x".into();
        new_branch.upstream = None;
        let mut broken = repo("bad");
        broken.error = Some("not a git repository\nmore".into());
        let (out, attention) = report(&[repo("ok"), dirty, ahead, new_branch, broken]);
        assert!(attention);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 5, "{out}");
        assert!(lines[0].starts_with("! error"), "{out}");
        assert!(lines[0].contains("not a git repository"));
        assert!(lines[1].starts_with("✎ dirty") && lines[1].contains("3 modified, 1 untracked"));
        assert!(lines[2].contains("hanzi") && lines[2].contains("2 commits not pushed"));
        assert!(lines[3].contains("feat/x has no upstream"));
        assert_eq!(lines[4], "4 of 5 repos need attention");
    }
}
