# gitglance

여러 폴더의 git 저장소를 훑어서 **커밋 안 한 변경 / push 안 한 커밋·브랜치 / 원격보다 뒤처짐 / 오래 방치됨**을
한 화면 표로 보여주는 macOS용 터미널 앱(TUI).

<!-- 스크린샷 자리: `cargo run -- --demo` 화면 (160×40) -->

## 장점

- **놓치기 쉬운 상태를 한눈에** — 폴더마다 `cd` 해서 `git status` 할 필요 없이, 커밋 안 한 변경·안 올린 커밋·뒤처진 저장소·방치된 저장소를 한 표로 본다. 탭(All · Dirty · Unpushed · Stale)으로 문제 있는 것만 추린다.
- **본 자리에서 바로 처리** — 일괄 fetch, 안 올린 커밋 일괄 push(확인 팝업), 상세 보기, 에디터·셸·lazygit 열기. 셸·lazygit 에서 나오면 표로 돌아온다.
- **빠르고 가볍다** — Rust 단일 바이너리(libgit2 내장, 별도 의존성 없음). git 작업은 백그라운드에서 해서 화면이 멈추지 않고, 로컬 상태는 주기적으로 자동 갱신된다.
- **인증 설정 불필요** — fetch·push 는 시스템 `git` 을 그대로 실행하므로 쓰던 SSH 키·credential helper 가 그대로 동작한다.
- **스크립트에도** — `--json` 으로 TUI 없이 결과를 출력해 cron·상태바·다른 도구와 연결할 수 있다.

lazygit·tig 가 저장소 **하나를 깊게** 다룬다면, gitglance 는 **여러 저장소를 넓게** 본다. gitglance 로 손볼 곳을 찾고 `g` 로 lazygit 에 들어가는 식으로 같이 쓴다.

## 설치

```bash
brew tap handpape/tap
brew trust handpape/tap      # 최근 Homebrew 는 외부 tap 을 신뢰해야 설치된다
brew install gitglance
```

업데이트는 `brew upgrade gitglance`. 소스에서 직접 설치하려면 (Rust stable 필요):

```bash
cargo install --git https://github.com/handpape/gitglance
```

`lazygit` 연동(`g`)을 쓰려면 `brew install lazygit`.

## 릴리스 (관리자용)

`Cargo.toml` 의 `version` 을 올려 커밋한 뒤 `packaging/release.sh <homebrew-tap clone 경로>` —
태그 push → GitHub Actions 가 Apple Silicon·Intel 실행 파일을 빌드해 릴리스에 올림 → sha256 으로 tap formula 갱신·push 까지 한다.
`gh` 로그인이 필요하다. 자세한 절차와 문제 해결은 [docs/DISTRIBUTION.md](docs/DISTRIBUTION.md).

## 사용

```bash
gitglance ~/dev ~/work      # 지정 폴더 스캔
gitglance                   # 설정의 roots, 없으면 현재 폴더
gitglance --demo            # 가짜 데이터로 화면만
gitglance --json ~/dev      # TUI 없이 JSON 출력
gitglance --check ~/dev     # 손봐야 할 저장소만 출력 (있으면 종료 코드 2)
```

옵션: `--depth N` (탐색 깊이), `--config PATH` (설정 파일).
`NO_COLOR` 환경변수가 있으면 색 없이 기호만 씁니다.

### 폴더별 제외 목록: `.gitglance-ignore`

스캔하는 폴더에 `.gitglance-ignore` 파일을 두면, 거기 적힌 폴더(그 아래 전체)는 건너뜁니다.
한 줄에 하나, 그 파일이 있는 폴더 기준 상대 경로이고 glob 을 쓸 수 있습니다 (`*` 는 한 단계, `**` 는 여러 단계).

```
# ~/dev/.gitglance-ignore
old
vendor/
tmp-*
**/archive
```

## 설정

`~/.config/gitglance/config.toml` (없으면 전부 기본값):

```toml
roots = ["~/dev", "~/work"]
max_depth = 3
ignore = ["**/archive/**"]
stale_days = 21              # 이보다 오래 손 안 댄 저장소는 Stale
refresh_seconds = 10         # 로컬 재스캔 주기 (0 = 끔)
fetch_interval_minutes = 0   # 자동 fetch 주기 (0 = 끔)
fetch_concurrency = 4
editor = "code {path}"
default_sort = "activity"    # activity | status | name
```

## 키

### 대시보드

| 키 | 동작 |
|---|---|
| `↑↓` `j k` | 이동 |
| `g g` / `G` | 처음 / 끝 |
| `⏎` | 저장소 상세 |
| `1`–`4` | 탭: All · Dirty · Unpushed · Stale |
| `s` | 정렬: 최근 활동 · 상태 · 이름 |
| `/` | 이름 필터 (`esc` 로 해제) |
| `r` | 재스캔 (네트워크 없음) |
| `f` | 모든 저장소 fetch |
| `P` | 안 올린 커밋 일괄 push (확인 팝업) |
| `F` | 뒤처진 저장소 일괄 pull (확인 팝업, `git pull --ff-only` — 병합·rebase 안 함) |
| `o` | 에디터로 열기 |
| `t` | 그 폴더에서 셸 (나가면 복귀) |
| `g` | lazygit (나가면 복귀) |
| `y` | 경로 복사 |
| `?` | 도움말 |
| `q` | 종료 |

### 상세 화면

| 키 | 동작 |
|---|---|
| `⇥` / `⇧⇥` | 패널 전환 (Unstaged → Staged → Branches → Diff) |
| `↑↓` `j k`, `PgUp` `PgDn` | 이동 · diff 스크롤 |
| `1`–`5` | 탭: Changes · Branches · Commits · Stash · Worktrees (Worktrees 탭에선 `o`·`t`·`g`·`y` 가 선택한 worktree 대상) |
| `space` | stage / unstage (확인 팝업) |
| `p` | 현재 브랜치 push (확인 팝업, upstream 없으면 `-u origin`) |
| `d` | 병합된 브랜치 삭제 (확인 팝업, `git branch -d`) |
| `x` | Unstaged 패널에서 선택 파일의 변경 버리기 (확인 팝업, 지금 파일은 휴지통으로 — staged 부분은 유지) |
| `esc` | 대시보드로 |

`--check` 는 dirty·unpushed·conflict·error 저장소를 한 줄씩 출력하고, 하나라도 있으면 종료 코드 2
(모두 깨끗하면 0, 설정·루트 오류는 1)라서 셸 프롬프트·cron·맥 종료 전 확인에 쓸 수 있습니다.

push·브랜치 삭제 같은 쓰기 작업은 모두 확인 팝업을 거치고, 실패하면 Log 창에 이유가 남습니다.
fetch·push 는 `git` 명령을 그대로 실행하므로 SSH 키·credential helper 설정을 그대로 씁니다.

## 라이선스

MIT — [LICENSE](LICENSE)
