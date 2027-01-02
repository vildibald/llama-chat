# Answers of the model

`POST /api/conversations/{id}/messages` sends a message to the model of the conversation and streams the answer. When the model calls tools, llama-chat runs them and asks the model again, until it answers. The browser has no part in that. The tools come from MCP servers, see [tools.md](tools.md).

## Commands

A message can begin with a command. After `/`, the page shows those that are available.

| Command | Meaning |
|---|---|
| `/xlsx`, `/docx`, `/pptx`, and all other [skills](skills.md) | Switches the skill on for the conversation, like the menu **Skills** |

The page takes the command out of the text, so the server and the model do not see it. Anything else that begins with `/` is normal text.

## Messages

The body is `{"text": "…"}`, and optionally:

| Field | Meaning |
|---|---|
| `pictures` | The ids of pictures in this conversation that come with the message |
| `media` | Sends the message to a model for [images or videos](media.md) instead: `kind` (`image` or `video`), `model`, and optionally `size` such as `1024x1024`, `n` (images, 1 to 4) or `seconds` (videos, 1 to 60) |

For new pictures and [other files](#files), the body is a form with this JSON as `message` and each file as `file`. The text can be missing then.

With `{}`, the model answers the last message again, or goes on after its last call. That is for a retry after an error, and is refused if there is an answer already. `{"again": true}` first removes everything after the last message of the user, and then answers it, with the same `media` as before. The old answer is gone, also if the new one fails.

## Effort

Under **Models**, users choose how much the chat model of a conversation thinks. The levels are the `reasoning_efforts` that the configuration of llama-lb has for the model. Without any, there is nothing to choose.

With **Automatic**, or if the model does not have the chosen level, it gets its `default_reasoning_effort`. Without one, no level is sent, and the engine decides. Titles of conversations and names of pictures are always found without a level, because they should not take long.

This needs a llama-lb that lists both in `/v1/models`, which 0.15.2 and older do not.

## Files

A message can have 4 files besides its pictures, 20 MB together. The model gets their text, so this works with every chat model.

| Type | What the model reads |
|---|---|
| Text, Markdown, CSV, JSON, code, HTML | The text as it is, in UTF-8, or in UTF-16 with a byte order mark |
| `.docx` | Text and tables. Comments, headers, footers and footnotes only with the [skill](skills.md) `read-docx` |
| `.xlsx` | All sheets as tables, with number formats, the results of formulas and the formulas |
| `.pptx` | Text, tables, the numbers of charts, and notes |
| `.pdf` | The text of all pages. Tables can come out in another order |

- **The content decides** about the type, not the name.
- **Refused with a reason:** PDF files with nothing but scans, files with a password, old formats (`.doc`, `.xls`, `.ppt`), RTF, archives and everything else that is not text. A photo of a page works with models that can see.
- **PDF and Office files need [chat-docs](documents.md)** in the same version. Without it, only text files can be read.
- **Long files:** the model gets the first 40,000 characters of all files of a message together, about 10,000 tokens. It reads the rest with the built-in tool `files__read_file`, if that is not switched off. More than 2 million characters of a PDF or Office file are not read.
- **Pictures in documents** are left out.
- **Numbers:** the model names a file by its number, such as file 1. Office files that tools have made count too, so that it can [change](documents.md#changing-a-file) them.
- The original is stored with its text, counts for the [storage](media.md#storage), and is deleted with the conversation. Models for images and videos do not take documents.

## Events

The answer is a stream of server-sent events, with JSON as data:

| Event | Data |
|---|---|
| `text`, `reasoning` | `delta`: the next piece |
| `question` | The first one, if new files came with the message. `files` has all of them as they are stored. Documents have `chars`, the length of their text |
| `tool_call` | `id`, `name` and `arguments`, as the model wrote them. The tool runs now, or asks first |
| `approval` | A tool on a [computer of the user](computers.md#what-a-tool-may-do) asks whether it may run. `id` is that of the question, `call` that of the call, and `computer` and `tool` are names for the user. With `"whole_answer": true`, `once` is for all calls of this tool in the answer. The answer goes on after the decision |
| `search` | The page makes a [search](web.md#exa-in-the-browser) for the server: a POST of `body` as JSON to `url`. It sends the `status` and `text` of the answer to `/api/conversations/{id}/searches/{id of the event}`, with status 0 if there was none. Without that, the answer goes on after 20 seconds |
| `approved` | The tool of `call` runs now |
| `tool_result` | `id`, `output`, `is_error` and `files`, each with `id`, `name`, `mime` and `size`. `videos`, if there are any, has the ids of [videos](media.md#videos) that are being made, and `model` is the one that made them, for the [tools for images and videos](media.md) |
| `media` | `files` and `videos` of a model for images or videos |
| `done` | The last one. `conversation` with its current title, and `cut_off`: whether the answer ended at the limit for its length |
| `error` | The last one, in place of `done`. `error` is a code, and `message` the reason of the engine, if it gave one |

| Code in `error` | Meaning |
|---|---|
| `model-busy` | All slots of llama-lb are in use |
| `model-failed` | The model gave an error or broke off, for example because the conversation is too long for it |
| `model-not-found` | llama-lb does not have the model, or the user may not use it |
| `too-many-steps` | The model has called tools 20 times in a row without an answer, or 100 times for the [control of a computer](desktop.md#control-of-the-computer) |
| `stopped` | The server is stopping |
| `not-logged-in`, `not-found`, `unavailable` | As for other requests. `not-found`: the user has deleted the conversation |

What is known before the stream begins comes as a normal error with a status, such as 409 `answering` when the conversation is already getting an answer, 413 `too-large`, 415 `not-a-picture`, 415 `unreadable-file` with the reason in `message`, 400 `too-many-files` or 507 `storage-full`.

## Stopping

To stop an answer, close the connection. The model stops at once and its slot in llama-lb becomes free. A running tool is cancelled. What was written so far stays in the conversation, also after an error. Closing the page or losing the connection has the same effect.

## Which API is used

llama-chat uses `/v1/responses` if `/v1/models` of llama-lb lists `responses` in `api` for the model, and otherwise `/v1/chat/completions`. llama-lb 0.11 and older does not list `api`, so there it is always Chat Completions. If only some backends of a model have Responses, llama-chat only uses those.

The model gets the whole conversation each time, and nothing is stored in llama-lb. A few things differ from what is stored:

- `llama_chat` of an item is not sent. It has files and videos, the `model` that made them, `media` as it was asked, and whether a call failed. The model gets notes instead, such as `[The user has attached picture 2.]` or `["Plan.docx" is file 3.]`, the texts of [files](#files), and the [pictures of the user](media.md#pictures-of-the-user).
- [Skills](skills.md) that the user has switched on and the [notes about the user](memory.md) come first, as one system message. There is no other one.
- Reasoning is only sent back while the model works on the same message, and only with Responses.
- Messages that follow each other without an answer are joined, because many models need the roles to alternate.
- If the arguments of a call are not a JSON object, the tool does not run. The model gets the error, and `{}` is stored in their place.

A conversation is not shortened when it becomes too long for the model.
