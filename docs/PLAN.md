# gitglance 작업 계획

한 번에 한 단계씩. 각 단계 끝에 `cargo fmt && cargo clippy -- -D warnings && cargo test` 통과 후 멈추고 보고한다.
완료한 단계는 체크하고, 결정한 사항이나 명세에서 벗어난 점은 아래 "결정 기록"에 한 줄씩 남긴다.

## 0단계 — 뼈대
- [x] `cargo new gitglance`, 의존성 추가 (`cargo add`): ratatui, crossterm, git2, clap(derive), serde(derive), toml, dirs, anyhow / dev: tempfile, insta
- [x] CLAUDE.md의 모듈 구조대로 빈 파일 생성
- [x] 터미널 초기화·복구 + 패닉 훅, `q`로 종료되는 빈 화면
- [x] `ui/theme.rs`에 DESIGN.md 팔레트 상수

완료 조건: `cargo run` → 빈 화면, `q`로 종료 후 터미널 정상. 패닉을 일부러 내도 터미널 복구됨.

## 1단계 — 데모 데이터로 대시보드 화면
- [x] `RepoInfo`, `Status` 타입 정의 (SPEC 3·4장)
- [x] 상태 판정 함수 `status(&RepoInfo) -> Status`, `is_stale(...)` + 단위 테스트 (경계값 포함: 정확히 21일, upstream 없음 + 원격 없음 등)
- [x] `--demo` 데이터 (DESIGN 8장 14개)
- [x] 화면 1 전체: 헤더, 탭, 표, Details, Log, 키 힌트
- [x] `↑↓ j k`, `1-4` 탭, `s` 정렬, `/` 이름 필터
- [x] `TestBackend(160, 40)` 스냅샷 테스트: 기본 화면, Dirty 탭, 필터 입력 중

완료 조건: `cargo run -- --demo`가 시안 1번과 같은 구성·색으로 보인다. 스냅샷 승인됨.

## 2단계 — 실제 저장소 스캔
- [x] `config.rs`: 기본값 + toml 로드, `~` 확장
- [x] `scan/mod.rs`: 루트 탐색 (깊이, 제외 폴더, 저장소 안으로 안 내려감)
- [x] `scan/repo.rs`: git2로 RepoInfo 수집 (diff 줄 수·activity_14d는 제외해도 됨)
- [x] `worker.rs`: 병렬 스캔, 결과를 채널로 하나씩 → 화면에 점진 표시, `scanning… n/N`
- [x] `r` 재스캔, `refresh_seconds` 주기 재스캔
- [x] `--json` 출력
- [x] 통합 테스트 (`tempfile`로 저장소 만들기): clean / 수정 파일 / untracked / bare 원격에 push 후 ahead·behind / upstream 없는 브랜치 / stash / 원격 없음

완료 조건: `cargo run -- ~/dev`가 실제 저장소를 1초 안팎으로 채운다. 저장소 하나가 깨져 있어도 그 행만 `! error`.

## 3단계 — 상세 화면
- [x] `⏎`로 화면 2, `esc`로 복귀
- [x] 선택 저장소에 대해 staged/unstaged 파일 + 줄 수, 브랜치(병합 여부), 미push 커밋, activity_14d 계산 (worker에서)
- [x] diff 표시 + 스크롤, `⇥` 패널 포커스
- [x] `space` stage/unstage
- [x] 스냅샷 테스트 (데모 keybar)

## 4단계 — 네트워크·쓰기 작업
- [x] `git_cli.rs`: fetch/push subprocess, 타임아웃(60초), stderr 수집, 환경변수 `GIT_TERMINAL_PROMPT=0` (인증 프롬프트로 멈추지 않게)
- [x] `f` fetch all (동시성 제한), Log 기록, 끝나면 재스캔
- [x] 상세 화면 `p` push (확인 팝업)
- [x] `P` 일괄 push 팝업 (화면 3), 진행 표시
- [x] `d` 병합된 브랜치 삭제 (확인 팝업)
- [x] 자동 fetch (`fetch_interval_minutes`)
- [x] 테스트: 로컬 bare 원격을 대상으로 push/fetch

