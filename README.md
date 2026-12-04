# gitglance

여러 폴더의 git 저장소를 훑어서 **커밋 안 한 변경 / push 안 한 커밋·브랜치 / 원격보다 뒤처짐 / 오래 방치됨**을
한 화면 표로 보여주는 macOS용 터미널 앱(TUI).

<!-- 스크린샷 자리: `cargo run -- --demo` 화면 (160×40) -->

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
태그 push, 소스 tarball sha256 계산, tap formula 갱신·push 까지 한다.

## 사용

```bash
gitglance ~/dev ~/work      # 지정 폴더 스캔
gitglance                   # 설정의 roots, 없으면 현재 폴더
gitglance --demo            # 가짜 데이터로 화면만
gitglance --json ~/dev      # TUI 없이 JSON 출력
```

옵션: `--depth N` (탐색 깊이), `--config PATH` (설정 파일).
`NO_COLOR` 환경변수가 있으면 색 없이 기호만 씁니다.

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
| `1`–`4` | 탭: Changes · Branches · Commits · Stash |
| `space` | stage / unstage (확인 팝업) |
| `p` | 현재 브랜치 push (확인 팝업, upstream 없으면 `-u origin`) |
| `d` | 병합된 브랜치 삭제 (확인 팝업, `git branch -d`) |
| `esc` | 대시보드로 |

push·브랜치 삭제 같은 쓰기 작업은 모두 확인 팝업을 거치고, 실패하면 Log 창에 이유가 남습니다.
fetch·push 는 `git` 명령을 그대로 실행하므로 SSH 키·credential helper 설정을 그대로 씁니다.

## 라이선스

MIT — [LICENSE](LICENSE)
