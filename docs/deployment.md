# Deployment

llama-chat needs a running [llama-lb](https://github.com/vildibald/llama-lb) and Docker with Compose. It consists of two containers: `llama-chat`, with the web page and one SQLite database, and `chat-docs`, which makes [Office documents](documents.md) and stores nothing. A third one, SearXNG, is for [searching the web](web.md#switching-it-on) and is off at first.

## Install

In an empty directory:

```sh
for file in compose.yaml config.yaml searxng.yml; do
  curl -fsSLO "https://raw.githubusercontent.com/vildibald/llama-chat/main/deploy/$file"
done
cat > .env <<END
LLAMA_LB_URL=https://llm.example.com
LLAMA_CHAT_SECRET=$(openssl rand -base64 32)
CHAT_DOCS_KEY=$(openssl rand -hex 32)
END
chmod 600 .env
```

1. In `.env`, set `LLAMA_LB_URL` to your llama-lb, see [below](#reaching-llama-lb).
2. For single sign-on, follow [login.md](login.md): uncomment `oidc` and `public_url` in `config.yaml`, and add `OIDC_CLIENT_SECRET=…` to `.env`. Without it, users log in with their password of llama-lb.
3. Check the config and start:

```sh
docker compose run --rm --no-deps llama-chat config check
docker compose up -d --wait
```

llama-chat now answers on port 8070 of this machine only. `LLAMA_CHAT_PORT` in `.env` changes the port. Open `http://localhost:8070` to try it there. For everyone else it needs a [reverse proxy](#reverse-proxy) with HTTPS, because browsers do not keep the session otherwise.

`config.yaml` must be readable for other users, because the container runs as user 65532. Keep secrets in `.env`. The settings are in [configuration.md](configuration.md). After a change of `config.yaml`, run `docker compose restart llama-chat`, and after one of `.env`, `docker compose up -d`.

## Reaching llama-lb

**`127.0.0.1` does not work** in `LLAMA_LB_URL`: inside of a container, that is the container itself. There are two ways:

- **The public address** of llama-lb, such as `https://llm.example.com`. Nothing else to do. llama-chat needs `/v1/` and `/admin/api/` there.
- **The Docker network of llama-lb**, if it runs with Compose on the same machine. Set `LLAMA_LB_URL=http://llama-lb:8080` and put this into `compose.override.yaml`, with the name from `docker network ls`:

  ```yaml
  networks:
    default:
      name: llama-lb_default
      external: true
  ```

llama-lb blocks an address for 15 minutes after 5 failed logins. So that this does not hit all users of llama-chat at once, put the address of llama-chat into `server.trusted_proxies` of llama-lb. With single sign-on, that does not matter.

## Reverse proxy

Answers are streamed and can take minutes, so the proxy must not buffer them or give up early.

Caddy:

```
chat.example.com {
	reverse_proxy 127.0.0.1:8070 {
		flush_interval -1
	}
}
```

nginx:

```nginx
server {
    listen 443 ssl;
    server_name chat.example.com;
    ssl_certificate     /etc/ssl/chat.example.com.pem;
    ssl_certificate_key /etc/ssl/chat.example.com.key;

    client_max_body_size 25m;      # pictures of a message

    # Only for computers of users, see computers.md.
    location = /api/computers/connect {
        proxy_pass http://127.0.0.1:8070;
        proxy_http_version 1.1;
        proxy_set_header Host $host;
        proxy_set_header Upgrade $http_upgrade;
        proxy_set_header Connection "upgrade";
        proxy_read_timeout 1h;
    }

    location / {
        proxy_pass http://127.0.0.1:8070;
        proxy_http_version 1.1;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_buffering off;
        proxy_read_timeout 1h;
    }
}
```

llama-chat needs a host name of its own and does not work below a sub-path.

## Operation

- **Update:** `docker compose pull && docker compose up -d`. The database is brought up to date at the start. There is no way back to an older version except a backup. `LLAMA_CHAT_VERSION` in `.env` keeps both containers on one version, such as `0.2.0`.
- **Stop:** running answers end, and what they have is saved. Videos go on after the start.
- **Health:** `docker compose ps` shows it, and `/healthz` answers `ok`. Logs: `docker compose logs llama-chat`.
- **Size:** pictures, videos and files are in the database, with 5 GB for each user at most, see `limits.storage_mb_per_user`. What users delete makes room for new files, but the database file does not become smaller.
- **Your own [skills](skills.md):** put them into the folder `skills` next to `compose.yaml`, and remove the `#` from the lines about skills in both files. Then run `docker compose up -d`, and after a change to a skill `docker compose restart llama-chat`.
- **One instance only.** Running answers and the connections to tools are in memory, and SQLite is one file.

**Backup:** `.env`, `config.yaml` and the database, while llama-chat is stopped:

```sh
docker compose stop llama-chat
docker run --rm -v llama-chat_data:/data busybox tar c -C /data . > data.tar
docker compose start llama-chat
```

To restore it, also into a new installation with the same `.env`. **This replaces the database that is there:**

```sh
docker compose down
docker volume rm -f llama-chat_data
docker compose create
docker run --rm -i -v llama-chat_data:/data busybox tar x -C /data < data.tar
docker compose up -d
```

Do not copy the files with `docker cp`: they would belong to another user, and llama-chat could not write to them.

## Without chat-docs

Remove the service `chat-docs` and the network `docs` from `compose.yaml`, and `mcp_servers` from `config.yaml`. The variable `CHAT_DOCS_KEY` can go too.
