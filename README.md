# ws.io-rs

Event-based WebSocket server and client inspired by Socket.IO, with namespaces, rooms, and pluggable packet codecs and transformers.

| Crate | Description |
| --- | --- |
| [`wsio-server`](./crates/wsio-server) | Server with namespaces, rooms, and broadcasting; mounts as a Tower layer (Axum) or a Hyper service |
| [`wsio-client`](./crates/wsio-client) | Client with automatic reconnection and buffered emits |
| [`wsio-core`](./crates/wsio-core) | Shared packets, codecs, transformers, and errors; re-exported as `wsio_server::core` / `wsio_client::core` |
| [`wsio-adapter`](./crates/wsio-adapter) | Reserved for adapter integrations |

A client must use the same codec and transformer as the namespace it connects to; namespaces inherit them from the server unless overridden.

## Links

- TypeScript client: [ws.io-ts-client](https://github.com/ws-io/ws.io-ts-client)
- Design reference: [socketioxide](https://github.com/Totodore/socketioxide)

## License

[MIT License](./LICENSE)
