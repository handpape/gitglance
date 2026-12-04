//! 색 상수 — DESIGN.md 1장 팔레트. 다른 파일에서 hex 를 하드코딩하지 않는다.

use ratatui::style::Color;

use crate::{app::LogKind, scan::status::Status};

/// 패널 제목 뒤 배경, 반전 글자색
pub const BG: Color = Color::Rgb(0x0E, 0x11, 0x16);
/// 선택된 행 배경
pub const SURFACE_SEL: Color = Color::Rgb(0x1C, 0x27, 0x33);
/// 비활성 패널 테두리, 표 헤더 구분선
pub const BORDER: Color = Color::Rgb(0x2B, 0x33, 0x40);
/// 활성 패널 테두리·제목, 선택 마커, 앱 이름 배지, 활성 탭
pub const ACCENT: Color = Color::Rgb(0x4F, 0xC3, 0xC0);
/// 기본 글자
pub const TEXT: Color = Color::Rgb(0xD3, 0xDA, 0xE3);
/// 상세 화면의 저장소 이름
pub const TEXT_STRONG: Color = Color::Rgb(0xFF, 0xFF, 0xFF);
/// 보조 글자, 키 힌트, 표 헤더
pub const DIM: Color = Color::Rgb(0x7D, 0x87, 0x96);
/// 값 없음 `·`, 로그 시각, 줄 번호
pub const FAINT: Color = Color::Rgb(0x4E, 0x56, 0x64);
/// 브랜치 이름, stash
pub const BRANCH: Color = Color::Rgb(0xC4, 0x9B, 0xEA);
/// dirty 상태, 변경 수, 커밋 해시
pub const DIRTY: Color = Color::Rgb(0xE6, 0xC2, 0x6B);
/// unpushed, `⊘ no up`, stale 의 LAST 칸, push 팝업 테두리
pub const UNPUSHED: Color = Color::Rgb(0xF2, 0x99, 0x5E);
/// behind, diff hunk 헤더
pub const BEHIND: Color = Color::Rgb(0x6C, 0xB6, 0xFF);
/// clean, diff 추가 줄, 성공 로그
pub const CLEAN: Color = Color::Rgb(0x8B, 0xD1, 0x7C);
/// diff 삭제 줄, 에러 로그
pub const DELETE: Color = Color::Rgb(0xF0, 0x71, 0x78);
/// diff 추가 줄 배경
pub const ADD_BG: Color = Color::Rgb(0x14, 0x24, 0x1A);
/// diff 삭제 줄 배경
pub const DEL_BG: Color = Color::Rgb(0x2A, 0x15, 0x19);
/// diff hunk 헤더 배경 (시안 Detail.dc.html)
pub const HUNK_BG: Color = Color::Rgb(0x12, 0x1A, 0x24);
/// diff 추가 줄 번호 (시안)
pub const ADD_GUTTER: Color = Color::Rgb(0x3F, 0x6B, 0x45);
/// diff 삭제 줄 번호 (시안)
pub const DEL_GUTTER: Color = Color::Rgb(0x7A, 0x3A, 0x44);

/// STATUS 칸 색
pub fn status_color(status: Status) -> Color {
    match status {
        Status::Error | Status::Conflict => DELETE,
        Status::Dirty => DIRTY,
        Status::Unpushed => UNPUSHED,
        Status::Behind => BEHIND,
        Status::Idle => DIM,
        Status::Clean => CLEAN,
    }
}

/// Log 메시지 색
pub fn log_color(kind: LogKind) -> Color {
    match kind {
        LogKind::Info => DIM,
        LogKind::Success => CLEAN,
        LogKind::Warning => UNPUSHED,
        LogKind::Remote => BEHIND,
        LogKind::Error => DELETE,
    }
}
