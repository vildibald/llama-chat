# Desktop app

llama-chat as an app for Linux, macOS and Windows. It shows the page of your server in a window of its own, and connects the [MCP servers on your computer](computers.md) without a terminal. It uses the web view of the system instead of bringing a browser along, so it is small, and it updates its page with the server.

It needs llama-chat on a server that you reach with `https://`. Conversations and files stay there.

## Install

From the [latest release](https://github.com/vildibald/llama-chat/releases/latest):

| System | File |
|---|---|
| Debian, Ubuntu (22.04 or newer) | `llama-chat-desktop-linux-x86_64.deb`, or `-arm64`. Install it with `sudo apt install ./FILE` |
| Fedora, openSUSE | `llama-chat-desktop-linux-x86_64.rpm`, or `-arm64` |
| Other Linux | `.tar.gz` with only the program. It needs WebKitGTK 4.1 |
| macOS (Apple Silicon) | `llama-chat-desktop-macos-arm64.dmg` |
| Windows | `llama-chat-desktop-windows-x86_64.msi` |

On macOS, [Homebrew](https://brew.sh) also has it:

```sh
brew install --cask vildibald/tap/llama-chat
```

The app is not signed with a paid certificate:

- **macOS** refuses to open the app from the `.dmg` at first. Run `xattr -dr com.apple.quarantine /Applications/llama-chat.app` once. Homebrew does this for you.
- **Windows** warns at the installation: choose **More info** and **Run anyway**.

`SHA256SUMS` of the release tells whether a download is right.

## Login

With [single sign-on](login.md), the button opens your own browser. There you log in as always, also with passkeys and a password manager, and the app then has a session of its own. The provider needs no changes for that.

## MCP servers on your computer

If the operator [allows it](computers.md#for-the-operator), open the menu **Tools** and choose **Connect a computer**:

1. **Connect this computer**.
2. **Add an MCP server**, with a name and the command that starts it, such as `uvx mcp-for-blender`, or with the address of one that runs already. The app shows the whole command in a window of the system and asks whether it may run. A web page cannot press that button, so only allow what you have just added yourself.

Read [what a tool may do](computers.md#what-a-tool-may-do) as well.

The servers are in the same [`servers.json`](computers.md#servers) as those of `llama-chat-connect`, so the app takes over what you have there. Only one of the two can run at a time.

## Without a window

If a server is switched on, the app goes on when you close the window, so that you can use its tools from a phone. This frees most of the memory. An icon in the tray opens the window again or quits the app. Where the desktop has no tray, start the app again to open the window, and run `llama-chat-desktop --quit` to end it. Without a server, closing the window quits the app.

## Good to know

- Downloads go to your folder for downloads and overwrite nothing.
- Links to other pages open in your browser.
- **Use another llama-chat** in **Your computers** or at the login changes the server.
- If the window stays empty on Linux with an NVIDIA card, start the app with `WEBKIT_DISABLE_DMABUF_RENDERER=1`.
- Videos on Linux need the codecs of GStreamer, such as the packages `gstreamer1.0-plugins-good` and `gstreamer1.0-libav`.
- A server at `http://localhost` only works for a login if the web view accepts its cookie. WebKit, on Linux and macOS, does not.
