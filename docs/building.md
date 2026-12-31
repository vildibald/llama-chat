# Building and development

You need Rust 1.94 or newer, Node 24 or newer with npm, Python 3.12 or newer and `make`.

| Command | What it does |
|---|---|
| `make build` | Builds the web page and then the server, which contains the page: `target/release/chat-bff` |
| `make run-dev` | Runs the server on port 8070 with a throwaway secret and a database in `data/`. It expects llama-lb on port 8080, or at `LLAMA_LB_URL` |
| `make lint` | Checks formatting, lints and types |
| `make test` | Builds the web page and runs all tests except those in a browser |
| `make test-e2e` | Tests the page in Chromium, with the real server and stand-ins for llama-lb and an MCP server. The first run downloads about 130 MB |
| `make test-stack` | Builds both images and starts the Compose file with them. Needs Docker |
| `make fmt` | Formats the code |
| `make run-docs` | Runs chat-docs on port 8090 with the key `local-development-only` |
| `make samples` | Makes the sample documents again, which the tests expect |
| `make pictures` | Turns the samples into pictures with LibreOffice, in `services/chat-docs/pictures` |

`make lint` and `make test` must pass before every commit, and `make test-e2e` when the page or the API changes.

## Parts

- `crates/chat-bff`: the server. It is the only part that talks to llama-lb, so API keys never reach the browser.
- `crates/mcp-client`: the [MCP client](mcp-client.md).
- `crates/connect`: the program for [the computers of users](computers.md).
- `services/chat-docs`: the MCP server for [Office documents](documents.md), in Python.
- `web`: the web page, made with Svelte, Vite and TypeScript. `tests` has unit tests, and `e2e` the ones in a browser. Colors come only from `src/colors.css`, which has the golden ones of Rauthy's default theme.

`cargo test` alone leaves out the test that calls chat-docs. `cargo build` alone also works without Node. If the page was never built, the server then answers with a hint instead of the page.

To work on the page, run `make run-dev`, and in a second terminal `npm --prefix web run dev`. Vite reloads the page on every change and passes API requests on to the server.

## Database changes

Add a file with the next number to `crates/chat-bff/migrations`. Never change one that was released: the server refuses a database whose migrations differ from its own.

## Release

Start the workflow **Release** on GitHub with a version such as `0.2.0`. It runs all checks, sets the version in `Cargo.toml`, tags it, and publishes the images `llama-chat` and `llama-chat-docs` for amd64 and arm64 on ghcr.io. The release also has `llama-chat-connect` for Linux, Windows and macOS. Both always have the same version. One with a hyphen, such as `0.2.0-rc.1`, does not become `latest`.

After the first release, check in the settings of both packages on GitHub that they are public.
