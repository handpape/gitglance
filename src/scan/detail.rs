//! 임시 스텁 — 실제 구현은 stage3-detail-data 브랜치. 병합할 때 그쪽 파일로 바꾼다.

use std::path::Path;

use super::repo::{RepoInfo, UnixTime};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLineKind {
    Meta,
    Hunk,
    Context,
    Add,
    Del,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
    pub text: String,
}

pub fn fill_detail(_info: &mut RepoInfo, _now: UnixTime) -> anyhow::Result<()> {
    Ok(())
}

pub fn file_diff(_repo_path: &Path, _file: &str, _staged: bool) -> anyhow::Result<Vec<DiffLine>> {
    Ok(Vec::new())
}

pub fn toggle_stage(_repo_path: &Path, _file: &str, _currently_staged: bool) -> anyhow::Result<()> {
    anyhow::bail!("toggle_stage not implemented yet")
}
