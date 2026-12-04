//! 설정 로드 (기본값 + ~/.config/gitglance/config.toml). SPEC 6장.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Deserialize;

/// 정렬 기준 (SPEC 4장 정렬, 설정 `default_sort`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortKey {
    #[default]
    Activity,
    Status,
    Name,
}

/// `config.toml` 전체. 빠진 키는 기본값.
// 일부 필드는 1·4단계 UI/worker 연결 전이라 아직 안 읽힌다.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// 스캔할 루트 폴더 (`~` 허용). 비어 있으면 현재 폴더.
    pub roots: Vec<String>,
    pub max_depth: usize,
    /// 건너뛸 경로 glob (`~` 허용), 예: `**/archive/**`
    pub ignore: Vec<String>,
    pub stale_days: u32,
    pub refresh_seconds: u64,
    /// 0 이면 자동 fetch 안 함
    pub fetch_interval_minutes: u64,
    pub fetch_concurrency: usize,
    /// `{path}` 가 저장소 경로로 바뀐다
    pub editor: String,
    pub default_sort: SortKey,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            roots: Vec::new(),
            max_depth: 3,
            ignore: Vec::new(),
            stale_days: 21,
            refresh_seconds: 10,
            fetch_interval_minutes: 0,
            fetch_concurrency: 4,
            editor: "code {path}".into(),
            default_sort: SortKey::Activity,
        }
    }
}

impl Config {
    /// 기본 설정 파일 경로: `~/.config/gitglance/config.toml`.
    /// macOS 에서도 `~/Library/Application Support` 가 아니라 `~/.config` 를 쓴다 (SPEC 6장).
    pub fn default_path() -> Option<PathBuf> {
        dirs::home_dir().map(|h| h.join(".config/gitglance/config.toml"))
    }

    /// `explicit` (`--config PATH`) 이 있으면 그 파일을 반드시 읽는다 (없으면 에러).
    /// 없으면 기본 경로를 읽되, 파일이 없으면 전부 기본값.
    pub fn load(explicit: Option<&Path>) -> Result<Self> {
        match explicit {
            Some(p) => Self::from_file(p),
            None => match Self::default_path() {
                Some(p) if p.exists() => Self::from_file(&p),
                _ => Ok(Self::default()),
            },
        }
    }

    pub fn from_file(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read config {}", path.display()))?;
        Self::from_toml(&text).with_context(|| format!("invalid config {}", path.display()))
    }

    pub fn from_toml(text: &str) -> Result<Self> {
        Ok(toml::from_str(text)?)
    }

    /// 실제로 스캔할 루트: CLI 인자 > 설정 `roots` > 현재 폴더. `~` 확장까지 한다.
    pub fn resolve_roots(&self, cli_roots: &[PathBuf]) -> Vec<PathBuf> {
        if !cli_roots.is_empty() {
            cli_roots.iter().map(expand_tilde).collect()
        } else if !self.roots.is_empty() {
            self.roots.iter().map(expand_tilde).collect()
        } else {
            vec![PathBuf::from(".")]
        }
    }
}

/// 앞의 `~` 또는 `~/` 를 홈 디렉터리로 바꾼다. `~user` 형식은 그대로 둔다.
pub fn expand_tilde(path: impl AsRef<Path>) -> PathBuf {
    let path = path.as_ref();
    let Some(home) = dirs::home_dir() else {
        return path.to_path_buf();
    };
    expand_tilde_with(path, &home)
}

fn expand_tilde_with(path: &Path, home: &Path) -> PathBuf {
    match path.strip_prefix("~") {
        Ok(rest) => home.join(rest),
        Err(_) => path.to_path_buf(),
    }
}

/// glob 패턴 문자열용 `~` 확장 (Path 로 바꾸면 `**` 가 망가질 일은 없지만 문자열 그대로 다룬다).
pub fn expand_tilde_str(pattern: &str) -> String {
    match (pattern, dirs::home_dir()) {
        ("~", Some(h)) => h.display().to_string(),
        (p, Some(h)) if p.starts_with("~/") => format!("{}{}", h.display(), &p[1..]),
        (p, _) => p.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_is_all_defaults() {
        assert_eq!(Config::from_toml("").unwrap(), Config::default());
    }

    #[test]
    fn defaults_match_spec() {
        let c = Config::default();
        assert_eq!(c.max_depth, 3);
        assert_eq!(c.stale_days, 21);
        assert_eq!(c.refresh_seconds, 10);
        assert_eq!(c.fetch_interval_minutes, 0);
        assert_eq!(c.fetch_concurrency, 4);
        assert_eq!(c.default_sort, SortKey::Activity);
    }

    #[test]
    fn full_spec_example_parses() {
        let c = Config::from_toml(
            r#"
roots = ["~/dev", "~/work"]
max_depth = 3
ignore = ["**/archive/**"]
stale_days = 21
refresh_seconds = 10
fetch_interval_minutes = 0
fetch_concurrency = 4
editor = "code {path}"
default_sort = "activity"   # activity | status | name
"#,
        )
        .unwrap();
        assert_eq!(c.roots, vec!["~/dev", "~/work"]);
        assert_eq!(c.ignore, vec!["**/archive/**"]);
    }

    #[test]
    fn partial_file_keeps_other_defaults() {
        let c = Config::from_toml("stale_days = 7\ndefault_sort = \"name\"").unwrap();
        assert_eq!(c.stale_days, 7);
        assert_eq!(c.default_sort, SortKey::Name);
        assert_eq!(c.max_depth, 3);
    }

    #[test]
    fn unknown_key_and_bad_value_are_errors() {
        assert!(Config::from_toml("stale_dayz = 7").is_err());
        assert!(Config::from_toml("default_sort = \"size\"").is_err());
    }

    #[test]
    fn load_explicit_file_and_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("c.toml");
        std::fs::write(&p, "max_depth = 5").unwrap();
        assert_eq!(Config::load(Some(&p)).unwrap().max_depth, 5);
        // --config 로 준 파일이 없으면 에러
        assert!(Config::load(Some(&dir.path().join("nope.toml"))).is_err());
    }

    #[test]
    fn tilde_expansion() {
        let home = Path::new("/Users/me");
        assert_eq!(expand_tilde_with(Path::new("~"), home), home);
        assert_eq!(
            expand_tilde_with(Path::new("~/dev"), home),
            Path::new("/Users/me/dev")
        );
        assert_eq!(
            expand_tilde_with(Path::new("/abs/~/x"), home),
            Path::new("/abs/~/x")
        );
        assert_eq!(
            expand_tilde_with(Path::new("~other/x"), home),
            Path::new("~other/x")
        );
        assert_eq!(expand_tilde_str("**/archive/**"), "**/archive/**");
        assert!(!expand_tilde_str("~/x/**").starts_with('~'));
    }

    #[test]
    fn roots_priority() {
        let mut c = Config::default();
        assert_eq!(c.resolve_roots(&[]), vec![PathBuf::from(".")]);
        c.roots = vec!["/a".into()];
        assert_eq!(c.resolve_roots(&[]), vec![PathBuf::from("/a")]);
        assert_eq!(
            c.resolve_roots(&[PathBuf::from("/b")]),
            vec![PathBuf::from("/b")]
        );
    }
}
