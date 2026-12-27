CARGO ?= cargo

.PHONY: all lint fmt test

all: lint test

# Strict lint levels (clippy all + pedantic + nursery) are configured in Cargo.toml.
lint:
	$(CARGO) fmt --all -- --check
	$(CARGO) clippy --workspace --all-targets --all-features -- -D warnings

fmt:
	$(CARGO) fmt --all

test:
	$(CARGO) test --workspace --all-targets
