#!/usr/bin/env bash
# Builds both images, starts compose.yaml with them, and waits until llama-chat has the tools of
# chat-docs and SearXNG answers. Set VERSION and BUILD=no to try images that are there already.
set -euo pipefail
cd "$(dirname "$0")"

export LLAMA_CHAT_VERSION="${VERSION:-test}"
export LLAMA_CHAT_PORT="${LLAMA_CHAT_PORT:-18075}"
LLAMA_CHAT_SECRET="$(openssl rand -base64 32)"
CHAT_DOCS_KEY="$(openssl rand -hex 32)"
export LLAMA_CHAT_SECRET CHAT_DOCS_KEY
# Nothing here asks it.
export LLAMA_LB_URL=http://llama-lb.invalid
SEARXNG_SECRET="$(openssl rand -hex 32)"
export SEARXNG_SECRET

if [ "${BUILD:-yes}" = yes ]; then
  docker build -t "ghcr.io/vildibald/llama-chat:$LLAMA_CHAT_VERSION" ..
  docker build -t "ghcr.io/vildibald/llama-chat-docs:$LLAMA_CHAT_VERSION" ../services/chat-docs
fi

# A project of its own, so that a real one on this machine is not touched.
compose() { docker compose -p llama-chat-test "$@"; }
trap 'compose down --volumes --timeout 5' EXIT

compose run --rm --no-deps llama-chat config check > /dev/null
compose up -d --wait --wait-timeout 90 || { compose logs; exit 1; }
curl -sSf "http://127.0.0.1:$LLAMA_CHAT_PORT/healthz"; echo
curl -sSf "http://127.0.0.1:$LLAMA_CHAT_PORT/" | grep -F 'id="app"' > /dev/null
curl -sSfI "http://127.0.0.1:$LLAMA_CHAT_PORT/" | grep -F 'https://mcp.exa.ai' > /dev/null
# Not whether it finds something, which depends on the search engines.
compose exec -T searxng wget -qO- 'http://127.0.0.1:8080/search?q=test&format=json' |
  grep -F '"results"' > /dev/null
for _ in $(seq 20); do
  if compose logs llama-chat | grep -F 'the MCP server docs has 10 tools' > /dev/null; then
    echo "The stack works."
    exit 0
  fi
  sleep 1
done
compose logs
echo "llama-chat does not find the tools of chat-docs" >&2
exit 1
