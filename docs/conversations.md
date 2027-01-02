# Conversations

llama-chat keeps conversations in its own database, and not in llama-lb. They stay until the user deletes them. They do not depend on the API key, and the model can be changed in the middle of one.

**Conversations are stored without encryption**, as llama-lb does with what it stores. Whoever can read the database file can read them. Through the API, users reach only their own. llama-chat has no admins who can read those of others. The models can search the [earlier conversations](memory.md) of the same user, unless that is switched off.

For a backup, copy the database and keep `security.secret`. While the server runs, copy it with `sqlite3 llama-chat.sqlite ".backup copy.sqlite"`, because the newest data is in a second file next to it.

## Titles

A conversation begins with the first line of its first message as the title. After the answer, its model is asked for a better one of a few words. It gets the beginning of the first message and of the answer, and is told that the title must be safe for work, whatever the conversation is about. That is an instruction to the model and not a filter.

A title that the user has chosen is never replaced. If the model is busy or gives no usable answer, the title stays, and the page asks again after the next two answers. These requests use the API key of the user like all others.

## API

For the web page, with its session cookie. Every request that changes something needs the header `X-Requested-With: llama-chat`.

| Request | Meaning |
|---|---|
| `GET /api/conversations` | The conversations of the user, the most recently active first. 50 at a time: `next` is the value of `?after=` for the next page, or null |
| `POST /api/conversations` | Creates one, from `model` and optionally `title`, `effort`, `image_model`, `video_model`, `tools_off` and `skills` |
| `GET /api/conversations/{id}` | One with its `items` |
| `POST /api/conversations/{id}/messages` | Sends a message to the model, see [chat.md](chat.md) |
| `POST /api/conversations/{id}/name` | Lets the model find a title, if the conversation still has its first one. The answer is the conversation with the title that it has then |
| `PATCH /api/conversations/{id}` | Changes `title`, `model`, `effort`, `image_model`, `video_model`, `tools_off`, `skills` or several of them |
| `DELETE /api/conversations/{id}` | Deletes one with everything in it |

A title has at most 200 characters, and is empty until someone sets it or sends the first message. Items are messages, tool calls and their results, in the format of the input items of the Responses API. What only the page needs is in `llama_chat`, see [chat.md](chat.md). `effort` is how much the chat model [thinks](chat.md#effort), and empty for its default. `image_model` and `video_model` are those for the [tools for pictures and videos](media.md), and empty if the chat model chooses. `tools_off` has the names of [servers and tools](tools.md) that are switched off, and `skills` those of [skills](skills.md) that are always loaded. Times are Unix milliseconds.

Errors look like `{"error": "not-found"}`. A conversation of another user is also just `not-found`.
