//! 루트 폴더에서 저장소 찾기 (SPEC 2장) + 병렬 수집.

// 타입은 1·2단계가 같이 쓰는데 아직 연결 전이라 임시로 허용. 2단계 통합 때 지운다.
#![allow(dead_code)]

pub mod repo;
pub mod status;

#[cfg(test)]
mod tests;

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    sync::Mutex,
};

use anyhow::{Context, Result};
use globset::{Glob, GlobSet, GlobSetBuilder};

use crate::config::expand_tilde_str;
use repo::RepoInfo;

/// 항상 건너뛰는 폴더 이름.
pub const SKIP_DIRS: &[&str] = &["node_modules", "target", ".venv", "build", "dist"];

/// 저장소 탐색 옵션.
#[derive(Debug, Clone)]
pub struct DiscoverOptions {
    /// 루트를 0 으로 센 깊이. 이 깊이의 폴더까지 저장소인지 본다.
    pub max_depth: usize,
    /// 설정 `ignore` glob (`~` 허용)
    pub ignore: Vec<String>,
}

/// 루트들 아래의 저장소 경로 목록 (루트 순서, 그 안에서는 이름순). 중복 제거.
/// 루트는 모두 존재하는 폴더여야 한다 (호출 쪽에서 확인 → 종료 코드 1).
pub fn discover(roots: &[PathBuf], opts: &DiscoverOptions) -> Result<Vec<PathBuf>> {
    let ignore = build_ignore(&opts.ignore)?;
    let mut found = Vec::new();
    for root in roots {
        let root = root
            .canonicalize()
            .with_context(|| format!("root folder not found: {}", root.display()))?;
        if !root.is_dir() {
            anyhow::bail!("root is not a folder: {}", root.display());
        }
        walk(&root, opts.max_depth, &ignore, &mut found);
    }
    let mut seen = std::collections::HashSet::new();
    found.retain(|p| seen.insert(p.clone()));
    Ok(found)
}

fn build_ignore(patterns: &[String]) -> Result<GlobSet> {
    let mut b = GlobSetBuilder::new();
    for p in patterns {
        let p = expand_tilde_str(p);
        b.add(Glob::new(&p).with_context(|| format!("invalid ignore pattern: {p}"))?);
    }
    Ok(b.build()?)
}

/// 폴더가 ignore 패턴에 걸리는지. `**/archive/**` 처럼 "안쪽"을 가리키는 패턴도
/// 폴더 자체에서 걸리도록 끝에 `/` 를 붙인 형태로도 맞춰 본다.
fn is_ignored(path: &Path, ignore: &GlobSet) -> bool {
    if ignore.is_empty() {
        return false;
    }
    ignore.is_match(path) || ignore.is_match(format!("{}/", path.display()))
}

fn walk(root: &Path, max_depth: usize, ignore: &GlobSet, found: &mut Vec<PathBuf>) {
    let mut it = walkdir::WalkDir::new(root)
        .max_depth(max_depth)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| {
            if !e.file_type().is_dir() {
                return false;
            }
            // 루트 자체는 이름으로 거르지 않는다 (예: `gitglance ~/proj/build`)
            if e.depth() > 0 {
                let name = e.file_name().to_string_lossy();
                if name == ".git" || SKIP_DIRS.contains(&name.as_ref()) {
                    return false;
                }
            }
            !is_ignored(e.path(), ignore)
        });
    while let Some(entry) = it.next() {
        // 권한 없는 폴더 등은 조용히 건너뛴다
        let Ok(entry) = entry else { continue };
        if is_repo_dir(entry.path()) {
            found.push(entry.path().to_path_buf());
            // 저장소 안으로는 내려가지 않는다 (submodule·중첩 worktree 제외)
            it.skip_current_dir();
        }
    }
}

/// `.git` 폴더 또는 파일(worktree·submodule)이 있거나, bare 저장소 모양인지.
pub fn is_repo_dir(dir: &Path) -> bool {
    dir.join(".git").exists() || is_bare_repo_dir(dir)
}

/// bare 저장소: `HEAD` 파일 + `objects/`·`refs/` 폴더.
fn is_bare_repo_dir(dir: &Path) -> bool {
    dir.join("HEAD").is_file() && dir.join("objects").is_dir() && dir.join("refs").is_dir()
}

/// 표시용: 홈 디렉터리 앞부분을 `~` 로 줄인다.
pub fn display_path(path: &Path) -> String {
    match dirs::home_dir() {
        Some(home) => shorten_home(path, &home),
        None => path.display().to_string(),
    }
}

fn shorten_home(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// 저장소들을 병렬로 수집. 결과 순서는 `paths` 순서와 같다.
/// 한 저장소에서 패닉이 나도 그 항목만 `error` 로 채운다.
pub fn scan_all(paths: &[PathBuf]) -> Vec<RepoInfo> {
    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(paths.len())
        .max(1);
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<RepoInfo>>> = Mutex::new(vec![None; paths.len()]);

    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(path) = paths.get(i) else { break };
                let info = std::panic::catch_unwind(|| repo::collect(path))
                    .unwrap_or_else(|_| repo::error_info(path, "panic while reading repository"));
                results.lock().unwrap_or_else(|e| e.into_inner())[i] = Some(info);
            });
        }
    });

    results
        .into_inner()
        .unwrap_or_else(|e| e.into_inner())
        .into_iter()
        .zip(paths)
        .map(|(r, p)| r.unwrap_or_else(|| repo::error_info(p, "not scanned")))
        .collect()
}

#[cfg(test)]
mod path_tests {
    use super::*;

    #[test]
    fn shorten_home_paths() {
        let home = Path::new("/Users/me");
        assert_eq!(shorten_home(Path::new("/Users/me/dev/x"), home), "~/dev/x");
        assert_eq!(shorten_home(Path::new("/Users/me"), home), "~");
        assert_eq!(
            shorten_home(Path::new("/Users/meow/x"), home),
            "/Users/meow/x"
        );
        assert_eq!(shorten_home(Path::new("/tmp/x"), home), "/tmp/x");
    }

    #[test]
    fn ignore_glob_matches_dir_itself() {
        let set = build_ignore(&["**/archive/**".into()]).unwrap();
        assert!(is_ignored(Path::new("/a/archive"), &set));
        assert!(is_ignored(Path::new("/a/archive/x"), &set));
        assert!(!is_ignored(Path::new("/a/archived"), &set));
    }
}
