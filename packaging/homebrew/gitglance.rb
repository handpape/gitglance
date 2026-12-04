# Homebrew formula 템플릿 — tap 저장소(예: <you>/homebrew-tap)의 Formula/gitglance.rb 로 복사해서 쓴다.
# <OWNER>, <VERSION>, <SHA256> 은 릴리스 때 채운다 (packaging/homebrew/README.md 참고).
class Gitglance < Formula
  desc "Terminal dashboard for uncommitted and unpushed work across many git repos"
  homepage "https://github.com/<OWNER>/gitglance"
  url "https://github.com/<OWNER>/gitglance/archive/refs/tags/v<VERSION>.tar.gz"
  sha256 "<SHA256>"
  license "MIT"

  depends_on "rust" => :build
  depends_on :macos

  def install
    system "cargo", "install", *std_cargo_args
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/gitglance --version")
    # 저장소가 없는 폴더도 빈 JSON 배열로 끝나야 한다
    assert_equal "[]", shell_output("#{bin}/gitglance --json #{testpath}").strip
  end
end
