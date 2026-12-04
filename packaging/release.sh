#!/usr/bin/env bash
# gitglance 릴리스: 태그 push → GitHub 소스 tarball 의 sha256 → tap formula 갱신·push.
#   사용: packaging/release.sh <homebrew-tap 로컬 clone 경로>
#   전제: 이 저장소의 origin 이 github.com/handpape/gitglance, master 가 push 돼 있음.
#   Cargo.toml 의 version 을 올리고 커밋한 뒤 실행한다.
set -euo pipefail

TAP_DIR="${1:?usage: packaging/release.sh <path to homebrew-tap clone>}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
TAG="v$VERSION"
URL="https://github.com/handpape/gitglance/archive/refs/tags/$TAG.tar.gz"

[[ -z "$(git status --porcelain)" ]] || { echo "작업 트리에 커밋 안 한 변경이 있음"; exit 1; }
[[ "$(git rev-parse --abbrev-ref HEAD)" == "master" ]] || { echo "master 에서 실행"; exit 1; }
git rev-parse -q --verify "refs/tags/$TAG" >/dev/null && { echo "$TAG 태그가 이미 있음"; exit 1; }
[[ -f "$TAP_DIR/Formula/gitglance.rb" || -d "$TAP_DIR/.git" ]] || { echo "$TAP_DIR 는 tap clone 이 아님"; exit 1; }

echo "== 검사"
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --quiet

echo "== $TAG 태그 push"
git tag -a "$TAG" -m "gitglance $VERSION"
git push origin master "$TAG"

echo "== sha256 ($URL)"
SHA="$(curl -fsSL "$URL" | shasum -a 256 | cut -d' ' -f1)"
echo "$SHA"

echo "== tap formula 갱신"
mkdir -p "$TAP_DIR/Formula"
sed -e "s|/v[0-9][0-9.]*\.tar\.gz|/$TAG.tar.gz|" \
    -e "s|sha256 \".*\"|sha256 \"$SHA\"|" \
    packaging/homebrew-tap/Formula/gitglance.rb > "$TAP_DIR/Formula/gitglance.rb"
cp packaging/homebrew-tap/README.md "$TAP_DIR/README.md"
git -C "$TAP_DIR" add Formula/gitglance.rb README.md
git -C "$TAP_DIR" commit -m "gitglance $VERSION"
git -C "$TAP_DIR" push -u origin HEAD

echo "== 완료. 확인: brew update && brew upgrade gitglance (처음이면 brew tap handpape/tap && brew install gitglance)"
