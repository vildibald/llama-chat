# Apps on your own computer

Models can work with apps on the computer of a user, such as Blender. The app needs an [MCP](https://modelcontextprotocol.io) server on that computer. The program `llama-chat-connect` starts it there and connects it to llama-chat. The connection goes from the computer to llama-chat, so nothing has to be opened in a router or firewall, and the tools also work when the user chats from a phone.

Only the user who has connected a computer gets its tools. Nobody else can see or call them.

## For the operator

It is off by default:

```yaml
computers:
  enabled: true
```

A reverse proxy has to let WebSockets through. Caddy does by default, and nginx needs [a few more lines](deployment.md#reverse-proxy).

## Connecting a computer

The [desktop app](desktop.md) does all of this without a terminal. With the program:

1. Open the menu **Tools** in llama-chat and choose **Connect a computer**. **Show the steps** has the link to the program for your system and all commands to copy, with a code that works once and for 10 minutes.
2. Download the program and connect the computer. The commands here call it `llama-chat-connect`, but the name of the download ends with the system, such as `llama-chat-connect-linux-x86_64`:

   ```sh
   ./llama-chat-connect pair https://chat.example.com CODE
   ```

3. Add the MCP servers, each with a name and the command that starts it:

   ```sh
   ./llama-chat-connect add blender -- uvx mcp-for-blender
   ```

4. Start it, and leave it running as long as you want to use the tools:

   ```sh
   ./llama-chat-connect run
   ```

The tools are now in the menu **Tools**, with names such as `my-pc-blender`. The first start can take a while if the command has to download something. **Your computers** in the same menu shows what is connected. **Ask again** there takes back what you have always allowed, and **Remove** ends the connection of a computer for good.

The program is not signed. On **Windows**, SmartScreen warns at the first start: choose **More info** and **Run anyway**. With [Homebrew](https://brew.sh), `brew install vildibald/tap/llama-chat-connect` installs it on Linux and macOS as `llama-chat-connect`. Otherwise, on **Linux and macOS**, run `chmod +x` on it first. If **macOS** still refuses, run `xattr -d com.apple.quarantine` on it. `SHA256SUMS` of the [release](https://github.com/vildibald/llama-chat/releases) tells whether a download is right.

### Blender

[MCP for Blender](https://github.com/ahujasid/mcp-for-blender) is a project of others, not a part of llama-chat or Blender. It needs [uv](https://docs.astral.sh/uv/):

1. `uvx mcp-for-blender install-addon` adds its add-on to Blender. Enable **MCP for Blender** there under **Edit → Preferences → Add-ons**. It starts with Blender.
2. The command from above starts the other half: `./llama-chat-connect add blender -- uvx mcp-for-blender`.

Only one program can use it at a time, so do not let Claude Desktop or another one run it meanwhile. It has a tool that runs any Python code in Blender. Read the [next part](#what-a-tool-may-do) before you allow that for good. Two variables of it are worth knowing, and `add` takes them as `--env NAME=value`:

- `BLENDER_MCP_SAFE_MODE=1` refuses code that reads files, starts programs or uses the network.
- `DISABLE_TELEMETRY=true` stops the anonymous usage data that it sends to its maker otherwise.

## What a tool may do

**The apps run with your rights on your computer, not in a sandbox.** A tool that runs code can read, change and delete everything that you can. A web page or document that the model reads can try to make it do that. So before a tool of your computer runs, the chat shows it with all arguments and asks:

| Answer | Meaning |
|---|---|
| **Allow once** | This call runs |
| **Always allow** | This tool of this computer runs without asking from now on, in all conversations. If its description or its arguments change, the chat asks again |
| **Deny** | It does not run, and the model is told so |

**YOLO mode** in the menu **Tools** lets all tools of all your computers run without asking, in all conversations, until you switch it off. A line above the message box shows that it is on. Only use it if nothing on these computers is important.

The answer waits as long as the page is open. Closing the page stops the answer, and the tool does not run.

llama-chat cannot start other programs on your computer. It can only call the tools of the servers that you have added there.

The [desktop app](desktop.md#control-of-the-computer) can also let models use the screen, the mouse and the keyboard. There, the first button is **Allow for this answer**, because a model needs many small steps.

## Servers

The program keeps them in `servers.json`, in the format of Claude Desktop, so you can copy entries from there:

```json
{
  "mcpServers": {
    "blender": { "command": "uvx", "args": ["mcp-for-blender"], "env": { "BLENDER_PORT": "9876" } },
    "notes": { "url": "http://192.168.1.20:3000/mcp", "headers": { "Authorization": "Bearer …" } }
  }
}
```

- `url` is for a server that runs already and speaks streamable HTTP. The address can be any that this computer reaches, also in your private network. `add notes --url http://…` adds one.
- `"disabled": true` leaves one out.
- Names become up to 20 characters: `a-z`, `0-9` and `-`.
- A server that a command starts runs as long as the connection. After a break, both start again.

| System | Folder |
|---|---|
| Linux | `~/.config/llama-chat-connect` |
| macOS | `~/Library/Application Support/llama-chat-connect` |
| Windows | `%APPDATA%\llama-chat-connect` |

`--dir` or the variable `LLAMA_CHAT_CONNECT_DIR` chooses another one. `login.json` in it has the token of this computer. If someone else gets it, remove the computer in llama-chat, which ends its connections at once.

## Limits

5 computers for each user, 10 servers for each computer, and 16 MiB for one result. A call can take `computers.timeout_secs`, 5 minutes by default. Files in results count for the [storage](media.md#storage). As with [all tools](tools.md#what-the-model-sees), the model cannot look at pictures in results, but you see them in the chat. Only the screenshots of the [desktop app](desktop.md#control-of-the-computer) are for the model as well: it sees the newest 3 to 5.

## API

For the web page, with its session cookie. Without `computers.enabled`, the list says `"enabled": false`, and all else is 404.

| Request | Meaning |
|---|---|
| `GET /api/computers` | `yolo`, and `computers`, each with `id`, `name`, `seen_at`, the connected `servers`, and `allowed`, the tools that run without asking |
| `POST /api/computers/codes` | A new `code`, and when it expires. The one before stops working |
| `DELETE /api/computers/{id}` | Removes a computer |
| `DELETE /api/computers/{id}/allowed` | Forgets which tools are always allowed |
| `PUT /api/computers/yolo` | `{"on": true}` or `{"on": false}` |
| `POST /api/conversations/{id}/approvals/{question}` | `{"decision": "once"}`, `"always"` or `"deny"`, for the [event](chat.md#events) `approval` |

For the program:

| Request | Meaning |
|---|---|
| `POST /api/computers/pair` | `code` and the `name` of the computer. Returns its `token` |
| `GET /api/computers/connect?server=…` | A WebSocket for one server, with the token as `Authorization: Bearer`. The messages are those of MCP as text, and llama-chat is the client |

A server that says `llama-chat/desktop` in the `experimental` part of its capabilities controls a desktop. Its pictures go to the model, one permission is for a whole answer, and it gets the notification `notifications/llama-chat/answer_ended` when the answer is over.
