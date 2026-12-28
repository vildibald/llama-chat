# Announcements

Admins can tell all users something, such as a planned downtime. It appears as a card at the top of the page, for everyone who is logged in.

## Writing

Users with the role `admin` in llama-lb have a button next to "Log out". It opens a list of all announcements, where they can be added, changed and deleted.

- **Kind:** information or warning. They differ only in color and icon.
- **Text:** up to 2000 characters, with Markdown.
- **Start and end:** both can be left out. Without a start, the announcement is visible at once, and without an end until it is deleted. The times are in the time zone of the browser. The clock of the server decides when they have come.

The role is taken over at the login. Who has just become an admin has to log in again. Who is no longer one can still write until the next login, or until the session ends after `security.session_hours`. To stop someone at once, disable the user in llama-lb, see [Login](login.md#good-to-know).

## Reading

Open pages look for new announcements every minute. A closed card stays closed for that user, on all devices. When an admin changes the announcement, everyone sees it again.

While llama-chat itself is down, nobody sees the cards, so announce a downtime before it begins.

## API

All requests need a session, and those that change something the header `X-Requested-With: llama-chat`.

| Request | For | |
|---|---|---|
| `GET /api/announcements` | all | `items` that are visible now and that the user has not closed |
| `POST /api/announcements/{id}/close` | all | closes one. The body is `{"updated_at": …}` from the version that the user has seen. After a change in between, it stays open |
| `GET /api/admin/announcements` | admins | all `items` |
| `POST /api/admin/announcements` | admins | adds one: `text`, `kind` (`info` or `warning`), and optionally `starts_at` and `ends_at` in Unix milliseconds |
| `PUT /api/admin/announcements/{id}` | admins | replaces these fields |
| `DELETE /api/admin/announcements/{id}` | admins | deletes one |

Others than admins get the error `not-admin` with the status 403.
