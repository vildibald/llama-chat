# Memory

What models know from earlier conversations: short **notes** about the user, which every conversation gets, and a **search** in what was said before. Each user has their own, and admins cannot see it.

## Notes

The chat model saves a note on its own when the user mentions something lasting, such as their work or how they want their answers, or when they ask for it. The chat then shows **Noted: …**, and the next message in any conversation gets it.

The model is told to note only what the user has said about themself, and no secrets. That is an instruction and not a filter, so look at the notes from time to time. The most common mistake: a text to translate or correct says "I am a doctor", and the model takes that for the user.

**Memory** at the bottom of the sidebar shows all notes, to add, change and delete them. A user can have 100 notes with 300 characters each, and 8,000 characters together, because they come with every message. When there is no room, the model is asked to join or delete some.

Deleting a conversation does not delete the notes from it, and "Answer again" keeps them, too.

## Search

When the user refers to something from before, the model searches the other conversations of the user, also those from before llama-chat had a memory. It gets up to 8 conversations with the parts that fit, and can read one in pieces of 20,000 characters.

- Only messages of the user and the model are searched, not reasoning, results of tools and the text of attached files.
- It looks for words, not for their meaning. Case and accents do not matter, and longer words are also found with other endings. Chinese, Japanese and Thai, which have no spaces between words, are found only from the beginning of a sentence.

## Switching it off

| Where | Effect |
|---|---|
| **memory** in the menu **Tools** | This conversation gets no notes, saves none and does not search. Others do not find it |
| **Use the memory** in **Memory** | The same for all conversations of the user. The notes stay until they are deleted |
| `memory.enabled: false` in the [config](configuration.md) | Nobody has a memory. Notes stay in the database |

## Tools

They are built in, and the model gets them with every message.

| Tool | Does |
|---|---|
| `memory__save` | Saves a note, or replaces one by its number |
| `memory__delete` | Deletes a note by its number |
| `memory__search` | Finds conversations by words. Without words: the latest ones |
| `memory__read` | Reads a conversation from the search |

- **Some engines refuse tools**, see [tools.md](tools.md#before-you-add-a-server). Then switch the memory off for the server.
- **Notes are a system message.** Without notes and skills, there is none, because some models refuse it.
- After a note changes, the engine reads the whole conversation once more at the next message.

[What a manipulated text can do](security.md#models-and-tools) with it.

## API

For the web page, with its session cookie. Every request that changes something needs the header `X-Requested-With: llama-chat`.

| Request | Meaning |
|---|---|
| `GET /api/memory` | `on`, and `notes`, each with `id`, `text` and `updated_at` |
| `PUT /api/memory` | Switches it on or off, with `{"on": false}` |
| `POST /api/memory/notes` | Adds a note, from `text` |
| `PUT /api/memory/notes/{id}` | Changes its `text` |
| `DELETE /api/memory/notes/{id}` | Deletes one |
| `DELETE /api/memory/notes` | Deletes all |

400 `too-many-notes` means that there is no room. `GET /auth/me` has `memory`, whether the server has one.
