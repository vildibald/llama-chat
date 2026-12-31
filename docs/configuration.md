# Configuration

`chat-bff` reads a YAML file: the one named by `--config`, or else by the variable `LLAMA_CHAT_CONFIG`, or else `config.yaml` in the current directory. Start with [`config.example.yaml`](../config.example.yaml).

In every text value, `${VAR}` is replaced with an environment variable, which must be set. `${VAR:-default}` uses the default when the variable is unset or empty. Unknown settings are errors.

| Setting | Default | Meaning |
|---|---|---|
| `server.listen` | `0.0.0.0:8070` | Address and port |
| `server.public_url` | none | Address in the browser, without a path. Needed for `oidc` |
| `server.log_format` | `json` | `json` or `pretty`. The variable `RUST_LOG` sets the level, `rmcp=off,info` by default |
| `database.path` | `/data/llama-chat.sqlite` | SQLite file. Created if missing, but its directory must exist. Do not use the file of llama-lb |
| `security.secret` | required | At least 32 random bytes as base64, from `openssl rand -base64 32`. Encrypts API keys in the database |
| `security.session_hours` | `12` | How long a login lasts |
| `llama_lb.url` | required | Address of llama-lb |
| `limits.storage_mb_per_user` | `5120` | How much the pictures, videos and files of one user may take, also in the editor, in MiB. `0`: no limit |
| `oidc.issuer` | none | Address of the provider for [single sign-on](login.md), the same as in llama-lb. Without `oidc`, users log in with their password of llama-lb |
| `oidc.client_id`, `oidc.client_secret` | required | Of the client at the provider |
| `oidc.name` | `Single sign-on` | Text of the login button |
| `mcp_servers.<name>.url` | required | Address of an MCP server whose [tools](tools.md) the models may call. The name has up to 20 characters: `a-z`, `0-9` and `-`. `media`, `skills`, `files`, `memory` and `web` are taken |
| `mcp_servers.<name>.headers` | none | Sent with every request, such as `Authorization` |
| `mcp_servers.<name>.timeout_secs` | `60` | For connecting and for each call |
| `mcp_servers.<name>.enabled` | `true` | `false` leaves the server out |
| `computers.enabled` | `false` | Lets users connect [apps on their own computers](computers.md) |
| `computers.timeout_secs` | `300` | For connecting to a server there, and for each call |
| `memory.enabled` | `true` | Lets models take [notes about users and search](memory.md) their earlier conversations |
| `web.searxng_url` | none | Address of a SearXNG with JSON output. With it or Exa, models can [search the web and read pages](web.md). It is asked after the browser |
| `web.exa_api_key` | none | Key for [Exa](web.md#exa-with-a-key), asked last |
| `web.exa_in_browser` | `false` | Lets the [browsers of the users](web.md#exa-in-the-browser) ask Exa, without a key |
| `web.exa_url` | `https://api.exa.ai` | `https://api.eu.exa.ai` for teams with data in the EU |
| `web.private_hosts` | none | Hosts with their port, such as `wiki.lan:443`, whose pages can be read although they are [not public](web.md#what-can-be-read) |
| `skills.path` | none | Folder with your own [skills](skills.md) |
| `skills.built_in` | `true` | `false` removes the built-in skills for Office documents |

Without the same `security.secret`, the API keys in the database cannot be read any more. Users then get new ones at the next login.

## Commands

- `chat-bff serve` runs the server. It updates the database schema first, and stops on SIGTERM or Ctrl-C after running requests are finished. Running answers of models are stopped, and what they have so far is saved.
- `chat-bff config check` reports what is wrong with the config and the skills, or prints it with defaults filled in and secrets masked.
- `chat-bff healthcheck` succeeds when the server on this machine answers `GET /healthz`.
