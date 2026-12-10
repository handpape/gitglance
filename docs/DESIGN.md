# gitglance 화면 명세

시안(캔버스): https://claude.ai/artifact/GPjSTuk3yRxhvA12mj9RJ2
— 1 대시보드 / 2 저장소 상세 / 3 일괄 push 확인. 이 문서는 시안을 Ratatui 구현 단위로 옮긴 것이다.

기준 터미널 크기는 **160×40**. 최소 **100×28**에서도 깨지지 않아야 한다 (아래 "좁은 화면" 참고).

## 1. 팔레트 (`ui/theme.rs`)

배경은 터미널 기본 배경을 쓴다 (`Color::Reset`). 아래 색은 전경·강조용 `Color::Rgb`.

| 이름 | hex | 용도 |
|---|---|---|
| `BG` | `#0E1116` | 패널 제목 뒤 배경, 반전 글자색 (터미널 배경과 맞추는 용도) |
| `SURFACE_SEL` | `#1C2733` | 선택된 행 배경 |
| `BORDER` | `#2B3340` | 비활성 패널 테두리, 표 헤더 구분선 |
| `ACCENT` | `#4FC3C0` | 활성 패널 테두리·제목, 선택 마커 `▶`, 앱 이름 배지 배경, 활성 탭 |
| `TEXT` | `#D3DAE3` | 기본 글자 |
| `TEXT_STRONG` | `#FFFFFF` | 상세 화면의 저장소 이름 |
| `DIM` | `#7D8796` | 보조 글자, 키 힌트, 표 헤더 |
| `FAINT` | `#4E5664` | 값 없음 `·`, 로그 시각, 줄 번호 |
| `BRANCH` | `#C49BEA` | 브랜치 이름, stash |
| `DIRTY` | `#E6C26B` | dirty 상태, 변경 수, 커밋 해시 |
| `UNPUSHED` | `#F2995E` | unpushed, `⊘ no up`, stale의 LAST 칸, push 팝업 테두리 |
| `BEHIND` | `#6CB6FF` | behind, diff hunk 헤더 |
| `CLEAN` | `#8BD17C` | clean, diff 추가 줄, 성공 로그 |
| `DELETE` | `#F07178` | diff 삭제 줄, 에러 로그 |
| `ADD_BG` | `#14241A` | diff 추가 줄 배경 |
| `DEL_BG` | `#2A1519` | diff 삭제 줄 배경 |

색만으로 구분하지 않는다. 모든 상태에 기호를 붙인다: `✎ dirty`, `↑ unpushed`, `↓ behind`, `✓ clean`, `◌ idle`, `‼ conflict`, `! error`.
`NO_COLOR` 환경변수가 있으면 색을 끄고 기호만 쓴다.

## 2. 공통 요소 (`ui/widgets.rs`)

### 패널 (Block)
- `Block::bordered().border_type(BorderType::Rounded)`
- 제목은 왼쪽 위 `" Repositories "` (앞뒤 공백 1칸), 굵게. 보조 제목은 `title_top(Line::from(..).right_aligned())`로 오른쪽 위 (예: `sort: last activity ▾`).
- **포커스된 패널**: 테두리·제목 `ACCENT`. 나머지: 테두리 `BORDER`, 제목 `TEXT`.
- 팝업: 테두리·제목 `UNPUSHED`(위험 작업) 또는 `ACCENT`(일반).

### 헤더 줄 (1줄)
```
 gitglance  ~/dev  14 repos · scanned 2s ago · auto-fetch 5m            [1 All 14] 2 Dirty 4  3 Unpushed 4  4 Stale 4
```
- `gitglance`: 글자 `BG`, 배경 `ACCENT`, 굵게, 앞뒤 공백 1칸 (배지)
- 루트 경로 `TEXT`, 나머지 `DIM`
- 탭: 활성 탭은 배경 `ACCENT` + 글자 `BG`, 비활성은 `TEXT`. 탭 사이 2칸.

### 키 힌트 바 (맨 아래 1줄)
- 키는 배지(글자 `BG`, 배경 `DIM`, 앞뒤 공백 1칸), 설명은 `DIM`. 항목 사이 2칸.
- 화면마다 다른 목록 (아래 각 화면 참고). 폭이 모자라면 뒤에서부터 생략하고 마지막에 `? help`는 항상 남긴다.

