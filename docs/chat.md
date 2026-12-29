# Answers of the model

`POST /api/conversations/{id}/messages` sends a message to the model of the conversation and streams the answer. When the model calls tools, llama-chat runs them and asks the model again, until it answers. The browser has no part in that. The tools come from MCP servers, see [tools.md](tools.md).

## Commands

A message can begin with a command. After `/`, the page shows those that are available.

| Command | Meaning |
|---|---|
| `/image`, `/video` | Sends the message to a model for [images or videos](media.md), like the buttons above it |
| `/xlsx`, `/docx`, `/pptx`, and all other [skills](skills.md) | Switches the skill on for the conversation, like the menu **Skills** |

The page takes the command out of the text, so the server and the model do not see it. Anything else that begins with `/` is normal text.

## Messages

The body is `{"text": "…"}`, and optionally:

| Field | Meaning |
|---|---|
| `pictures` | The ids of pictures in this conversation that come with the message |
| `media` | Sends the message to a model for [images or videos](media.md) instead: `kind` (`image` or `video`), `model`, and optionally `size` such as `1024x1024`, `n` (images, 1 to 4) or `seconds` (videos, 1 to 60) |

For new pictures, the body is a form with this JSON as `message` and each picture as `file`. The text can be missing if there are pictures.

With `{}`, the model answers the last message again, or goes on after its last call. That is for a retry after an error, and is refused if there is an answer already. `{"again": true}` first removes everything after the last message of the user, and then answers it, with the same `media` as before. The old answer is gone, also if the new one fails.

## Events

The answer is a stream of server-sent events, with JSON as data:

| Event | Data |
|---|---|
| `text`, `reasoning` | `delta`: the next piece |
| `question` | The first one, if new pictures came with the message. `files` has all its pictures as they are stored |
| `tool_call` | `id`, `name` and `arguments`, as the model wrote them. The tool runs now |
| `tool_result` | `id`, `output`, `is_error` and `files`, each with `id`, `name`, `mime` and `size`. `videos`, if there are any, has the ids of [videos](media.md#videos) that are being made |
| `media` | `files` and `videos` of a model for images or videos |
| `done` | The last one. `conversation` with its current title, and `cut_off`: whether the answer ended at the limit for its length |
| `error` | The last one, in place of `done`. `error` is a code, and `message` the reason of the engine, if it gave one |

| Code in `error` | Meaning |
|---|---|
| `model-busy` | All slots of llama-lb are in use |
| `model-failed` | The model gave an error or broke off, for example because the conversation is too long for it |
| `model-not-found` | llama-lb does not have the model, or the user may not use it |
| `too-many-steps` | The model has called tools 20 times in a row without an answer |
| `stopped` | The server is stopping |
| `not-logged-in`, `not-found`, `unavailable` | As for other requests. `not-found`: the user has deleted the conversation |

What is known before the stream begins comes as a normal error with a status, such as 409 `answering` when the conversation is already getting an answer, 413 `too-large`, 415 `not-a-picture` or 507 `storage-full`.

## Stopping

To stop an answer, close the connection. The model stops at once and its slot in llama-lb becomes free. A running tool is cancelled. What was written so far stays in the conversation, also after an error. Closing the page or losing the connection has the same effect.

## Which API is used

llama-chat uses `/v1/responses` if `/v1/models` of llama-lb lists `responses` in `api` for the model, and otherwise `/v1/chat/completions`. llama-lb 0.11 and older does not list `api`, so there it is always Chat Completions. If only some backends of a model have Responses, llama-chat only uses those.

The model gets the whole conversation each time, and nothing is stored in llama-lb. A few things differ from what is stored:

- `llama_chat` of an item is not sent. It has files and videos, `media` as it was asked, and whether a call failed. The model gets notes instead, such as `[The user has attached picture 2.]`, and the [pictures of the user](media.md#pictures-of-the-user).
- [Skills](skills.md) that the user has switched on come first, as a system message. There is no other one.
- Reasoning is only sent back while the model works on the same message, and only with Responses.
- Messages that follow each other without an answer are joined, because many models need the roles to alternate.
- If the arguments of a call are not a JSON object, the tool does not run. The model gets the error, and `{}` is stored in their place.

A conversation is not shortened when it becomes too long for the model.
