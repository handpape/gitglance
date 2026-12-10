# gitglance 기능 명세

## 1. 목적

로컬에 흩어진 git 저장소가 많을 때, "어디에 아직 안 올린 작업이 남아 있나?"를 한눈에 본다.
가장 중요한 질문 세 가지:

1. 커밋 안 한 변경이 있는 저장소는? (**Dirty**)
2. 이 Mac에만 있고 원격에 없는 커밋·브랜치는? (**Unpushed**)
3. 오래 손 안 댄 저장소는? (**Stale**)

## 2. 저장소 탐색

- 입력: 하나 이상의 루트 폴더 (CLI 인자 또는 설정 `roots`). 인자가 없으면 설정의 `roots`를 쓰고, 설정도 없으면 현재 폴더.
- 루트 아래를 `max_depth`(기본 3)까지 내려가며 `.git`이 있는 폴더를 저장소로 인식한다.
- 저장소를 찾으면 그 안으로는 더 내려가지 않는다 (submodule 제외).
- `node_modules`, `target`, `.venv`, `build`, `dist`, 그리고 설정 `ignore` 패턴은 건너뛴다.
- 폴더에 `.gitglance-ignore` 파일이 있으면, 거기 적힌 폴더도 건너뛴다 (그 아래 전체).
  - 한 줄에 하나, 그 파일이 있는 폴더 기준 상대 경로. glob 허용 (`*` 는 `/` 를 넘지 않음, `**` 는 여러 단계).
  - 빈 줄·`#` 주석 무시. 앞의 `/`·`./`, 뒤의 `/` 는 무시. 잘못된 패턴 줄은 조용히 건너뛴다.
  - 루트와 그 아래 저장소 아닌 폴더의 파일만 읽는다 (저장소 안으로는 내려가지 않으므로).
- bare 저장소와 linked worktree(`.git`이 파일인 경우)도 인식한다.
  - linked worktree는 **원 저장소 행에 묶는다**: 원 저장소의 `worktrees` 목록에 들어가고 따로 행을 만들지 않는다.
  - 원 저장소가 스캔 대상에 없을 때만(루트 밖·ignore 등) worktree를 별개 행으로 보여준다.
  - 원 저장소 안에 있는 worktree(예: `.claude/worktrees/…`)도 `git worktree list` 기준으로 잡힌다 (폴더 탐색으로 찾지 않음).
  - submodule(`.git` 파일이 `.git/modules/…`를 가리킴)은 묶지 않는다.
- 경로 표시는 홈 디렉터리를 `~`로 줄인다.

## 3. 저장소마다 수집하는 정보 (`RepoInfo`)

| 필드 | 설명 | 출처 |
|---|---|---|
| `name` | 폴더 이름 | 경로 |
| `path` | 절대 경로 | 경로 |
| `branch` | 현재 브랜치. detached HEAD면 `(detached a3f9c21)` | git2 HEAD |
| `upstream` | 추적 원격 브랜치 이름, 없으면 None | git2 branch.upstream() |
| `ahead`, `behind` | upstream 대비 커밋 수 | `graph_ahead_behind` |
| `modified` | 추적 파일 변경 수 (staged + unstaged, 파일 단위 중복 제거) | git2 statuses |
| `untracked` | 추적 안 되는 파일 수 (`.gitignore` 반영) | git2 statuses |
| `staged` / `unstaged` | 상세 화면용 파일 목록 (경로, 상태 코드, +/- 줄 수) | git2 statuses + diff stats |
| `conflicted` | 충돌 파일 수 | git2 statuses |
| `stash_count` | stash 개수 | git2 stash_foreach |
| `branches` | 로컬 브랜치 목록: 이름, upstream 유무, ahead/behind, 현재 HEAD에 병합됐는지 | git2 |
| `unpushed_commits` | 현재 브랜치에서 upstream에 없는 커밋 (최대 20개): hash 7자리, 제목, 시간, 변경 파일 수 | revwalk |
| `last_commit` | 가장 최근 커밋: 제목, 시각 | HEAD |
| `last_activity` | 마지막 커밋 시각과 작업 트리 파일 최종 수정 시각 중 늦은 것 | 커밋 + 파일 mtime |
| `activity_14d` | 최근 14일 일별 커밋 수 (모든 로컬 브랜치, 중복 제거) | revwalk |
| `worktrees` | linked worktree 목록 (원 저장소에서만, 메인 작업 트리 제외): 이름, 경로, 브랜치, modified/untracked/conflicted, upstream·ahead/behind, `missing`(폴더 없음, prune 대상), `locked` | git2 `worktrees()` + 각 worktree 열기 |
| `error` | 읽기 실패 시 메시지 (행은 표시하되 상태는 `! error`) | |