### Sparkline 문자열
14일 커밋 수 → `▁▂▃▄▅▆▇█` 중 하나씩. `index = min(7, count * 2)`. 색 `ACCENT`. (Ratatui `Sparkline` 위젯 대신 문자열로 그려도 된다 — 한 줄에 라벨과 같이 쓰기 위해.)

## 3. 화면 1 — 대시보드

```
┌ 헤더 (1줄) ───────────────────────────────────────────────────────────────┐
│ ╭ Repositories ──────────────── sort ▾ ╮ ╭ Details ──────────────────────╮ │
│ │ 표 (남은 높이)                          │ │ 선택된 저장소 정보             │ │
│ ╰─────────────────────────────────────╯ │                               │ │
│ ╭ Log ────────────────────────────────╮ │                               │ │
│ │ 4줄                                  │ │                               │ │
│ ╰─────────────────────────────────────╯ ╰───────────────────────────────╯ │
└ 키 힌트 (1줄) ─────────────────────────────────────────────────────────────┘
```

레이아웃:
- 세로: `[Length(1) 헤더, Length(1) 여백, Fill(1) 본문, Length(1) 키 힌트]`
- 본문 가로: `[Fill(7) 왼쪽, Length(1), Fill(4) Details]` (≈ 1.75 : 1)
- 왼쪽 세로: `[Fill(1) Repositories, Length(6) Log]`

### Repositories 표 (`Table`)
| 칸 | 폭 | 내용 / 색 |
|---|---|---|
| (마커) | 2 | 선택 행에 `▶` (`ACCENT`) |
| REPO | 24 | 이름. 선택 행은 굵게. 넘치면 `…` |
| BRANCH | 18 | `BRANCH`. 원격 없음이면 뒤에 ` (local)` `DIM` |
| CHANGES | 10 | `~3 ?1` (`DIRTY`), 없으면 `·` (`FAINT`). 충돌은 `!2` |
| ↑ / ↓ | 11 | `↑2 ↓0` — ahead>0이면 `UNPUSHED`, behind만 있으면 `BEHIND`. upstream 없음 `⊘ no up` (`UNPUSHED`). 둘 다 0이면 `·` |
| STASH | 6 | `≡1` (`BRANCH`), 없으면 `·` |
| WT | 4 | linked worktree 개수 `⎇2` (`BRANCH`). 하나라도 주의(SPEC 4장 worktree 주의)면 `⎇2!` (`UNPUSHED`). 없으면 `·` |
| LAST | 6 | `12m`, `5h`, `3d`, `5w` — stale이면 `UNPUSHED`, 아니면 `TEXT` |
| STATUS | Fill | 4장 상태표의 표시 문자열과 색 |

- 헤더 행 `DIM`, 아래 테두리 대신 헤더 다음에 `BORDER` 색 구분선 (`Table::header(...).bottom_margin(0)` + 별도 1줄이 어려우면 헤더 스타일 underline으로 대체 가능)
- 행 높이 1, 선택 행 배경 `SURFACE_SEL` (`row_highlight_style`), `highlight_symbol` 대신 마커 칸 사용
- 목록이 길면 `TableState`로 스크롤, 오른쪽 테두리에 `Scrollbar`
- 필터 결과가 비면 표 안에 `No repositories match this filter.` (`DIM`)

### Details 패널 (선택된 저장소)
```
keybar                                    ← 굵게, TEXT_STRONG
~/dev/keybar                              ← DIM

branch    main                            ← 라벨 DIM(폭 10), 값 BRANCH
upstream  origin/main  ↑2 ↓0              ← upstream 없으면 "⊘ none — never pushed" UNPUSHED
last      feat: touch id unlock
14d       ▁▂▁▃▅▁▁▂▇▃▁▅█▇                  ← ACCENT

Changes (4)                               ← DIM, 아래 BORDER 구분선
M   src/vault.rs                          ← 코드 DIRTY, 새 파일 ?? 는 DIM
...                                       ← 없으면 "✓ working tree clean" CLEAN

Not pushed (2)
a3f9c21  feat: touch id unlock        3h  ← 해시 DIRTY, 시간 DIM
...                                       ← 없으면 "nothing to push" DIM

Stash
1 stash entry — press z to view           ← BRANCH, 없으면 "empty" DIM

Worktrees (2)                             ← linked worktree 가 있을 때만 이 섹션을 그린다
feat/touch-id     ~2 ↑1   ../keybar-touchid      ← 브랜치 BRANCH, 변경 DIRTY, ↑ UNPUSHED, 경로 DIM
fix/menu-flicker  ! missing  ~/dev/keybar/.cla…  ← missing UNPUSHED, 깨끗하면 ✓ CLEAN. 폴더가 없어도 브랜치는 .git/worktrees/<name>/HEAD 에서
1 worktree folder is gone — prune with git  ← missing 이 있을 때만, UNPUSHED
```
- worktree 경로는 원 저장소의 부모 폴더 기준이면 `../이름`, 그 밖이면 `~` 줄인 경로. 넘치면 뒤에서 `…`.
각 섹션은 높이가 모자라면 마지막 줄을 `… N more`로 줄인다.

