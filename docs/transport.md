# Transport limits and tuning

Outgoing packets, incoming WebSocket messages and frames, and decompressed LZ4/Zstd packets default to **4 MiB**. The event name and envelope count toward the packet limit. With built-in transformers, MessagePack, CBOR and Postcard serialize each event or init payload once and count its full encoded packet size even after reaching the buffer limit. LZ4 and Zstd apply `max_decompressed_size` before compression and `max_outgoing_message_size` to the resulting frame.

| Setting | Linux loopback results (system allocator) |
| --- | --- |
| Reduce `read_buffer_size` from the default 8 KiB to 4 KiB on both peers | Saved 154 MiB of combined RSS across 20,000 idle connections. In a separate test, 1 MiB echo throughput fell 8%. |
| Call `set_nodelay(true)` on accepted server TCP streams before passing them to Hyper | 4 KiB echo throughput rose about 69×. At 1 MiB it fell 16%. |

## Choosing a packet transformer

The LZ4 and Zstd measurements in the table use a 256 B compression threshold on the encoded packet (including its envelope) and a 64 KiB blocking threshold. Both peers must select the same transformer, but Zstd peers can choose their compression levels independently.

| Traffic | Configuration | Measured trade-off |
| --- | --- | --- |
| Mostly incompressible binary on a fast link | `WsIoPacketTransformer::default()` | With 1 MiB pseudorandom payloads, four loopback clients sustained 3,370 echoes/s. LZ4 and Zstd level 1 sustained 1,703 and 1,931 echoes/s and added a 5 B raw frame header. |
| Large, highly repetitive binary | `WsIoPacketTransformer::lz4(WsIoPacketLz4TransformerConfig::default())` | A 1 MiB repeated-byte echo sustained 5,700 echoes/s on loopback, against 3,364 with compression disabled. |
| Bandwidth-limited batches of structured records | `WsIoPacketTransformer::zstd(WsIoPacketZstdTransformerConfig::default())` | With both TCP directions paced at 10 Mbit/s, a 512-record MessagePack echo sustained 177 echoes/s at the default level 1, against 164 at level 3, 86 with LZ4 and 25 with compression disabled. |

For 64 KiB chunks of Cargo registry JSON, Zstd levels 1 and 3 produced almost the same average frame size (3,390 and 3,369 B). Level 1 encoded each frame in 19.8 µs and level 3 in 24.3 µs. On gzip-compressed crate archives, both levels added the 5 B raw header to every 64 KiB sample.

If the peers already use compression and most packets up to 1 MiB are incompressible, a 2 MiB `compression_threshold` preserves the framing and skips that work. On the 1 MiB pseudorandom loopback workload, LZ4 rose from 1,729 to 2,961 echoes/s and Zstd level 3 from 1,575 to 2,922.

The blocking threshold matters when compression shares a Tokio runtime with latency-sensitive tasks. With four workers and sixteen continuously ready tasks processing 64 KiB packets, moving compression off the workers reduced the scheduling probe's p99 from 4.24 to 0.11 ms with LZ4 and from 10.25 to 0.10 ms with Zstd level 3. Keeping compression inline gave higher throughput in that workload.