성능 목표: 저장소 30개를 1초 안에 스캔. 저장소별로 병렬 처리 (스레드 풀 또는 `std::thread::scope`).
diff 줄 수(+/-)와 `activity_14d`는 비싸므로 **상세 화면을 열 때 또는 선택된 저장소에 대해서만** 계산해도 된다.

## 4. 상태 판정

한 저장소는 여러 조건에 동시에 해당할 수 있다. 표의 STATUS 칸에는 **우선순위가 가장 높은 하나**만 보여준다.

| 우선순위 | 상태 | 조건 | 표시 |
|---|---|---|---|
| 0 | Error | 읽기 실패 | `! error` |
| 1 | Conflict | `conflicted > 0` | `‼ conflict` |
| 2 | Dirty | `modified + untracked > 0` | `✎ dirty` |
| 3 | Unpushed | `ahead > 0` 또는 현재 브랜치에 upstream 없음 (원격이 하나라도 있을 때) | `↑ unpushed` |
| 4 | Behind | `behind > 0` | `↓ behind` |
| 5 | Idle | 위에 해당 없고 Stale | `◌ idle` |
| 6 | Clean | 그 외 | `✓ clean` |

- **Stale**은 상태와 별개인 플래그다: `last_activity`가 `stale_days`(기본 21일)보다 오래됨. 표의 LAST 칸을 주황색으로 칠한다.
- 원격이 아예 없는 저장소는 Unpushed로 보지 않고 BRANCH 옆에 `(local)`을 붙인다.
- upstream 없는 **다른** 로컬 브랜치가 있으면 Unpushed 필터에 포함한다 (현재 브랜치가 깨끗해도).
- **worktree 주의**: linked worktree 중 하나라도 `modified + untracked + conflicted > 0`, `ahead > 0`, 또는 `missing`이면 원 저장소에 주의 표시(WT 칸 `⎇N!`)를 한다. STATUS 칸·필터 탭 개수는 바꾸지 않는다 (원 저장소 자신의 상태만).

### 필터 탭

| 탭 | 포함 조건 |
|---|---|
| 1 All | 전체 |
| 2 Dirty | modified + untracked + conflicted > 0 |
| 3 Unpushed | ahead > 0, 또는 upstream 없는 로컬 브랜치가 하나라도 있음 |
| 4 Stale | Stale 플래그 |

탭 라벨에 해당 개수를 함께 표시: `2 Dirty 4`.

### 정렬 (`s`로 순환)

1. last activity (기본, 최근 것이 위)
2. status 우선순위 (급한 것이 위)
3. name (가나다순)

## 5. 동작

