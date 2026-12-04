# handpape/homebrew-tap 의 Formula/gitglance.rb 원본.
# url 의 버전과 sha256 은 packaging/release.sh 가 릴리스 때 채운다.
class Gitglance < Formula
  desc "Terminal dashboard for uncommitted and unpushed work across many git repos"
  homepage "https://github.com/handpape/gitglance"
  url "https://github.com/handpape/gitglance/archive/refs/tags/v0.1.0.tar.gz"
  sha256 "RELEASE_SHA256"
  license "MIT"
  head "https://github.com/handpape/gitglance.git", branch: "master"

  depends_on "rust" => :build
  depends_on :macos

  def install
    system "cargo", "install", *std_cargo_args
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/gitglance --version")
    # 저장소가 없는 폴더는 빈 JSON 배열
    assert_equal "[]", shell_output("#{bin}/gitglance --json #{testpath}").strip
  end
end
