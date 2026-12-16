# Transport limits and tuning

The default **4 MiB** limit applies to outgoing messages, incoming WebSocket frames and messages, and decompressed packets. Include the event name and envelope when sizing packets. LZ4 and Zstd check `max_decompressed_size` before compression and `max_outgoing_message_size` afterward, including the 5 B compression header.

Built-in codecs serialize each event or init payload once. An oversized payload is still fully serialized so the error can report its exact size.

| Setting | Linux loopback results (system allocator) |
| --- | --- |
| Reduce `read_buffer_size` from the default 8 KiB to 4 KiB on both peers | Saved 154 MiB of combined RSS across 20,000 idle connections. In a separate test, 1 MiB echo throughput fell 8%. |
| Call `set_nodelay(true)` on accepted server TCP streams before passing them to Hyper | 4 KiB echo throughput rose about 69×. At 1 MiB it fell 16%. |

## Choosing a packet transformer

Use the same transformer on both peers. Zstd levels can differ. Measurements below use a 256 B compression threshold on the encoded packet and a 64 KiB blocking threshold unless noted.

| Traffic | Configuration | Measured trade-off |
| --- | --- | --- |
| Mostly incompressible binary on a fast link | `WsIoPacketTransformer::default()` | With 1 MiB pseudorandom payloads, four loopback clients sustained 3,370 echoes/s. LZ4 and Zstd level 1 sustained 1,703 and 1,931 echoes/s and added a 5 B raw frame header. |
| Large, highly repetitive binary | `WsIoPacketTransformer::lz4(WsIoPacketLz4TransformerConfig::default())` | A 1 MiB repeated-byte echo sustained 5,700 echoes/s on loopback, against 3,364 with compression disabled. |
| Bandwidth-limited batches of structured records | `WsIoPacketTransformer::zstd(WsIoPacketZstdTransformerConfig::default())` | With both TCP directions paced at 10 Mbit/s, a 512-record MessagePack echo sustained 177 echoes/s at the default level 1, against 164 at level 3, 86 with LZ4 and 25 with compression disabled. |

For 64 KiB chunks of Cargo registry JSON, Zstd level 1 averaged 3,390 B in 19.8 µs and level 3 averaged 3,369 B in 24.3 µs. Both sent every gzip-compressed archive sample raw with a 5 B header.

If the peers already use compression but most packets are incompressible, raise `compression_threshold` above their size to skip compression while keeping the framing. At 2 MiB on the 1 MiB pseudorandom loopback workload, LZ4 rose from 1,729 to 2,961 echoes/s and Zstd level 3 from 1,575 to 2,922.

`blocking_threshold` matters when compression shares a Tokio runtime with latency-sensitive tasks. With four workers and sixteen continuously ready tasks processing 64 KiB packets, offloading compression reduced scheduling p99 from 4.24 to 0.11 ms with LZ4 and from 10.25 to 0.10 ms with Zstd level 3. Inline compression gave higher throughput.
