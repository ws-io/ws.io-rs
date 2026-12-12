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

## Features

No features are enabled by default.

| Feature | Enables |
| --- | --- |
| `full` | Every feature below except `tracing`, `tls-native`, `tls-rustls`, and `tls-rustls-native` |
| `packet-codec-cbor` | CBOR codec (MessagePack is always available and the default) |
| `packet-codec-postcard` | Postcard codec |
| `packet-transformer-lz4` | LZ4 packet compression |
| `packet-transformer-zstd` | Zstandard packet compression |
| `tls-native` | `wss://` with native-tls |
| `tls-rustls` | `wss://` with rustls and no root certificates; pass a configuration to `tls_connector` |
| `tls-rustls-native` | `wss://` with rustls and native root certificates |
| `tls-rustls-webpki` | `wss://` with rustls and webpki root certificates |
| `tracing` | `tracing` instrumentation |

For rustls, enable a crypto provider in the application. When several providers are enabled,
install the chosen process default before the first `wss://` connection.

## License

[MIT License](./LICENSE)

<!-- Badges -->
[codecov-href]: https://codecov.io/gh/ws-io/ws.io-rs
[codecov-src]: https://codecov.io/gh/ws-io/ws.io-rs/graph/badge.svg

[license-href]: https://github.com/ws-io/ws.io-rs/blob/main/LICENSE
[license-src]: https://img.shields.io/github/license/ws-io/ws.io-rs?colorA=18181b&colorB=28cf8d&style=flat
