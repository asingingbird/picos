# Build and run picos with GNU Make (on Windows, for example `choco install
# make`, or MSYS2's make).
#
# Needs Bun 1.4 or newer, Rust through rustup (it installs the version
# rust-toolchain.toml pins), and Tauri's platform prerequisites:
# https://v2.tauri.app/start/prerequisites/. x86_64 builds also need NASM on
# PATH (AVIF decoding assembles with it); Apple Silicon builds do not.
#
# Every recipe is one plain command, so it runs the same under sh and cmd.

.DEFAULT_GOAL := help

ifeq ($(OS),Windows_NT)
# Where the development PC keeps a portable NASM (DESIGN.md §10.1); used
# when present, so `make run` works without putting NASM on PATH first.
NASM_DIR := $(LOCALAPPDATA)\picos-dev\nasm
ifneq ($(wildcard $(subst \,/,$(NASM_DIR))/nasm.exe),)
export PATH := $(NASM_DIR);$(PATH)
endif
endif

# Installed once, and again when package.json or the lockfile changes.
DEPS := node_modules/.picos-deps

define HELP
Usage: make <target>

  run              Start picos; code changes reload it (`make dev` too)
  run FILE=<path>  ...with that image open
  build            Release build and installers, in target/release/bundle/
  app              Release build without installers: target/release/picos
  check            Formatting, lints, and type checks
  test             Rust and frontend tests
  e2e              End-to-end tests against a test build of the app
  clean            Delete the Rust build output (target/)
endef

.PHONY: help run dev build app check test e2e clean

help:
	$(info $(HELP))
	@exit 0

$(DEPS): package.json bun.lock
	bun install --frozen-lockfile
	bun -e "require('node:fs').writeFileSync('$(DEPS)', '')"

run: $(DEPS)
	bun tauri dev$(if $(FILE), -- -- "$(FILE)")

dev: run

build: $(DEPS)
	bun run build

app: $(DEPS)
	bun tauri build --no-bundle

check: $(DEPS)
	bun run check

test: $(DEPS)
	bun run test

e2e: $(DEPS)
	bun run test:e2e

clean:
	cargo clean