## 5단계 — 외부 도구 연동·마무리
- [x] `o` 에디터, `t` 셸, `g` lazygit (TUI 잠시 내렸다 복귀), `y` 경로 복사
- [x] `?` 도움말 팝업
- [x] 좁은 화면 규칙 (DESIGN 7장) + 스냅샷 (100×28, 79×20)
- [x] `NO_COLOR` 지원
- [x] README.md: 설치(`cargo install --path .`), 설정 예시, 키 목록, 스크린샷 자리

## 6단계 — 선택
- [x] 파일 감시(`notify`)로 변경 즉시 반영, 주기 재스캔 대체
- [x] `c` 커밋 메시지 입력 팝업
- [x] Branches / Commits / Stash 탭 완성
- [ ] Homebrew tap 배포

## 7단계 — 변경 버리기 · 일괄 pull · --check
- [x] `x` (상세 Unstaged) 선택 파일 변경 버리기: 확인 팝업 → 휴지통으로 옮기고 추적 파일은 index 에서 되살림, 실행 직전 상태 재확인
- [x] `F` 일괄 pull 팝업 (`git pull --ff-only --no-rebase`), 진행 표시, Log
- [x] `--check`: 손봐야 할 저장소 목록 + 종료 코드 2
- [x] 테스트: 임시 저장소에서 discard(수정·삭제·untracked 파일·폴더·staged 유지·상태 바뀐 경우 거부), 로컬 bare 원격으로 ff pull 성공·갈라짐 실패, `--check` 출력·종료 코드
- [x] 도움말·README·DESIGN 키 목록 갱신

완료 조건: 임시 저장소에서 실제 TUI 로 `x` 가 파일을 휴지통으로 보내고 되살림, `F` 가 뒤처진 저장소를 fast-forward, `--check` 종료 코드가 상태대로.

## 8단계 — worktree 묶어 보기 (보기 전용)
- [x] `RepoInfo.worktrees` 수집 (git2 `worktrees()`, 각 worktree 의 브랜치·변경 수·ahead/behind·missing·locked)
- [x] 탐색: 원 저장소가 스캔 대상에 있는 linked worktree 는 별개 행에서 뺌 (submodule 은 그대로)
- [x] 대시보드 WT 칸 (`⎇N` / 주의 `⎇N!`), 좁은 화면에서 STASH 와 같이 숨김
- [x] Details 패널 Worktrees 섹션 (있을 때만)
- [x] 상세 화면 `5 Worktrees` 탭, 이 탭에서 `o`·`t`·`g`·`y` 는 선택한 worktree 대상
- [x] 데모 데이터 (DESIGN 8장), 스냅샷 갱신
- [x] 테스트: 임시 저장소에 worktree 추가 → 원 저장소에 묶임·변경 수·ahead, 폴더 지운 worktree 는 missing, submodule 은 안 묶임, 원 저장소가 스캔 밖이면 worktree 가 행으로 남음

완료 조건: 실제 TUI 에서 `.claude/worktrees/…` 를 가진 저장소의 WT 칸·Worktrees 탭이 `git worktree list` 와 맞는다. 쓰기 작업(prune·remove)은 다음 단계.

