# Picture editor

The editor is at `/editor`, with a link at the top of the sidebar. It has its own list of pictures, which do not belong to a conversation. Everything in it happens in the browser, without a model.

A picture begins as a file (button, drop or paste), as an empty canvas, or with **Edit** below a picture in a conversation or on an attachment. PNG, JPEG and WebP are possible, with 20 MB. Pictures with more than 4096 pixels on a side are made smaller.

## Tools

| Tool | Key | |
|---|---|---|
| Move | `H` | Also with the space bar, the middle button or two fingers |
| Brush | `B` | Color, opacity, size and soft edge. `[` and `]` change the size |
| Eraser | `E` | Makes the picture transparent |
| Blur | `U` | For faces, names and number plates |
| Color picker | `I` | Takes the color and the opacity |
| Line, arrow, rectangle, ellipse | `L`, `A`, `R`, `O` | Shift makes straight lines, squares and circles |
| Text | `T` | Can be moved until it is placed |
| Crop | `C` | |
| Resize and turn | `S` | Also flips |
| Adjust colors | `J` | Brightness, contrast and saturation |

- **Colors** can be typed with an opacity, such as `#ff000080`. One stroke has the same opacity everywhere, also where it crosses itself.
- **The blur** is made of the averages of large squares, whose size is the strength. Details that are smaller cannot be brought back from the result. Older versions still have them, and so does the picture in the conversation it came from.
- Ctrl+Z undoes and Ctrl+Shift+Z does it again. How far back that goes depends on the size of the picture. Ctrl+S saves.
- The wheel moves the picture, and zooms with Ctrl.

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
| `DELETE /api/pictures/{id}` | Deletes it with all versions |
| `POST /api/pictures/{id}/versions` | Adds a version |
| `GET /api/pictures/{id}/versions/{version}` | The content |
| `DELETE /api/pictures/{id}/versions/{version}` | Deletes a version. The first one is refused with 400 |

Errors have the same codes as for [messages](chat.md): `too-large`, `not-a-picture` and `storage-full`.
