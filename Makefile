CARGO ?= cargo
NPM ?= npm

# npm writes this file at the end of an installation.
WEB_DEPS := web/node_modules/.package-lock.json

.PHONY: all lint fmt test test-e2e test-web build web run-dev lint-web lint-spikes test-spikes

all: lint test build

# Strict lint levels (clippy all + pedantic + nursery) are configured in Cargo.toml.
lint: lint-web lint-spikes
	$(CARGO) fmt --all -- --check
	$(CARGO) clippy --workspace --all-targets --all-features -- -D warnings

fmt: $(WEB_DEPS)
	$(CARGO) fmt --all
	$(NPM) --prefix web run format

# The tests check the web page as the server delivers it.
test: web test-web test-spikes
	$(CARGO) test --workspace --all-targets

test-web: $(WEB_DEPS)
	$(NPM) --prefix web test

# The page in a real browser, with the real server and a stand-in for llama-lb. Not part of `test`,
# because it downloads Chromium the first time.
test-e2e: web
	$(CARGO) build -p chat-bff
	cd web && npx playwright install --only-shell chromium && npx playwright test

build: web
	$(CARGO) build --release

# The web page, which the server embeds.
web: $(WEB_DEPS)
	$(NPM) --prefix web run build

lint-web: $(WEB_DEPS)
	$(NPM) --prefix web run check
	$(NPM) --prefix web run format:check

$(WEB_DEPS): web/package.json web/package-lock.json
	$(NPM) --prefix web ci
	@touch $@

# config.example.yaml with a throwaway secret and a database in ./data.
run-dev: web
	@mkdir -p data
	LLAMA_CHAT_SECRET=$${LLAMA_CHAT_SECRET:-$$(printf 'local-development-only-0123456789' | base64)} \
	LLAMA_CHAT_DB=data/dev.sqlite $(CARGO) run -p chat-bff -- --config config.example.yaml serve

lint-spikes:
	$(MAKE) -C spikes/doc-gen lint

test-spikes:
	$(MAKE) -C spikes/doc-gen test
