# Comandos canônicos do FileRSK. O CI chama estas receitas; não duplique comandos.
set shell := ["bash", "-uc"]

default: ci

fmt:
    cargo fmt --all -- --check

fmt-fix:
    cargo fmt --all

lint:
    cargo clippy --workspace --all-targets -- -D warnings

test:
    cargo test --workspace

doc:
    cargo test --workspace --doc

build:
    cargo build --release

installer: build
    iscc installer/filersk.iss

run:
    cargo run -p filersk

deny:
    cargo deny check

machete:
    cargo machete

commits:
    npx --no-install commitlint --from origin/main --to HEAD --verbose

hooks:
    git config core.hooksPath .githooks

ci: fmt lint test deny
