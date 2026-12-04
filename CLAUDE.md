# gitglance

여러 폴더의 git 저장소를 훑어서 **커밋 안 한 변경 / push 안 한 커밋·브랜치 / 원격보다 뒤처짐 / 오래 방치됨**을
한 화면 표로 보여주는 macOS용 터미널 앱(TUI). Rust + Ratatui.

작업 전에 반드시 읽을 문서:

| 문서 | 내용 |
|---|---|
| `docs/SPEC.md` | 기능 명세 — 무엇을 하는가, 상태 판정 규칙, 설정, CLI |
| `docs/DESIGN.md` | 화면 명세 — 레이아웃, 색, 위젯 매핑, 키 바인딩 |
| `docs/PLAN.md` | 단계별 작업 계획과 완료 조건 — **현재 단계만** 작업한다 |
| `docs/DISTRIBUTION.md` | 배포 — Homebrew tap 구조, 새 버전 릴리스 절차, 동료용 설치 안내 |

## 기술 스택

- Rust stable (edition 2021), 단일 바이너리 `gitglance`
- UI: `ratatui` + `crossterm` 백엔드
- git 읽기: `git2` (status, ahead/behind, 브랜치, stash, 최근 커밋)
- git 네트워크 작업(fetch, push): **`git` CLI를 subprocess로 실행** — 사용자의 SSH 키·credential helper를 그대로 쓰기 위해서. `git2`로 인증 구현하지 말 것.
- 그 외: `clap`(derive), `serde` + `toml`(설정), `dirs`(설정 경로), `anyhow`(에러), `ignore` 또는 `walkdir`(저장소 탐색)
- 테스트: `tempfile`(임시 저장소), `insta`(TestBackend 화면 스냅샷)
- 크레이트 버전은 `cargo add`로 최신 안정 버전을 받는다. 버전을 추측해서 Cargo.toml에 직접 쓰지 않는다.

## 구조 (목표)

```
src/
  main.rs          # CLI 파싱, 터미널 초기화/복구, 이벤트 루프
  app.rs           # App 상태 + update(Action) — 순수 로직, UI 없음
  action.rs        # Action enum (키 입력·백그라운드 결과 → Action)
  config.rs        # 설정 로드 (기본값 + ~/.config/gitglance/config.toml)
  scan/
    mod.rs         # 루트 폴더에서 .git 찾기
    repo.rs        # RepoInfo 수집 (git2)
    status.rs      # 상태 판정 (Dirty/Unpushed/Behind/Clean, Stale)
  git_cli.rs       # fetch/push subprocess
  worker.rs        # 백그라운드 스레드 + mpsc 채널
  ui/
    mod.rs         # draw(frame, &app)
    theme.rs       # 색 상수 (DESIGN.md의 팔레트)
    dashboard.rs   # 화면 1
    detail.rs      # 화면 2
    push_modal.rs  # 화면 3
    widgets.rs     # 공통: 제목 달린 Block, 키 힌트 바, sparkline 문자열
```

원칙:
- **UI 스레드에서 git 작업을 하지 않는다.** 스캔·fetch·push는 `worker`에서 하고 결과를 채널로 보낸다. 렌더는 항상 즉시 끝나야 한다.
- `app.rs`의 상태 변경은 `update(&mut self, Action)` 하나로만. UI 코드는 `&App`만 읽는다 (Elm 스타일).
- 패닉·에러가 나도 터미널은 반드시 복구한다 (raw mode 해제, alternate screen 종료). 패닉 훅을 설치한다.
- 색·기호는 `ui/theme.rs`에만 정의하고 다른 곳에서 hex를 하드코딩하지 않는다.
- UI 문자열은 영어. 코드 주석은 한국어여도 된다.

## 명령어

```bash
cargo run -- ~/dev            # 지정 폴더 스캔
cargo run -- --demo           # 가짜 데이터로 UI만 띄우기 (git 없이 화면 확인용)
cargo test                    # 단위 + 스냅샷 테스트
cargo insta review            # 스냅샷 변경 검토
cargo clippy -- -D warnings   # 경고 0 유지
cargo fmt
```

## 이 맥에 설치된 gitglance (개발용)

- 셸에서 `gitglance`를 치면 실행되는 바이너리는 `~/.local/bin/gitglance`다 (`~/.local/bin`이 PATH에 있음).
- `cargo install --path . --root ~/.local`로 설치했다. `~/.cargo/bin`은 이 맥에 없고 PATH에도 없으므로 `--root` 없이 `cargo install`하지 않는다.
- 복사본이라서 코드를 고쳐도 PATH의 `gitglance`는 자동으로 바뀌지 않는다. 새 버전을 쓰려면 같은 명령을 다시 실행한다 (덮어씀).
- 지우기: `cargo uninstall gitglance --root ~/.local`
- 다른 Mac 배포용 Homebrew tap은 따로 있다 (`packaging/`).

## 작업 규칙

- 한 번에 `docs/PLAN.md`의 한 단계만 구현하고, 그 단계의 완료 조건을 모두 통과시킨 뒤 멈춰서 보고한다.
- 단계가 끝나면 `cargo fmt && cargo clippy -- -D warnings && cargo test`가 통과해야 한다.
- 사용자의 실제 저장소에 쓰기 작업(push, branch 삭제 등)을 하는 기능은 반드시 확인 팝업을 거친다. 테스트는 `tempfile` 임시 저장소에서만 한다.
- 명세와 다르게 구현해야 할 이유가 생기면 임의로 바꾸지 말고 먼저 묻는다.
- `--demo` 모드의 데이터는 `DESIGN.md`의 예시 데이터와 같게 유지한다 (시안과 화면을 비교하기 위해).

<!-- teamtasks:begin -->
## Team Tasks
- 이 폴더의 Team Tasks 프로젝트는 `#gitglance` 이다.
- task 를 만들 때(`/task`, `/task-plan`, create_task)는 제목에 `#gitglance` 을 붙인다.
- task 목록을 볼 때는 list_tasks 의 project 에 `gitglance` 을 넣어 이 프로젝트 것만 본다 (query 에 `#gitglance` 을 넣으면 비슷한 이름의 다른 태그도 섞인다). 다른 프로젝트 task 는 사용자가 물을 때만 본다.
- 현재 task(get_current_task)가 없는 상태에서 코드 작업을 시작하면, 이 프로젝트의 처리 중 task 중 요청과 맞는 것을 찾아 `/task-start` 로 시작할지 제안한다. 맞는 것이 없으면 `/task` 로 새로 만들지 제안한다. 질문·짧은 확인만 하는 대화에서는 제안하지 않는다. 사용자가 거절하면 그 세션에서는 다시 제안하지 않는다.
- 작업 중 지금 범위 밖의 할 일(버그, 후속 작업)을 발견하면 바로 고치지 말고 task 로 만들지 제안한다.
- 현재 task(get_current_task)가 있으면 커밋 메시지 끝에 `(task <짧은 ID>)` 를 붙인다.
- 작업이 한 단계 끝나면 `/handoff` 로 진행 상황을 남길지 묻는다.
<!-- teamtasks:end -->
