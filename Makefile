.PHONY: app run-app menubar build status devices processes watch fmt lint test check

build:
	cargo build --workspace

status devices processes watch:
	@cargo run --quiet -- $@ $(ARGS)

menubar:
	@cargo run --quiet -p sonoxide-menubar

APP := target/Sonoxide.app
SIGN_IDENTITY ?= -

app:
	MACOSX_DEPLOYMENT_TARGET=14.2 cargo build --release -p sonoxide-menubar --target-dir target/app
	mkdir -p $(APP)/Contents/MacOS
	cp crates/menubar/Info.plist $(APP)/Contents/Info.plist
	cp target/app/release/sonoxide-menubar $(APP)/Contents/MacOS/sonoxide-menubar
	codesign --force --sign "$(SIGN_IDENTITY)" $(APP)

run-app: app
	open $(APP)

fmt:
	cargo fmt --all

lint:
	cargo clippy --workspace --all-targets -- -D warnings

test:
	cargo test --workspace

check: lint test
	cargo fmt --all -- --check
