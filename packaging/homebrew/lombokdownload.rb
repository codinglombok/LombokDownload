# Homebrew formula for LombokDownload.
#
# The formula builds from the v0.1.0 git tag. Once the first GitHub release
# publishes source tarballs, maintainers may switch to a tarball URL plus a
# real sha256 (computed by the release workflow) for reproducible installs.
class Lombokdownload < Formula
  desc "Multi-segment HTTP download accelerator with crash-safe resume"
  homepage "https://github.com/codinglombok/LombokDownload"
  url "https://github.com/codinglombok/LombokDownload.git",
      tag:      "v0.1.0",
      revision: "0000000000000000000000000000000000000000"
  license "MIT OR Apache-2.0"

  depends_on "rust" => :build

  def install
    system "cargo", "install", "--locked", "--path", "crates/lombokdownload-cli"
    bin.install "target/release/lombokdownload"
    bin.install Dir["target/release/lombokdownload-nmh*"].select { |f| File.file?(f) }.first
  end

  def caveats
    <<~EOS
      Register the Native Messaging Host for your browsers:
        #{bin}/lombokdownload-nmh install --chrome-id <ID> --firefox-id <ID>
    EOS
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/lombokdownload --version")
  end
end
