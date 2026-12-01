# ws.io-rs

Event-based WebSocket server and client inspired by Socket.IO, with namespaces, rooms, and pluggable packet codecs and transformers.

| Crate | Description |
| --- | --- |
| [`wsio-server`](./crates/wsio-server) | Server with namespaces, rooms, and broadcasting; mounts as a Tower layer (Axum) or a Hyper service |
| [`wsio-client`](./crates/wsio-client) | Client with automatic reconnection and buffered emits |
| [`wsio-core`](./crates/wsio-core) | Shared packets, codecs, transformers, and errors; re-exported as `wsio_server::core` / `wsio_client::core` |
| [`wsio-adapter`](./crates/wsio-adapter) | Reserved for adapter integrations |

## Transport limits and tuning

Outgoing packets, incoming WebSocket messages and frames, and decompressed LZ4/Zstd packets default to **4 MiB**. The event name and envelope count toward the limit. With the default transformer, MessagePack and CBOR bound their own serialization buffers and report the full encoded size of oversized events and init packets in one pass.

| Setting | Linux loopback results (system allocator) |
| --- | --- |
| Reduce `read_buffer_size` from the default 8 KiB to 4 KiB on both peers | Saved 154 MiB of combined RSS across 20,000 idle connections. In a separate test, 1 MiB echo throughput fell 8%. |
| Call `set_nodelay(true)` on accepted server TCP streams before passing them to Hyper | 4 KiB echo throughput rose about 69×. At 1 MiB it fell 16%. |

## Links

- TypeScript client: [ws.io-ts-client](https://github.com/ws-io/ws.io-ts-client)
- Design reference: [socketioxide](https://github.com/Totodore/socketioxide)

## License

[MIT License](./LICENSE)
