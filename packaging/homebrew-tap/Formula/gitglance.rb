# handpape/homebrew-tap 의 Formula/gitglance.rb 원본 (템플릿).
# __VERSION__ / __ARM_SHA256__ / __INTEL_SHA256__ 은 packaging/release.sh 가 채운다.
# 미리 빌드한 실행 파일(GitHub 릴리스, .github/workflows/release.yml)을 받으므로 Rust 빌드가 없다.
class Gitglance < Formula
  desc "Terminal dashboard for uncommitted and unpushed work across many git repos"
  homepage "https://github.com/handpape/gitglance"
  version "__VERSION__"
  license "MIT"

  on_arm do
    url "https://github.com/handpape/gitglance/releases/download/v__VERSION__/gitglance-v__VERSION__-aarch64-apple-darwin.tar.gz"
    sha256 "__ARM_SHA256__"
  end
  on_intel do
    url "https://github.com/handpape/gitglance/releases/download/v__VERSION__/gitglance-v__VERSION__-x86_64-apple-darwin.tar.gz"
    sha256 "__INTEL_SHA256__"
  end

  depends_on :macos

  def install
    bin.install "gitglance"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/gitglance --version")
    # 저장소가 없는 폴더는 빈 JSON 배열
    assert_equal "[]", shell_output("#{bin}/gitglance --json #{testpath}").strip
  end
end
