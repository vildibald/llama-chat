# Security

What llama-chat protects, how, and what is left to the operator. From a review in December 2026.

## Reporting a hole

Please do not open an issue. Use [Report a vulnerability](https://github.com/vildibald/llama-chat/security/advisories/new) on GitHub, which only the maintainer can read. Say which version you use and how to repeat it.

## What is trusted

| Who | Trusted with |
|---|---|
| Operator, who writes the config and the [skills](skills.md) | Everything |
| llama-lb and the single sign-on provider | Who a user is and what they may do |
| Admins of llama-lb | [Announcements](announcements.md) for all users. They cannot read conversations |
| Users | Their own conversations, notes, files and pictures, and [their own computers](computers.md) |
| Models, results of tools, files, web pages | **Nothing** |

Whoever can read the database can read all conversations, because they are not encrypted.

## Keys and sessions

- **API keys of users** never reach the browser. They are in the database, encrypted with ChaCha20-Poly1305 and a key derived from `security.secret` with HKDF. Each is bound to its user, so it cannot be copied to another one.
- **Sessions** are random, last `security.session_hours`, and only their hash is stored. The cookie is `HttpOnly`, `Secure` and `SameSite=Lax`.
- **Changes from other sites** are refused: every request that changes something needs a header that a browser does not let other sites send. A test goes through all of these routes.
- **The desktop app** logs in with the browser of the user. The code for that only goes to the computer of this browser, and only works with a secret of the app that began. So a link from someone else cannot bring them a session.
- **Failed logins** are counted by llama-lb, for each address. It has to [trust llama-chat](deployment.md#reaching-llama-lb) for that. With single sign-on, the provider does this.
- **Blocking a user** in llama-lb stops their API key at once. The session here ends at the next request that needs llama-lb. Until then, they can still read their own conversations, and an admin can write announcements.

### Changing `security.secret`

Put a new one into `.env` and run `docker compose up -d`. There is nothing to encrypt again: the old API keys cannot be read any more, so users are logged out at their next message and get a new key at the login, which replaces the old one in llama-lb. Conversations and files stay. Videos that are being made are lost.

The keys of users who never log in again stay valid in llama-lb. If the old secret and the database were stolen, delete all API keys named `llama-chat` there.

## Models and tools

A text that a model or a tool reads can contain instructions, and the model may follow them. This cannot be ruled out, so the damage is limited:

- **The operator chooses the MCP servers for all.** Their tools run without asking, so read [this](tools.md#before-you-add-a-server) before adding one.
- **Users can connect their own computers** if the operator switches it on. Their tools are only there for them, and ask before they run, unless the user has allowed that. [What this protects](computers.md#what-a-tool-may-do), and what it does not. llama-chat never connects to an address that a user enters: the computer connects to llama-chat, with a random token of which only the hash is stored.
- **The [desktop app](desktop.md) lets the page of one server manage MCP servers on the computer.** Only the address that the user has chosen gets that, only in the main window, and not the frames in it. A new command needs the consent of the user in a window of the system that shows all of it, which the page cannot press. The page does not learn arguments, variables, addresses or the token. What is left: a manipulated page can switch off or remove servers, and switch on again what the user has allowed before.
- **Models can [control the computer](desktop.md#control-of-the-computer)** only if the user has switched it on in a window of the system, and allows it in the answer. Without the golden border, nothing is clicked. Meanwhile, the app refuses new servers and other changes, so that a model cannot agree to them itself. What is left: text on the screen can mislead the model, which can reach everything that the user is logged in to.
- **The [memory](memory.md) makes a manipulated text last longer.** It can try to make the model save a wrong note, which then comes with every conversation, or search earlier conversations and pass on what it finds with another tool. The model is told not to take notes from files, web pages and results, and the chat shows every note and every search, but that is no guarantee. Users can delete notes and switch the memory off, and so can the operator for all.
- **The addresses of MCP servers are not checked,** also not for private networks, because chat-docs is in one. Redirects to another server are not followed, so the configured headers stay with the configured server.
- **The [web](web.md) brings in foreign texts,** and could carry private ones out. So models can read only addresses that are in the conversation already, from the user, a search or a page. They cannot make one up that contains what they know. Addresses in private networks are refused, after the name is looked up and for each redirect. Pages are read in a process of its own, without secrets and with limits for time and memory. With `web.exa_in_browser`, the page may also connect to `mcp.exa.ai`, and sends the results to the server. A user can falsify them, but only in their own conversation. What is left: the words of a search go to search engines, a page can still mislead the model, and the choice between known links tells a site a little.
- **Answers are shown as text.** HTML in them is not run, links cannot run scripts and open in a new tab, and pictures from other servers are not loaded, because that would tell them what is in the conversation. The content security policy of the page forbids both as well.
- **Files** are shown only if they are pictures or videos in a few known formats. Everything else is a download. They come with a policy of their own that allows no scripts.
- **Previews of documents** are drawn in a frame without an origin and with a policy of its own. A manipulated file can change its own preview or make it hang. It cannot read the chat or the session, and cannot load or send anything.
- **Attached PDF and Office files** are read and changed by chat-docs, each in a process of its own without the key of the server, with limits for time, memory and unpacked size. The container has no access to the internet.
- **Skills** are read at the start and only from the configured folder. The model can read their files, but no others, and nothing in them is run.
- An answer can call tools 20 times, and 100 times for the control of a computer, and results and files have [limits](tools.md).

## Limits for users

Each user can store 5 GB by default. Models are limited by llama-lb, for each user. There is no limit for the number of requests or of conversations, so a user with bad intentions can still slow the server down.

## Containers

All run without root, without capabilities and with a read-only file system. chat-docs has no access to the internet and no port outside. `no-new-privileges` is not set, because Docker from snap then starts nothing. If yours is from elsewhere, you can add `security_opt: ["no-new-privileges:true"]` to all.

## Left to the operator

- HTTPS, and a header for HSTS if you want one. Do not open port 8070 to others.
- Backups, and keeping them as safe as the database.
- Updates of llama-chat, which also bring those of its dependencies.

## Known holes in dependencies

Checked on 28 December 2026 with `cargo audit`, `npm audit` and `pip-audit`:

| Package | Finding | Here |
|---|---|---|
| Pillow 13.0.0 (chat-docs) | [CVE-2026-137940](https://github.com/advisories/GHSA-rr9w-vmjp-9cg9): `ImageMath` can crash on a crafted TIFF. No fixed version yet | Not reachable: `ImageMath` is not used, and chat-docs does not open the pictures in files |
| unsafe-libyaml 0.2.11 | [Not maintained](https://rustsec.org/advisories/RUSTSEC-2024-0449), no known hole | Only reads the config of the operator |
