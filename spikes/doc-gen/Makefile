CARGO ?= cargo
PYTHON ?= python3
BIN := $(CURDIR)/.venv/bin

.PHONY: lint test samples pictures

# pip comes as a single file, because Debian and Ubuntu leave it out of new environments.
$(BIN)/ruff: python/requirements.txt
	$(PYTHON) -m venv --without-pip .venv
	curl -sSfL -o .venv/pip.pyz https://bootstrap.pypa.io/pip/pip.pyz
	$(PYTHON) .venv/pip.pyz -q --python $(BIN)/python install -r python/requirements.txt
	touch $@

lint: $(BIN)/ruff
	$(BIN)/ruff format --check python
	$(BIN)/ruff check python
	$(CARGO) fmt --manifest-path rust/Cargo.toml -- --check
	$(CARGO) clippy --manifest-path rust/Cargo.toml --all-targets -- -D warnings

test: $(BIN)/ruff
	cd python && $(BIN)/python -m unittest
	$(CARGO) test --manifest-path rust/Cargo.toml

samples: $(BIN)/ruff
	cd python && $(BIN)/python -m docgen ../input ../output/python ../rust/template.pptx
	$(CARGO) run --manifest-path rust/Cargo.toml -- input output/rust rust/template.pptx

# Needs LibreOffice and pdftoppm.
pictures:
	./render.sh pictures output/*/*
