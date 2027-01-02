# Desktop app

llama-chat as an app for Linux, macOS and Windows. It shows the page of your server in a window of its own, and connects the [MCP servers on your computer](computers.md) without a terminal. It uses the web view of the system instead of bringing a browser along, so it is small, and it updates its page with the server.

It needs llama-chat on a server that you reach with `https://`. Conversations and files stay there.

## Install

From the [latest release](https://github.com/vildibald/llama-chat/releases/latest):

| System | File |
|---|---|
| Debian, Ubuntu (22.04 or newer) | `llama-chat-desktop-linux-x86_64.deb`, or `-arm64`. Install it with `sudo apt install ./FILE` |
| Fedora, openSUSE | `llama-chat-desktop-linux-x86_64.rpm`, or `-arm64` |
| Other Linux | `.tar.gz` with only the program. It needs WebKitGTK 4.1 and GStreamer |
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

## Control of the computer

Models can also use the computer itself: they see the screen, move the mouse and type. It is off at first. Connect this computer, then switch on **Let models use the screen, mouse and keyboard** in **Your computers**. The app asks whether you want that, and then your system can ask as well. In your conversations, the tool is called `computer`. Only models that see pictures get it.

1. Ask for something, such as "Open the text editor and write a shopping list".
2. The chat asks once in each answer whether the model may begin. **Always allow** and YOLO mode work as with [other tools](computers.md#what-a-tool-may-do).
3. The window of llama-chat disappears, and a **golden border** is around the screen as long as the model is in control. After the answer, the window comes back.

To take the control back, press **Stop** on the border, or **Stop the model on this computer** in the menu of the tray icon. The model then cannot begin again in this answer. It also ends with the answer, without a connection, and after 5 minutes in which the model does nothing.

**A model in control can do everything that you can**, in all programs and pages that you are logged in to. Text on the screen, such as in a mail or on a web page, can mislead it. So close what it does not need, stay there, and do not let it work with money or passwords. The app itself refuses changes of its servers during that time, but the model could open llama-chat in a browser. The screenshots go to your llama-chat server and to the model, and are kept with the conversation.

| System | What it needs |
|---|---|
| Linux with Wayland | A desktop with the portal for remote control, such as GNOME or KDE, XWayland for the border, and the package `gstreamer1.0-pipewire` (Fedora: `pipewire-gstreamer`). The system asks once. Choose the screen there. In GNOME, also switch on **Allow Remote Interaction** and **Remember This Selection**, and leave **Allow Clipboard Access** on. To choose again, switch the control off and on |
| Linux with X11 | Nothing else |
| macOS | **Screen Recording** and **Accessibility** for llama-chat in **System Settings → Privacy & Security**. As the app is not signed with a paid certificate, macOS can ask again after an update |
| Windows | Nothing else. Windows that run as administrator do not take its clicks |

On Wayland, lines with letters such as `č` or `€` go through the clipboard, as GNOME leaves out those that your keyboard does not have. What you had copied comes back afterwards if it was text.

Only one screen is used: on Wayland the one that you have chosen, otherwise the main one. The rest of a computer with more screens stays out of sight for the model. So far, nobody has tried this on macOS and Windows.

## Without a window

If a server is switched on, the app goes on when you close the window, so that you can use its tools from a phone. This frees most of the memory. An icon in the tray opens the window again or quits the app. Where the desktop has no tray, start the app again to open the window, and run `llama-chat-desktop --quit` to end it. Without a server, closing the window quits the app.

## Good to know

- Downloads go to your folder for downloads and overwrite nothing.
- Links to other pages open in your browser.
- **Use another llama-chat** in **Your computers** or at the login changes the server.
- If the window stays empty on Linux with an NVIDIA card, start the app with `WEBKIT_DISABLE_DMABUF_RENDERER=1`.
- Videos on Linux need the codecs of GStreamer, such as the packages `gstreamer1.0-plugins-good` and `gstreamer1.0-libav`.
- A server at `http://localhost` only works for a login if the web view accepts its cookie. WebKit, on Linux and macOS, does not.
