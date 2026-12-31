# Changelog

## 2.0.7 - 2026-12-31T11:07:23Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v2.0.6...wsio-core-v2.0.7)

### 🏡 Chore

- upgrade deps ([d4e98a6](https://github.com/ws-io/ws.io-rs/commit/d4e98a699074450a379d3a343911f98f799cbf1b))

## 2.0.6 - 2026-12-27T07:07:20Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v2.0.5...wsio-core-v2.0.6)

### 🏡 Chore

- *(core)* upgrade lz4_flex to 1.0.0 and drop its removed safety features ([168beae](https://github.com/ws-io/ws.io-rs/commit/168beaefbcefdc3698d941547ace210ee08b2682))
- upgrade deps ([b114294](https://github.com/ws-io/ws.io-rs/commit/b1142948bae840ada8516db81d47ca89c0a6ff5d))

### 💅 Refactors

- apply lint fixes across crates ([1276ff0](https://github.com/ws-io/ws.io-rs/commit/1276ff030bb43bc3f97bcdcdfccdc0511a5a0adc))
- *(core)* derive compression algorithm decoding with num_enum ([6658cd3](https://github.com/ws-io/ws.io-rs/commit/6658cd345162683ae45b6bdf6f75501bcf70b6c3))

## 2.0.5 - 2026-12-22T01:22:51Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v2.0.4...wsio-core-v2.0.5)

### 🏡 Chore

- upgrade deps ([109810d](https://github.com/ws-io/ws.io-rs/commit/109810d65e94f39426d87fa34b0c8192f2b117b6))

### 💅 Refactors

- *(core)* drop an expect that cannot fail when writing small struct headers ([287be32](https://github.com/ws-io/ws.io-rs/commit/287be3290e015b4fc968069d82190d50ef4a362f))

## 2.0.4 - 2026-12-19T14:58:25Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v2.0.3...wsio-core-v2.0.4)

### 🏡 Chore

- upgrade deps ([16501b6](https://github.com/ws-io/ws.io-rs/commit/16501b684115484f0b681cf46dadb7d4766664a5))
- *(cargo)* sync the full feature comment with the template ([ba6539d](https://github.com/ws-io/ws.io-rs/commit/ba6539db82282ebc7200f2417be42735f2c4a4a1))

### 📖 Documentation

- *(readme)* reduce crate features sections to one line and restore the template comment ([75b7015](https://github.com/ws-io/ws.io-rs/commit/75b701561c035a303fd0d617d03ef295f7a23a52))

## 2.0.3 - 2026-12-16T16:18:43Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v2.0.2...wsio-core-v2.0.3)

### ✅ Tests

- tighten assertions, cover untested paths and trim docs ([00e35a7](https://github.com/ws-io/ws.io-rs/commit/00e35a727e517ad5e371a3d36c96b2f290217e56))

### 🏡 Chore

- upgrade deps ([9544e7c](https://github.com/ws-io/ws.io-rs/commit/9544e7ca52d6a7e0024ebb2e559d4f5566caa6eb))

### 🩹 Fixes

- wait for event handlers to stop before connection cleanup continues ([b2aa64f](https://github.com/ws-io/ws.io-rs/commit/b2aa64f7259d9d41029939a52862fe8f2e945bfb))

## 2.0.2 - 2026-12-15T19:12:35Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v2.0.1...wsio-core-v2.0.2)

### 🎨 Styles

- satisfy module-layout and must_use lints ([4cfd07b](https://github.com/ws-io/ws.io-rs/commit/4cfd07bb8cec6b299fc22a701af65625be35c0b7))

### 🏡 Chore

- upgrade deps ([9434f4f](https://github.com/ws-io/ws.io-rs/commit/9434f4f9ea277349620b5bf1b8cc1a4951ffc2ee))

## 2.0.1 - 2026-12-12T13:33:34Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v2.0.0...wsio-core-v2.0.1)

### 🏡 Chore

- upgrade deps ([dea06a8](https://github.com/ws-io/ws.io-rs/commit/dea06a86868f6d3ecb8e4c812f5c25eefe783e59))
- upgrade deps and sync crate manifests with the template ([9dc52a7](https://github.com/ws-io/ws.io-rs/commit/9dc52a730f4ab9f75b441ef7cbb6b858bb760551))

## 2.0.0 - 2026-12-01T07:49:37Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v1.0.1...wsio-core-v2.0.0)

### ✅ Tests

- *(core)* cover handler ID removal before and after wraparound ([394ee85](https://github.com/ws-io/ws.io-rs/commit/394ee8520683b5ebf841afe7867fa3f9132a03db))
- strengthen codec boundaries and connection lifecycle coverage ([0bcddce](https://github.com/ws-io/ws.io-rs/commit/0bcddcea10d2bd41ddf9b9ab9377aa5d0bf9cb0b))

### 💅 Refactors

- *(core)* clarify compression framing and size limits ([2c2a682](https://github.com/ws-io/ws.io-rs/commit/2c2a682315a8be0e5997ae74e0ce1e79db895341))
- clarify transport and lifecycle contracts ([fd51a36](https://github.com/ws-io/ws.io-rs/commit/fd51a36c544e8695179f3a1416f5295a174e1706))

### 📖 Documentation

- align crate descriptions, categories, and keywords ([3f4db27](https://github.com/ws-io/ws.io-rs/commit/3f4db277664dc674c65b7fdf09cc6b1c3730f661))

### 🔥 Performance

- *(transport)* default Zstd compression to level 1 ([0a95495](https://github.com/ws-io/ws.io-rs/commit/0a95495e4b69ec98d77f098dec6a14bfce5d27cd))
- *(core)* trim work in bounded payload writes and compression framing ([cf32feb](https://github.com/ws-io/ws.io-rs/commit/cf32feba0e9944e8be5d56cb42a377a3a8f594ac))
- *(core)* binary-search handler removal in large event lists ([918c844](https://github.com/ws-io/ws.io-rs/commit/918c8449516d29a1e253a9e1df71a25df7bc4d97))
- *(core)* reduce allocations when dispatching typed events ([6f899dd](https://github.com/ws-io/ws.io-rs/commit/6f899dd9138f7cb745d45c34cfcaad2e7f78fc5a))

### 🚀 Enhancements

- *(transport)* [**breaking**] bound packet encoding and align default limits at 4 MiB ([63d4b2a](https://github.com/ws-io/ws.io-rs/commit/63d4b2a7d4bdef1a0eba385bcdafbaf3a34ee860))

### 🩹 Fixes

- *(core)* release lifecycle waiters when operations stop ([86d8c6d](https://github.com/ws-io/ws.io-rs/commit/86d8c6dcaf062528b8c2aff2cffc6768a3c9eb26))

## 1.0.1 - 2026-11-30T15:52:05Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v1.0.0...wsio-core-v1.0.1)

### 🔥 Performance

- *(core)* reduce allocations when decoding compression frames ([5dd6ae5](https://github.com/ws-io/ws.io-rs/commit/5dd6ae5ae6313e03ab3293d54a229c211425fa81))

## 1.0.0 - 2026-11-30T13:33:09Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.17.0...wsio-core-v1.0.0)

### ✅ Tests

- *(core)* consolidate transformer and transport tests ([3a24b13](https://github.com/ws-io/ws.io-rs/commit/3a24b13f862a1439ea80a2a5410cea6af118f77a))

### 🎨 Styles

- apply dylint, clippy, and mordant fixes ([809f0d7](https://github.com/ws-io/ws.io-rs/commit/809f0d71f5b5604764e67789b2b3124bc8000daf))

### 🏡 Chore

- lint code ([52c6192](https://github.com/ws-io/ws.io-rs/commit/52c61929bd0147e98176064e643155042a12f045))
- *(cargo)* fill crate descriptions ([d2a6b55](https://github.com/ws-io/ws.io-rs/commit/d2a6b559a1a94ce5f4136c8a4a34b741f6f0fe16))
- *(cargo)* [**breaking**] sync crate manifests with the template ([d8b9dfb](https://github.com/ws-io/ws.io-rs/commit/d8b9dfb24bde814464f4f051b2b9b586503a992a))
- upgrade deps ([8a82536](https://github.com/ws-io/ws.io-rs/commit/8a825369663d676bc42b9f9e8f28c297b082aa13))

### 💅 Refactors

- trim docs to non-obvious behavior and tighten tests ([2c6114c](https://github.com/ws-io/ws.io-rs/commit/2c6114c5c13771afbe4a4cab41ae07256b07aa71))
- *(core)* consolidate registry state and inline built-in codecs ([de3413d](https://github.com/ws-io/ws.io-rs/commit/de3413d7370bde9598f88c4f8442d81fdf6585f4))
- *(core)* share the inbound event dispatch loop ([4e4da12](https://github.com/ws-io/ws.io-rs/commit/4e4da122023f9f33780a0351b883bf0f3daeb63f))
- trim redundant docs and tests across crates ([0b959b6](https://github.com/ws-io/ws.io-rs/commit/0b959b6c3fef78e796ff668538595760f8568ab2))
- inline test modules and flatten single-file module directories ([5f56b1a](https://github.com/ws-io/ws.io-rs/commit/5f56b1a0fd9ecafa96fa2b74840c7e609eeefd60))
- *(core)* trim docs and avoid needless allocations ([2ce4fb8](https://github.com/ws-io/ws.io-rs/commit/2ce4fb831144b238862f4b80add16bd593d996ca))
- standardize module-qualified imports ([c5aab7a](https://github.com/ws-io/ws.io-rs/commit/c5aab7a838a492f198243d2a66ec068d504c9d5f))

### 📖 Documentation

- hide wsio-core internal modules from public API docs ([a34c832](https://github.com/ws-io/ws.io-rs/commit/a34c8325946f11cc64e845fcaac81f69f46c0aab))
- document packet type wire compatibility and client handle lifetime ([046328b](https://github.com/ws-io/ws.io-rs/commit/046328b2921e44bcb2510cd6a84429524ddd8f2e))
- trim redundant rustdoc and tidy tests ([0766db2](https://github.com/ws-io/ws.io-rs/commit/0766db29ed0afa5270f82bfc2e46ace3bd517aad))
- rewrite workspace and crate READMEs ([781c73a](https://github.com/ws-io/ws.io-rs/commit/781c73a6d70c047bad15549614fe49f033d94df6))

### 📦 Build

- *(deps)* upgrade kikiutils to v1 and switch to foldhash collections ([e49fd57](https://github.com/ws-io/ws.io-rs/commit/e49fd5778089881740f6d8c2b0679083267e5c5c))

### 🔥 Performance

- *(core)* update event handlers in place and simplify compression frame allocation ([a5f1de7](https://github.com/ws-io/ws.io-rs/commit/a5f1de728b357eaff4aa0bf94a94bff3406c7de0))

### 🚀 Enhancements

- *(core)* [**breaking**] mark public enums and structs non-exhaustive ([2ab7886](https://github.com/ws-io/ws.io-rs/commit/2ab7886f6594cec51c2a27ae6ccf0800d035ddab))
- *(core)* [**breaking**] add typed errors, zero-copy decode, and pending event budget ([f05bb10](https://github.com/ws-io/ws.io-rs/commit/f05bb10fecc436ec954bf5acff857cdf49a933f3))

### 🩹 Fixes

- *(server)* drop running setup callbacks when the connection closes ([5faaf6f](https://github.com/ws-io/ws.io-rs/commit/5faaf6f28c15156252134361830f7e9ef363ea6b))
- *(core)* trim excess capacity from outgoing compression frames ([6bb9121](https://github.com/ws-io/ws.io-rs/commit/6bb91216abf1ed458928bb06a5ce59e7de258c37))
- preserve connection cleanup and retries after callback panics ([9a42f35](https://github.com/ws-io/ws.io-rs/commit/9a42f35a86ebdfbc52713bd4d57d4e5b77f53ec4))
- reject empty event names before emitting ([65a94b9](https://github.com/ws-io/ws.io-rs/commit/65a94b9c2fefd3d2ba7a86cd4a5cd689210a90cd))
- [**breaking**] send the WebSocket Close frame without the outgoing queue ([91bd5c3](https://github.com/ws-io/ws.io-rs/commit/91bd5c3503eb877571a1e0221825dffd2a5d2a26))

## 0.17.0 - 2026-11-06T14:16:16Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.16.0...wsio-core-v0.17.0)

### 🏡 Chore

- upgrade deps ([bf2e116](https://github.com/ws-io/ws.io-rs/commit/bf2e116d23eb1125c9ad9158604e10448d988106))

### 💅 Refactors

- derive debug implementations for configs and packet codecs ([c7f6609](https://github.com/ws-io/ws.io-rs/commit/c7f6609a360a1cf83e38ae312f0cbdd949f004ac))

### 🚀 Enhancements

- *(core)* [**breaking**] add LZ4 packet compression ([ca6fba0](https://github.com/ws-io/ws.io-rs/commit/ca6fba07a202dff8589e1bde975dbf01845ce40a))

## 0.16.0 - 2026-10-24T20:51:43Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.15.2...wsio-core-v0.16.0)

### 💅 Refactors

- centralize packet encoding and consolidate test support ([5a31dea](https://github.com/ws-io/ws.io-rs/commit/5a31deaba9ad8015b82c4a5fc5b0daa81705cc99))
- *(path)* [**breaking**] unify path resolution and validation ([d09e9b6](https://github.com/ws-io/ws.io-rs/commit/d09e9b60587e5265ab7e08480a1cf3e2a3a28155))

### 🩹 Fixes

- *(namespace)* [**breaking**] restrict namespace paths to URL-safe ASCII names ([b08ed27](https://github.com/ws-io/ws.io-rs/commit/b08ed27b165b122201fe1ac7c083313e51566c75))
- *(server)* [**breaking**] normalize configured request paths ([21c986b](https://github.com/ws-io/ws.io-rs/commit/21c986bf79e56ad3b2e90c205ef16be14de74424))
- *(namespace)* [**breaking**] normalize namespace paths consistently ([4ee9af8](https://github.com/ws-io/ws.io-rs/commit/4ee9af8698edc9e6cad1b397c14cc1efeaead89a))

## 0.15.2 - 2026-10-24T11:35:12Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.15.1...wsio-core-v0.15.2)

### 🏡 Chore

- upgrade deps ([a83057f](https://github.com/ws-io/ws.io-rs/commit/a83057f9af967f2cf37c5a9370eb43b80431ebe1))

## 0.15.1 - 2026-10-21T08:26:49Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.15.0...wsio-core-v0.15.1)

### 🩹 Fixes

- *(zstd)* replace uninitialized slices with safe buffer APIs ([af121b2](https://github.com/ws-io/ws.io-rs/commit/af121b25e355d336d46455a3ae93a8bc6e142a67))

## 0.15.0 - 2026-10-21T07:28:21Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.14.2...wsio-core-v0.15.0)

### ✅ Tests

- cover transformer routing and outgoing message limits ([ffb0b0e](https://github.com/ws-io/ws.io-rs/commit/ffb0b0e8f03315569c82a3c86560d5a9c51c9ebf))
- add focused protocol and lifecycle unit tests ([a80f1ca](https://github.com/ws-io/ws.io-rs/commit/a80f1ca5c303ba67e088d27ca8953ce2371cb7f0))

### 🏡 Chore

- remove all test units, e2e, benches ([9db3d01](https://github.com/ws-io/ws.io-rs/commit/9db3d0101e4c018657cd7b8e740fb417bfaab33b))
- lint code ([af92280](https://github.com/ws-io/ws.io-rs/commit/af92280f6f70bdfbf80179f999f8d1a30acdb688))

### 🔥 Performance

- *(core)* run single event handlers inline ([82e33bd](https://github.com/ws-io/ws.io-rs/commit/82e33bd6a7a014363d3377c88b7c167dd8f5cdd7))

### 🚀 Enhancements

- *(transport)* [**breaking**] validate outgoing message limits before queueing ([0f0672b](https://github.com/ws-io/ws.io-rs/commit/0f0672b42c17416eb383fd8c17420e3b02567cb0))

### 🩹 Fixes

- bound connection shutdown when close cannot be queued ([9b6c325](https://github.com/ws-io/ws.io-rs/commit/9b6c32581834b3b28271d7e11c2e6ff476b61adc))

## 0.14.2 - 2026-10-20T10:08:01Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.14.1...wsio-core-v0.14.2)

### 🏡 Chore

- lint code ([c80422b](https://github.com/ws-io/ws.io-rs/commit/c80422b3a01f243927f5116c93ee8ae4b3f5a653))
- upgrade deps ([f04738d](https://github.com/ws-io/ws.io-rs/commit/f04738d609a6ee300ed6597fb91d38d13776e9ed))
- upgrade deps ([a86568a](https://github.com/ws-io/ws.io-rs/commit/a86568a70dc8121b6782274c88f61c04028264cc))

### 💅 Refactors

- adopt async closures across lifecycle callbacks and tests ([1896e16](https://github.com/ws-io/ws.io-rs/commit/1896e1696943be4615b9ae8b454b0f28d4ef44ac))

### 📖 Documentation

- align Rustdoc with API documentation standards ([54c103b](https://github.com/ws-io/ws.io-rs/commit/54c103b9522698dd899324619a000c931969fdf9))

## 0.14.1 - 2026-10-01T16:31:54Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.14.0...wsio-core-v0.14.1)

### 💅 Refactors

- qualify Tokio channel types and constructors by module ([edb4c1a](https://github.com/ws-io/ws.io-rs/commit/edb4c1ab4e8f855223bc49b21344030e78735b9d))

### 🩹 Fixes

- *(lifecycle)* cancel connection work when closing ([9e87933](https://github.com/ws-io/ws.io-rs/commit/9e8793356dbadf2e2f8f44053e7a20e2994ab7ff))

## 0.14.0 - 2026-09-17T07:09:21Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.13.1...wsio-core-v0.14.0)

### 🎨 Styles

- make Arc clones explicit ([3cb00bb](https://github.com/ws-io/ws.io-rs/commit/3cb00bb707f066e2a1c07a13a8334c46f76ff4c6))

### 🏡 Chore

- upgrade deps ([2017b74](https://github.com/ws-io/ws.io-rs/commit/2017b74cf3ee0a5876acfbaafca95e5acd15c21e))

### 🚀 Enhancements

- *(core)* add dynamic custom packet codec ([0e9b073](https://github.com/ws-io/ws.io-rs/commit/0e9b073d6c2024e592117f4dde0d9b9d1ac41c21))

## 0.13.1 - 2026-09-15T18:51:44Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.13.0...wsio-core-v0.13.1)

### ✅ Tests

- *(core)* add transformer benchmarks and coverage tests ([a48cdda](https://github.com/ws-io/ws.io-rs/commit/a48cddac07122c40ae725f8ad65bfa54875e46d1))

### 📖 Documentation

- *(rustdoc)* standardize Rustdoc style ([7a77b9b](https://github.com/ws-io/ws.io-rs/commit/7a77b9b2d1679919ab67ebba8c8b726a85190df6))

### 🚀 Enhancements

- make packet transformers async with reusable zstd contexts ([c2857b2](https://github.com/ws-io/ws.io-rs/commit/c2857b2396e085817fe52f7639d9f08da2c31601))
- *(packet)* add optional zstd packet transformation ([09f1fcc](https://github.com/ws-io/ws.io-rs/commit/09f1fcc9848afc7da758daba36ef446a6ca3d308))
- add optional packet transformers ([576a83e](https://github.com/ws-io/ws.io-rs/commit/576a83e15705e9540afba91e50cc2332d9dde280))

### 🩹 Fixes

- *(runtime)* make lifecycle operations cancellation-safe ([fc379c6](https://github.com/ws-io/ws.io-rs/commit/fc379c6ebc731036d0df80a727a5c034f8898fa2))
- propagate errors and simplify request handling ([d7f3915](https://github.com/ws-io/ws.io-rs/commit/d7f39154bc332f4cbdd7273e84a25d35640a72a1))
- *(runtime)* prioritize shutdown in select loops ([21cb271](https://github.com/ws-io/ws.io-rs/commit/21cb27191c283c83e05af8624ac28c8b5a74d2b3))

## 0.13.0 - 2026-09-02T09:07:31Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.12.11...wsio-core-v0.13.0)

### 🏡 Chore

- upgrade deps ([fb54232](https://github.com/ws-io/ws.io-rs/commit/fb54232cb6b79e2ace5a9713045ff04e6faf2189))
- resolve workspace lint warnings ([6a37fa4](https://github.com/ws-io/ws.io-rs/commit/6a37fa4d523eace5ce1c300751501c71e2fca89b))
- upgrade deps ([dae255a](https://github.com/ws-io/ws.io-rs/commit/dae255acf84337fe2755fc7b881464376bbb7a73))
- copy LICENSE into each crates ([5e2a4ec](https://github.com/ws-io/ws.io-rs/commit/5e2a4ecbe8dcf37b2cef811c5dab2bbba231574f))

### 🚀 Enhancements

- *(protocol)* [**breaking**] switch Rust packets to binary MsgPack ([ad7fdd7](https://github.com/ws-io/ws.io-rs/commit/ad7fdd72b24bfc5cc1c2b6d8081b43b3efceddb5))

### 🩹 Fixes

- [**breaking**] enforce event-key validation and simplify cancellation handles ([fa37ec1](https://github.com/ws-io/ws.io-rs/commit/fa37ec1dc7c903b4e39498ee0db57bf1b5447de6))
- [**breaking**] close connections on event dispatcher failure ([dcb560d](https://github.com/ws-io/ws.io-rs/commit/dcb560d6f41c31409cf6d35f26c69758e447b1aa))
- [**breaking**] preserve per-connection event ordering ([ab28136](https://github.com/ws-io/ws.io-rs/commit/ab281366466649003ac388650c8c527db6aa0526))

## 0.12.11 - 2026-07-17T03:19:49Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.12.10...wsio-core-v0.12.11)

### ✅ Tests

- harden async coverage and benchmarks ([0f180f2](https://github.com/ws-io/ws.io-rs/commit/0f180f2740521b2d0fc6b36a8002894f91048948))

### 🏡 Chore

- upgrade deps ([87018e5](https://github.com/ws-io/ws.io-rs/commit/87018e5ed65bf819c7efd8a584b3e6951e4ac72f))

### 🩹 Fixes

- make namespace registration atomic and broaden APIs ([1df4ec2](https://github.com/ws-io/ws.io-rs/commit/1df4ec2f957b056f661fddfe54d7c5d53f86de07))

## 0.12.10 - 2026-07-04 04:48

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.12.9...wsio-core-v0.12.10)

### 🏡 Chore

- upgrade deps ([8e3125e](https://github.com/ws-io/ws.io-rs/commit/8e3125e))

### 🚀 Enhancements

- add feature-gated tracing ([09e4ef5](https://github.com/ws-io/ws.io-rs/commit/09e4ef5))

## 0.12.9 - 2026-06-22 04:09

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.12.7...wsio-core-v0.12.9)

### 🏡 Chore

- format and lint code ([aa05f01](https://github.com/ws-io/ws.io-rs/commit/aa05f01))
- sync all `Cargo.toml` form template ([89c1c2e](https://github.com/ws-io/ws.io-rs/commit/89c1c2e))

## 0.12.7 - 2026-06-09 16:37

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.12.6...wsio-core-v0.12.7)

### 🏡 Chore

- upgrade deps ([1b3e642](https://github.com/ws-io/ws.io-rs/commit/1b3e642))

## 0.12.6 - 2026-06-03 04:01

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.12.5...wsio-core-v0.12.6)

### ✅ Tests

- organize tests and benchmarks ([6be6cc3](https://github.com/ws-io/ws.io-rs/commit/6be6cc3))
- expand benchmark coverage for realtime paths ([7665ff5](https://github.com/ws-io/ws.io-rs/commit/7665ff5))
- tiny up test units and add more units ([d0c4949](https://github.com/ws-io/ws.io-rs/commit/d0c4949))

### 🏡 Chore

- organize and unify `Cargo.toml` ([3616d52](https://github.com/ws-io/ws.io-rs/commit/3616d52))
- upgrade deps ([4106075](https://github.com/ws-io/ws.io-rs/commit/4106075))
- upgrade deps ([51c9ef3](https://github.com/ws-io/ws.io-rs/commit/51c9ef3))

## 0.12.5 - 2026-05-03 13:42

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.12.4...wsio-core-v0.12.5)

### 🏡 Chore

- update deps ([acfdd1e](https://github.com/ws-io/ws.io-rs/commit/acfdd1e))

## 0.12.4 - 2026-03-24 07:00

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.12.3...wsio-core-v0.12.4)

### 🏡 Chore

- upgrade deps ([378bf42](https://github.com/ws-io/ws.io-rs/commit/378bf42))

## 0.12.3 - 2026-03-22 19:45

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.12.2...wsio-core-v0.12.3)

### ✅ Tests

- *(core)* add unit for `WsIoEventRegistry` ([12f1189](https://github.com/ws-io/ws.io-rs/commit/12f1189))

### 🏡 Chore

- lint code ([7c03d10](https://github.com/ws-io/ws.io-rs/commit/7c03d10))

## 0.12.2 - 2026-03-02 03:01

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.12.1...wsio-core-v0.12.2)

### ✅ Tests

- add benches for event registry and packet codecs ([4d9f013](https://github.com/ws-io/ws.io-rs/commit/4d9f013))
- add unit for packet codec ([f7bb03a](https://github.com/ws-io/ws.io-rs/commit/f7bb03a))

## 0.12.1 - 2026-02-26 05:59

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.12.0...wsio-core-v0.12.1)

### ✅ Tests

- *(core)* add some test units ([4045d7d](https://github.com/ws-io/ws.io-rs/commit/4045d7d))

### 🩹 Fixes

- *(core)* resolve potential lock and data race conditions in `WsIoEventRegistry.off_by_handler_id` ([2a28d3d](https://github.com/ws-io/ws.io-rs/commit/2a28d3d))

## 0.12.0 - 2026-01-13 02:14

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.11.2...wsio-core-v0.12.0)

### 🏡 Chore

- update deps ([86c5861](https://github.com/ws-io/ws.io-rs/commit/86c5861))
- update deps ([902b742](https://github.com/ws-io/ws.io-rs/commit/902b742))

### 💅 Refactors

- [**breaking**] completely remove bincode-related packet codec support due to bincode being permanently unmaintained ([9bd8cc0](https://github.com/ws-io/ws.io-rs/commit/9bd8cc0))

## 0.11.2 - 2025-11-29 07:30

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.11.1...wsio-core-v0.11.2)

### 🏡 Chore

- update deps ([e13c875](https://github.com/ws-io/ws.io-rs/commit/e13c875))

## 0.11.1 - 2025-11-26 06:01

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.11.0...wsio-core-v0.11.1)

### 💅 Refactors

- *(core)* remove unnecessary `clone` ([1d95406](https://github.com/ws-io/ws.io-rs/commit/1d95406))

## 0.11.0 - 2025-11-21 01:56

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.10.0...wsio-core-v0.11.0)

### 💅 Refactors

- extract some internal types and utilities into a separate crate ([3b02fd0](https://github.com/ws-io/ws.io-rs/commit/3b02fd0))

## 0.10.0 - 2025-11-13 04:25

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.9.0...wsio-core-v0.10.0)

### 💅 Refactors

- rename `AtomicStatus` to `AtomicEnum`, `SessionStatus` to `SessionState`, `ConnectionStatus` to `ConnectionState` ([15d6f96](https://github.com/ws-io/ws.io-rs/commit/15d6f96))

## 0.9.0 - 2025-11-12 09:15

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.8.0...wsio-core-v0.9.0)

### 💅 Refactors

- rename `MsgPack` to `Msgpack` and use `to_vec_named` for internal encoding ([2dc3615](https://github.com/ws-io/ws.io-rs/commit/2dc3615))

## [0.8.0](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.7.1...wsio-core-v0.8.0) - 2025-11-06 09:35

### 🏡 Chore

- update dependencies ([c99dd2e](https://github.com/ws-io/ws.io-rs/commit/c99dd2e))

### 💅 Refactors

- *(core)* [**breaking**] unify actual packet transmission data structure as tuple regardless of codec used ([38e5948](https://github.com/ws-io/ws.io-rs/commit/38e5948))

## [0.7.1](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.7.0...wsio-core-v0.7.1) - 2025-11-02 10:21

### 🏡 Chore

- update package metadata ([9d8c0de](https://github.com/ws-io/ws.io-rs/commit/9d8c0de))

### 💅 Refactors

- replace all `.to_string` calls with `.into` ([91b178b](https://github.com/ws-io/ws.io-rs/commit/91b178b))

## [0.7.0](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.6.1...wsio-core-v0.7.0) - 2025-10-30 12:55

### 🎨 Styles

- update string formatting style in some parts of the code ([1195fd0](https://github.com/ws-io/ws.io-rs/commit/1195fd0))

### 🚀 Enhancements

- [**breaking**] update custom protocol handshake behavior, all auth-related behavior and replace with init-based flow ([a85248b](https://github.com/ws-io/ws.io-rs/commit/a85248b))

## [0.6.1](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.6.0...wsio-core-v0.6.1) - 2025-10-29 06:31

### 🏡 Chore

- update packet meta ([8ada5df](https://github.com/ws-io/ws.io-rs/commit/8ada5df))

### 💅 Refactors

- *(core)* update all codec `encode` methods to support packet references, separating handling of `InnerPacketRef` and `InnerPacket` ([a870635](https://github.com/ws-io/ws.io-rs/commit/a870635))
- replace all maps and sets with versions using `rustc_hash::FxBuildHasher` ([14cd911](https://github.com/ws-io/ws.io-rs/commit/14cd911))
- replace all `impl Into<String>` with `impl AsRef<str>` and update internal string-related function parameters to `&str` ([7452d7b](https://github.com/ws-io/ws.io-rs/commit/7452d7b))

### 🚀 Enhancements

- implement server namespace broadcast functionality, refactor and clean up code ([7619362](https://github.com/ws-io/ws.io-rs/commit/7619362))

### 🩹 Fixes

- *(core)* resolve warning caused by `InnerPacket` not being gated by feature flag ([2a412e9](https://github.com/ws-io/ws.io-rs/commit/2a412e9))
- avoid potential deadlocks by collecting map values into `Vec` before iterating and executing operations ([4913a78](https://github.com/ws-io/ws.io-rs/commit/4913a78))

## [0.6.0](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.5.0...wsio-core-v0.6.0) - 2025-10-28

### Added

- implement spawn management in `WsIoEventRegistry`, update and clean up code

### Fixed

- *(core)* enable tokio macros feature

### Other

- *(core)* lint code
- clean up, modify, and optimize code

## [0.5.0](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.4.0...wsio-core-v0.5.0) - 2025-10-27 08:04

### 🏡 Chore

- *(core)* remove unused or unimplemented TODOs ([a2435d4](https://github.com/ws-io/ws.io-rs/commit/a2435d4))
- *(core)* tidy up dependencies ([da06bcb](https://github.com/ws-io/ws.io-rs/commit/da06bcb))
- mark `WsIoPacketCodec.is_text` method is inline ([d43ff08](https://github.com/ws-io/ws.io-rs/commit/d43ff08))

### 💅 Refactors

- further simplify and merge parts of code ([bed226c](https://github.com/ws-io/ws.io-rs/commit/bed226c))
- simplify and modify parts of the code ([4923c46](https://github.com/ws-io/ws.io-rs/commit/4923c46))
- clean up and optimize code ([0282065](https://github.com/ws-io/ws.io-rs/commit/0282065))
- *(core)* remove unused generic type definitions ([73387d7](https://github.com/ws-io/ws.io-rs/commit/73387d7))

### 🚀 Enhancements

- add postcard packet codec ([1f1297f](https://github.com/ws-io/ws.io-rs/commit/1f1297f))
- clean up and optimize code, implement initial event handling after receiving event ([8c6e461](https://github.com/ws-io/ws.io-rs/commit/8c6e461))
- add event registration functionality ([2dfcb1d](https://github.com/ws-io/ws.io-rs/commit/2dfcb1d))

## [0.4.0](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.3.2...wsio-core-v0.4.0) - 2025-10-25 07:21

### 💅 Refactors

- [**breaking**] update auth handler to require sending `data` ([4a273c2](https://github.com/ws-io/ws.io-rs/commit/4a273c2))
- merge/extract parts of code and replace some `Arc` with `Box` ([65a6b50](https://github.com/ws-io/ws.io-rs/commit/65a6b50))

## [0.3.2](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.3.1...wsio-core-v0.3.2) - 2025-10-23 07:04

### 🏡 Chore

- *(core)* remove some todo comments ([b2dcc04](https://github.com/ws-io/ws.io-rs/commit/b2dcc04))

### 🚀 Enhancements

- *(core)* add `abort_locked_task` utils ([e712702](https://github.com/ws-io/ws.io-rs/commit/e712702))
- *(core)* add `is` method to `AtomicStatus` ([ac954e1](https://github.com/ws-io/ws.io-rs/commit/ac954e1))

## [0.3.1](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.3.0...wsio-core-v0.3.1) - 2025-10-22 05:54

### 🎨 Styles

- *(core)* format code ([af9329d](https://github.com/ws-io/ws.io-rs/commit/af9329d))

### 💅 Refactors

- change all `status` fields to use `AtomicU8` and add operation lock for major actions like connect/disconnect ([5321b97](https://github.com/ws-io/ws.io-rs/commit/5321b97))

## [0.3.0](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.2.0...wsio-core-v0.3.0) - 2025-10-20 17:48

### 💅 Refactors

- *(core)* serialize and deserialize `WsIoPacketType` as numeric values instead of stringified numbers ([0112ebb](https://github.com/ws-io/ws.io-rs/commit/0112ebb))

### 🚀 Enhancements

- add cbor packet codec ([f3e1fa9](https://github.com/ws-io/ws.io-rs/commit/f3e1fa9))

## [0.2.0](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.1.1...wsio-core-v0.2.0) - 2025-10-19 18:40

### 💅 Refactors

- major code overhaul ([09c6773](https://github.com/ws-io/ws.io-rs/commit/09c6773))
- remove functionality that sends codec type data after connection establishment ([f8190ff](https://github.com/ws-io/ws.io-rs/commit/f8190ff))

## [0.1.1](https://github.com/ws-io/ws.io-rs/compare/wsio-core-v0.1.0...wsio-core-v0.1.1) - 2025-10-19 00:35

### 🏡 Chore

- lint code ([945b186](https://github.com/ws-io/ws.io-rs/commit/945b186))

### 🚀 Enhancements

- add `connection.on` method to register event handlers ([3e352f6](https://github.com/ws-io/ws.io-rs/commit/3e352f6))
