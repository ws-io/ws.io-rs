# wsio-server

[![crates.io](https://img.shields.io/crates/v/wsio-server)](https://crates.io/crates/wsio-server)
[![docs.rs](https://docs.rs/wsio-server/badge.svg)](https://docs.rs/wsio-server)
[![MSRV](https://img.shields.io/crates/msrv/wsio-server)](./Cargo.toml)
[![codecov][codecov-src]][codecov-href]
[![License][license-src]][license-href]

Event-based WebSocket server for ws.io with namespaces, rooms, and broadcasting, mounted as a Tower layer (Axum) or a Hyper service.

- [✨ Release Notes](./CHANGELOG.md)

## Installation

```bash
cargo add wsio-server
```

## Features

No features are enabled by default.

| Feature | Enables |
| --- | --- |
| `full` | Every feature below except `tracing` |
| `connection-extensions` | Per-connection typed storage |
| `packet-codec-cbor` | CBOR codec (MessagePack is always available and the default) |
| `packet-codec-postcard` | Postcard codec |
| `packet-transformer-lz4` | LZ4 packet compression |
| `packet-transformer-zstd` | Zstandard packet compression |
| `tracing` | `tracing` instrumentation |

## License

[MIT License](./LICENSE)

<!-- Badges -->
[codecov-href]: https://codecov.io/gh/ws-io/ws.io-rs
[codecov-src]: https://codecov.io/gh/ws-io/ws.io-rs/graph/badge.svg

[license-href]: https://github.com/ws-io/ws.io-rs/blob/main/LICENSE
[license-src]: https://img.shields.io/github/license/ws-io/ws.io-rs?colorA=18181b&colorB=28cf8d&style=flat
