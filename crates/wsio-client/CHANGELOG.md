# Changelog

## 1.3.2 - 2026-12-31T11:07:23Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v1.3.1...wsio-client-v1.3.2)

### 🏡 Chore

- upgrade deps ([d4e98a6](https://github.com/ws-io/ws.io-rs/commit/d4e98a699074450a379d3a343911f98f799cbf1b))

### 🩹 Fixes

- log why handling a received packet failed ([ad652f7](https://github.com/ws-io/ws.io-rs/commit/ad652f742897098272fc1b28bf055ab157e18ef7))
- *(client)* log failed connection attempts as warnings ([1911cfb](https://github.com/ws-io/ws.io-rs/commit/1911cfb58288e207487e7ac5e1f39c75f5ffc99f))

## 1.3.1 - 2026-12-27T07:07:20Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v1.3.0...wsio-client-v1.3.1)

### 🏡 Chore

- upgrade deps ([ac9a1cd](https://github.com/ws-io/ws.io-rs/commit/ac9a1cdc9556754e885236ece9440a171b690162))
- upgrade deps ([b114294](https://github.com/ws-io/ws.io-rs/commit/b1142948bae840ada8516db81d47ca89c0a6ff5d))

### 💅 Refactors

- apply lint fixes across crates ([1276ff0](https://github.com/ws-io/ws.io-rs/commit/1276ff030bb43bc3f97bcdcdfccdc0511a5a0adc))

## 1.3.0 - 2026-12-22T14:07:26Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v1.2.3...wsio-client-v1.3.0)

### 🚀 Enhancements

- *(client)* reconnect stalled connections after a TCP user timeout on Linux ([5389402](https://github.com/ws-io/ws.io-rs/commit/5389402b89094d1bb78da3c0d2a84b95834fbe4b))

## 1.2.3 - 2026-12-22T01:22:51Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v1.2.2...wsio-client-v1.2.3)

### 🏡 Chore

- upgrade deps ([109810d](https://github.com/ws-io/ws.io-rs/commit/109810d65e94f39426d87fa34b0c8192f2b117b6))

### 🔥 Performance

- *(client)* free the handshake state once connected instead of holding it for the whole connection ([b75d83d](https://github.com/ws-io/ws.io-rs/commit/b75d83df6e6f52f892adcca31968f7f323730c88))

## 1.2.2 - 2026-12-19T14:58:25Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v1.2.1...wsio-client-v1.2.2)

### ✅ Tests

- state the checked constraint instead of fix history in test comments ([7cce0e5](https://github.com/ws-io/ws.io-rs/commit/7cce0e56fc640875bcf33713457b06f4396033d9))

### 🎨 Styles

- *(cargo)* add the trailing comma to the tracing feature arrays ([66de8ee](https://github.com/ws-io/ws.io-rs/commit/66de8eeccf436a2cd3607697317cae5ca40d3eda))

### 🏡 Chore

- upgrade deps ([7194e9e](https://github.com/ws-io/ws.io-rs/commit/7194e9e1ea65fe5a771a3aa18ca1c4c7ca44bc93))
- *(cargo)* sync the full feature comment with the template ([ba6539d](https://github.com/ws-io/ws.io-rs/commit/ba6539db82282ebc7200f2417be42735f2c4a4a1))
- upgrade deps ([b27078e](https://github.com/ws-io/ws.io-rs/commit/b27078eb3130ebd7e75eb5000f27945b07fcdb5b))

### 📖 Documentation

- *(readme)* reduce crate features sections to one line and restore the template comment ([75b7015](https://github.com/ws-io/ws.io-rs/commit/75b701561c035a303fd0d617d03ef295f7a23a52))

## 1.2.1 - 2026-12-16T16:18:43Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v1.2.0...wsio-client-v1.2.1)

### ✅ Tests

- tighten assertions, cover untested paths and trim docs ([00e35a7](https://github.com/ws-io/ws.io-rs/commit/00e35a727e517ad5e371a3d36c96b2f290217e56))

### 🏡 Chore

- upgrade deps ([9544e7c](https://github.com/ws-io/ws.io-rs/commit/9544e7ca52d6a7e0024ebb2e559d4f5566caa6eb))

### 🩹 Fixes

- *(client)* reject Connector::Plain for wss:// URLs at build time ([4009544](https://github.com/ws-io/ws.io-rs/commit/4009544fc7b4d99034f2c6ce9767e1e7fdcd9427))
- wait for event handlers to stop before connection cleanup continues ([b2aa64f](https://github.com/ws-io/ws.io-rs/commit/b2aa64f7259d9d41029939a52862fe8f2e945bfb))

## 1.2.0 - 2026-12-15T19:12:35Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v1.1.0...wsio-client-v1.2.0)

### 🏡 Chore

- upgrade deps ([9434f4f](https://github.com/ws-io/ws.io-rs/commit/9434f4f9ea277349620b5bf1b8cc1a4951ffc2ee))

### 🚀 Enhancements

- *(client)* add session-scoped emit ([9fd596d](https://github.com/ws-io/ws.io-rs/commit/9fd596dcf539d0f403f0e2c509bcc5005a2da5d0))

## 1.1.0 - 2026-12-12T13:33:34Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v1.0.2...wsio-client-v1.1.0)

### 🏡 Chore

- upgrade deps ([dea06a8](https://github.com/ws-io/ws.io-rs/commit/dea06a86868f6d3ecb8e4c812f5c25eefe783e59))
- upgrade deps ([d3229ba](https://github.com/ws-io/ws.io-rs/commit/d3229bae78706b2bef3791fef628cfb8719334ee))
- upgrade deps and sync crate manifests with the template ([9dc52a7](https://github.com/ws-io/ws.io-rs/commit/9dc52a730f4ab9f75b441ef7cbb6b858bb760551))
- upgrade deps ([9255568](https://github.com/ws-io/ws.io-rs/commit/9255568ca9752841ac303b9110a2dcbdfb9db800))
- upgrade deps ([11f0b84](https://github.com/ws-io/ws.io-rs/commit/11f0b84db77a0dbff338bcce9572b849ae098f2b))

### 💅 Refactors

- *(client)* call the connect functions by full path instead of cfg-gated imports ([4ac07bc](https://github.com/ws-io/ws.io-rs/commit/4ac07bc31d07e42db2bc64a15c5b62ba51d58343))

### 🚀 Enhancements

- *(client)* add tls-rustls feature and custom TLS connector ([d68f943](https://github.com/ws-io/ws.io-rs/commit/d68f9431c30a3e6093ad4d8a306f8c59da18c9d5))

## 1.0.2 - 2026-12-01T07:49:37Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v1.0.1...wsio-client-v1.0.2)

### ✅ Tests

- *(client)* verify event delivery before and after server close ([2861e96](https://github.com/ws-io/ws.io-rs/commit/2861e96da8c8c206d0ad72547cc83e1d49c1a05c))
- strengthen codec boundaries and connection lifecycle coverage ([0bcddce](https://github.com/ws-io/ws.io-rs/commit/0bcddcea10d2bd41ddf9b9ab9377aa5d0bf9cb0b))

### 💅 Refactors

- clarify transport and lifecycle contracts ([fd51a36](https://github.com/ws-io/ws.io-rs/commit/fd51a36c544e8695179f3a1416f5295a174e1706))

### 📖 Documentation

- align crate descriptions, categories, and keywords ([3f4db27](https://github.com/ws-io/ws.io-rs/commit/3f4db277664dc674c65b7fdf09cc6b1c3730f661))
- *(client)* clarify where the session ready handler runs ([652945c](https://github.com/ws-io/ws.io-rs/commit/652945cfca76f7bf4795b9f1cb0b8a668e8bd89d))
- document transport tuning and rustls provider setup ([82bddfd](https://github.com/ws-io/ws.io-rs/commit/82bddfda6d1ddb432c7bf795050c9604bb194949))

### 🔥 Performance

- *(runtime)* allocate incoming event queues on demand ([805ded5](https://github.com/ws-io/ws.io-rs/commit/805ded5006877eda4e7fe4420ee82e77e9739cdc))

### 🩹 Fixes

- *(client)* keep events queued for reconnect after a server Close frame ([a62a9a6](https://github.com/ws-io/ws.io-rs/commit/a62a9a6993ad3f111e738ccaddf17538a49d60e9))

## 1.0.1 - 2026-11-30T15:52:05Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v1.0.0...wsio-client-v1.0.1)

### 💅 Refactors

- *(client)* consolidate configuration setters ([6a5d3ab](https://github.com/ws-io/ws.io-rs/commit/6a5d3ab98f20191ef810a9d89f31089ce06edd40))

### 🩹 Fixes

- *(client)* keep queued events for reconnect when a session closes ([d1d83e0](https://github.com/ws-io/ws.io-rs/commit/d1d83e0849da10eb8e96f0244f84d1ad7062d410))

## 1.0.0 - 2026-11-30T13:33:09Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.12.0...wsio-client-v1.0.0)

### ✅ Tests

- *(client)* merge builder rejection tests into one table ([07b74ea](https://github.com/ws-io/ws.io-rs/commit/07b74eab38d9a7b00a36050c7f64502059476dca))

### 🎨 Styles

- apply dylint, clippy, and mordant fixes ([809f0d7](https://github.com/ws-io/ws.io-rs/commit/809f0d71f5b5604764e67789b2b3124bc8000daf))

### 🏡 Chore

- *(cargo)* fill crate descriptions ([d2a6b55](https://github.com/ws-io/ws.io-rs/commit/d2a6b559a1a94ce5f4136c8a4a34b741f6f0fe16))
- *(cargo)* [**breaking**] sync crate manifests with the template ([d8b9dfb](https://github.com/ws-io/ws.io-rs/commit/d8b9dfb24bde814464f4f051b2b9b586503a992a))
- upgrade deps ([8a82536](https://github.com/ws-io/ws.io-rs/commit/8a825369663d676bc42b9f9e8f28c297b082aa13))
- upgrade deps ([5dd6579](https://github.com/ws-io/ws.io-rs/commit/5dd65796ebc1619d64d08816ee7f22b52a39509e))

### 💅 Refactors

- trim docs to non-obvious behavior and tighten tests ([2c6114c](https://github.com/ws-io/ws.io-rs/commit/2c6114c5c13771afbe4a4cab41ae07256b07aa71))
- *(core)* share the inbound event dispatch loop ([4e4da12](https://github.com/ws-io/ws.io-rs/commit/4e4da122023f9f33780a0351b883bf0f3daeb63f))
- trim redundant docs and tests across crates ([0b959b6](https://github.com/ws-io/ws.io-rs/commit/0b959b6c3fef78e796ff668538595760f8568ab2))
- merge redundant lifecycle states ([d9adbe5](https://github.com/ws-io/ws.io-rs/commit/d9adbe58cfd6582ee9740fc176eaa7110c91343f))
- inline test modules and flatten single-file module directories ([5f56b1a](https://github.com/ws-io/ws.io-rs/commit/5f56b1a0fd9ecafa96fa2b74840c7e609eeefd60))
- standardize module-qualified imports ([c5aab7a](https://github.com/ws-io/ws.io-rs/commit/c5aab7a838a492f198243d2a66ec068d504c9d5f))

### 📖 Documentation

- hide wsio-core internal modules from public API docs ([a34c832](https://github.com/ws-io/ws.io-rs/commit/a34c8325946f11cc64e845fcaac81f69f46c0aab))
- document packet type wire compatibility and client handle lifetime ([046328b](https://github.com/ws-io/ws.io-rs/commit/046328b2921e44bcb2510cd6a84429524ddd8f2e))
- trim redundant rustdoc and tidy tests ([0766db2](https://github.com/ws-io/ws.io-rs/commit/0766db29ed0afa5270f82bfc2e46ace3bd517aad))
- rewrite workspace and crate READMEs ([781c73a](https://github.com/ws-io/ws.io-rs/commit/781c73a6d70c047bad15549614fe49f033d94df6))

### 📦 Build

- *(deps)* upgrade kikiutils to v1 and switch to foldhash collections ([e49fd57](https://github.com/ws-io/ws.io-rs/commit/e49fd5778089881740f6d8c2b0679083267e5c5c))

### 🚀 Enhancements

- *(core)* [**breaking**] mark public enums and structs non-exhaustive ([2ab7886](https://github.com/ws-io/ws.io-rs/commit/2ab7886f6594cec51c2a27ae6ccf0800d035ddab))
- *(client)* add jittered reconnect backoff ([b73df27](https://github.com/ws-io/ws.io-rs/commit/b73df27b81867f1885c160551bcf4e02bf77c7c0))
- *(client)* [**breaking**] batch writes, bound pending events, and fix timeout races ([cb54eaf](https://github.com/ws-io/ws.io-rs/commit/cb54eaf343fbe44d90a370f5b92347e9208cecfe))

### 🩹 Fixes

- *(server)* drop close handlers registered during or after cleanup ([967b203](https://github.com/ws-io/ws.io-rs/commit/967b203f6b329134e58775caff9b011ba713745a))
- *(client)* redact URLs from Debug output and stop runtime Debug recursion ([9a39238](https://github.com/ws-io/ws.io-rs/commit/9a39238b4fdf191f105dc8f7e93d241ffbb11adc))
- *(server)* drop running setup callbacks when the connection closes ([5faaf6f](https://github.com/ws-io/ws.io-rs/commit/5faaf6f28c15156252134361830f7e9ef363ea6b))
- [**breaking**] scope client disconnects to each run and await namespace cleanup ([67acc68](https://github.com/ws-io/ws.io-rs/commit/67acc685c8e17cad8422386f2592e45cfe3df3ee))
- preserve connection cleanup and retries after callback panics ([9a42f35](https://github.com/ws-io/ws.io-rs/commit/9a42f35a86ebdfbc52713bd4d57d4e5b77f53ec4))
- reject empty event names before emitting ([65a94b9](https://github.com/ws-io/ws.io-rs/commit/65a94b9c2fefd3d2ba7a86cd4a5cd689210a90cd))
- *(client)* drop a running init handler when the session closes ([46d510c](https://github.com/ws-io/ws.io-rs/commit/46d510cdce2560b1a7972aeca7469c15bf121972))
- *(client)* keep reconnecting when the session close handler panics ([9bce09d](https://github.com/ws-io/ws.io-rs/commit/9bce09d8fc75db4c019efc4ee8913e22e07bb177))
- [**breaking**] send the WebSocket Close frame without the outgoing queue ([91bd5c3](https://github.com/ws-io/ws.io-rs/commit/91bd5c3503eb877571a1e0221825dffd2a5d2a26))
- *(client)* stop the ping task after the write channel closes ([c42c16a](https://github.com/ws-io/ws.io-rs/commit/c42c16a7c80d2307100b9ddba30a783dd3e918fd))

## 0.12.0 - 2026-11-06T14:16:16Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.11.0...wsio-client-v0.12.0)

### ✅ Tests

- *(client)* cover event queue lifecycle boundaries ([98fcd0a](https://github.com/ws-io/ws.io-rs/commit/98fcd0a8d4414abdbb783194c08399d843b381e8))

### 🏡 Chore

- upgrade deps ([bf2e116](https://github.com/ws-io/ws.io-rs/commit/bf2e116d23eb1125c9ad9158604e10448d988106))

### 💅 Refactors

- derive debug implementations for configs and packet codecs ([c7f6609](https://github.com/ws-io/ws.io-rs/commit/c7f6609a360a1cf83e38ae312f0cbdd949f004ac))

### 🚀 Enhancements

- *(core)* [**breaking**] add LZ4 packet compression ([ca6fba0](https://github.com/ws-io/ws.io-rs/commit/ca6fba07a202dff8589e1bde975dbf01845ce40a))

### 🩹 Fixes

- *(client)* publish sessions before starting transport tasks ([15c9b07](https://github.com/ws-io/ws.io-rs/commit/15c9b07e428d5fd0a112ba9c59d6b272fc980b85))
- *(client)* isolate event queues across explicit reconnects ([7191402](https://github.com/ws-io/ws.io-rs/commit/7191402c31b216d172b7373a3ee7dbabd2cf6922))

## 0.11.0 - 2026-10-24T20:51:43Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.10.2...wsio-client-v0.11.0)

### 💅 Refactors

- centralize packet encoding and consolidate test support ([5a31dea](https://github.com/ws-io/ws.io-rs/commit/5a31deaba9ad8015b82c4a5fc5b0daa81705cc99))
- *(path)* [**breaking**] unify path resolution and validation ([d09e9b6](https://github.com/ws-io/ws.io-rs/commit/d09e9b60587e5265ab7e08480a1cf3e2a3a28155))

### 🩹 Fixes

- *(namespace)* [**breaking**] restrict namespace paths to URL-safe ASCII names ([b08ed27](https://github.com/ws-io/ws.io-rs/commit/b08ed27b165b122201fe1ac7c083313e51566c75))
- *(server)* [**breaking**] normalize configured request paths ([21c986b](https://github.com/ws-io/ws.io-rs/commit/21c986bf79e56ad3b2e90c205ef16be14de74424))
- *(namespace)* [**breaking**] normalize namespace paths consistently ([4ee9af8](https://github.com/ws-io/ws.io-rs/commit/4ee9af8698edc9e6cad1b397c14cc1efeaead89a))

## 0.10.2 - 2026-10-24T11:35:12Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.10.1...wsio-client-v0.10.2)

### 🏡 Chore

- upgrade deps ([a83057f](https://github.com/ws-io/ws.io-rs/commit/a83057f9af967f2cf37c5a9370eb43b80431ebe1))

## 0.10.1 - 2026-10-21T08:26:49Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.10.0...wsio-client-v0.10.1)

### 🏡 Chore

- updated the following local packages: wsio-core ([0000000](https://github.com/ws-io/ws.io-rs/commit/0000000))

## 0.10.0 - 2026-10-21T07:28:21Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.9.4...wsio-client-v0.10.0)

### ✅ Tests

- cover transformer routing and outgoing message limits ([ffb0b0e](https://github.com/ws-io/ws.io-rs/commit/ffb0b0e8f03315569c82a3c86560d5a9c51c9ebf))
- enable futures-util async-await for client and server tests ([5f3c935](https://github.com/ws-io/ws.io-rs/commit/5f3c9350fc57b75fbbe08fe91a3f1bb2540ab274))
- add focused protocol and lifecycle unit tests ([a80f1ca](https://github.com/ws-io/ws.io-rs/commit/a80f1ca5c303ba67e088d27ca8953ce2371cb7f0))

### 🏡 Chore

- remove all test units, e2e, benches ([9db3d01](https://github.com/ws-io/ws.io-rs/commit/9db3d0101e4c018657cd7b8e740fb417bfaab33b))

### 🚀 Enhancements

- *(transport)* [**breaking**] validate outgoing message limits before queueing ([0f0672b](https://github.com/ws-io/ws.io-rs/commit/0f0672b42c17416eb383fd8c17420e3b02567cb0))
- *(server)* add configurable connection idle timeout ([a995552](https://github.com/ws-io/ws.io-rs/commit/a99555204bf1c2c560b2823a4f4708ca770b0c70))

### 🩹 Fixes

- bound connection shutdown when close cannot be queued ([9b6c325](https://github.com/ws-io/ws.io-rs/commit/9b6c32581834b3b28271d7e11c2e6ff476b61adc))

## 0.9.4 - 2026-10-20T10:08:01Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.9.3...wsio-client-v0.9.4)

### 🏡 Chore

- lint code ([c80422b](https://github.com/ws-io/ws.io-rs/commit/c80422b3a01f243927f5116c93ee8ae4b3f5a653))
- upgrade deps ([f04738d](https://github.com/ws-io/ws.io-rs/commit/f04738d609a6ee300ed6597fb91d38d13776e9ed))
- upgrade deps ([a86568a](https://github.com/ws-io/ws.io-rs/commit/a86568a70dc8121b6782274c88f61c04028264cc))

### 💅 Refactors

- adopt async closures across lifecycle callbacks and tests ([1896e16](https://github.com/ws-io/ws.io-rs/commit/1896e1696943be4615b9ae8b454b0f28d4ef44ac))

### 📖 Documentation

- align Rustdoc with API documentation standards ([54c103b](https://github.com/ws-io/ws.io-rs/commit/54c103b9522698dd899324619a000c931969fdf9))

## 0.9.3 - 2026-10-01T16:31:54Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.9.2...wsio-client-v0.9.3)

### 💅 Refactors

- qualify Tokio channel types and constructors by module ([edb4c1a](https://github.com/ws-io/ws.io-rs/commit/edb4c1ab4e8f855223bc49b21344030e78735b9d))

### 🩹 Fixes

- *(lifecycle)* cancel connection work when closing ([9e87933](https://github.com/ws-io/ws.io-rs/commit/9e8793356dbadf2e2f8f44053e7a20e2994ab7ff))

## 0.9.2 - 2026-09-17T07:09:21Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.9.1...wsio-client-v0.9.2)

### 🎨 Styles

- make Arc clones explicit ([3cb00bb](https://github.com/ws-io/ws.io-rs/commit/3cb00bb707f066e2a1c07a13a8334c46f76ff4c6))

### 🏡 Chore

- upgrade deps ([2017b74](https://github.com/ws-io/ws.io-rs/commit/2017b74cf3ee0a5876acfbaafca95e5acd15c21e))

## 0.9.1 - 2026-09-15T18:51:44Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.9.0...wsio-client-v0.9.1)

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
- make close state handling exhaustive ([9868ae5](https://github.com/ws-io/ws.io-rs/commit/9868ae539514de95892ccc10f072932a8fc39701))

## 0.9.0 - 2026-09-02T09:07:31Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.8.11...wsio-client-v0.9.0)

### 🎨 Styles

- standardize Rust error variable names ([c247b0c](https://github.com/ws-io/ws.io-rs/commit/c247b0c0d787dd8fece5e5224da56e1bc16ddeff))

### 🏡 Chore

- upgrade deps ([fb54232](https://github.com/ws-io/ws.io-rs/commit/fb54232cb6b79e2ace5a9713045ff04e6faf2189))
- resolve workspace lint warnings ([6a37fa4](https://github.com/ws-io/ws.io-rs/commit/6a37fa4d523eace5ce1c300751501c71e2fca89b))
- upgrade deps ([dae255a](https://github.com/ws-io/ws.io-rs/commit/dae255acf84337fe2755fc7b881464376bbb7a73))
- copy LICENSE into each crates ([5e2a4ec](https://github.com/ws-io/ws.io-rs/commit/5e2a4ecbe8dcf37b2cef811c5dab2bbba231574f))

### 🚀 Enhancements

- *(protocol)* [**breaking**] switch Rust packets to binary MsgPack ([ad7fdd7](https://github.com/ws-io/ws.io-rs/commit/ad7fdd72b24bfc5cc1c2b6d8081b43b3efceddb5))

### 🩹 Fixes

- [**breaking**] enforce event-key validation and simplify cancellation handles ([fa37ec1](https://github.com/ws-io/ws.io-rs/commit/fa37ec1dc7c903b4e39498ee0db57bf1b5447de6))
- preserve client query encoding ([4c78901](https://github.com/ws-io/ws.io-rs/commit/4c78901ba87cae6ed35bf0e05255c0d5d363d4fe))
- [**breaking**] close connections on event dispatcher failure ([dcb560d](https://github.com/ws-io/ws.io-rs/commit/dcb560d6f41c31409cf6d35f26c69758e447b1aa))
- [**breaking**] preserve per-connection event ordering ([ab28136](https://github.com/ws-io/ws.io-rs/commit/ab281366466649003ac388650c8c527db6aa0526))
- *(client)* cancel in-flight connection setup ([7a68dfa](https://github.com/ws-io/ws.io-rs/commit/7a68dfac0d240497acd0abadaeb02be2d9de0eb9))

## 0.8.11 - 2026-07-17T03:19:49Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.8.10...wsio-client-v0.8.11)

### ✅ Tests

- harden async coverage and benchmarks ([0f180f2](https://github.com/ws-io/ws.io-rs/commit/0f180f2740521b2d0fc6b36a8002894f91048948))

### 🏡 Chore

- upgrade deps ([87018e5](https://github.com/ws-io/ws.io-rs/commit/87018e5ed65bf819c7efd8a584b3e6951e4ac72f))

### 🩹 Fixes

- make namespace registration atomic and broaden APIs ([1df4ec2](https://github.com/ws-io/ws.io-rs/commit/1df4ec2f957b056f661fddfe54d7c5d53f86de07))
- *(client)* avoid polling completed WebSocket tasks ([6e67dda](https://github.com/ws-io/ws.io-rs/commit/6e67dda47ea4890ed90a677b3c2dfc4a0bb2e8fe))

## 0.8.10 - 2026-07-04 04:48

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.8.9...wsio-client-v0.8.10)

### 🏡 Chore

- upgrade deps ([8e3125e](https://github.com/ws-io/ws.io-rs/commit/8e3125e))

### 🚀 Enhancements

- add feature-gated tracing ([09e4ef5](https://github.com/ws-io/ws.io-rs/commit/09e4ef5))
- *(client)* add WebSocket connect timeout ([f075b5f](https://github.com/ws-io/ws.io-rs/commit/f075b5f))

## 0.8.9 - 2026-06-22 04:09

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.8.8...wsio-client-v0.8.9)

### 🏡 Chore

- format and lint code ([aa05f01](https://github.com/ws-io/ws.io-rs/commit/aa05f01))
- sync all `Cargo.toml` form template ([89c1c2e](https://github.com/ws-io/ws.io-rs/commit/89c1c2e))

### 🩹 Fixes

- bump `adapter` version to `0.1.1` and `core` version to `0.12.8` to resolve skipped git commit and versions ([1109f89](https://github.com/ws-io/ws.io-rs/commit/1109f89))

## 0.8.8 - 2026-06-09 16:37

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.8.7...wsio-client-v0.8.8)

### 🏡 Chore

- upgrade deps ([1b3e642](https://github.com/ws-io/ws.io-rs/commit/1b3e642))

## 0.8.7 - 2026-06-09 07:05

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.8.6...wsio-client-v0.8.7)

### 🩹 Fixes

- *(client)* bound disconnect graceful shutdown ([f2582df](https://github.com/ws-io/ws.io-rs/commit/f2582df))

## 0.8.6 - 2026-06-03 04:01

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.8.5...wsio-client-v0.8.6)

### ✅ Tests

- organize tests and benchmarks ([6be6cc3](https://github.com/ws-io/ws.io-rs/commit/6be6cc3))
- tiny up test units and add more units ([d0c4949](https://github.com/ws-io/ws.io-rs/commit/d0c4949))

### 🏡 Chore

- organize and unify `Cargo.toml` ([3616d52](https://github.com/ws-io/ws.io-rs/commit/3616d52))
- upgrade deps ([51c9ef3](https://github.com/ws-io/ws.io-rs/commit/51c9ef3))

### 📖 Documentation

- *(config)* document client and server configuration ([2b49c13](https://github.com/ws-io/ws.io-rs/commit/2b49c13))

### 🚀 Enhancements

- *(client)* add async request modifier ([6fc8e07](https://github.com/ws-io/ws.io-rs/commit/6fc8e07))

### 🩹 Fixes

- *(client)* avoid missed wakeup while flushing buffered emits ([74572c4](https://github.com/ws-io/ws.io-rs/commit/74572c4))

## 0.8.5 - 2026-05-03 13:42

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.8.4...wsio-client-v0.8.5)

### 🏡 Chore

- update deps ([acfdd1e](https://github.com/ws-io/ws.io-rs/commit/acfdd1e))

## 0.8.4 - 2026-03-24 07:00

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.8.3...wsio-client-v0.8.4)

### 🏡 Chore

- upgrade deps ([378bf42](https://github.com/ws-io/ws.io-rs/commit/378bf42))

## 0.8.3 - 2026-03-22 19:45

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.8.2...wsio-client-v0.8.3)

### ✅ Tests

- add more unit and e2e ([24b6bac](https://github.com/ws-io/ws.io-rs/commit/24b6bac))
- add more units ([d973d57](https://github.com/ws-io/ws.io-rs/commit/d973d57))

### 🏡 Chore

- lint code ([7c03d10](https://github.com/ws-io/ws.io-rs/commit/7c03d10))

## 0.8.2 - 2026-03-02 03:01

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.8.1...wsio-client-v0.8.2)

### 🏡 Chore

- updated the following local packages: wsio-core ([0000000](https://github.com/ws-io/ws.io-rs/commit/0000000))

## 0.8.1 - 2026-02-26 05:59

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.8.0...wsio-client-v0.8.1)

### 🏡 Chore

- updated the following local packages: wsio-core ([0000000](https://github.com/ws-io/ws.io-rs/commit/0000000))

## 0.8.0 - 2026-01-13 02:14

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.7.16...wsio-client-v0.8.0)

### 🏡 Chore

- update deps ([86c5861](https://github.com/ws-io/ws.io-rs/commit/86c5861))
- update deps ([902b742](https://github.com/ws-io/ws.io-rs/commit/902b742))

### 💅 Refactors

- [**breaking**] completely remove bincode-related packet codec support due to bincode being permanently unmaintained ([9bd8cc0](https://github.com/ws-io/ws.io-rs/commit/9bd8cc0))

### 🩹 Fixes

- lint code ([47f5268](https://github.com/ws-io/ws.io-rs/commit/47f5268))

## 0.7.16 - 2025-11-30 06:36

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.7.15...wsio-client-v0.7.16)

### 🩹 Fixes

- *(client)* create new cancel token in `connect` instead of in `disconnect` ([638db51](https://github.com/ws-io/ws.io-rs/commit/638db51))

## 0.7.15 - 2025-11-29 07:30

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.7.14...wsio-client-v0.7.15)

### 🏡 Chore

- update deps ([e13c875](https://github.com/ws-io/ws.io-rs/commit/e13c875))

### 🩹 Fixes

- *(client)* in `run_connection`, wait on cancel token in post-spawn `select`; call `session.close` upon cancel and await read/write tasks; simplify `disconnect` to rely solely on cancel token ([5b17ce3](https://github.com/ws-io/ws.io-rs/commit/5b17ce3))

## 0.7.14 - 2025-11-26 06:01

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.7.13...wsio-client-v0.7.14)

### 💅 Refactors

- *(client)* create `notified` before calling `emit_event_message` and awaiting in `send_event_message_task` ([433bb3c](https://github.com/ws-io/ws.io-rs/commit/433bb3c))
- *(client)* replace `wake_reconnect_wait_notify` with `cancel_token` control ([c86ddd0](https://github.com/ws-io/ws.io-rs/commit/c86ddd0))
- *(client)* replace in-loop running-state check with `while` condition ([69d9088](https://github.com/ws-io/ws.io-rs/commit/69d9088))

## 0.7.13 - 2025-11-23 11:04

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.7.12...wsio-client-v0.7.13)

### 🩹 Fixes

- change some iterator impls from `AsRef<str>` to `Into<String>` to fix certain errors ([33a0675](https://github.com/ws-io/ws.io-rs/commit/33a0675))

## 0.7.12 - 2025-11-21 06:24

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.7.11...wsio-client-v0.7.12)

### 🚀 Enhancements

- *(client)* periodically send ping frames after connection to prevent it from being closed ([1219b60](https://github.com/ws-io/ws.io-rs/commit/1219b60))

## 0.7.11 - 2025-11-21 05:44

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.7.9...wsio-client-v0.7.11)

### 🚀 Enhancements

- *(client)* add TLS-related features for `tokio-tungstenite` and validate TLS feature when using `wss` in client builder ([144a6a5](https://github.com/ws-io/ws.io-rs/commit/144a6a5))

## 0.7.9 - 2025-11-21 05:26

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.7.8...wsio-client-v0.7.9)

### 🚀 Enhancements

- *(client)* add additional tracing features ([afe0f1e](https://github.com/ws-io/ws.io-rs/commit/afe0f1e))

## 0.7.8 - 2025-11-21 01:56

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.7.7...wsio-client-v0.7.8)

### 💅 Refactors

- extract some internal types and utilities into a separate crate ([3b02fd0](https://github.com/ws-io/ws.io-rs/commit/3b02fd0))

## 0.7.7 - 2025-11-17 01:44

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.7.6...wsio-client-v0.7.7)

### 🏡 Chore

- unify and organize all default timeout durations ([277ea3b](https://github.com/ws-io/ws.io-rs/commit/277ea3b))

## 0.7.6 - 2025-11-13 04:25

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.7.5...wsio-client-v0.7.6)

### 💅 Refactors

- rename `AtomicStatus` to `AtomicEnum`, `SessionStatus` to `SessionState`, `ConnectionStatus` to `ConnectionState` ([15d6f96](https://github.com/ws-io/ws.io-rs/commit/15d6f96))
- adjust timing of status check in handle event packet ([034c3e8](https://github.com/ws-io/ws.io-rs/commit/034c3e8))

## 0.7.5 - 2025-11-12 09:15

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.7.4...wsio-client-v0.7.5)

### 🏡 Chore

- updated the following local packages: wsio-core ([0000000](https://github.com/ws-io/ws.io-rs/commit/0000000))

## 0.7.4 - 2025-11-12 01:24

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.7.3...wsio-client-v0.7.4)

### 🏡 Chore

- update some comments ([23a2919](https://github.com/ws-io/ws.io-rs/commit/23a2919))

### 💅 Refactors

- *(client)* rename some internal variables ([774dcb9](https://github.com/ws-io/ws.io-rs/commit/774dcb9))
- *(client)* rename some internal variables ([6dc637e](https://github.com/ws-io/ws.io-rs/commit/6dc637e))

### 🩹 Fixes

- ignore event packets received when not in ready state ([a651d33](https://github.com/ws-io/ws.io-rs/commit/a651d33))

## [0.7.3](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.7.2...wsio-client-v0.7.3) - 2025-11-08 15:17

### 🏡 Chore

- update some comments ([c8e62ac](https://github.com/ws-io/ws.io-rs/commit/c8e62ac))

### 💅 Refactors

- *(client)* remove unnecessary break ([57748ce](https://github.com/ws-io/ws.io-rs/commit/57748ce))

### 🩹 Fixes

- *(client)* abort event-message-flush task before canceling cancel_token on disconnect ([f9ca3fb](https://github.com/ws-io/ws.io-rs/commit/f9ca3fb))
- *(client)* adjust timing of calling `session.close` in `disconnect` ([6809ed7](https://github.com/ws-io/ws.io-rs/commit/6809ed7))

## [0.7.2](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.7.1...wsio-client-v0.7.2) - 2025-11-06 09:35

### 🏡 Chore

- update dependencies ([c99dd2e](https://github.com/ws-io/ws.io-rs/commit/c99dd2e))

### 💅 Refactors

- rename some params name ([2bd3db2](https://github.com/ws-io/ws.io-rs/commit/2bd3db2))

## [0.7.1](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.7.0...wsio-client-v0.7.1) - 2025-11-02 10:21

### 🏡 Chore

- update package metadata ([9d8c0de](https://github.com/ws-io/ws.io-rs/commit/9d8c0de))

### 🚀 Enhancements

- *(client)* add `is_ready` method to client and session ([c26b878](https://github.com/ws-io/ws.io-rs/commit/c26b878))

## [0.7.0](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.6.0...wsio-client-v0.7.0) - 2025-10-31 16:59

### 💅 Refactors

- *(client)* [**breaking**] rename `connection` to `session` and `reconnection_delay` config to `reconnect_delay` ([fb4e96c](https://github.com/ws-io/ws.io-rs/commit/fb4e96c))

## [0.6.0](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.5.1...wsio-client-v0.6.0) - 2025-10-30 12:55

### 🎨 Styles

- update string formatting style in some parts of the code ([1195fd0](https://github.com/ws-io/ws.io-rs/commit/1195fd0))

### 💅 Refactors

- *(client)* separate `connect_url` field from config and normalize path when setting via `builder.request_path` ([5f9bfa5](https://github.com/ws-io/ws.io-rs/commit/5f9bfa5))

### 🚀 Enhancements

- [**breaking**] update custom protocol handshake behavior, all auth-related behavior and replace with init-based flow ([a85248b](https://github.com/ws-io/ws.io-rs/commit/a85248b))

### 🩹 Fixes

- *(client)* preserve original query when processing input URI on client side ([5216c9b](https://github.com/ws-io/ws.io-rs/commit/5216c9b))

## [0.5.1](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.5.0...wsio-client-v0.5.1) - 2025-10-29 06:31

### 🏡 Chore

- update packet meta ([8ada5df](https://github.com/ws-io/ws.io-rs/commit/8ada5df))

### 💅 Refactors

- replace all `impl Into<String>` with `impl AsRef<str>` and update internal string-related function parameters to `&str` ([7452d7b](https://github.com/ws-io/ws.io-rs/commit/7452d7b))

### 🚀 Enhancements

- implement server namespace broadcast functionality, refactor and clean up code ([7619362](https://github.com/ws-io/ws.io-rs/commit/7619362))

## [0.5.0](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.4.1...wsio-client-v0.5.0) - 2025-10-28

### Added

- implement spawn management in `WsIoEventRegistry`, update and clean up code

### Other

- clean up, modify, and optimize code

## [0.4.1](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.4.0...wsio-client-v0.4.1) - 2025-10-27 08:04

### 💅 Refactors

- further simplify and merge parts of code ([bed226c](https://github.com/ws-io/ws.io-rs/commit/bed226c))
- simplify and modify parts of the code ([4923c46](https://github.com/ws-io/ws.io-rs/commit/4923c46))
- clean up and optimize code ([0282065](https://github.com/ws-io/ws.io-rs/commit/0282065))

### 🚀 Enhancements

- add postcard packet codec ([1f1297f](https://github.com/ws-io/ws.io-rs/commit/1f1297f))
- clean up and optimize code, implement initial event handling after receiving event ([8c6e461](https://github.com/ws-io/ws.io-rs/commit/8c6e461))
- add event registration functionality ([2dfcb1d](https://github.com/ws-io/ws.io-rs/commit/2dfcb1d))

## [0.4.0](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.3.0...wsio-client-v0.4.0) - 2025-10-25 07:21

### 🏡 Chore

- remove unused or unnecessary TODO comments ([ddb0c19](https://github.com/ws-io/ws.io-rs/commit/ddb0c19))

### 💅 Refactors

- *(client)* lint code ([a846571](https://github.com/ws-io/ws.io-rs/commit/a846571))
- *(client)* change functions that unnecessarily returned `Result` to return directly ([0f7e3fc](https://github.com/ws-io/ws.io-rs/commit/0f7e3fc))
- *(client)* remove unreachable condition check in `.disconnect` method ([16a691a](https://github.com/ws-io/ws.io-rs/commit/16a691a))
- [**breaking**] update auth handler to require sending `data` ([4a273c2](https://github.com/ws-io/ws.io-rs/commit/4a273c2))
- merge/extract parts of code and replace some `Arc` with `Box` ([65a6b50](https://github.com/ws-io/ws.io-rs/commit/65a6b50))

### 🚀 Enhancements

- *(client)* implement `emit` with buffering and automatic retry functionality ([da0ede9](https://github.com/ws-io/ws.io-rs/commit/da0ede9))

### 🩹 Fixes

- resolve issue where calling `.auth` methods on builder captured current codec, causing inconsistent results when codec and auth builder method call order differed ([d4f7bd2](https://github.com/ws-io/ws.io-rs/commit/d4f7bd2))

## [0.3.0](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.2.2...wsio-client-v0.3.0) - 2025-10-23 07:04

### 🏡 Chore

- [**breaking**] adjust default timeout durations ([4e882f7](https://github.com/ws-io/ws.io-rs/commit/4e882f7))
- add some todo ([6bfd3f6](https://github.com/ws-io/ws.io-rs/commit/6bfd3f6))
- *(client)* format code ([18ae855](https://github.com/ws-io/ws.io-rs/commit/18ae855))

### 💅 Refactors

- change `message_tx.send` to `try_send` in `connection.close` method ([100e2c6](https://github.com/ws-io/ws.io-rs/commit/100e2c6))
- *(client)* [**breaking**] rename some config fields and add some config comments ([16503b5](https://github.com/ws-io/ws.io-rs/commit/16503b5))
- *(client)* simplify `WsIoClientConnection` abort-timeout task logic using core utils ([344d718](https://github.com/ws-io/ws.io-rs/commit/344d718))
- *(client)* merge duplicate code sections ([8640aeb](https://github.com/ws-io/ws.io-rs/commit/8640aeb))
- *(client)* replace `matches!(self.status.get(), RuntimeStatus::Running)` with `self.status.is(RuntimeStatus::Running)` ([ad58649](https://github.com/ws-io/ws.io-rs/commit/ad58649))
- *(client)* code cleanup and handler improvements ([9cac566](https://github.com/ws-io/ws.io-rs/commit/9cac566))
- *(client)* clean up, simplify, and review status transition logic within runtime ([bcb2a80](https://github.com/ws-io/ws.io-rs/commit/bcb2a80))
- *(client)* rename `WsIoClientRuntimeStatus` to `RuntimeStatus` ([eab14e3](https://github.com/ws-io/ws.io-rs/commit/eab14e3))
- dynamically determine internal channel capacity during connection creation based on WebSocket config ([a7526f6](https://github.com/ws-io/ws.io-rs/commit/a7526f6))
- spawn `on_ready_handler` execution and prevent connection interruption if it panics ([52eddc9](https://github.com/ws-io/ws.io-rs/commit/52eddc9))

### 🚀 Enhancements

- *(client)* add `WsIoClientConnection.spawn_task` method ([70b86bd](https://github.com/ws-io/ws.io-rs/commit/70b86bd))

### 🩹 Fixes

- *(client)* force abort the counterpart task when either `read_ws_stream_task` or `write_ws_stream_task` completes in `run_connection` ([5365513](https://github.com/ws-io/ws.io-rs/commit/5365513))
- *(client)* spawn `disconnect` call after receiving `disconnect` packet to prevent potential deadlock ([dabb379](https://github.com/ws-io/ws.io-rs/commit/dabb379))
- *(client)* immediately break `run_connection_loop` upon receiving `break_notify.notified` ([1310e0d](https://github.com/ws-io/ws.io-rs/commit/1310e0d))
- *(client)* replace `ws_stream_writer.flush()` with `close` method ([0b25ad7](https://github.com/ws-io/ws.io-rs/commit/0b25ad7))

## [0.2.2](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.2.1...wsio-client-v0.2.2) - 2025-10-22 05:54

### 🏀 Examples

- move files to `examples` workspace ([667bfe5](https://github.com/ws-io/ws.io-rs/commit/667bfe5))
- add disconnect example ([dacb448](https://github.com/ws-io/ws.io-rs/commit/dacb448))
- add `connection_stress` client example ([61719a0](https://github.com/ws-io/ws.io-rs/commit/61719a0))
- rename files ([cf536ad](https://github.com/ws-io/ws.io-rs/commit/cf536ad))

### 🏡 Chore

- *(client)* format `Cargo.toml` ([03bd228](https://github.com/ws-io/ws.io-rs/commit/03bd228))
- disable or replace certain dependency features to reduce overall dependencies ([1d88ae3](https://github.com/ws-io/ws.io-rs/commit/1d88ae3))

### 💅 Refactors

- *(client)* change `WsIoClientRuntime.connection` to `ArcSwapOption<WsIoClientConnection>` ([e1576a2](https://github.com/ws-io/ws.io-rs/commit/e1576a2))
- change all `status` fields to use `AtomicU8` and add operation lock for major actions like connect/disconnect ([5321b97](https://github.com/ws-io/ws.io-rs/commit/5321b97))
- change return type of some `struct::new` functions to `Arc<Self>` ([a7ce497](https://github.com/ws-io/ws.io-rs/commit/a7ce497))
- rename `xxxConnectionStatus` to `ConnectionStatus` ([3863d68](https://github.com/ws-io/ws.io-rs/commit/3863d68))
- update some format usage ([efdba68](https://github.com/ws-io/ws.io-rs/commit/efdba68))
- simplify status checking and transitions within `connection.close` ([d5c478e](https://github.com/ws-io/ws.io-rs/commit/d5c478e))
- replace `match` statements for extracting and converting `Option` values with chained `map` and `transpose` calls ([cf7f9b3](https://github.com/ws-io/ws.io-rs/commit/cf7f9b3))

### 🚀 Enhancements

- *(client)* add clone derive to `WsIoClient` ([53c3476](https://github.com/ws-io/ws.io-rs/commit/53c3476))
- allow configuration of WebSocket settings such as `max_frame_size` ([0b2b491](https://github.com/ws-io/ws.io-rs/commit/0b2b491))
- *(client)* handle disconnect packet ([4da8353](https://github.com/ws-io/ws.io-rs/commit/4da8353))

### 🩹 Fixes

- *(client)* ensure `disconnect` immediately breaks `run_connection_loop` even if it's sleeping ([0f4a780](https://github.com/ws-io/ws.io-rs/commit/0f4a780))
- *(client)* normalize multiple consecutive slashes in URL namespace to a single slash ([0322671](https://github.com/ws-io/ws.io-rs/commit/0322671))
- *(client)* resolve issue where leading `/` in connection URL path caused connection failure ([fa5ca8c](https://github.com/ws-io/ws.io-rs/commit/fa5ca8c))

## [0.2.1](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.2.0...wsio-client-v0.2.1) - 2025-10-20 17:48

### 🏀 Examples

- add client and server examples ([88a2fce](https://github.com/ws-io/ws.io-rs/commit/88a2fce))

### 💅 Refactors

- update `handle_incoming_packet` to require successful decoding before processing; return error to upper layer and exit `read_ws_stream_task` on failure ([76bf3dd](https://github.com/ws-io/ws.io-rs/commit/76bf3dd))
- tidy up code ([4e5a362](https://github.com/ws-io/ws.io-rs/commit/4e5a362))
- change `Connection` message `tx/rx` from `unbounded_channel` to bounded `channel` ([4e6a130](https://github.com/ws-io/ws.io-rs/commit/4e6a130))
- *(client)* rename `namespace_url` to `url` ([97e7675](https://github.com/ws-io/ws.io-rs/commit/97e7675))
- *(client)* move `connection.init` call in `run_connection` to occur before spawning read/write tasks ([0fcf536](https://github.com/ws-io/ws.io-rs/commit/0fcf536))
- *(client)* rename `WsIoClientBuilder.on_ready` to `on_connection_ready` ([ed0c7ca](https://github.com/ws-io/ws.io-rs/commit/ed0c7ca))

### 🚀 Enhancements

- add cbor packet codec ([f3e1fa9](https://github.com/ws-io/ws.io-rs/commit/f3e1fa9))
- *(client)* allow custom configuration of `init_timeout`, `ready_timeout`, and `reconnection_delay` ([161e055](https://github.com/ws-io/ws.io-rs/commit/161e055))
- *(client)* add `WsIoClientBuilder.on_connection_close` method and invoke it inside `connection.cleanup` ([7f8fb23](https://github.com/ws-io/ws.io-rs/commit/7f8fb23))
- *(client)* add `on_ready` method to builder and invoke configured handler after connection transitions to `ready` state ([167d618](https://github.com/ws-io/ws.io-rs/commit/167d618))

## [0.2.0](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.1.1...wsio-client-v0.2.0) - 2025-10-20 05:35

### 💅 Refactors

- *(client)* rename `WsIoClientConfig.auth` to `auth_handler` ([0a73a04](https://github.com/ws-io/ws.io-rs/commit/0a73a04))

### 🚀 Enhancements

- *(client)* implement connection establishment with init/ready packet handling and add connection close/cleanup functionality ([28bb1a1](https://github.com/ws-io/ws.io-rs/commit/28bb1a1))

### 🩹 Fixes

- add missing Tokio features ([0fa2c13](https://github.com/ws-io/ws.io-rs/commit/0fa2c13))

## [0.1.1](https://github.com/ws-io/ws.io-rs/compare/wsio-client-v0.1.0...wsio-client-v0.1.1) - 2025-10-19 18:40

### 🚀 Enhancements

- *(client)* add empty `WsIoClientConnection` struct ([78df31b](https://github.com/ws-io/ws.io-rs/commit/78df31b))
- *(client)* add namespace url and auth configs ([6934beb](https://github.com/ws-io/ws.io-rs/commit/6934beb))
- *(client)* add base config, builder and runtime files ([859e39a](https://github.com/ws-io/ws.io-rs/commit/859e39a))

## [0.1.0](https://github.com/ws-io/ws.io-rs/releases/tag/wsio-client-v0.1.0) - 2025-10-19 03:28

### 🏡 Chore

- *(client)* add base files ([a70927d](https://github.com/ws-io/ws.io-rs/commit/a70927d))
