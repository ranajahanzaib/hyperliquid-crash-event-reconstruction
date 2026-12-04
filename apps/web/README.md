# Web application

This directory contains the Next.js interface for Crash Reconstruction. For project setup, data preparation, API usage, Docker, and contribution guidance, see the [repository README](../../README.md).

## Run locally

From the repository root, prepare the analytical database and start the API and web app:

```bash
make setup
make data
make dev
```

The frontend runs on port 3000 and reads the API from `CRASH_API_URL` (default `http://localhost:8080`). The interface uses real processed data when available and clearly identifies the empty state when it is not.

## Checks

Run the frontend checks from the repository root:

```bash
pnpm --filter web lint
pnpm --filter web exec tsc --noEmit
pnpm --filter web build
pnpm --filter web test:e2e
```
