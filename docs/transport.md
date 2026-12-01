# Transport limits and tuning

Outgoing packets, incoming WebSocket messages and frames, and decompressed LZ4/Zstd packets default to **4 MiB**. The event name and envelope count toward the packet limit. With the default transformer, MessagePack and CBOR bound their serialization buffers and report the full encoded size of oversized events and init packets in one pass.

| Setting | Linux loopback results (system allocator) |
| --- | --- |
| Reduce `read_buffer_size` from the default 8 KiB to 4 KiB on both peers | Saved 154 MiB of combined RSS across 20,000 idle connections. In a separate test, 1 MiB echo throughput fell 8%. |
| Call `set_nodelay(true)` on accepted server TCP streams before passing them to Hyper | 4 KiB echo throughput rose about 69×. At 1 MiB it fell 16%. |
