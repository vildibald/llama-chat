CARGO ?= cargo
NPM ?= npm
PYTHON ?= python3

# npm writes this file at the end of an installation.
WEB_DEPS := web/node_modules/.package-lock.json

DESKTOP := --manifest-path desktop/Cargo.toml
TAURI := npx --yes @tauri-apps/cli@2.13.1

DOCS := services/chat-docs
# Relative to $(DOCS), where these programs run.
DOCS_BIN := .venv/bin
DOCS_DEPS := $(DOCS)/.venv/installed

.PHONY: all lint fmt test test-e2e test-web test-stack build web run-dev lint-web lint-docs test-docs run-docs samples pictures desktop run-desktop lint-desktop test-desktop

all: lint test build

# Strict lint levels (clippy all + pedantic + nursery) are configured in Cargo.toml.
lint: lint-web lint-docs
	$(CARGO) fmt --all -- --check
	$(CARGO) clippy --workspace --all-targets --all-features -- -D warnings

fmt: $(WEB_DEPS) $(DOCS_DEPS)
	$(CARGO) fmt --all
	$(NPM) --prefix web run format
	cd $(DOCS) && $(DOCS_BIN)/ruff format

# The tests check the web page as the server delivers it. The ignored ones need chat-docs.
# Not with --all-targets, which leaves out the plain examples, and tests start one.
test: web test-web test-docs
	$(CARGO) test --workspace -- --include-ignored

test-web: $(WEB_DEPS)
	$(NPM) --prefix web test

# The page in a real browser, with the real server and a stand-in for llama-lb. Not part of `test`,
# because it downloads Chromium the first time.
test-e2e: web
	$(CARGO) build -p chat-bff -p llama-chat-connect
	cd web && npx playwright install --only-shell chromium && npx playwright test

# Builds both images and starts deploy/compose.yaml with them. Needs Docker with Compose.
test-stack:
	deploy/test.sh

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

# The desktop app. Apart from the rest, because on Linux it needs libraries that the server does not:
# see docs/building.md.
lint-desktop:
	$(CARGO) fmt $(DESKTOP) -- --check
	$(CARGO) clippy $(DESKTOP) --locked --all-targets -- -D warnings

test-desktop:
	$(CARGO) test $(DESKTOP) --locked

run-desktop:
	$(CARGO) run $(DESKTOP)

# Installers for this system, in desktop/target/release/bundle. BUNDLES: deb,rpm or dmg or msi.
# DEBUG=1 builds them faster, in desktop/target/debug/bundle.
desktop:
	cd desktop && $(TAURI) build $(if $(DEBUG),--debug )$(if $(BUNDLES),--bundles $(BUNDLES)) -- --locked

lint-docs: $(DOCS_DEPS)
	cd $(DOCS) && $(DOCS_BIN)/ruff format --check && $(DOCS_BIN)/ruff check

test-docs: $(DOCS_DEPS)
	cd $(DOCS) && $(DOCS_BIN)/python -m unittest

run-docs: $(DOCS_DEPS)
	cd $(DOCS) && CHAT_DOCS_KEY=$${CHAT_DOCS_KEY:-local-development-only} $(DOCS_BIN)/python -m chat_docs

# The files that the tests expect.
samples: $(DOCS_DEPS)
	cd $(DOCS) && $(DOCS_BIN)/python -m chat_docs.samples samples

# Needs LibreOffice and pdftoppm.
pictures: samples
	cd $(DOCS) && ./render.sh pictures samples/sample.*

# pip comes as a single file, because Debian and Ubuntu leave it out of new environments.
$(DOCS_DEPS): $(DOCS)/requirements.txt $(DOCS)/requirements-dev.txt
	cd $(DOCS) && $(PYTHON) -m venv --clear --without-pip .venv
	curl -sSfL -o $(DOCS)/.venv/pip.pyz https://bootstrap.pypa.io/pip/pip.pyz
	cd $(DOCS) && $(PYTHON) .venv/pip.pyz -q --python $(DOCS_BIN)/python install -r requirements-dev.txt
	@touch $@
