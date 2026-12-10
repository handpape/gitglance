#!/usr/bin/env bash
# gitglance 릴리스: 태그 push → GitHub Actions 가 실행 파일 빌드·릴리스 업로드 → sha256 → tap formula 갱신·push.
#   사용: packaging/release.sh <homebrew-tap 로컬 clone 경로>
#   전제: 이 저장소의 origin 이 github.com/handpape/gitglance, master 가 push 돼 있음.
#   Cargo.toml 의 version 을 올리고 커밋한 뒤 실행한다.
#   tap 은 여러 앱(gitglance, claudemgr …)이 같이 쓰므로 README 를 덮어쓰지 않고 표에 자기 줄만 추가한다.
set -euo pipefail

TAP_DIR="${1:?usage: packaging/release.sh <path to homebrew-tap clone>}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
TAG="v$VERSION"

[[ -z "$(git status --porcelain)" ]] || { echo "작업 트리에 커밋 안 한 변경이 있음"; exit 1; }
[[ "$(git rev-parse --abbrev-ref HEAD)" == "master" ]] || { echo "master 에서 실행"; exit 1; }
git rev-parse -q --verify "refs/tags/$TAG" >/dev/null && { echo "$TAG 태그가 이미 있음"; exit 1; }
[[ -d "$TAP_DIR/.git" ]] || { echo "$TAP_DIR 는 tap clone 이 아님"; exit 1; }

echo "== 검사"
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --quiet

echo "== $TAG 태그 push"
git tag -a "$TAG" -m "gitglance $VERSION"
git push origin master "$TAG"

echo "== 실행 파일 빌드 기다리기 (GitHub Actions: release)"
find_run() {
  gh run list --repo handpape/gitglance --workflow release.yml --limit 10 \
    --json databaseId,headBranch,event,displayTitle \
    -q "[.[] | select(.headBranch == \"$TAG\" or .event == \"workflow_dispatch\")][0].databaseId" 2>/dev/null || true
}
RUN_ID=""
for _ in $(seq 1 12); do
  RUN_ID="$(gh run list --repo handpape/gitglance --workflow release.yml --branch "$TAG" --limit 1 --json databaseId -q '.[0].databaseId' 2>/dev/null || true)"
  [[ -n "$RUN_ID" ]] && break
  sleep 5
done
if [[ -z "$RUN_ID" ]]; then
  # 태그 push 가 workflow 를 깨우지 못하는 경우가 있다 → 수동 실행
  echo "태그 push 로 시작된 빌드가 없어 수동으로 시작"
  gh workflow run release.yml --repo handpape/gitglance --ref master -f tag="$TAG"
  sleep 10
  RUN_ID="$(find_run)"
fi
[[ -n "$RUN_ID" ]] || { echo "release workflow 실행을 찾지 못함"; exit 1; }
gh run watch "$RUN_ID" --repo handpape/gitglance --exit-status

echo "== sha256"
TMP="$(mktemp -d)"
gh release download "$TAG" --repo handpape/gitglance -p '*.sha256' -D "$TMP"
ARM_SHA="$(cut -d' ' -f1 "$TMP/gitglance-$TAG-aarch64-apple-darwin.tar.gz.sha256")"
INTEL_SHA="$(cut -d' ' -f1 "$TMP/gitglance-$TAG-x86_64-apple-darwin.tar.gz.sha256")"
echo "arm64  $ARM_SHA"; echo "x86_64 $INTEL_SHA"

echo "== tap formula 갱신"
git -C "$TAP_DIR" pull --ff-only
mkdir -p "$TAP_DIR/Formula"
sed -e "s|__VERSION__|$VERSION|g" -e "s|__ARM_SHA256__|$ARM_SHA|" -e "s|__INTEL_SHA256__|$INTEL_SHA|" \
    packaging/homebrew-tap/Formula/gitglance.rb > "$TAP_DIR/Formula/gitglance.rb"
# tap README 표에 gitglance 줄이 없으면 추가 (다른 앱 줄은 그대로 둔다)
ROW='| [gitglance](https://github.com/handpape/gitglance) | 여러 git 저장소의 커밋 안 한 변경·안 올린 커밋을 한 화면에 보여주는 터미널 앱 |'
grep -q 'handpape/gitglance' "$TAP_DIR/README.md" || printf '%s\n' "$ROW" >> "$TAP_DIR/README.md"
git -C "$TAP_DIR" add Formula/gitglance.rb README.md
git -C "$TAP_DIR" commit -m "gitglance $VERSION"
git -C "$TAP_DIR" push -u origin HEAD

echo "== 완료. 확인: brew update && brew upgrade gitglance (처음이면 brew tap handpape/tap && brew trust handpape/tap && brew install gitglance)"
