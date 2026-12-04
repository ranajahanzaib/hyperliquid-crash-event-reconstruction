# Contributing

Bug reports, corrections, and focused improvements are welcome. For substantial changes, open an issue first so the scope and analytical assumptions can be discussed before implementation.

## Development setup

```bash
git clone https://github.com/ranajahanzaib/hyperliquid-crash-event-reconstruction.git
cd hyperliquid-crash-event-reconstruction
make setup
```

Preparing the historical dataset is optional for Rust unit tests and frontend empty-state checks. To run the application with observed event data, prepare the local database with `make data` before starting services with `make dev`. Data files are not included in Git.

## Before opening a pull request

Run the checks relevant to the change:

```bash
make test
make lint
make build
```

For changes to data processing or analytical definitions, include a deterministic fixture or source-backed explanation and update the methodology documentation. Preserve the distinction between account-side fills, canonical market executions, and liquidation fills. Do not infer mark prices, order-book depth, unique liquidation events, account identity, or causality from fields that do not support those claims.

Use a focused branch and a clear commit message. Pull requests should explain the motivation, summarize behavior changes, list validation performed, and call out any remaining limitations.
