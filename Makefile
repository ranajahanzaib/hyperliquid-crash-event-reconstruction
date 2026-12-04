.PHONY: setup data dev test lint build benchmark
setup:
	pnpm install
	cargo fetch
data:
	cargo run --release -p crash-cli -- prepare
dev:
	cargo run -p crash-api & api_pid=$$!; trap 'kill $$api_pid 2>/dev/null || true' EXIT; pnpm --filter web dev
test:
	cargo test --workspace
lint:
	cargo fmt --all -- --check
	cargo clippy --workspace --all-targets -- -D warnings
	pnpm --filter web lint
	pnpm --filter web exec tsc --noEmit
build:
	cargo build --release --workspace
	pnpm --filter web build
benchmark:
	cargo run --release -p crash-cli -- benchmark
