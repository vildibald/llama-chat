# Conversations

llama-chat keeps conversations in its own database, and not in llama-lb. They stay until the user deletes them. They do not depend on the API key, and the model can be changed in the middle of one.

**Conversations are stored without encryption**, as llama-lb does with what it stores. Whoever can read the database file can read them. Through the API, users reach only their own. llama-chat has no admins who can read those of others.

For a backup, copy the database and keep `security.secret`. While the server runs, copy it with `sqlite3 llama-chat.sqlite ".backup copy.sqlite"`, because the newest data is in a second file next to it.

## API

For the web page, with its session cookie. Every request that changes something needs the header `X-Requested-With: llama-chat`.

| Request | Meaning |
|---|---|
| `GET /api/conversations` | The conversations of the user, the most recently active first. 50 at a time: `next` is the value of `?after=` for the next page, or null |
| `POST /api/conversations` | Creates one, from `model` and optionally `title`, `tools_off` and `skills` |
| `GET /api/conversations/{id}` | One with its `items` |
| `POST /api/conversations/{id}/messages` | Sends a message to the model, see [chat.md](chat.md) |
| `PATCH /api/conversations/{id}` | Changes `title`, `model`, `tools_off`, `skills` or several of them |
| `DELETE /api/conversations/{id}` | Deletes one with everything in it |

A title has at most 200 characters, and is empty until someone sets it or sends the first message. Items are messages, tool calls and their results, in the format of the input items of the Responses API. What only the page needs is in `llama_chat`, see [chat.md](chat.md). `tools_off` has the names of [servers and tools](tools.md) that are switched off, and `skills` those of [skills](skills.md) that are always loaded. Times are Unix milliseconds.

Errors look like `{"error": "not-found"}`. A conversation of another user is also just `not-found`.
