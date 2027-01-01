# Tools

Models can call the tools of [MCP](https://modelcontextprotocol.io) servers. llama-chat connects to the servers in its config over streamable HTTP, offers their tools to the model and runs the calls. Local servers over stdio are not supported.

```yaml
mcp_servers:
  docs:
    url: http://chat-docs:8090/mcp
    headers:
      Authorization: Bearer ${MCP_DOCS_KEY}
```

The server `docs` makes [Office documents](documents.md) and is a part of llama-chat. The settings are in [configuration.md](configuration.md).

Users can add tools for themselves, from [apps on their own computers](computers.md).

There are also built-in tools for [images and videos](media.md), if the user has models for them, for loading [skills](skills.md), for the [memory](memory.md), for the [web](web.md), and for reading on in long [files](chat.md#files) of the user.

## Before you add a server

- **Tools run without asking.** Users see each call in the chat, can stop the answer and can switch tools off. So only add servers whose tools every user may run.
- **Results are untrusted.** A web page or document that a tool reads can try to make the model call other tools. Be careful with a server that reads foreign content next to one that can change or send something.
- **All users share the headers.** The server cannot tell them apart. Do not add the `/mcp` of llama-lb: everything would count for the one API key in the config, and the [built-in tools](media.md) do the same.
- **Many tools make every request longer**, and small models choose worse between them. A [skill](skills.md#tools-of-a-skill) can hold tools back until they are needed.
- **Some engines refuse tools**, for example vLLM without `--enable-auto-tool-choice`. Then messages fail with the reason of the engine, until the user switches the tools off in the conversation.

## Connections

llama-chat starts without waiting for the servers. It asks each one for its tools every minute, so changes and failures show up by themselves. While a server is away, its tools are missing, the chat goes on without them, and llama-chat tries again at least once a minute. The log says when a server goes and comes back.

A call that fails or takes longer than `timeout_secs` ends with an error that the model can read.

## What the model sees

- A tool is called `server__tool`. Characters other than letters, digits, `_` and `-` become `_`. Names over 64 characters, or that would then be the same, end with a hash.
- Schemas of the arguments are simplified, because local models know only a part of the standard: references are filled in, and what refers to itself accepts anything.
- The grammar that llama.cpp makes for Gemma can lose fields in lists of different objects, although the model wrote them. For a server of your own: give each kind of object a required field that the others do not have, avoid optional fields, and put an example into the description.
- Text of a result, up to 100,000 characters. Structured data only if there is no other content.
- Pictures and other files only as a note with name, type and size. **The model cannot look at them**, unless the user attaches a picture to a message.

## Files

Pictures, sound and other binary content of a result are stored in the database, and shown or offered as a download. They are deleted with the conversation, and when the answer is replaced with "Answer again". The space is then used for new data, but the database file does not become smaller.

A server sends a file with a name as an embedded resource with a `blob`. The name is the last part of its `uri`, such as `file:///report.xlsx`. One result can have 64 MiB, in which files are base64. When the [storage](media.md#storage) of the user is full, files are left out, and the model is told so.

Only the owner of the conversation can load a file. PNG, JPEG, WebP, GIF, MP4 and WebM are shown. Everything else, also SVG and HTML, is only a download, because it could contain scripts.

## API

For the web page, with its session cookie.

| Request | Meaning |
|---|---|
| `GET /api/tools` | `servers`, each with `name`, `online` and `tools`. A tool has `name`, `title` and `description` |
| `GET /api/files/{id}` | The content of a file |

A conversation has `tools_off`, the names of servers and tools that are switched off. New ones are on.
