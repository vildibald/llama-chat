# Images and videos

llama-chat gets images and videos from the models that llama-lb has for them, see [its documentation](https://github.com/vildibald/llama-lb/blob/main/docs/media.md). There is nothing to configure here. Every request uses the API key of the user, so the limits and the usage in llama-lb are those of the right person.

The chat model makes them: it calls the built-in [tools](tools.md) `make_image`, `edit_image` and `make_video`. Each is there if the user has a model for it. The user can switch them off in the list of tools, under `media`. An MCP server cannot have that name.

The list of models in the message box has a section for each kind: **Chat model**, **Image model** and **Video model**. The last two are there if the user has several models for that. With **Automatic**, the chat model takes the [preferred one](#preferred-models), or chooses one itself if there is none. Otherwise it should take the chosen one. It can still take another one if the work needs it, such as an upscaler when the user wants to upscale a picture, or if the chosen one cannot do the work. The names of the models tell it what they are for. Below each result the page says which model made it. The choice belongs to the conversation, and a new one begins with the last choice.

| Tool | What the user can ask for |
|---|---|
| `make_image` | Square, landscape, portrait or a large square, and up to 4 variants |
| `edit_image` | The same. Otherwise, the picture keeps its size |
| `make_video` | Landscape or portrait, both also large, and the length. Otherwise, the engine decides about the size |

Variants are made one after the other, because many engines make only one picture at a time. If one fails, those before it are kept.

The page has no other way, but the [API](chat.md#messages) can also send a message directly to such a model.

If the `/mcp` of llama-lb is in `mcp_servers`, remove it: its tools do the same, but with one key for everyone.

## Preferred models

Users with the role `admin` in llama-lb have a button for this next to "Log out". They can prefer one model each for new pictures, changed pictures and videos. That applies to all users, from the next message on, and the list of models says "preferred" next to it.

The tools use the first of these that the user may use and that can do the work:

1. The one that the chat model names. It is told to take the next one of this list, unless the user asks for another one, or the name of another one says that it is made for the work, such as an upscaler.
2. The one that the user has chosen in the conversation.
3. The preferred one.

Without any of them, the tool takes the only model there is, or tells the chat model to choose one. The [editor](editor.md) begins with the preferred model until the user chooses another one there. As for [announcements](announcements.md), the role is taken over at the login.

## Pictures of the user

A message can have 4 pictures, as PNG, JPEG or WebP, by button, paste or drag. **Use** below a picture attaches it to the next message, so it can be changed further. **Edit** opens it in the [editor](editor.md). New ones can have 20 MB together. The page makes pictures smaller that have more than 2048 pixels on a side, and turns photos upright. A message that is sent before that is done waits for it.

| Sent to | Meaning of the pictures |
|---|---|
| Image model | They are changed, combined or upscaled. Upscalers need no text |
| Video model | One picture, with which the video begins |
| Chat model | It looks at them, if `/v1/models` lists `image` in its `input_modalities`. Any other model only learns that they are there, and can still use its tools on them |

A chat model gets the 10 newest pictures that the user has attached, with 20 MB at most. **It does not see pictures that were made**, unless the user attaches them with **Use**. All pictures of a conversation are numbered for the model, which names them by number in its tools.

## Videos

A video takes minutes. llama-chat asks llama-lb for the state every two seconds, and stores the file as soon as it is done. That goes on when the page is closed, and after a restart of llama-chat. The conversation can be used meanwhile.

A video is cancelled with its button, when its conversation is deleted and when its answer is replaced. If there is no video, `error` says why:

| Code in `error` | Meaning |
|---|---|
| `cancelled` | By the user |
| `model-failed` | The engine gave an error. `message` has its reason |
| `video-lost` | The engine has restarted, llama-lb does not know the video any more, or the user got a new API key. Also if it is not done after a day |
| `video-expired` | The engine had deleted the file before llama-chat could load it |
| `video-too-large` | Over 200 MB |

llama-lb does not tell the position in a queue. When all slots are taken, the user gets `model-busy`.

## Storage

Everything is stored in the database, like the [files of tools](tools.md#files), and makes it grow. Each user has 5 GB for pictures, videos and files, with those of the [editor](editor.md), see `limits.storage_mb_per_user` in [configuration.md](configuration.md).

When that is used up, new pictures and videos are refused with `storage-full` until the user deletes conversations, or pictures of the editor. Text goes on working. What is being made at that moment is still stored, so the limit can be exceeded a little.

## API

For the web page, with its session cookie.

| Request | Meaning |
|---|---|
| `POST /api/conversations/{id}/messages` | With `media` or `pictures`, see [chat.md](chat.md#messages) |
| `GET /api/models` | As in llama-lb, with `can` for each model: `chat`, `see`, `make_image`, `edit_image`, `mask`, `make_video`. `mask` only if `capabilities` in llama-lb says so. `preferred` lists for which of these an admin prefers it |
| `GET /api/admin/preferred-models` | For admins: the names in `make_image`, `edit_image` and `make_video`. Empty means none |
| `PUT /api/admin/preferred-models` | For admins: replaces all three |
| `GET /api/videos/{id}` | `status` (`queued`, `running`, `done` or `failed`), `progress` in percent or null, `error`, `message`, and `file` when it is done |
| `DELETE /api/videos/{id}` | Cancels a video |
| `GET /api/files/{id}` | The content, also in parts (`Range`) |