### Log 패널
`HH:MM:SS`(`FAINT`) + 2칸 + 저장소 이름 + 메시지. 성공 `CLEAN`, 경고 `UNPUSHED`, 원격 새 커밋 `BEHIND`, 에러 `DELETE`.

### 키 (대시보드)
`↑↓/jk` move · `⏎` open · `f` fetch all · `P` push unpushed · `F` pull behind · `o` open in editor · `/` filter · `1-4` tabs · `s` sort · `?` help · `q` quit
(힌트 바에 안 보여도 동작: `r` rescan, `t` shell, `g` lazygit, `y` copy path, `g g`/`G` 처음/끝)

### `/` 이름 필터
키 힌트 줄이 입력 줄로 바뀐다: `/ chin▏` — 입력할 때마다 REPO 이름 부분일치로 걸러짐(대소문자 무시). `⏎` 확정, `esc` 취소. 확정된 필터는 헤더에 `filter: chin ×`로 표시.

## 4. 화면 2 — 저장소 상세 (`⏎`)

```
헤더: [gitglance] › keybar  main  ↑2  ↓0 · origin/main              ✎ 4 changes  ≡ 1 stash
탭:   [1 Changes]  2 Branches  3 Commits  4 Stash  5 Worktrees
본문: ┌ 왼쪽 열 (폭 40) ─────┐ ┌ Diff · src/vault.rs ───────── +4 −1 ┐
      │ Unstaged 3          │ │ diff (스크롤)                        │
      │ Staged 1            │ │                                      │
      │ Branches            │ │                                      │
      └─────────────────────┘ └──────────────────────────────────────┘
아래: ┌ Not pushed 2 (높이 6) ─────────────────────────────────────────┐
키 힌트
```

- 레이아웃 세로: `[Length(1) 헤더, Length(1) 탭, Fill(1) 본문, Length(6) Not pushed, Length(1) 키]`
- 본문 가로: `[Length(40), Length(1), Fill(1)]`
- 왼쪽 열 세로: `[Length(n+2) Unstaged, Length(m+2) Staged, Fill(1) Branches]`
- 탭은 `Tabs` 위젯. 활성 탭 `ACCENT` 굵게 + 배경 `SURFACE_SEL`. 1단계 구현은 **Changes 탭만** 동작하고 나머지 탭은 해당 목록을 크게 보여주는 단순 화면이면 된다.
- 파일 행: `M  src/vault.rs            +4 -1` — 코드(staged는 `CLEAN`, unstaged는 `DIRTY`, untracked `?` `DIM`), +수 `CLEAN`, -수 `DELETE`. 선택 행 `▶` + `SURFACE_SEL`.
- Branches: `* main ↑2`, `feat/touch-id ⊘ no up`, `fix/menu-flicker merged` (`CLEAN`). 마지막 줄 `N merged branch can be deleted` `DIM`.
- Diff: 선택 파일의 diff. hunk 헤더 `BEHIND` + 배경 살짝, 삭제 줄 `DELETE` on `DEL_BG`, 추가 줄 `CLEAN` on `ADD_BG`, 문맥 줄 `DIM`. 줄 번호 4칸. 문법 강조는 하지 않는다.
- 패널 포커스는 `⇥`로 순환: Unstaged → Staged → Branches → Diff.
- Worktrees 탭 (`5`): 메인 작업 트리 + linked worktree 전체를 표로.
  ```
  ╭ Worktrees 3 ─────────────────────────────────────────────────────────────╮
  │   BRANCH            CHANGES  ↑ / ↓   PATH                          STATE │
  │   * main            ~3 ?1    ↑2      ~/dev/keybar                  main  │
  │ ▶ feat/touch-id     ~2       ↑1      ~/dev/keybar-touchid          ✎ dirty│
  │   fix/menu-flicker  ·        ·       ~/dev/keybar/.claude/wor…     ! gone │
  │                                                                           │
  │   1 worktree folder is gone — run git worktree prune to clean up          │
  ╰───────────────────────────────────────────────────────────────────────────╯
  ```
  - 칸 색은 대시보드 표와 같음. STATE: 메인 `main` `DIM`, 폴더 없음 `! gone` `UNPUSHED`, 잠김 `locked` `DIM`(다른 상태 뒤에 붙음), 변경 있음 `✎ dirty` `DIRTY`, ahead 만 `↑ unpushed` `UNPUSHED`, 그 외 `✓ clean` `CLEAN`.
  - 선택 행 `▶` + `SURFACE_SEL`. 이 탭에서 `o`·`t`·`g`·`y` 는 선택한 worktree 경로 대상.
  - linked worktree 가 없으면 메인 한 줄 + `No linked worktrees.` `DIM`.