## 결정 기록
- (예) 2026-12-xx: diff 줄 수는 선택 저장소만 계산 — 30개 전체 계산 시 2.3초 걸려서.
- 2026-12-04: 폴더가 이미 있어서 `cargo new` 대신 `cargo init` 사용 (git 저장소도 같이 만들어짐). edition 은 기본값 2024 대신 CLAUDE.md 대로 2021.
- 2026-12-04: crossterm 은 `ratatui::crossterm` 재노출을 써서 버전 불일치를 피함 (직접 의존성도 0.29 로 같음). 터미널 초기화·패닉 훅은 `ratatui::init()`/`restore()` 사용.
- 2026-12-04: 패닉 복구 확인용으로 디버그 빌드에서만 `GITGLANCE_DEBUG_PANIC=1` 이면 첫 화면 뒤 일부러 패닉. 릴리스 빌드에선 무시됨.
- 2026-12-04: `ui/theme.rs` 에 임시 `#![allow(dead_code)]` — 1단계에서 팔레트를 다 쓰면 지운다.
- 2026-12-04: SPEC/DESIGN/PLAN.md 를 루트에서 CLAUDE.md 가 가리키는 `docs/` 로 옮김.
- 2026-12-04: 데모 데이터는 시안(Main.dc.html)의 파일 목록·커밋·14일 활동·Log 4줄까지 그대로 옮김 (`src/demo.rs`, 구조표에 없던 파일 추가). 시안 데이터로 계산하면 Dirty 탭은 4가 아니라 5 (desktop-cat 포함) — DESIGN 헤더 예시 숫자 대신 계산값을 씀.
- 2026-12-04: `status(&RepoInfo, stale: bool)` — Idle 판정에 stale 이 필요해서 인자로 받음. detached HEAD 는 upstream 없음을 unpushed 로 보지 않으려고 `RepoInfo.detached` 필드 추가.
- 2026-12-04: LAST 칸 경과 시간은 60일 미만이면 일(`58d`, 시안 기준), 그 뒤 주(`9w`), 1년 이상 `y`.
- 2026-12-04: `cargo-insta` 가 설치돼 있지 않아 스냅샷은 `INSTA_UPDATE=always cargo test` 로 쓰고 파일을 직접 검토해 승인. 스냅샷은 글자만 비교하므로 핵심 색은 `ui::tests::key_colors` 에서 따로 검사.
- 2026-12-04: 표 스크롤 offset 은 매 프레임 TableState 로 다시 계산 (App 은 선택 저장소 경로만 기억). 표시 폭 계산용으로 `unicode-width` 추가.
- 2026-12-04: (2단계) 탐색은 `walkdir` + `globset`. `ignore` glob 은 절대 경로에 맞추고, `**/archive/**` 가 폴더 자체도 거르도록 끝에 `/` 붙인 경로로도 맞춘다. 루트 자체는 이름(build 등)으로 거르지 않는다.
- 2026-12-04: (2단계) 바이너리 전용 크레이트라 `tests/` 대신 `src/scan/tests.rs` 모듈 테스트로 통합 테스트를 둠 (lib 분리는 안 함).
- 2026-12-04: (2단계) untracked 는 `git status` 처럼 untracked 폴더를 하나로 센다 (재귀 안 함 — 큰 폴더에서 느려서). rename 탐지도 끔 → 이름 바꾼 파일은 D + A 로 셈 (`git status` 보다 수가 약간 많을 수 있음).
- 2026-12-04: (2단계) 충돌 파일은 `modified` 에 안 넣고 `conflicted` 로만 센다. 상세 목록에선 충돌은 `U`, untracked 는 `??` 로 `unstaged` 에 넣는다.
- 2026-12-04: (2단계) `last_activity` 의 파일 mtime 은 작업 트리 전체가 아니라 변경·untracked 파일만 본다 (전체 순회는 비쌈). 커밋 없는 저장소는 mtime 만.
- 2026-12-04: (2단계) upstream 없는 브랜치의 `unpushed_commits` 는 어느 `refs/remotes/*` 에도 없는 커밋 (원격이 있고 detached 가 아닐 때만). 원격 없으면 빈 목록.
- 2026-12-04: (2단계) bare 저장소는 작업 트리가 없으니 파일 상태는 건너뛰고 브랜치·커밋만 읽는다.
- 2026-12-04: (2단계) 설정은 `deny_unknown_fields` (오타를 에러로). `--config PATH` 파일이 없으면 에러, 기본 경로에 없으면 기본값. `editor` 기본값은 예시대로 `code {path}`. 정렬 enum 은 `config::SortKey`.
- 2026-12-04: (2단계) `scan_all` 은 `available_parallelism` 개 스레드 + 작업 인덱스(atomic), 저장소별 `catch_unwind` 로 패닉도 그 항목만 error. 실측: `~/devbox` 62개 저장소 릴리스 빌드 0.65초 (디스크 캐시 없는 첫 실행 2.4초).
- 2026-12-04: (2단계) 스캔 코어는 서브세션 브랜치에서, worker·점진 표시는 메인에서 병렬로 만들고 병합. worker 는 `Scanner { discover, collect }` 클로저를 받아 테스트에서 가짜를 끼울 수 있게 함.
- 2026-12-04: (2단계) 주기 재스캔과 그 에러는 Log 에 남기지 않음 (10초마다 쌓이지 않게). 시작 스캔과 `r` 만 `scan  N repos (0.7s)` 와 저장소별 에러를 기록.
- 2026-12-04: (2단계) `auto-fetch Nm` 헤더 표시는 fetch 가 구현되는 4단계에서 켠다 (지금은 설정값이 있어도 숨김). 루트가 여러 개면 헤더에 `, ` 로 이어 표시.
- 2026-12-04: (2단계) 완료 확인: `~/devbox` 62개 저장소 TUI 스캔 0.7초, `.git/HEAD` 를 깨뜨린 임시 저장소는 그 행만 `! error`, 없는 루트는 종료 코드 1.
- 2026-12-04: (3단계) `space` stage/unstage 도 SPEC 5장 "모든 쓰기 작업은 확인 팝업" 에 따라 확인 팝업(`⏎`/`y` 확인, `esc`/`n` 취소)을 거친다. 같은 팝업을 4단계 push·브랜치 삭제에 재사용.
- 2026-12-04: (3단계) 시안 diff 의 hunk 배경·줄 번호 색은 DESIGN 팔레트에 없어서 `theme.rs` 에 `HUNK_BG`·`ADD_GUTTER`·`DEL_GUTTER` 로 추가 (값은 시안 그대로).
- 2026-12-04: (3단계) 상세 정보(줄 수·14일 활동)는 대시보드 선택 저장소와 상세 화면 저장소에 대해서만 worker 에서 계산. 주기 재스캔이 행을 바꾸면 이전 값을 유지한 채 다시 계산 요청 (깜빡임 없음).
- 2026-12-04: (3단계) 데모도 같은 worker 경로를 타도록 데모 백엔드(`demo::scanner`)를 둠: diff 는 시안 내용, stage 토글은 "demo mode is read-only" 로 거부.
- 2026-12-04: (3단계) Branches/Commits/Stash 탭은 DESIGN 대로 목록만 크게 보여주는 단순 화면 (stash 는 개수만 — 내용 보기는 6단계).
- 2026-12-04: (3단계 데이터) `scan/detail.rs` — `fill_detail`·`file_diff`·`toggle_stage`. 줄 수는 HEAD↔index, index↔workdir diff 두 번을 한 번씩만 만들고 `Patch::line_stats` 로 파일별로 셈. 4MB 넘는 파일은 바이너리 취급(None), 파일 2000개 넘으면 나머지는 None (거대한 untracked 폴더 대비).
- 2026-12-04: (3단계 데이터) untracked 폴더 항목(`dir/`)의 줄 수는 안쪽 텍스트 파일 합 (.gitignore 반영, 바이너리 제외, 텍스트가 없으면 None). `file_diff(.., "dir/", false)` 는 파일마다 경로 Meta 줄 + 전체 Add, `toggle_stage("dir/")` 는 안쪽 전체 add / index 에서 그 아래 전부 되돌림.
- 2026-12-04: (3단계 데이터) diff 의 파일 헤더(`diff --git`, `---/+++`)는 넣지 않음 (경로는 패널 제목에 있음). 끝 개행 없음은 Meta `\ No newline at end of file`. pathspec 은 glob 해석을 끈 정확한 경로. CR 은 줄 끝에서 뗌.
- 2026-12-04: (3단계 데이터) `activity_14d` 는 `refs/heads/*` + (detached 면) HEAD 를 committer 시각순 revwalk, 14일 창 밖 커밋을 만나면 중단. 날짜는 `chrono::Local` 기준, 미래 시각 커밋은 버림. 커밋 시각이 뒤섞인(시계 틀린) 이력에선 창 안 커밋 일부를 놓칠 수 있음.
- 2026-12-04: (3단계 데이터) unstage 는 `reset_default` 대신 HEAD 트리 항목으로 index 항목을 직접 되돌림 (stat 0, pathspec glob 문제 없음). HEAD 에 없거나 커밋이 없으면 `remove_path`. `detail.rs` 에 임시 `#![allow(dead_code)]` — worker/app 에 연결하면 지운다.
- 2026-12-04: (4단계 git_cli) `GitOutput` 에 `code: Option<i32>` 필드 추가 — `error_line` 의 "git exited with <code>" 에 종료 코드가 필요해서 (요청 시그니처에서 유일한 변경).
- 2026-12-04: (4단계 git_cli) `run_git` 은 `LC_ALL=C` 로 실행 — 사용자 로캘(중국어·한국어 등)이면 git 메시지가 번역돼 `fatal: `/`error: ` 접두어 제거가 안 되고 Log(영어 UI)에 섞여서.
- 2026-12-04: (4단계 git_cli) git 을 `setsid` 로 새 세션에서 실행 — 제어 터미널이 없어 ssh 가 /dev/tty 로 암호를 묻지 못하고 바로 실패 (TUI 화면을 덮거나 60초 멈추지 않게). 타임아웃 때는 프로세스 그룹 전체(ssh, alias 셸)를 SIGKILL. 이를 위해 `libc` 추가 (이미 간접 의존성).
- 2026-12-04: (4단계 git_cli) 타임아웃 뒤 출력 읽기 스레드는 최대 0.5초만 기다리고 놓아 줌 (파이프를 쥔 손자 프로세스 때문에 멈추지 않게). `delete_branch` 는 `git branch -d -- <name>`.
- 2026-12-04: (4단계 git_cli) `fetch_many` 는 `run_many(work, on_done)` 위의 얇은 래퍼 — 동시 실행 수 테스트에서 가짜 작업을 끼우려고. `concurrency` 0 은 1 로 취급.
- 2026-12-04: (3단계) 완료 확인: 임시 저장소에서 `+2 -1` 줄 수·실제 diff 표시, 확인 팝업으로 stage 후 `git status` 가 `M ` 로 바뀜.
- 2026-12-04: (4단계) fetch all 은 worker 의 스레드 풀(`fetch_concurrency`)로 돌리고 저장소마다 끝나는 즉시 그 행만 다시 읽음 (전체 재스캔 대신). 새 커밋 수는 fetch 전후 `behind` 차이로 Log 에 남김. `git_cli::fetch_many` 는 단독 사용·테스트용으로 남김.
- 2026-12-04: (4단계) 자동 fetch 는 시작 직후가 아니라 `fetch_interval_minutes` 가 지난 뒤 첫 실행. 헤더 `auto-fetch Nm` 은 이제 설정값대로 표시.
- 2026-12-04: (4단계) `p`·`d` 는 상세 화면 확인 팝업(UNPUSHED 테두리)을 재사용. push 할 것이 없거나 원격·브랜치가 없으면 팝업 없이 Log 에 이유만 남김.
- 2026-12-04: (4단계) 일괄 push 팝업 행 순서: 기본 선택(upstream 있음) 먼저, 그 안에서 최근 활동 순 — DESIGN 5장 예시와 같은 순서. 진행 중 `esc` 로 닫아도 push 는 계속되고 결과는 Log 에.
- 2026-12-04: (4단계) 완료 확인: 로컬 bare 원격으로 fetch(동료 커밋 → `1 new commit on origin/main`), 앞선 원격에 push 거부(non-fast-forward)는 실패로 표시, rebase 뒤 `p` push 성공, `d` 로 병합된 브랜치 삭제, `P` 로 새 브랜치 `-u` push 까지 실제로 확인.
- 2026-12-04: (5단계) 대시보드 `g`(lazygit)와 `g g`(맨 위)가 겹쳐서: `g` 뒤 0.6초 안에 `g` 가 또 오면 맨 위, 아니면 lazygit. 상세 화면에서는 `g` 가 바로 lazygit (상세엔 `g g` 없음).
- 2026-12-04: (5단계) `o`·`y` 는 TUI 를 그대로 두고 실행, `t`·`g` 는 TUI 를 내렸다가 끝나면 복귀하고 재스캔. 데모 모드에선 외부 도구를 실행하지 않고 Log 에 안내만. 에디터 템플릿은 먼저 나눈 뒤 `{path}` 를 넣어서 공백 있는 경로도 한 인자.
- 2026-12-04: (5단계) `NO_COLOR` 는 값이 비어 있지 않을 때만 (no-color.org). 그릴 때 모든 색을 지우고, 배경으로 강조하던 칸(선택 행·배지·버튼)은 반전으로 남김.
- 2026-12-04: (5단계) "Terminal too small" 은 상세 화면에도 적용. 100×28 에서는 헤더 왼쪽 글자가 길면 오른쪽 탭이 덮음 (`auto-fetch` 부분).
- 2026-12-04: (6단계 데이터) `scan/detail.rs` 에 `commit`·`stash_list`·`stash_diff`·`recent_commits`·`StashEntry` 추가 (요청 시그니처 그대로). `file_diff` 의 줄 변환을 `diff_lines` 로 빼서 `stash_diff` 와 같이 씀. `repo.rs` 의 `commit_info`·`short_id` 를 `pub(super)` 로.
- 2026-12-04: (6단계 데이터) `commit` 은 충돌이 없어도 병합·rebase 등 진행 중(`repo.state() != Clean`)이면 거부 — 부모 하나짜리 커밋으로 병합을 망치지 않게 (그런 경우는 git 으로). git2 커밋이라 hook(pre-commit 등)은 실행하지 않음.
- 2026-12-04: (6단계 데이터) `stash_diff` 는 untracked 로 stash 한 파일(셋째 부모)은 넣지 않음. `recent_commits` 는 `TOPOLOGICAL | TIME` 정렬 (같은 초 커밋에서도 자식이 먼저), 커밋 없는 저장소는 빈 목록.
- 2026-12-04: (6단계) `c` 커밋은 메시지 입력 팝업이 확인 단계 (따로 확인 팝업 없음). staged 가 없으면 팝업 대신 Log 안내. 대시보드 `z` 는 선택 저장소 상세의 Stash 탭을 바로 연다.
- 2026-12-04: (6단계) stash 항목은 App 쪽 `StashItem` 으로 옮겨 담음 (UI 가 scan 내부 타입에 묶이지 않게). Commits 탭은 최근 50개, 안 올린 커밋은 `↑`.
- 2026-12-04: (6단계) Homebrew tap 은 원격 저장소가 없어서 `packaging/homebrew/` 에 formula 템플릿·배포 순서만 준비 (공개는 사용자 확인 뒤). formula 의 `license "MIT"` 는 자리값.
- 2026-12-04: (6단계) 완료 확인: 임시 저장소에서 팝업으로 커밋 생성, Commits 탭에 표시, Stash 탭에 stash 와 diff 표시.
- 2026-12-04: (6단계 감시) `src/watch.rs` `RepoWatcher` — `notify` 9 (macOS FSEvents) 하나로 저장소 루트들을 재귀 감시, 자체 디바운스(조용히 300ms, 계속 바뀌어도 최대 2초마다 한 번). 경로는 정규화(`/private/var/…`)해서 가장 긴 접두 경로로 저장소를 찾고, 알릴 때는 `set_repos` 에 넘긴 경로 그대로. `.git` 안은 `HEAD`·`index`·`refs/**`·`packed-refs`·`*_HEAD`·`logs/HEAD` 만 신호(`*.lock` 제외), 작업 트리는 저장소별로 한 번 연 git2 `status_should_ignore` 로 .gitignore 거름. 감시 실패한 저장소는 건너뛰고(`update_paths` 오류의 나머지를 이어서 적용), 목록에서 빠진 저장소의 대기 중 알림은 버림. 링크드 worktree(`.git` 이 파일)의 git 디렉터리 변경은 못 봄.
- 2026-12-04: (6단계) 파일 감시가 바뀐 저장소만 다시 읽음 (worker `RefreshRepo`). 감시 중엔 전체 재스캔을 새 저장소·지운 저장소 찾기용으로만 `max(refresh_seconds, 300초)` 마다. 감시를 못 켜면 Log 에 남기고 기존 주기 재스캔으로 계속. 스캔이 끝날 때마다 감시 대상 목록을 맞춤.
- 2026-12-04: (6단계) 완료 확인: TUI 실행 중 밖에서 파일을 고치자 0.43초 만에 그 행이 `✎ dirty` 로 바뀜.
- 2026-12-04: (6단계) Homebrew tap 공개는 아직 — GitHub 원격·라이선스가 정해지면 `packaging/homebrew/README.md` 순서대로.
- 2026-12-04: 배포용으로 `git2` 에 `vendored-libgit2` 기능을 켬 — 끄면 실행 파일이 Homebrew 의 `libgit2.dylib` 에 묶여서 libgit2 가 없는 Mac 에선 실행이 안 됨. 이제 macOS 기본 라이브러리만 사용 (otool -L 로 확인).
- 2026-12-04: (6단계) Homebrew: 공개 저장소 `handpape/gitglance` + tap `handpape/homebrew-tap`, MIT. formula 원본은 `packaging/homebrew-tap/`, 릴리스는 `packaging/release.sh` (태그 push → sha256 → tap 갱신). 소스에서 빌드하는 formula 라 서명·Intel/Apple Silicon 문제 없음.
- 2026-12-04: (배포) formula 를 소스 빌드에서 미리 빌드한 실행 파일 방식으로 바꿈 — 소스 빌드는 사용자 Mac 에 Rust·LLVM 등 600MB 넘게 받고 컴파일까지 해서. 태그 push 시 `.github/workflows/release.yml` 이 Apple Silicon 러너에서 arm64·x86_64 를 빌드해 릴리스에 올리고, `release.sh` 가 그 sha256 으로 tap 을 갱신. 릴리스 빌드는 `strip = true`.
- 2026-12-04: (배포) v0.1.1 을 미리 빌드한 실행 파일로 릴리스 (arm64·x86_64 각 1.8MB). 첫 태그 push 가 workflow 를 깨우지 못해 수동 실행으로 빌드 — `release.sh` 가 이 경우 자동으로 수동 실행하도록 고침. 이 Mac 에서 `brew upgrade` 로 의존성 없이 1초 설치, `brew test` 통과. Intel Mac 실제 설치는 확인 못 함 (CI 에서 x86_64 실행 파일 형식만 확인).
- 2026-12-04: (7단계) `x` 는 지우지 않고 휴지통으로: 지금 파일을 휴지통으로 옮긴 뒤 추적 파일이면 git2 `checkout_index`(force, 그 경로만)로 index 내용을 되살림 → staged 부분 유지, 지워진 파일은 휴지통 없이 되살리기만. 휴지통은 `trash` 크레이트의 NSFileManager 방식 (Finder 방식은 자동화 권한 팝업이 떠서) — 대신 Finder "되돌리기"는 안 되고 휴지통에서 끌어내야 함. 실행 직전 git2 status 로 그 경로가 같은 상태인지 다시 확인, untracked 폴더 안에 추적·staged 파일이 섞이면 거부. 테스트는 실제 휴지통 대신 임시 폴더로 옮기는 함수를 주입.
- 2026-12-04: (7단계) 일괄 pull 은 화면 3 팝업을 `ModalKind::{Push, Pull}` 로 같이 씀 (`PushState` 는 `Running`/`Done` 으로 이름만 바꿈). 키는 `F` (fetch `f` 의 짝, fast-forward). 사용자의 `pull.rebase=true` 에 끌려가지 않게 `--no-rebase` 를 같이 줌.
- 2026-12-04: (7단계) `--check` 종료 코드: 손봐야 할 저장소가 있으면 **2** — 기존 SPEC 의 치명적 오류 1 과 구분하려고. scan error 저장소도 확인할 수 없으니 대상에 넣음. 출력 로직은 `src/check.rs` (구조표에 없던 파일 추가). `--json`·`--demo` 와 같이 못 씀.
- 2026-12-10: (8단계) worktree 는 원 저장소 행에 묶음 (SPEC 2장 변경, 사용자 확인). 탐색은 `.git` 파일의 `gitdir` 아래 `commondir` 파일로 linked worktree 를 가려냄 — git2 를 열지 않아 빠르고, submodule(`.git/modules/…`)엔 `commondir` 이 없어 안 묶임. 원 저장소가 스캔 목록에 없을 때만 worktree 행을 남김.
- 2026-12-10: (8단계) worktree 상태는 기존 `read_head`·`read_upstream`·`read_statuses` 를 임시 RepoInfo 에 돌려 재사용. 폴더가 없으면(missing) 브랜치는 `.git/worktrees/<name>/HEAD` 에서 읽음. worktree 주의는 WT 칸 색으로만 — STATUS·필터 탭 개수는 안 바꿈.
- 2026-12-10: (8단계) WT 칸 폭 4, LAST 칸 7→6 — 160 폭에서 STATUS `↑ unpushed` 가 잘리지 않게. worktree 그리기는 `src/ui/worktrees.rs` (구조표에 없던 파일 추가). 쓰기 작업(prune·remove)은 넣지 않음.
- 2026-12-10: (8단계) 파일 감시는 worktree 폴더 변경을 원 저장소 갱신으로 잇지 않음 — 원 저장소 안 `.claude/worktrees` 는 보통 .gitignore 라 걸러지고, 밖의 worktree 는 감시 대상이 아님. 주기 전체 재스캔(최대 5분)에서 갱신됨.
- 2026-12-10: (8단계) 확인: `--json ~/devbox/macapp` 결과의 worktree 목록이 `git worktree list` 와 같음 (gitglance 3개, todoapp 1개). 이 맥에 tmux 가 없어 실제 TUI 화면은 스냅샷으로만 확인.
