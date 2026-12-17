# wsio-client

[![crates.io](https://img.shields.io/crates/v/wsio-client)](https://crates.io/crates/wsio-client)
[![docs.rs](https://docs.rs/wsio-client/badge.svg)](https://docs.rs/wsio-client)
[![MSRV](https://img.shields.io/crates/msrv/wsio-client)](./Cargo.toml)
[![codecov][codecov-src]][codecov-href]
[![License][license-src]][license-href]

Event-based WebSocket client for ws.io with automatic reconnection, buffered emits, and optional TLS.

- [✨ Release Notes](./CHANGELOG.md)

## Installation

```bash
cargo add wsio-client
```

<!-- Drop this section if the crate has no optional features. -->
## Features

No features are enabled by default; `full` enables all of them except `tracing` and the TLS features other than `tls-rustls-webpki`.

`tls-rustls` ships no root certificates; pass a configuration to `tls_connector`. For rustls, enable a crypto provider in the application. When several providers are enabled, install the chosen process default before the first `wss://` connection.

## License

[MIT License](./LICENSE)

<!-- Badges -->
[codecov-href]: https://codecov.io/gh/ws-io/ws.io-rs
[codecov-src]: https://codecov.io/gh/ws-io/ws.io-rs/graph/badge.svg

[license-href]: https://github.com/ws-io/ws.io-rs/blob/main/LICENSE
[license-src]: https://img.shields.io/github/license/ws-io/ws.io-rs?colorA=18181b&colorB=28cf8d&style=flat