- Not pushed: `a3f9c21  feat: touch id unlock      3 files · 3h ago`, 마지막 줄 경고 `2 commits waiting 3h+ · press p to push to origin/main` (`UNPUSHED`, 3시간 이상일 때만).

키: `⇥` switch panel · `space` stage/unstage · `x` discard · `c` commit · `p` push · `d` delete merged · `g` open lazygit · `esc` back
(`x` 는 Unstaged 패널에서만 동작)

### `x` 변경 버리기 확인 팝업
기존 확인 팝업(위험 테두리 `UNPUSHED`) 재사용. 제목 ` Discard changes `, 버튼 `Discard`.
```
src/ui/menu.rs   +12 −7 will be discarded            ← 추적 파일 (줄 수 모르면 "changes will be discarded")
notes.md   untracked — the file will be removed       ← untracked
The current file goes to the Trash — restore it from Finder.
Staged changes are kept.                              ← 추적 파일이고 staged 부분이 있을 때만
```

## 5. 화면 3 — 일괄 push 확인 (`P`)

- 대시보드 위에 중앙 팝업 (`Clear` 위젯 후 그림). 폭 72칸, 높이는 내용에 맞춤. 뒤 화면은 `DIM`으로 다시 그려 흐리게(가능하면 `Modifier::DIM`).
- 테두리·제목 `UNPUSHED`: ` Push unpushed commits `
- 본문:
```
4 repos have commits that only exist on this Mac.              ← DIM

[x] keybar               main → origin/main          ↑2 commits
[x] hanzi-deckbuilder    dev → origin/dev            ↑4 commits
[ ] trikey               feat/triple-tap → new        ⊘ set up
[ ] korean-pronunciation ui-rework → new              ⊘ set up
─────────────────────────────────────────────────────────────────
! keybar and hanzi-deckbuilder also have uncommitted changes.  ← DIRTY
  Only committed work is pushed — the changes stay local.      ← DIM
  New branches are pushed with git push -u origin <branch>.

                                   esc  Cancel    ⏎  Push 2 repos
```
- `[x]` `CLEAN`, `[ ]` `DIM`. 선택 행 배경 `SURFACE_SEL`. 브랜치 `BRANCH`, 수치 `UNPUSHED`.
- 경고 블록은 선택된 저장소 중 dirty가 있을 때만.
- 버튼: Cancel은 테두리만, Push는 배경 `UNPUSHED` 글자 `BG` 굵게. 버튼 라벨의 숫자는 선택 수에 따라 바뀜. 0개면 Push 버튼 `DIM`.
- 진행 중: 각 행 오른쪽이 `⠋ pushing…` 스피너 → `✓ pushed` / `✗ <에러 첫 줄>`로 바뀌고, 모두 끝나면 버튼이 `⏎ Close`.
- 키: `↑↓` 이동 · `space` toggle · `a` select all · `⏎` push · `esc` cancel

