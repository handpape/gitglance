# Homebrew tap 배포

아직 원격 저장소가 없어서 배포하지 않았습니다. 아래는 공개할 때의 순서입니다.

1. gitglance 를 GitHub 에 올리고 버전 태그를 만든다: `git tag v0.1.0 && git push origin v0.1.0`
2. 소스 tarball 의 sha256 을 구한다:
   `curl -L https://github.com/<OWNER>/gitglance/archive/refs/tags/v0.1.0.tar.gz | shasum -a 256`
3. tap 저장소 `<OWNER>/homebrew-tap` 을 만들고 `gitglance.rb` 를 `Formula/` 에 복사해 `<OWNER>`·`<VERSION>`·`<SHA256>` 을 채운다.
4. 확인: `brew install --build-from-source ./Formula/gitglance.rb && brew test gitglance && brew audit --strict gitglance`
5. 사용자는 `brew tap <OWNER>/tap && brew install gitglance` 로 설치.

`license "MIT"` 는 자리값입니다 — 실제 라이선스를 정하면 맞춰서 바꾸고 `Cargo.toml` 의 `license` 도 같이 채운다.
