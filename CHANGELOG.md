# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- A Rust data pipeline for inspecting the Reservoir Parquet sources, preserving account-side fills, deriving single-count market executions, and reconstructing UTC OHLCV candles.
- A read-only Axum API and Next.js research interface for the October 10, 2025 event, including replay, market, liquidation, participant, and data-quality views.
- Dataset schema, analytical methodology, data limitations, API, architecture, and measured query documentation.
- Local Docker Compose setup, CI checks, and Playwright end-to-end coverage.

### Changed

- Docker Compose publishes the web and API ports on loopback by default; the API also binds to loopback outside the container configuration.
- Contributor, security, issue-reporting, and project README guidance now describe this repository and its data licensing directly.
