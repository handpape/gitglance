# gitglance 배포 문서

동료에게 gitglance 를 나눠 주는 방법과, 새 버전을 내보내는 절차를 정리한다.

- 소스 저장소: https://github.com/handpape/gitglance (공개, MIT)
- Homebrew tap: https://github.com/handpape/homebrew-tap
- 현재 버전: **v0.1.1** (2026-12-04)

---

## 1. 동료용 설치 안내 (그대로 복사해서 보내면 된다)

> **gitglance 설치 안내**
>
> 여러 폴더의 git 저장소를 한 화면에 모아 커밋 안 한 변경·push 안 한 커밋·오래 방치된 저장소를 보여주는 터미널 앱입니다. macOS 전용 (Apple Silicon·Intel 모두).
>
> **설치** (Homebrew 필요)
> ```bash
> brew tap handpape/tap
> brew trust handpape/tap
> brew install gitglance
> ```
> 두 번째 줄은 최근 Homebrew 가 외부 tap 을 처음 쓸 때 요구하는 확인 단계입니다.
>
> **실행**
> ```bash
> gitglance ~/dev          # 저장소들이 있는 폴더 지정
> gitglance --demo         # 가짜 데이터로 화면만 구경
> ```
> 화면에서 `?` 를 누르면 키 목록이 나옵니다. 자주 쓰는 키: `⏎` 상세, `f` 전체 fetch, `P` 일괄 push, `q` 종료.
>
> **업데이트 / 삭제**
> ```bash
> brew upgrade gitglance
> brew uninstall gitglance
> ```
>
> push·브랜치 삭제는 항상 확인 팝업을 거칩니다. fetch·push 는 각자의 git·SSH 설정을 그대로 씁니다.
> 설정 방법은 https://github.com/handpape/gitglance 를 보세요.

---

## 2. 배포 구조

```
태그 v* push
  └─ GitHub Actions (.github/workflows/release.yml, macos-latest = Apple Silicon 러너)
       ├─ cargo build --release --target aarch64-apple-darwin   → gitglance-vX-aarch64-apple-darwin.tar.gz
       ├─ cargo build --release --target x86_64-apple-darwin    → gitglance-vX-x86_64-apple-darwin.tar.gz
       └─ GitHub 릴리스 vX 에 tar.gz 와 .sha256 업로드
packaging/release.sh
  └─ 위 sha256 으로 formula 템플릿을 채워 handpape/homebrew-tap 에 push
동료 Mac
  └─ brew install/upgrade → CPU 에 맞는 실행 파일만 받음 (약 1.8MB, 의존성 없음)
```

| 파일 | 역할 |
|---|---|
| `.github/workflows/release.yml` | 태그 push(또는 수동 실행) 때 두 CPU 용 실행 파일을 빌드해 릴리스에 올림 |
| `packaging/homebrew-tap/Formula/gitglance.rb` | formula 템플릿. `__VERSION__`, `__ARM_SHA256__`, `__INTEL_SHA256__` 를 `release.sh` 가 채움 |
| `packaging/homebrew-tap/README.md` | tap 저장소 README 원본 |
| `packaging/release.sh` | 검사 → 태그 push → 빌드 대기 → sha256 → tap 갱신·push |
| `LICENSE` | MIT |

### 이렇게 정한 이유

- **소스 빌드 대신 미리 빌드한 실행 파일**: 처음(v0.1.0)에는 formula 가 소스를 받아 각자 Mac 에서 빌드했는데,
  그러려면 Rust·LLVM 등 600MB 넘게 받고 몇 분 컴파일해야 했다. 지금은 실행 파일 하나만 받는다.
- **libgit2 를 실행 파일 안에 포함** (`git2` 의 `vendored-libgit2`): 안 그러면 Homebrew 의 `libgit2.dylib` 에 묶여서
  그게 없는 Mac 에선 실행이 안 된다. 지금은 macOS 기본 라이브러리만 쓴다 (`otool -L` 로 확인).