| 동작 | 설명 |
|---|---|
| 시작 | 즉시 화면을 띄우고, 스캔 결과가 오는 대로 행을 채운다. 스캔 중에는 헤더에 `scanning… 12/30` |
| 재스캔 `r` | 로컬 정보만 다시 읽음 (네트워크 없음) |
| fetch all `f` | 모든 저장소에 `git fetch --prune --quiet`를 동시 4개까지 실행. 끝나면 해당 저장소를 재스캔. 결과는 Log 창에 |
| 자동 fetch | 설정 `fetch_interval_minutes` (기본 0 = 끔). 켜면 주기적으로 fetch all |
| 파일 감시 | 선택 사항(PLAN 마지막 단계). 처음에는 `refresh_seconds`(기본 10초)마다 로컬 재스캔 |
| 에디터로 열기 `o` | 설정 `editor` 명령 실행 (기본 `code {path}`). 터미널을 떠나지 않음 |
| 셸로 열기 `t` | TUI를 잠시 내리고 `$SHELL`을 해당 경로에서 실행, 종료하면 복귀 |
| lazygit `g` | 설치돼 있으면 TUI를 잠시 내리고 `lazygit -p <path>` 실행 후 복귀. 없으면 Log에 안내 |
| 경로 복사 `y` | `pbcopy`로 경로를 클립보드에 |
| worktree 보기 `5` (상세) | Worktrees 탭. 이 탭에서 `o`·`t`·`g`·`y` 는 저장소 대신 **선택한 worktree 경로**를 대상으로 한다 (폴더가 없는 worktree는 Log 안내만). 정리(`git worktree prune`)·삭제 같은 쓰기 작업은 이번 단계에 넣지 않는다 |
| push `p` (상세 화면) | 현재 브랜치 push. 확인 팝업 → `git push` (upstream 없으면 `git push -u origin <branch>`) |
| 일괄 push `P` | 화면 3 팝업. 기본 선택: upstream이 있고 ahead > 0인 저장소. upstream 없는 브랜치는 기본 해제 |
| 병합된 브랜치 삭제 `d` (상세) | 현재 브랜치에 병합된 로컬 브랜치 목록 확인 팝업 → `git branch -d`. `main`/`master`/현재 브랜치는 제외 |
| stage/unstage `space` (상세) | 선택 파일 stage 토글 (git2 index) |
| commit `c` (상세) | 한 줄 메시지 입력 팝업 → 커밋. 이후 단계 |
| 변경 버리기 `x` (상세, Unstaged 패널) | 선택한 unstaged 파일의 변경을 버린다. 확인 팝업(파일·사라질 줄 수) → 지금 파일을 **macOS 휴지통으로 옮긴 뒤**, 추적 중인 파일이면 index 내용으로 되살린다 (staged 부분은 그대로). untracked 파일·폴더는 휴지통으로 옮기기만. 충돌 파일(`U`)은 거부(lazygit 으로). 실행 직전에 그 경로가 여전히 같은 상태(unstaged 변경 / untracked)인지 다시 확인하고 아니면 거부. 한 번에 파일 하나만 |
| 일괄 pull `F` | 뒤처진 저장소 팝업 (화면 3과 같은 모양). 대상: upstream 이 있고 behind > 0 인 저장소 (마지막 fetch 기준). 기본 선택: ahead = 0 (fast-forward 가능). 갈라진(ahead > 0) 저장소는 기본 해제. `git pull --ff-only --no-rebase --quiet` — 병합·rebase 는 절대 하지 않고, 안 되면 실패로 보고 |

모든 쓰기 작업은:
- 확인 팝업을 거친다.
- 실패하면 Log 창에 stderr 첫 줄을 빨간색으로 남기고, 앱은 계속 동작한다.
- 끝나면 해당 저장소를 재스캔한다.

### Log 창

최근 이벤트 50개를 메모리에 유지하고 화면에는 최근 4줄. 형식: `HH:MM:SS  <repo>  <메시지>`.
기록 대상: 스캔 완료, fetch 결과(새 커밋 수), push 결과, 에러, "N commits not pushed for 3h+" 같은 경고.

## 6. 설정

경로: `~/.config/gitglance/config.toml` (없으면 전부 기본값)

```toml
roots = ["~/dev", "~/work"]
max_depth = 3
ignore = ["**/archive/**"]
stale_days = 21
refresh_seconds = 10
fetch_interval_minutes = 0
fetch_concurrency = 4
editor = "code {path}"
default_sort = "activity"   # activity | status | name
```

## 7. CLI

```
gitglance [ROOTS...] [--depth N] [--demo] [--json] [--check] [--config PATH]
```

- `--demo`: git을 읽지 않고 DESIGN.md의 예시 데이터 14개로 화면을 띄운다.
- `--json`: TUI 없이 스캔 결과를 JSON으로 출력하고 종료 (스크립트·디버깅용). 스캔 로직 테스트에도 쓴다.
- `--check`: TUI 없이 스캔(fetch 없음)해서 손봐야 할 저장소만 한 줄씩 출력하고 종료. 대상 상태: error · conflict · dirty · unpushed (behind·idle·stash 는 제외). 형식 `✎ dirty     keybar   3 modified, 1 untracked   ~/dev/keybar`, 마지막 줄 요약 `2 of 14 repos need attention` (없으면 `all 14 repos clean`). 색 없음. `--json` 과 같이 쓸 수 없음. 셸 프롬프트·cron·종료 전 훅용.
- 종료 코드: 정상 0, 루트 폴더 없음 등 치명적 오류 1. `--check` 에서 손봐야 할 저장소가 있으면 2.

## 8. 범위 밖 (지금은 하지 않음)

- 원격 호스팅(GitHub 등) API 연동, PR 상태
- 리베이스·머지 같은 복잡한 git 작업 (lazygit에 맡긴다)
- Windows 지원 (macOS 우선, Linux는 되면 좋음)
