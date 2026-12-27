# Configuration

`chat-bff` reads a YAML file: the one named by `--config`, or else by the variable `LLAMA_CHAT_CONFIG`, or else `config.yaml` in the current directory. Start with [`config.example.yaml`](../config.example.yaml).

In every text value, `${VAR}` is replaced with an environment variable, which must be set. `${VAR:-default}` uses the default when the variable is unset or empty. Unknown settings are errors.

| Setting | Default | Meaning |
|---|---|---|
| `server.listen` | `0.0.0.0:8090` | Address and port |
| `server.log_format` | `json` | `json` or `pretty`. The variable `RUST_LOG` sets the level, `info` by default |
| `database.path` | `/data/llama-chat.sqlite` | SQLite file. Created if missing, but its directory must exist. Do not use the file of llama-lb |
| `security.secret` | required | At least 32 random bytes as base64, from `openssl rand -base64 32`. Encrypts API keys in the database |

Without the same `security.secret`, the API keys in the database cannot be read any more.

## Commands

- `chat-bff serve` runs the server. It updates the database schema first, and stops on SIGTERM or Ctrl-C after running requests are finished.
- `chat-bff config check` reports what is wrong with the config, or prints it with defaults filled in and secrets masked.
- `chat-bff healthcheck` succeeds when the server on this machine answers `GET /healthz`.
