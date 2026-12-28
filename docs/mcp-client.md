# MCP client

`crates/mcp-client` connects to MCP servers over streamable HTTP, lists their tools and calls them. It answers [issue #4](https://github.com/vildibald/llama-chat/issues/4): `rmcp` 3.17, the version that llama-lb uses, is enough, so nothing has to be upgraded. How llama-chat uses it is in [tools.md](tools.md).

## Version and features

```toml
rmcp = { version = "3.17", default-features = false, features = ["client", "transport-streamable-http-client-reqwest", "reqwest"] }
```

- `transport-streamable-http-client-reqwest` alone has no TLS, so `https://` servers need `reqwest` (rustls) as well.
- The features of the server are only used by the tests.

## Behaviour

- **Sessions:** servers without `Mcp-Session-Id`, such as llama-lb, work without any setting.
- **Cancellation:** dropping the future of `Client::call` cancels the call, and so does the timeout. The tests check that the tool on the server notices. A server without sessions only sees that the connection closed, which over SSE it notices with its next keep-alive.
- **Size of answers:** `rmcp` accepts 16 MiB. Files arrive as base64, a third larger than they are, so `Server::max_response` is 64 MiB by default.
- **Errors:** a tool that ran and failed returns a result with `is_error`, which is for the model. `Err` means that the request itself failed.
- **Timeout:** one limit for each request, 60 seconds by default. Progress messages do not extend it.
- **Not supported:** tools that ask the user something during a call, and tasks. Such calls fail with an error.

## Try it

```sh
MCP_API_KEY=llb_… cargo run --example list_and_call -- https://llama-lb.example/mcp list_media_models
```
