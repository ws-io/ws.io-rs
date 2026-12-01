# wsio-core

[![crates.io](https://img.shields.io/crates/v/wsio-core)](https://crates.io/crates/wsio-core)
[![docs.rs](https://docs.rs/wsio-core/badge.svg)](https://docs.rs/wsio-core)
[![MSRV](https://img.shields.io/crates/msrv/wsio-core)](./Cargo.toml)
[![codecov][codecov-src]][codecov-href]
[![License][license-src]][license-href]

Shared packets, codecs, transformers, and errors for the ws.io server and client, re-exported as `wsio_server::core` and `wsio_client::core`.

- [✨ Release Notes](./CHANGELOG.md)

## Installation

```bash
cargo add wsio-core
```

## Features

No features are enabled by default.

| Feature | Enables |
| --- | --- |
| `full` | Every feature below except `tracing` |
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
