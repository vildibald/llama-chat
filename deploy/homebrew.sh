#!/usr/bin/env bash
# Writes the formula and the cask of a release into a clone of vildibald/homebrew-tap:
# deploy/homebrew.sh VERSION SHA256SUMS TAP
set -euo pipefail

version=$1
sums=$(realpath "$2")
cd "$3"
mkdir -p Formula Casks

sum() {
  local found
  found=$(awk -v file="$1" '$2 == file { print $1 }' "$sums")
  if ! [[ "$found" =~ ^[0-9a-f]{64}$ ]]; then
    echo "$1 is not in SHA256SUMS" >&2
    return 1
  fi
  echo "$found"
}

connect_mac=$(sum llama-chat-connect-macos-arm64)
connect_arm=$(sum llama-chat-connect-linux-arm64)
connect_intel=$(sum llama-chat-connect-linux-x86_64)

cat > Formula/llama-chat-connect.rb <<RUBY
# Made by deploy/homebrew.sh of llama-chat.
class LlamaChatConnect < Formula
  desc "Connects the MCP servers on your computer to llama-chat"
  homepage "https://github.com/vildibald/llama-chat"
  version "$version"
  license "MIT"

  on_macos do
    depends_on arch: :arm64

    on_arm do
      url "https://github.com/vildibald/llama-chat/releases/download/v$version/llama-chat-connect-macos-arm64"
      sha256 "$connect_mac"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/vildibald/llama-chat/releases/download/v$version/llama-chat-connect-linux-arm64"
      sha256 "$connect_arm"
    end
    on_intel do
      url "https://github.com/vildibald/llama-chat/releases/download/v$version/llama-chat-connect-linux-x86_64"
      sha256 "$connect_intel"
    end
  end

  def install
    bin.install Dir["llama-chat-connect-*"].first => "llama-chat-connect"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/llama-chat-connect --version")
  end
end
RUBY

app=$(sum llama-chat-desktop-macos-arm64.dmg)

cat > Casks/llama-chat.rb <<RUBY
# Made by deploy/homebrew.sh of llama-chat.
cask "llama-chat" do
  version "$version"
  sha256 "$app"

  url "https://github.com/vildibald/llama-chat/releases/download/v#{version}/llama-chat-desktop-macos-arm64.dmg"
  name "llama-chat"
  desc "Chat for self-hosted models behind llama-lb"
  homepage "https://github.com/vildibald/llama-chat"

  depends_on arch: :arm64
  depends_on macos: :monterey

  app "llama-chat.app"

  # The app is ad-hoc signed, not notarized, so Gatekeeper would refuse to open it.
  postflight_steps do
    run "/usr/bin/xattr", args: ["-dr", "com.apple.quarantine", "{{appdir}}/llama-chat.app"]
  end

  uninstall quit: "io.github.vildibald.llama-chat"

  zap trash: [
    "~/Library/Application Support/io.github.vildibald.llama-chat",
    "~/Library/Application Support/llama-chat-connect",
    "~/Library/Caches/io.github.vildibald.llama-chat",
    "~/Library/WebKit/io.github.vildibald.llama-chat",
  ]
end
RUBY