### 일괄 pull 팝업 (`F`)
화면 3과 같은 틀. 다른 점만:
- 테두리·제목 `BEHIND`: ` Pull behind repos `
- 첫 줄 `3 repos are behind their upstream (as of last fetch).` `DIM`
- 행: `[x] vocab-answer-extractor  main ← origin/main          ↓3 commits` (수치 `BEHIND`). 갈라진 저장소는 오른쪽 `↓3 ↑1 diverged` (`UNPUSHED`), 기본 해제.
- 경고(선택된 것 중 dirty 가 있을 때): `! <이름> also has uncommitted changes.` `DIRTY` + `  Pull stops if they would be overwritten.` `DIM`
- 고정 안내: `  Runs git pull --ff-only — never merges or rebases.` `DIM`
- 버튼 `⏎  Pull N repos` (배경 `BEHIND`), 진행 `⠋ pulling…` → `✓ pulled` / `✗ <에러>`.
- 대상이 없으면 팝업 대신 Log: `nothing to pull — press f to fetch first`.

## 6. 도움말 (`?`)

중앙 팝업(`ACCENT` 테두리)에 화면별 키 목록 전체. 아무 키나 누르면 닫힘.

## 7. 좁은 화면

- 폭 < 140: Details 패널 숨김 (`⏎`로 상세 화면 이동은 그대로). 표가 전체 폭 사용.
- 폭 < 110: STASH·WT 칸 숨김, BRANCH 폭 14.
- 높이 < 30: Log 패널 숨김.
- 폭 < 80 또는 높이 < 20: 가운데에 `Terminal too small (need 80×20)`만 표시.

## 8. 예시 데이터 (`--demo`와 스냅샷 테스트에 사용)

| name | branch | mod | untracked | ahead | behind | upstream | stash | last | last commit |
|---|---|---|---|---|---|---|---|---|---|
| keybar | main | 3 | 1 | 2 | 0 | 있음 | 1 | 12m | feat: touch id unlock |
| trikey | feat/triple-tap | 5 | 0 | 0 | 0 | **없음** | 0 | 1h | wip: detect 3x keydown window |
| daily-chinese | main | 2 | 0 | 0 | 0 | 있음 | 0 | 5h | fix: pinyin tone marks |
| hanzi-deckbuilder | dev | 1 | 0 | 4 | 0 | 있음 | 0 | 1d | feat: radical combo cards |
| economy-web-game | main | 0 | 0 | 0 | 0 | 있음 | 0 | 1d | feat: market price ticks |
| vocab-answer-extractor | main | 0 | 0 | 0 | 3 | 있음 | 0 | 2d | feat: batch OCR |
| team-tasks | main | 0 | 0 | 0 | 0 | 있음 | 2 | 3d | fix: due date sort |
| idea-inbox | main | 0 | 0 | 0 | 0 | 있음 | 0 | 6d | feat: quick capture hotkey |
| korean-pronunciation | ui-rework | 0 | 0 | 0 | 0 | **없음** | 0 | 9d | ui: waveform view |
| project-launcher | main | 0 | 0 | 0 | 0 | 있음 | 0 | 12d | feat: resume card |
| spider-notify | main | 0 | 0 | 0 | 0 | 있음 | 0 | 24d | anim: web drop |
| desktop-cat | main | 1 | 2 | 0 | 0 | 있음 | 0 | 31d | sprite: walk cycle |
| juju_store | main | 0 | 0 | 0 | 1 | 있음 | 0 | 40d | db: seed products |
| dotfiles | main | 0 | 0 | 0 | 0 | 있음 | 0 | 58d | zsh: aliases |

worktree (WT 칸·Worktrees 탭 확인용): keybar 에 `feat/touch-id` → `~/dev/keybar-touchid` (mod 2, ahead 1, upstream 없음)와 `fix/menu-flicker` → `~/dev/keybar/.claude/worktrees/menu-fix` (폴더 없음), team-tasks 에 `release` → `~/dev/team-tasks-release` (깨끗함, upstream 있음).

keybar 상세(화면 2)의 파일·커밋·diff 내용은 시안과 같게: unstaged `src/vault.rs +4 -1`, `src/ui/menu.rs +12 -7`, `notes.md (new)`, staged `Cargo.toml +1 -0`, 커밋 `a3f9c21 feat: touch id unlock`, `91be0d4 refactor: split vault module`.
