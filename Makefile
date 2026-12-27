CARGO ?= cargo

.PHONY: all lint fmt test lint-spikes test-spikes

all: lint test

# Strict lint levels (clippy all + pedantic + nursery) are configured in Cargo.toml.
lint: lint-spikes
	$(CARGO) fmt --all -- --check
	$(CARGO) clippy --workspace --all-targets --all-features -- -D warnings

fmt:
	$(CARGO) fmt --all

test: test-spikes
	$(CARGO) test --workspace --all-targets

lint-spikes:
	$(MAKE) -C spikes/doc-gen lint

test-spikes:
	$(MAKE) -C spikes/doc-gen test