- **Intel 용은 CI 에서 크로스 빌드**: 이 Mac 의 Rust 는 Homebrew 판이라 다른 CPU 용 빌드를 못 한다. GitHub 러너에는 rustup 이 있다.
- **brew 로 받은 실행 파일은 macOS 보안 경고가 없다**: 서명하지 않은 파일을 브라우저·메신저로 직접 보내면
  "확인되지 않은 개발자" 경고가 뜬다 (`xattr -d com.apple.quarantine ./gitglance` 로 풀어야 함). brew 는 이 표시를 붙이지 않는다.
- **커밋 작성자 이메일**: 공개 전에 회사 메일을 `handpape@gmail.com` 으로 바꿨다. 이 저장소의 로컬 git 설정도 같은 메일 (전역 설정은 그대로).

---

## 3. 새 버전 내보내기

준비물: `gh` 로그인 (`gh auth status`), tap 저장소 clone.

```bash
git clone https://github.com/handpape/homebrew-tap.git ~/devbox/homebrew-tap   # 처음 한 번
```

1. `Cargo.toml` 의 `version` 을 올린다 (예: `0.1.1` → `0.1.2`). `cargo build` 로 `Cargo.lock` 도 갱신.
2. 커밋한다. 작업 트리가 깨끗해야 하고 `master` 여야 한다.
3. 실행:
   ```bash
   packaging/release.sh ~/devbox/homebrew-tap
   ```
   스크립트가 하는 일: `cargo fmt --check` · `clippy` · `test` → `vX` 태그 push → GitHub Actions 빌드 완료까지 대기
   (태그 push 로 시작되지 않으면 수동 실행) → 릴리스의 sha256 내려받기 → tap formula 갱신·push.
4. 확인:
   ```bash
   brew update && brew upgrade gitglance && brew test gitglance && gitglance --version
   ```
5. 동료에게 "`brew upgrade gitglance` 하세요" 라고 알린다.

빌드만 다시 돌리고 싶으면 (태그는 이미 있을 때):

```bash
gh workflow run release.yml --repo handpape/gitglance --ref master -f tag=vX.Y.Z
```

---

## 4. 문제와 해결

| 증상 | 원인 / 해결 |
|---|---|
| `Refusing to load formula … from untrusted tap` | 최근 Homebrew 는 외부 tap 을 신뢰 등록해야 한다. `brew trust handpape/tap` |
| 설치 때 rust·llvm 등을 수백 MB 받음 | v0.1.0 (소스 빌드) formula. `brew update` 후 `brew upgrade gitglance` 로 0.1.1 이상을 받으면 실행 파일만 받는다. 이미 받은 빌드 도구는 `brew autoremove` 로 정리 |
| `release.sh` 가 "release workflow 실행을 찾지 못함" | 태그 push 가 workflow 를 깨우지 못한 경우 (v0.1.1 첫 릴리스에서 실제로 발생). 지금 스크립트는 자동으로 수동 실행한다. 직접 하려면 위의 `gh workflow run …` |
| `Your Xcode … is outdated`, `Tier 2 configuration` 경고 | 그 Mac 의 Xcode/Command Line Tools 가 오래돼서 나오는 Homebrew 경고. gitglance 설치와는 무관 |
| brew 로 설치했는데 `gitglance --version` 이 다른 버전 | PATH 앞쪽에 다른 gitglance 가 있다 (`which -a gitglance`). 이 개발 Mac 에는 `~/.local/bin/gitglance` 가 있다 → `cargo uninstall gitglance --root ~/.local` |
| 브라우저로 받은 실행 파일이 안 열림 | 서명 안 된 파일의 macOS 격리 표시. `xattr -d com.apple.quarantine ./gitglance` (brew 설치는 해당 없음) |

---

## 5. 확인한 것 / 못 한 것 (v0.1.1)

- ✅ CI 빌드: arm64·x86_64 실행 파일 형식, macOS 기본 라이브러리만 사용, `--version` 실행
- ✅ 릴리스 파일 sha256 과 formula 값 일치 (arm64 직접 내려받아 대조)
- ✅ 이 Mac (Apple Silicon): `brew upgrade` 로 의존성 없이 1초 설치, `brew test` 통과
- ❌ **Intel Mac 실제 설치는 확인 못 함** — Intel 을 쓰는 동료가 처음 설치할 때 결과를 받아 볼 것
