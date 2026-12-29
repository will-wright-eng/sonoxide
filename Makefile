.DEFAULT_GOAL := help

PHONY_TARGETS := $(shell awk -F: '/^[A-Za-z0-9_-]+( [A-Za-z0-9_-]+)*:([^=]|$$)/ {print $$1}' $(MAKEFILE_LIST))
.PHONY: $(PHONY_TARGETS)

APP := target/Sonoxide.app
SIGN_IDENTITY ?= -
VERSION := $(shell sed -n 's/^version = "\(.*\)"$$/\1/p' Cargo.toml)

help: ## Show this help
	@awk 'BEGIN {FS = ":.*## "} /^[A-Za-z0-9_-]+( [A-Za-z0-9_-]+)*:.*## / {printf "  %-14s %s\n", $$1, $$2}' $(MAKEFILE_LIST)

build: ## Build the whole workspace
	cargo build --workspace

status: ## Show audio defaults, devices, processes and paired Bluetooth devices
	@cargo run --quiet -- status $(ARGS)

devices: ## List HAL audio devices and stream capabilities
	@cargo run --quiet -- devices $(ARGS)

processes: ## List HAL clients and their observed input and output activity
	@cargo run --quiet -- processes $(ARGS)

watch: ## Stream a snapshot followed by ordered changes as JSON Lines
	@cargo run --quiet -- watch $(ARGS)

menubar: ## Run the menu bar frontend from source
	@cargo run --quiet -p sonoxide-menubar

app: ## Build and sign target/Sonoxide.app (ad-hoc unless SIGN_IDENTITY is set)
	MACOSX_DEPLOYMENT_TARGET=14.2 cargo build --locked --release -p sonoxide-menubar --target-dir target/app
	mkdir -p $(APP)/Contents/MacOS
	cp crates/menubar/Info.plist $(APP)/Contents/Info.plist
	plutil -replace CFBundleShortVersionString -string "$(VERSION)" $(APP)/Contents/Info.plist
	plutil -replace CFBundleVersion -string "$(VERSION)" $(APP)/Contents/Info.plist
	rm -f $(APP)/Contents/MacOS/sonoxide-menubar
	cp target/app/release/sonoxide-menubar $(APP)/Contents/MacOS/sonoxide-menubar
	codesign --force --sign "$(SIGN_IDENTITY)" $(APP)

run-app: app ## Build the app bundle and open it
	open $(APP)

fmt: ## Format all crates with rustfmt
	cargo fmt --all

lint: ## Run clippy across the workspace, denying warnings
	cargo clippy --workspace --all-targets -- -D warnings

test: ## Run the workspace test suite
	cargo test --workspace

check: lint test ## Run lint, tests and a format check
	cargo fmt --all -- --check

deny: ## Check dependency licenses, advisories and sources (needs cargo-deny)
	cargo deny check

hooks: ## Install the prek Git hooks
	prek install

pre-commit: ## Run the pre-commit hooks on all files
	prek run --all-files
