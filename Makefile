.PHONY: build status devices processes fmt lint test check

build:
	cargo build --workspace

status devices processes:
	@cargo run --quiet -- $@ $(ARGS)

fmt:
	cargo fmt --all

lint:
	cargo clippy --workspace --all-targets -- -D warnings

test:
	cargo test --workspace

check: lint test
	cargo fmt --all -- --check
