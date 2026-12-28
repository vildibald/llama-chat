# Answers of the model

`POST /api/conversations/{id}/messages` sends a message to the model of the conversation and streams the answer. When the model calls tools, llama-chat runs them and asks the model again, until it answers. The browser has no part in that. The tools come from MCP servers, see [tools.md](tools.md).

The body is `{"text": "…"}`. With `{}`, the model answers the last message again, or goes on after its last call. That is for a retry after an error, and is refused if there is an answer already. `{"again": true}` first removes everything after the last message of the user, and then answers it. The old answer is gone, also if the new one fails.

## Events

The answer is a stream of server-sent events, with JSON as data:

| Event | Data |
|---|---|
| `text`, `reasoning` | `delta`: the next piece |
| `tool_call` | `id`, `name` and `arguments`, as the model wrote them. The tool runs now |
| `tool_result` | `id`, `output`, `is_error` and `files`, each with `id`, `name`, `mime` and `size` |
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

What is known before the stream begins comes as a normal error with a status, such as 409 `answering` when the conversation is already getting an answer.

## Stopping

To stop an answer, close the connection. The model stops at once and its slot in llama-lb becomes free. A running tool is cancelled. What was written so far stays in the conversation, also after an error. Closing the page or losing the connection has the same effect.

## Which API is used

llama-chat uses `/v1/responses` if `/v1/models` of llama-lb lists `responses` in `api` for the model, and otherwise `/v1/chat/completions`. llama-lb 0.11 and older does not list `api`, so there it is always Chat Completions. If only some backends of a model have Responses, llama-chat only uses those.

The model gets the whole conversation each time, and nothing is stored in llama-lb. A few things differ from what is stored:

- `llama_chat` in the result of a tool is not sent. It has the files, and whether the call failed.
- Reasoning is only sent back while the model works on the same message, and only with Responses.
- Messages that follow each other without an answer are joined, because many models need the roles to alternate.
- If the arguments of a call are not a JSON object, the tool does not run. The model gets the error, and `{}` is stored in their place.

A conversation is not shortened when it becomes too long for the model.
