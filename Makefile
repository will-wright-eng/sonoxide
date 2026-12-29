.PHONY: menubar build status devices processes watch fmt lint test check

build:
	cargo build --workspace

status devices processes watch:
	@cargo run --quiet -- $@ $(ARGS)

menubar:
	@cargo run --quiet -p sonoxide-menubar

fmt:
	cargo fmt --all

lint:
	cargo clippy --workspace --all-targets -- -D warnings

test:
	cargo test --workspace

check: lint test
	cargo fmt --all -- --check
