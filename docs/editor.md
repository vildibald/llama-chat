# Picture editor

The editor is at `/editor`, with a link at the top of the sidebar. It has its own list of pictures, which do not belong to a conversation. The tools work in the browser. Only [Change with a model](#models), the [magic eraser](#magic-eraser) and a new picture from a description need a model.

A picture begins as a file (button, drop or paste), with **Create a picture**, or with **Edit** below a picture in a conversation or on an attachment. PNG, JPEG and WebP are possible, with 20 MB. Pictures with more than 4096 pixels on a side are made smaller.

**Create a picture** asks for a size and for an optional description. With one, a model makes the picture; without one, it is empty.

A chat model finds the name of a new picture: from the description, or else from a small copy of the picture. An empty picture gets its name when it is saved for the first time. The name is made like the [title of a conversation](conversations.md#titles), so the model is told to keep it safe for work, and one that the user gives stays. The model is the one that was used last, or another one if that one cannot see. Without any, a picture has the name of its file or the beginning of the description.

## Tools

Every button explains itself under the mouse, or when it has the focus of the keyboard.

| Tool | Key | |
|---|---|---|
| Move | `H` | Also with the space bar, the middle button or two fingers |
| Change with a model | `M` | Marks what a model may change, see [below](#models) |
| Magic eraser | `X` | Lets a model remove something, see [below](#magic-eraser) |
| Brush | `B` | Color, opacity, size and soft edge. `[` and `]` change the size |
| Eraser | `E` | Makes the picture transparent |
| Blur | `U` | For faces, names and number plates |
| Color picker | `I` | Takes the color and the opacity |
| Line, arrow, rectangle, ellipse | `L`, `A`, `R`, `O` | Shift makes straight lines, squares and circles |
| Text | `T` | Typed on the picture, see [below](#texts) |
| Crop | `C` | |
| Resize and turn | `S` | Also flips |
| Adjust colors | `J` | Brightness, contrast and saturation |

- **Colors** can be typed with an opacity, such as `#ff000080`. One stroke has the same opacity everywhere, also where it crosses itself.
- **The blur** is made of the averages of large squares, whose size is the strength. Details that are smaller cannot be brought back from the result. Older versions still have them, and so does the picture in the conversation it came from.
- Ctrl+Z undoes and Ctrl+Shift+Z does it again. How far back that goes depends on the size of the picture. Ctrl+S saves.
- The wheel moves the picture, and zooms with Ctrl.

## Texts

| | |
|---|---|
| Click an empty place | Begins a text there. Enter makes a new line |
| Click a text | Selects it. The panel shows its size, color and opacity, and changes them |
| Click it again, or Enter | Changes the words |
| Drag it, or the dot at its corner | Moves it, or changes the size of the letters |
| Delete | Removes it |
| Escape, or a click elsewhere | Ends typing |

Texts lie above the picture and can be changed **as long as it is open**, also after saving, sending and a visit to the chats. After a reload, or when the picture is opened again, they are part of it.

They move along when the picture is cropped, and grow or shrink with it. Some changes make them part of the picture before that, and undoing makes them texts again:

- rotating, flipping, adjusting the colors, resizing without keeping the proportions, and a model that changes the whole picture: all texts,
- drawing, erasing, blurring, and a model that changes a mark: the texts that are touched, and those below them. So a blurred name cannot be uncovered by moving it.

## Models

The tool is there if the user has a model with `edit_image`, see [media.md](media.md#api). It begins with the [preferred one](media.md#preferred-models).

1. Mark what may change. To [correct it](#correcting-the-mark), hold Ctrl. Without a mark, the whole picture changes.
2. Choose a model, describe the change and press **Go**. It can be cancelled, also in the engine.
3. Drag over the picture to compare before and after. **Keep** saves the result as a version and can be undone.

What happens with a mark:

- The model gets the mark with its surroundings, enlarged to about a megapixel if it is small. Transparent parts, such as an erased hole, become white for it.
- If `/v1/models` of llama-lb lists `mask` for the model, it also gets a mask. Any other model sees only the picture, so the description should name what to change, such as "Replace the blue cup with an apple".
- The mark grows by a few pixels and gets a soft edge, through which the result is laid back. **Nothing outside of it changes.**

Without a mark, the picture keeps its size. Models work with up to about 2 megapixels, so large pictures lose details; mark a part to avoid that. Models that can only change pictures, such as upscalers, need no description and decide about the size, up to 4096 pixels on a side. They get at most 2048.

### Correcting the mark

These draw the mark away, for the magic eraser too. The tip is then dashed, with a minus:

- **Ctrl**, or Cmd on a Mac, held when a stroke begins,
- **the button of a pen**: press it with the pen just above the picture to switch, and again to switch back,
- the eraser at the other end of a pen,
- **Take away from the mark** in the panel, which also shows what the button of the pen has switched.

The button can also be held while drawing, and letting go switches back. Some browsers on Android do not let a Samsung S Pen draw with its button held, so let go of it there before the pen touches.

### Magic eraser

Mark something, press **Erase**, and a model removes it and fills in the background. The mark is magenta. The prompt is built in, and a text of yours is added to it, such as "Behind it is a brick wall".

- **Mark shadows and reflections too.** Nothing outside of the mark changes, so they would stay.
- The model gets the marked area in plain magenta, which hardly any photo has. So it cannot draw the thing again, and knows what to fill even if it takes no mask. A model with `mask` gets that as well. It goes a little further than the magenta, so that no magenta stays at the edge.
- The result gets the tone of its surroundings, because models often return a picture a little lighter or darker. So the edge is hard to see.
- What was behind the thing is invented. That works well for grass, walls, sky or sand, and less for faces, text and patterns.
- Upscalers cannot do this and are not in the list. Without another model, the tool is not there.

## Saving

**Save** adds a version. The original always stays, and the others can be opened and deleted. Changes that are not saved survive a visit to the chats, but not a reload, before which the browser asks.

**Send to chat** saves and attaches the picture to the next message: in the conversation that it came from, or else in a new one. It gets smaller there like every [attachment](media.md#pictures-of-the-user).

Pictures are saved as PNG, and as JPEG if they are not transparent and the PNG would have more than 10 MB. All versions count towards the [storage](media.md#storage) of the user. When that is full, the picture stays open and can still be downloaded.

## API

For the web page, with its session cookie. The body of a new picture or version is the file itself.

| Request | Meaning |
|---|---|
| `GET /api/pictures` | `items`, each with `id`, `name` and `updated_at`, the last changed first |
| `POST /api/pictures?name=` | A new picture with its first version |
| `GET /api/pictures/{id}` | The same with `versions`, each with `id`, `created_at` and `size`, the oldest first |
| `PATCH /api/pictures/{id}` | Changes the `name` |
| `POST /api/pictures/{id}/name` | Lets a chat model find a name, from JSON with `model` and either `description` or `preview`, which is a small copy as base64. The answer is the picture with the name that it has then |
| `DELETE /api/pictures/{id}` | Deletes it with all versions |
| `POST /api/pictures/{id}/versions` | Adds a version |
| `GET /api/pictures/{id}/versions/{version}` | The content |
| `POST /api/pictures/generate` | A model makes or changes a picture, see below |
| `DELETE /api/pictures/{id}/versions/{version}` | Deletes a version. The first one is refused with 400 |

Errors have the same codes as for [messages](chat.md): `too-large`, `not-a-picture` and `storage-full`.

`POST /api/pictures/generate` takes a form with `order`, which is JSON with `model`, `prompt` and `size` (both optional for changes), and with the files `picture` and `mask`. What is transparent in the mask may change. It is ignored if the model takes none. Nothing is stored.

The answer is a stream of events, like that of a [message](chat.md). Each `part` has a piece of the base64 of the picture in `content`, and `picture` comes last with its `mime`. If it fails, there is an `error` with the same codes. Closing the connection cancels the work.
