# Changelog

## 1.1.3 - 2026-12-31T11:07:23Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v1.1.2...wsio-server-v1.1.3)

### 🏡 Chore

- upgrade deps ([d4e98a6](https://github.com/ws-io/ws.io-rs/commit/d4e98a699074450a379d3a343911f98f799cbf1b))

### 🩹 Fixes

- log why handling a received packet failed ([ad652f7](https://github.com/ws-io/ws.io-rs/commit/ad652f742897098272fc1b28bf055ab157e18ef7))

## 1.1.2 - 2026-12-27T07:07:20Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v1.1.1...wsio-server-v1.1.2)

### 🏡 Chore

- upgrade deps ([ac9a1cd](https://github.com/ws-io/ws.io-rs/commit/ac9a1cdc9556754e885236ece9440a171b690162))
- upgrade deps ([b114294](https://github.com/ws-io/ws.io-rs/commit/b1142948bae840ada8516db81d47ca89c0a6ff5d))

### 💅 Refactors

- apply lint fixes across crates ([1276ff0](https://github.com/ws-io/ws.io-rs/commit/1276ff030bb43bc3f97bcdcdfccdc0511a5a0adc))

## 1.1.1 - 2026-12-22T01:22:51Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v1.1.0...wsio-server-v1.1.1)

### 🏡 Chore

- upgrade deps ([109810d](https://github.com/ws-io/ws.io-rs/commit/109810d65e94f39426d87fa34b0c8192f2b117b6))

### 🔥 Performance

- *(server)* copy request headers and URI so connections do not keep the Hyper read buffer alive ([4100ada](https://github.com/ws-io/ws.io-rs/commit/4100ada4c2a4c459d82c8dca5c72d9699bca4e76))

### 🩹 Fixes

- *(server)* close upgrades finishing during shutdown without a Disconnect packet ([3640f00](https://github.com/ws-io/ws.io-rs/commit/3640f000007376d18439cd5bd974b81fc1dd1d4a))

## 1.1.0 - 2026-12-19T14:58:25Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v1.0.5...wsio-server-v1.1.0)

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

### 🚀 Enhancements

- *(server)* expose connection room membership ([d5e770e](https://github.com/ws-io/ws.io-rs/commit/d5e770e4277e5e38a5b5279b00c62dcbacb3532f))

## 1.0.5 - 2026-12-16T16:18:43Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v1.0.4...wsio-server-v1.0.5)

### ✅ Tests

- tighten assertions, cover untested paths and trim docs ([00e35a7](https://github.com/ws-io/ws.io-rs/commit/00e35a727e517ad5e371a3d36c96b2f290217e56))

### 🏡 Chore

- upgrade deps ([9544e7c](https://github.com/ws-io/ws.io-rs/commit/9544e7ca52d6a7e0024ebb2e559d4f5566caa6eb))

### 🩹 Fixes

- wait for event handlers to stop before connection cleanup continues ([b2aa64f](https://github.com/ws-io/ws.io-rs/commit/b2aa64f7259d9d41029939a52862fe8f2e945bfb))
- *(server)* keep reading after a client Close so the reply is sent ([1fa39a4](https://github.com/ws-io/ws.io-rs/commit/1fa39a42c4132049173f1ac269c5fd3fc0c68041))

## 1.0.4 - 2026-12-15T19:12:35Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v1.0.3...wsio-server-v1.0.4)

### 🎨 Styles

- satisfy module-layout and must_use lints ([4cfd07b](https://github.com/ws-io/ws.io-rs/commit/4cfd07bb8cec6b299fc22a701af65625be35c0b7))

### 🏡 Chore

- upgrade deps ([9434f4f](https://github.com/ws-io/ws.io-rs/commit/9434f4f9ea277349620b5bf1b8cc1a4951ffc2ee))

### 📖 Documentation

- *(server)* note that clients missing a broadcast Disconnect reconnect ([732a6ac](https://github.com/ws-io/ws.io-rs/commit/732a6ac4099dd6b9805db06041ef18ec5987fe47))

## 1.0.3 - 2026-12-12T13:33:34Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v1.0.2...wsio-server-v1.0.3)

### 🏡 Chore

- upgrade deps ([dea06a8](https://github.com/ws-io/ws.io-rs/commit/dea06a86868f6d3ecb8e4c812f5c25eefe783e59))
- upgrade deps ([d3229ba](https://github.com/ws-io/ws.io-rs/commit/d3229bae78706b2bef3791fef628cfb8719334ee))
- upgrade deps and sync crate manifests with the template ([9dc52a7](https://github.com/ws-io/ws.io-rs/commit/9dc52a730f4ab9f75b441ef7cbb6b858bb760551))
- upgrade deps ([9255568](https://github.com/ws-io/ws.io-rs/commit/9255568ca9752841ac303b9110a2dcbdfb9db800))
- upgrade deps ([11f0b84](https://github.com/ws-io/ws.io-rs/commit/11f0b84db77a0dbff338bcce9572b849ae098f2b))

## 1.0.2 - 2026-12-01T07:49:37Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v1.0.1...wsio-server-v1.0.2)

### ✅ Tests

- strengthen codec boundaries and connection lifecycle coverage ([0bcddce](https://github.com/ws-io/ws.io-rs/commit/0bcddcea10d2bd41ddf9b9ab9377aa5d0bf9cb0b))

### 💅 Refactors

- clarify transport and lifecycle contracts ([fd51a36](https://github.com/ws-io/ws.io-rs/commit/fd51a36c544e8695179f3a1416f5295a174e1706))

### 📖 Documentation

- align crate descriptions, categories, and keywords ([3f4db27](https://github.com/ws-io/ws.io-rs/commit/3f4db277664dc674c65b7fdf09cc6b1c3730f661))

### 🔥 Performance

- *(runtime)* allocate incoming event queues on demand ([805ded5](https://github.com/ws-io/ws.io-rs/commit/805ded5006877eda4e7fe4420ee82e77e9739cdc))

### 🩹 Fixes

- *(server)* reject WebSocket upgrades after shutdown ([591f226](https://github.com/ws-io/ws.io-rs/commit/591f226e413cce6b580a5adc2298c7928c773450))

## 1.0.1 - 2026-11-30T15:52:05Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v1.0.0...wsio-server-v1.0.1)

### 🔥 Performance

- *(server)* avoid allocating canonical namespace lookup paths ([0adf025](https://github.com/ws-io/ws.io-rs/commit/0adf025fc54cc625b7366b5871413606b0df0492))

### 🩹 Fixes

- *(server)* synchronize init watchdogs and close broadcasts outside the lock ([7aad9cf](https://github.com/ws-io/ws.io-rs/commit/7aad9cf0261018b9442d74ddc27db40230a3af53))

## 1.0.0 - 2026-11-30T13:33:09Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.17.0...wsio-server-v1.0.0)

### ✅ Tests

- *(server)* remove tests of dependency and pass-through behavior ([1bc278f](https://github.com/ws-io/ws.io-rs/commit/1bc278f10f028a3ed35e8a9e2aa5e3a208be374b))

### 🎨 Styles

- *(server)* use fully qualified std Mutex in extensions test ([c4a8462](https://github.com/ws-io/ws.io-rs/commit/c4a8462ee83db9f0c2a4f57e94ad687196ff612a))
- apply dylint, clippy, and mordant fixes ([809f0d7](https://github.com/ws-io/ws.io-rs/commit/809f0d71f5b5604764e67789b2b3124bc8000daf))

### 🏡 Chore

- lint code ([52c6192](https://github.com/ws-io/ws.io-rs/commit/52c61929bd0147e98176064e643155042a12f045))
- *(cargo)* fill crate descriptions ([d2a6b55](https://github.com/ws-io/ws.io-rs/commit/d2a6b559a1a94ce5f4136c8a4a34b741f6f0fe16))
- *(cargo)* [**breaking**] sync crate manifests with the template ([d8b9dfb](https://github.com/ws-io/ws.io-rs/commit/d8b9dfb24bde814464f4f051b2b9b586503a992a))
- upgrade deps ([8a82536](https://github.com/ws-io/ws.io-rs/commit/8a825369663d676bc42b9f9e8f28c297b082aa13))

### 💅 Refactors

- trim docs to non-obvious behavior and tighten tests ([2c6114c](https://github.com/ws-io/ws.io-rs/commit/2c6114c5c13771afbe4a4cab41ae07256b07aa71))
- *(core)* share the inbound event dispatch loop ([4e4da12](https://github.com/ws-io/ws.io-rs/commit/4e4da122023f9f33780a0351b883bf0f3daeb63f))
- *(server)* share settings between server and namespace builders ([e3eb020](https://github.com/ws-io/ws.io-rs/commit/e3eb02006271718d57628a0cb0385be02759de19))
- trim redundant docs and tests across crates ([0b959b6](https://github.com/ws-io/ws.io-rs/commit/0b959b6c3fef78e796ff668538595760f8568ab2))
- merge redundant lifecycle states ([d9adbe5](https://github.com/ws-io/ws.io-rs/commit/d9adbe58cfd6582ee9740fc176eaa7110c91343f))
- inline test modules and flatten single-file module directories ([5f56b1a](https://github.com/ws-io/ws.io-rs/commit/5f56b1a0fd9ecafa96fa2b74840c7e609eeefd60))
- *(server)* trim docs and reduce allocations on hot paths ([4980a3d](https://github.com/ws-io/ws.io-rs/commit/4980a3d9de814c6dfa0c7e4cecbc1120c6ba9866))
- standardize module-qualified imports ([c5aab7a](https://github.com/ws-io/ws.io-rs/commit/c5aab7a838a492f198243d2a66ec068d504c9d5f))

### 📖 Documentation

- hide wsio-core internal modules from public API docs ([a34c832](https://github.com/ws-io/ws.io-rs/commit/a34c8325946f11cc64e845fcaac81f69f46c0aab))
- trim redundant rustdoc and tidy tests ([0766db2](https://github.com/ws-io/ws.io-rs/commit/0766db29ed0afa5270f82bfc2e46ace3bd517aad))
- rewrite workspace and crate READMEs ([781c73a](https://github.com/ws-io/ws.io-rs/commit/781c73a6d70c047bad15549614fe49f033d94df6))

### 📦 Build

- *(deps)* upgrade kikiutils to v1 and switch to foldhash collections ([e49fd57](https://github.com/ws-io/ws.io-rs/commit/e49fd5778089881740f6d8c2b0679083267e5c5c))

### 🚀 Enhancements

- *(server)* [**breaking**] time out full broadcast targets and expose builder types ([652885d](https://github.com/ws-io/ws.io-rs/commit/652885df6b462f054dec9991326a4bc44a9ad6e1))
- *(server)* [**breaking**] batch writes, bound pending events, and fix connection lifecycle races ([ce66616](https://github.com/ws-io/ws.io-rs/commit/ce66616c15cf9893daea017a9fa754f239467a38))

### 🩹 Fixes

- *(server)* drop close handlers registered during or after cleanup ([967b203](https://github.com/ws-io/ws.io-rs/commit/967b203f6b329134e58775caff9b011ba713745a))
- *(server)* redact request details from Debug output and drop close handlers outside the lock ([98dc484](https://github.com/ws-io/ws.io-rs/commit/98dc4840f8d65d28051609ced3aa42bbf485d160))
- *(server)* drop running setup callbacks when the connection closes ([5faaf6f](https://github.com/ws-io/ws.io-rs/commit/5faaf6f28c15156252134361830f7e9ef363ea6b))
- [**breaking**] scope client disconnects to each run and await namespace cleanup ([67acc68](https://github.com/ws-io/ws.io-rs/commit/67acc685c8e17cad8422386f2592e45cfe3df3ee))
- preserve connection cleanup and retries after callback panics ([9a42f35](https://github.com/ws-io/ws.io-rs/commit/9a42f35a86ebdfbc52713bd4d57d4e5b77f53ec4))
- reject empty event names before emitting ([65a94b9](https://github.com/ws-io/ws.io-rs/commit/65a94b9c2fefd3d2ba7a86cd4a5cd689210a90cd))
- [**breaking**] send the WebSocket Close frame without the outgoing queue ([91bd5c3](https://github.com/ws-io/ws.io-rs/commit/91bd5c3503eb877571a1e0221825dffd2a5d2a26))

## 0.17.0 - 2026-11-06T14:16:16Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.16.0...wsio-server-v0.17.0)

### ✅ Tests

- *(server)* cover Tower routing and readiness contracts ([d2d47d1](https://github.com/ws-io/ws.io-rs/commit/d2d47d105a27296a3bc2b4176e0435925eea0425))
- *(server)* cover HTTP upgrade validation and metadata preservation ([6b8e237](https://github.com/ws-io/ws.io-rs/commit/6b8e237935c44b38ae42924955394e8c260538de))
- *(server)* guard ready packet ordering before activation ([84d2a12](https://github.com/ws-io/ws.io-rs/commit/84d2a12a08d90314f55e19d1bfd4c664674d83a8))
- *(server)* cover stalled initialization after reader failure ([4b83176](https://github.com/ws-io/ws.io-rs/commit/4b83176cd0aa24e81a8973d6a8fc86c9e387f84d))

### 🏡 Chore

- upgrade deps ([847ca5b](https://github.com/ws-io/ws.io-rs/commit/847ca5be9d07ddd5323a4496bc31b1c1dcb8da2c))
- upgrade deps ([bf2e116](https://github.com/ws-io/ws.io-rs/commit/bf2e116d23eb1125c9ad9158604e10448d988106))

### 💅 Refactors

- *(server)* [**breaking**] make Tower integration always available ([321a1b7](https://github.com/ws-io/ws.io-rs/commit/321a1b727a439ddd6665116b9457bc2310ef22dd))
- derive debug implementations for configs and packet codecs ([c7f6609](https://github.com/ws-io/ws.io-rs/commit/c7f6609a360a1cf83e38ae312f0cbdd949f004ac))

### 🚀 Enhancements

- *(core)* [**breaking**] add LZ4 packet compression ([ca6fba0](https://github.com/ws-io/ws.io-rs/commit/ca6fba07a202dff8589e1bde975dbf01845ce40a))
- *(server)* add native Hyper and standalone services ([31b5871](https://github.com/ws-io/ws.io-rs/commit/31b5871af033299ff56cf089497a19ff1a0c3de4))
- *(server)* expose transport-only connection close ([0554b7b](https://github.com/ws-io/ws.io-rs/commit/0554b7b9068a5e8e15fc3e163b49203e30940088))

### 🩹 Fixes

- *(server)* remove unnecessary Default bound on request bodies ([f42314f](https://github.com/ws-io/ws.io-rs/commit/f42314f777f740ec606f48a11d08ab6f40af5e37))
- *(server)* supervise initialization and queue ready before activation ([b0e0984](https://github.com/ws-io/ws.io-rs/commit/b0e0984bbe7259ed1ef4a1d98f6d85ae0a1ab947))
- *(client)* isolate event queues across explicit reconnects ([7191402](https://github.com/ws-io/ws.io-rs/commit/7191402c31b216d172b7373a3ee7dbabd2cf6922))

## 0.16.0 - 2026-10-24T20:51:43Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.15.3...wsio-server-v0.16.0)

### 💅 Refactors

- centralize packet encoding and consolidate test support ([5a31dea](https://github.com/ws-io/ws.io-rs/commit/5a31deaba9ad8015b82c4a5fc5b0daa81705cc99))
- *(path)* [**breaking**] unify path resolution and validation ([d09e9b6](https://github.com/ws-io/ws.io-rs/commit/d09e9b60587e5265ab7e08480a1cf3e2a3a28155))

### 🩹 Fixes

- *(namespace)* [**breaking**] restrict namespace paths to URL-safe ASCII names ([b08ed27](https://github.com/ws-io/ws.io-rs/commit/b08ed27b165b122201fe1ac7c083313e51566c75))
- *(server)* [**breaking**] normalize configured request paths ([21c986b](https://github.com/ws-io/ws.io-rs/commit/21c986bf79e56ad3b2e90c205ef16be14de74424))
- *(namespace)* [**breaking**] normalize namespace paths consistently ([4ee9af8](https://github.com/ws-io/ws.io-rs/commit/4ee9af8698edc9e6cad1b397c14cc1efeaead89a))
- *(server)* [**breaking**] break runtime and namespace reference cycle ([4b69990](https://github.com/ws-io/ws.io-rs/commit/4b69990cddf43158ed6e39faf8f48b6dd372459f))

## 0.15.3 - 2026-10-24T11:35:12Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.15.2...wsio-server-v0.15.3)

### 🏡 Chore

- upgrade deps ([a83057f](https://github.com/ws-io/ws.io-rs/commit/a83057f9af967f2cf37c5a9370eb43b80431ebe1))

## 0.15.2 - 2026-10-21T09:39:49Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.15.1...wsio-server-v0.15.2)

### 🚀 Enhancements

- *(server)* add room connection count queries ([8d93dd5](https://github.com/ws-io/ws.io-rs/commit/8d93dd50c427f2c1536bbd34123d5b5be9e91754))

## 0.15.1 - 2026-10-21T08:26:49Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.15.0...wsio-server-v0.15.1)

### 🏡 Chore

- updated the following local packages: wsio-core ([0000000](https://github.com/ws-io/ws.io-rs/commit/0000000))

## 0.15.0 - 2026-10-21T07:28:21Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.14.3...wsio-server-v0.15.0)

### ✅ Tests

- cover transformer routing and outgoing message limits ([ffb0b0e](https://github.com/ws-io/ws.io-rs/commit/ffb0b0e8f03315569c82a3c86560d5a9c51c9ebf))
- enable futures-util async-await for client and server tests ([5f3c935](https://github.com/ws-io/ws.io-rs/commit/5f3c9350fc57b75fbbe08fe91a3f1bb2540ab274))
- add focused protocol and lifecycle unit tests ([a80f1ca](https://github.com/ws-io/ws.io-rs/commit/a80f1ca5c303ba67e088d27ca8953ce2371cb7f0))

### 🏡 Chore

- remove all test units, e2e, benches ([9db3d01](https://github.com/ws-io/ws.io-rs/commit/9db3d0101e4c018657cd7b8e740fb417bfaab33b))

### 💅 Refactors

- *(server)* initialize connection ID counter directly ([6fda5ee](https://github.com/ws-io/ws.io-rs/commit/6fda5ee414d88aacf6a0e8c6548778f0c2341b72))

### 🔥 Performance

- *(server)* eliminate copy-on-write connection ID indexes ([0067004](https://github.com/ws-io/ws.io-rs/commit/00670048cc05b860d03e5a6b1a77d8008356cb94))
- *(server)* reduce per-connection collection overhead ([874b8a4](https://github.com/ws-io/ws.io-rs/commit/874b8a44963d93af6f950ad6bb2f3786f51b9523))
- *(server)* move request headers and URI into upgrade handling ([0d46485](https://github.com/ws-io/ws.io-rs/commit/0d46485b82dca1603c9db6c32fe04337fff3c3d3))

### 🚀 Enhancements

- *(transport)* [**breaking**] validate outgoing message limits before queueing ([0f0672b](https://github.com/ws-io/ws.io-rs/commit/0f0672b42c17416eb383fd8c17420e3b02567cb0))
- *(server)* add configurable connection idle timeout ([a995552](https://github.com/ws-io/ws.io-rs/commit/a99555204bf1c2c560b2823a4f4708ca770b0c70))

### 🩹 Fixes

- bound connection shutdown when close cannot be queued ([9b6c325](https://github.com/ws-io/ws.io-rs/commit/9b6c32581834b3b28271d7e11c2e6ff476b61adc))
- *(server)* release on-close handler lock before invoking handler ([c2cf5cf](https://github.com/ws-io/ws.io-rs/commit/c2cf5cf8f27a718a9af81f1fd1d7919478da29ff))
- *(server)* synchronize room membership with connection cleanup ([4935f27](https://github.com/ws-io/ws.io-rs/commit/4935f2730139d344245ae0c35a6f03145198a073))

## 0.14.3 - 2026-10-20T10:08:01Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.14.2...wsio-server-v0.14.3)

### 🏡 Chore

- lint code ([c80422b](https://github.com/ws-io/ws.io-rs/commit/c80422b3a01f243927f5116c93ee8ae4b3f5a653))
- upgrade deps ([f04738d](https://github.com/ws-io/ws.io-rs/commit/f04738d609a6ee300ed6597fb91d38d13776e9ed))
- upgrade deps ([a86568a](https://github.com/ws-io/ws.io-rs/commit/a86568a70dc8121b6782274c88f61c04028264cc))

### 💅 Refactors

- adopt async closures across lifecycle callbacks and tests ([1896e16](https://github.com/ws-io/ws.io-rs/commit/1896e1696943be4615b9ae8b454b0f28d4ef44ac))

### 📖 Documentation

- align Rustdoc with API documentation standards ([54c103b](https://github.com/ws-io/ws.io-rs/commit/54c103b9522698dd899324619a000c931969fdf9))

## 0.14.2 - 2026-10-01T16:31:54Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.14.1...wsio-server-v0.14.2)

### 🏡 Chore

- update deps ([aac06d0](https://github.com/ws-io/ws.io-rs/commit/aac06d0a80594b8c6b75babe32c1f87372d1ff87))

### 💅 Refactors

- qualify Tokio channel types and constructors by module ([edb4c1a](https://github.com/ws-io/ws.io-rs/commit/edb4c1ab4e8f855223bc49b21344030e78735b9d))

### 🩹 Fixes

- *(lifecycle)* cancel connection work when closing ([9e87933](https://github.com/ws-io/ws.io-rs/commit/9e8793356dbadf2e2f8f44053e7a20e2994ab7ff))
- *(server)* prevent late connections escaping namespace shutdown ([a00fa88](https://github.com/ws-io/ws.io-rs/commit/a00fa886ed953e27796e8a1f6b7a615b2cf607d2))

## 0.14.1 - 2026-09-17T07:09:21Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.14.0...wsio-server-v0.14.1)

### 🎨 Styles

- make Arc clones explicit ([3cb00bb](https://github.com/ws-io/ws.io-rs/commit/3cb00bb707f066e2a1c07a13a8334c46f76ff4c6))

### 🏡 Chore

- upgrade deps ([2017b74](https://github.com/ws-io/ws.io-rs/commit/2017b74cf3ee0a5876acfbaafca95e5acd15c21e))

### 🚀 Enhancements

- *(core)* add dynamic custom packet codec ([0e9b073](https://github.com/ws-io/ws.io-rs/commit/0e9b073d6c2024e592117f4dde0d9b9d1ac41c21))

## 0.14.0 - 2026-09-15T18:51:44Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.13.0...wsio-server-v0.14.0)

### 🏡 Chore

- upgrade deps ([3f8ef9d](https://github.com/ws-io/ws.io-rs/commit/3f8ef9d977362bae56415fd1df99a89fb14358f2))

### 💅 Refactors

- *(server)* rename `operation_lock` to `lifecycle_lock` ([6f39b14](https://github.com/ws-io/ws.io-rs/commit/6f39b14caef96e01cdf8b2621a0fb338cd7c0250))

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

## 0.13.0 - 2026-09-02T09:07:31Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.12.8...wsio-server-v0.13.0)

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
- *(server)* serialize concurrent shutdown operations ([f244c2c](https://github.com/ws-io/ws.io-rs/commit/f244c2cdf926adc92c7573761e22cf26c9d20b70))
- reap completed namespace tasks ([580e4f8](https://github.com/ws-io/ws.io-rs/commit/580e4f876d8dbdb048c9d9faf24531204da146a1))
- [**breaking**] close connections on event dispatcher failure ([dcb560d](https://github.com/ws-io/ws.io-rs/commit/dcb560d6f41c31409cf6d35f26c69758e447b1aa))
- [**breaking**] preserve per-connection event ordering ([ab28136](https://github.com/ws-io/ws.io-rs/commit/ab281366466649003ac388650c8c527db6aa0526))

## 0.12.8 - 2026-07-17T03:19:49Z

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.12.7...wsio-server-v0.12.8)

### ✅ Tests

- harden async coverage and benchmarks ([0f180f2](https://github.com/ws-io/ws.io-rs/commit/0f180f2740521b2d0fc6b36a8002894f91048948))

### 🏡 Chore

- upgrade deps ([87018e5](https://github.com/ws-io/ws.io-rs/commit/87018e5ed65bf819c7efd8a584b3e6951e4ac72f))

### 🩹 Fixes

- make namespace registration atomic and broaden APIs ([1df4ec2](https://github.com/ws-io/ws.io-rs/commit/1df4ec2f957b056f661fddfe54d7c5d53f86de07))
- *(server)* validate WebSocket upgrade handshakes ([68a4de7](https://github.com/ws-io/ws.io-rs/commit/68a4de78f3b29f6396ade624d4f4f2a6b27d31d0))

## 0.12.7 - 2026-07-04 04:48

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.12.6...wsio-server-v0.12.7)

### 🏡 Chore

- upgrade deps ([8e3125e](https://github.com/ws-io/ws.io-rs/commit/8e3125e))

### 🚀 Enhancements

- add feature-gated tracing ([09e4ef5](https://github.com/ws-io/ws.io-rs/commit/09e4ef5))

## 0.12.6 - 2026-06-22 04:09

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.12.5...wsio-server-v0.12.6)

### 🏡 Chore

- format and lint code ([aa05f01](https://github.com/ws-io/ws.io-rs/commit/aa05f01))
- sync all `Cargo.toml` form template ([89c1c2e](https://github.com/ws-io/ws.io-rs/commit/89c1c2e))

### 🩹 Fixes

- bump `adapter` version to `0.1.1` and `core` version to `0.12.8` to resolve skipped git commit and versions ([1109f89](https://github.com/ws-io/ws.io-rs/commit/1109f89))

## 0.12.5 - 2026-06-09 16:37

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.12.4...wsio-server-v0.12.5)

### 🏡 Chore

- upgrade deps ([1b3e642](https://github.com/ws-io/ws.io-rs/commit/1b3e642))

## 0.12.4 - 2026-06-09 07:05

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.12.3...wsio-server-v0.12.4)

### 🏡 Chore

- upgrade deps ([28f7366](https://github.com/ws-io/ws.io-rs/commit/28f7366))

## 0.12.3 - 2026-06-03 04:01

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.12.2...wsio-server-v0.12.3)

### ✅ Tests

- organize tests and benchmarks ([6be6cc3](https://github.com/ws-io/ws.io-rs/commit/6be6cc3))
- expand benchmark coverage for realtime paths ([7665ff5](https://github.com/ws-io/ws.io-rs/commit/7665ff5))
- tiny up test units and add more units ([d0c4949](https://github.com/ws-io/ws.io-rs/commit/d0c4949))

### 🏡 Chore

- organize and unify `Cargo.toml` ([3616d52](https://github.com/ws-io/ws.io-rs/commit/3616d52))
- upgrade deps ([4106075](https://github.com/ws-io/ws.io-rs/commit/4106075))
- upgrade deps ([51c9ef3](https://github.com/ws-io/ws.io-rs/commit/51c9ef3))

### 📖 Documentation

- *(config)* document client and server configuration ([2b49c13](https://github.com/ws-io/ws.io-rs/commit/2b49c13))

### 🩹 Fixes

- *(server)* accept tokenized WebSocket Connection headers ([1a40a40](https://github.com/ws-io/ws.io-rs/commit/1a40a40))

## 0.12.2 - 2026-05-03 13:42

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.12.1...wsio-server-v0.12.2)

### 🏡 Chore

- *(server)* upgrade deps ([96fdbd5](https://github.com/ws-io/ws.io-rs/commit/96fdbd5))
- *(server)* change `WsIoServerService` new method to `pub(super)` ([64d9362](https://github.com/ws-io/ws.io-rs/commit/64d9362))
- update deps ([acfdd1e](https://github.com/ws-io/ws.io-rs/commit/acfdd1e))

## 0.12.1 - 2026-03-24 07:00

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.12.0...wsio-server-v0.12.1)

### 🏡 Chore

- upgrade deps ([378bf42](https://github.com/ws-io/ws.io-rs/commit/378bf42))

## 0.12.0 - 2026-03-22 19:45

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.11.3...wsio-server-v0.12.0)

### ✅ Tests

- add more unit and e2e ([24b6bac](https://github.com/ws-io/ws.io-rs/commit/24b6bac))
- *(server)* add `ConnectionExtensions` unit ([1d2d8bb](https://github.com/ws-io/ws.io-rs/commit/1d2d8bb))
- add more units ([d973d57](https://github.com/ws-io/ws.io-rs/commit/d973d57))

### 🏡 Chore

- lint code ([7c03d10](https://github.com/ws-io/ws.io-rs/commit/7c03d10))

### 💅 Refactors

- *(server)* [**breaking**] remove name check from `new_namespace_builder` and return `WsIoServerNamespaceBuilder` direct ([9600364](https://github.com/ws-io/ws.io-rs/commit/9600364))

### 🚀 Enhancements

- *(server)* add `http_request_upgrade_timeout` config to server and namespace to resolve `handle_on_upgrade_request` may wait forever issue ([e9a0078](https://github.com/ws-io/ws.io-rs/commit/e9a0078))

### 🩹 Fixes

- *(server)* resolved `WsIoServerNamespace.remove_connection_id_from_room` method race issue ([46db631](https://github.com/ws-io/ws.io-rs/commit/46db631))

## 0.11.3 - 2026-03-02 03:01

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.11.2...wsio-server-v0.11.3)

### 🏡 Chore

- updated the following local packages: wsio-core ([0000000](https://github.com/ws-io/ws.io-rs/commit/0000000))

## 0.11.2 - 2026-02-26 05:59

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.11.1...wsio-server-v0.11.2)

### 🏡 Chore

- *(server)* remove `roaring/simd` feature ([5c794a7](https://github.com/ws-io/ws.io-rs/commit/5c794a7))

## 0.11.1 - 2026-01-27 06:16

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.11.0...wsio-server-v0.11.1)

### 💅 Refactors

- optimize server room system ([e09aee0](https://github.com/ws-io/ws.io-rs/commit/e09aee0))

### 🔥 Performance

- change `WsIoServerRuntime.connection_ids` to use `RoaringTreemap` ([90f4829](https://github.com/ws-io/ws.io-rs/commit/90f4829))

## 0.11.0 - 2026-01-13 02:14

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.10.2...wsio-server-v0.11.0)

### 🏡 Chore

- update deps ([86c5861](https://github.com/ws-io/ws.io-rs/commit/86c5861))
- update deps ([902b742](https://github.com/ws-io/ws.io-rs/commit/902b742))

### 💅 Refactors

- [**breaking**] completely remove bincode-related packet codec support due to bincode being permanently unmaintained ([9bd8cc0](https://github.com/ws-io/ws.io-rs/commit/9bd8cc0))

### 🩹 Fixes

- lint code ([47f5268](https://github.com/ws-io/ws.io-rs/commit/47f5268))

## 0.10.2 - 2025-11-29 07:30

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.10.1...wsio-server-v0.10.2)

### 🏡 Chore

- update deps ([e13c875](https://github.com/ws-io/ws.io-rs/commit/e13c875))

## 0.10.1 - 2025-11-26 06:01

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.10.0...wsio-server-v0.10.1)

### 🏡 Chore

- *(server)* upgrade deps ([2c85994](https://github.com/ws-io/ws.io-rs/commit/2c85994))

## 0.10.0 - 2025-11-23 13:22

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.9.9...wsio-server-v0.10.0)

### 💅 Refactors

- [**breaking**] make `close`, `disconnect`, and `emit` methods on `WsIoServerNamespaceBroadcastOperator` consume `self`, and add `Clone` derive ([4e50742](https://github.com/ws-io/ws.io-rs/commit/4e50742))

## 0.9.9 - 2025-11-23 11:04

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.9.8...wsio-server-v0.9.9)

### 🩹 Fixes

- change some iterator impls from `AsRef<str>` to `Into<String>` to fix certain errors ([33a0675](https://github.com/ws-io/ws.io-rs/commit/33a0675))

## 0.9.8 - 2025-11-21 01:56

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.9.7...wsio-server-v0.9.8)

### 💅 Refactors

- extract some internal types and utilities into a separate crate ([3b02fd0](https://github.com/ws-io/ws.io-rs/commit/3b02fd0))

## 0.9.7 - 2025-11-17 01:44

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.9.6...wsio-server-v0.9.7)

### 🏡 Chore

- unify and organize all default timeout durations ([277ea3b](https://github.com/ws-io/ws.io-rs/commit/277ea3b))
- *(server)* update deps ([741b869](https://github.com/ws-io/ws.io-rs/commit/741b869))

## 0.9.6 - 2025-11-13 09:32

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.9.5...wsio-server-v0.9.6)

### 🚀 Enhancements

- *(server)* treat 1-byte binary data from client as heartbeat and ignore processing ([0084288](https://github.com/ws-io/ws.io-rs/commit/0084288))

## 0.9.5 - 2025-11-13 04:25

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.9.4...wsio-server-v0.9.5)

### 💅 Refactors

- rename `AtomicStatus` to `AtomicEnum`, `SessionStatus` to `SessionState`, `ConnectionStatus` to `ConnectionState` ([15d6f96](https://github.com/ws-io/ws.io-rs/commit/15d6f96))
- adjust timing of status check in handle event packet ([034c3e8](https://github.com/ws-io/ws.io-rs/commit/034c3e8))

### 🚀 Enhancements

- *(server)* directly close connections during shutdown and add `close_all`/`disconnect_all` methods ([1dd4868](https://github.com/ws-io/ws.io-rs/commit/1dd4868))

## 0.9.4 - 2025-11-12 10:03

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.9.3...wsio-server-v0.9.4)

### 🚀 Enhancements

- *(server)* make `WsIoServerLayer` is public ([1a484cf](https://github.com/ws-io/ws.io-rs/commit/1a484cf))

## 0.9.3 - 2025-11-12 09:15

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.9.2...wsio-server-v0.9.3)

### 🏡 Chore

- updated the following local packages: wsio-core ([0000000](https://github.com/ws-io/ws.io-rs/commit/0000000))

## 0.9.2 - 2025-11-12 01:24

[compare changes](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.9.1...wsio-server-v0.9.2)

### 🏡 Chore

- update some comments ([23a2919](https://github.com/ws-io/ws.io-rs/commit/23a2919))

### 🩹 Fixes

- ignore event packets received when not in ready state ([a651d33](https://github.com/ws-io/ws.io-rs/commit/a651d33))

## [0.9.1](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.9.0...wsio-server-v0.9.1) - 2025-11-08 15:17

### 🏡 Chore

- update some comments ([c8e62ac](https://github.com/ws-io/ws.io-rs/commit/c8e62ac))

## [0.9.0](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.8.1...wsio-server-v0.9.0) - 2025-11-06 09:35

### 🏡 Chore

- update dependencies ([c99dd2e](https://github.com/ws-io/ws.io-rs/commit/c99dd2e))

### 💅 Refactors

- rename some params name ([2bd3db2](https://github.com/ws-io/ws.io-rs/commit/2bd3db2))
- *(server)* update generic parameter definition for `IntoIterator` ([c5545ec](https://github.com/ws-io/ws.io-rs/commit/c5545ec))

## [0.8.1](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.8.0...wsio-server-v0.8.1) - 2025-11-02 10:21

### 🏡 Chore

- update package metadata ([9d8c0de](https://github.com/ws-io/ws.io-rs/commit/9d8c0de))

### 💅 Refactors

- replace all `.to_string` calls with `.into` ([91b178b](https://github.com/ws-io/ws.io-rs/commit/91b178b))

### 🚀 Enhancements

- *(server)* add `.to` and `.except` methods to connection (similar to socket.io's `socket.to/except`) ([a23054e](https://github.com/ws-io/ws.io-rs/commit/a23054e))

## [0.8.0](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.7.0...wsio-server-v0.8.0) - 2025-10-30 12:55

### 🎨 Styles

- update string formatting style in some parts of the code ([1195fd0](https://github.com/ws-io/ws.io-rs/commit/1195fd0))

### 📖 Documentation

- update README ([d5ccbd1](https://github.com/ws-io/ws.io-rs/commit/d5ccbd1))

### 🚀 Enhancements

- *(server)* add `request_uri` getter to `WsIoServerConnection` ([6ddfec2](https://github.com/ws-io/ws.io-rs/commit/6ddfec2))
- [**breaking**] update custom protocol handshake behavior, all auth-related behavior and replace with init-based flow ([a85248b](https://github.com/ws-io/ws.io-rs/commit/a85248b))

## [0.7.0](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.6.0...wsio-server-v0.7.0) - 2025-10-29 06:31

### 🏡 Chore

- update packet meta ([8ada5df](https://github.com/ws-io/ws.io-rs/commit/8ada5df))

### 💅 Refactors

- *(server)* use reference instead of converting to `String` when retrieving namespace path in `dispatch_request` ([60e9860](https://github.com/ws-io/ws.io-rs/commit/60e9860))
- replace all maps and sets with versions using `rustc_hash::FxBuildHasher` ([14cd911](https://github.com/ws-io/ws.io-rs/commit/14cd911))
- *(server)* clean up code ([eb5d465](https://github.com/ws-io/ws.io-rs/commit/eb5d465))
- replace all `impl Into<String>` with `impl AsRef<str>` and update internal string-related function parameters to `&str` ([7452d7b](https://github.com/ws-io/ws.io-rs/commit/7452d7b))

### 🚀 Enhancements

- implement server namespace broadcast functionality, refactor and clean up code ([7619362](https://github.com/ws-io/ws.io-rs/commit/7619362))
- *(server)* add initial room join/leave functionality and auto-leave all rooms on disconnect ([a6f3acf](https://github.com/ws-io/ws.io-rs/commit/a6f3acf))

### 🩹 Fixes

- avoid potential deadlocks by collecting map values into `Vec` before iterating and executing operations ([4913a78](https://github.com/ws-io/ws.io-rs/commit/4913a78))

## [0.6.0](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.5.1...wsio-server-v0.6.0) - 2025-10-28

### Added

- implement spawn management in `WsIoEventRegistry`, update and clean up code
- *(server)* public namespace

### Other

- *(server)* [**breaking**] update tower-related service architecture
- clean up, modify, and optimize code

## [0.5.1](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.5.0...wsio-server-v0.5.1) - 2025-10-27 08:04

### 💅 Refactors

- further simplify and merge parts of code ([bed226c](https://github.com/ws-io/ws.io-rs/commit/bed226c))
- simplify and modify parts of the code ([4923c46](https://github.com/ws-io/ws.io-rs/commit/4923c46))
- clean up and optimize code ([0282065](https://github.com/ws-io/ws.io-rs/commit/0282065))

### 🚀 Enhancements

- add postcard packet codec ([1f1297f](https://github.com/ws-io/ws.io-rs/commit/1f1297f))
- *(server)* add `emit` method to server ([6439a60](https://github.com/ws-io/ws.io-rs/commit/6439a60))
- *(server)* add namespace emit method ([8343ee8](https://github.com/ws-io/ws.io-rs/commit/8343ee8))
- clean up and optimize code, implement initial event handling after receiving event ([8c6e461](https://github.com/ws-io/ws.io-rs/commit/8c6e461))
- add event registration functionality ([2dfcb1d](https://github.com/ws-io/ws.io-rs/commit/2dfcb1d))

## [0.5.0](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.4.0...wsio-server-v0.5.0) - 2025-10-25 07:21

### 🏡 Chore

- remove unused or unnecessary TODO comments ([ddb0c19](https://github.com/ws-io/ws.io-rs/commit/ddb0c19))

### 💅 Refactors

- *(server)* change `emit` event parameter type to `impl Into<String>` ([b190c9e](https://github.com/ws-io/ws.io-rs/commit/b190c9e))
- [**breaking**] update auth handler to require sending `data` ([4a273c2](https://github.com/ws-io/ws.io-rs/commit/4a273c2))
- *(server)* store `Weak` instead of `Arc` for connections in runtime ([f678413](https://github.com/ws-io/ws.io-rs/commit/f678413))
- merge/extract parts of code and replace some `Arc` with `Box` ([65a6b50](https://github.com/ws-io/ws.io-rs/commit/65a6b50))
- *(server)* split `WsIoServerNamespace.handle_on_upgrade_request` to reduce complexity and fix incorrect variable naming ([9dbea5e](https://github.com/ws-io/ws.io-rs/commit/9dbea5e))

### 🔥 Performance

- *(server)* optimize `dispatch_request` ([f327974](https://github.com/ws-io/ws.io-rs/commit/f327974))

### 🚀 Enhancements

- *(server)* in `handle_upgraded_request`, check status and send disconnect packet if not running before ending process ([e57702e](https://github.com/ws-io/ws.io-rs/commit/e57702e))
- *(server)* add `remove_namespace` method ([d77896a](https://github.com/ws-io/ws.io-rs/commit/d77896a))
- *(server)* add `shutdown` method to server and namespace ([172808e](https://github.com/ws-io/ws.io-rs/commit/172808e))

### 🩹 Fixes

- resolve issue where calling `.auth` methods on builder captured current codec, causing inconsistent results when codec and auth builder method call order differed ([d4f7bd2](https://github.com/ws-io/ws.io-rs/commit/d4f7bd2))
- *(server)* correct incorrect parameter type ([9c7f2d7](https://github.com/ws-io/ws.io-rs/commit/9c7f2d7))

## [0.4.0](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.3.1...wsio-server-v0.4.0) - 2025-10-23 07:04

### 🏡 Chore

- [**breaking**] adjust default timeout durations ([4e882f7](https://github.com/ws-io/ws.io-rs/commit/4e882f7))
- add some todo ([6bfd3f6](https://github.com/ws-io/ws.io-rs/commit/6bfd3f6))

### 💅 Refactors

- change `message_tx.send` to `try_send` in `connection.close` method ([100e2c6](https://github.com/ws-io/ws.io-rs/commit/100e2c6))
- *(server)* [**breaking**] code cleanup and optimization ([3b1486e](https://github.com/ws-io/ws.io-rs/commit/3b1486e))
- dynamically determine internal channel capacity during connection creation based on WebSocket config ([a7526f6](https://github.com/ws-io/ws.io-rs/commit/a7526f6))
- spawn `on_ready_handler` execution and prevent connection interruption if it panics ([52eddc9](https://github.com/ws-io/ws.io-rs/commit/52eddc9))

### 🩹 Fixes

- *(server)* lint code ([72eac7c](https://github.com/ws-io/ws.io-rs/commit/72eac7c))
- *(server)* ensure `connection.emit` only executes when connection status is `ready` ([98e151e](https://github.com/ws-io/ws.io-rs/commit/98e151e))

## [0.3.1](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.3.0...wsio-server-v0.3.1) - 2025-10-22 05:54

### 🏀 Examples

- move files to `examples` workspace ([667bfe5](https://github.com/ws-io/ws.io-rs/commit/667bfe5))
- add disconnect example ([dacb448](https://github.com/ws-io/ws.io-rs/commit/dacb448))
- rename files ([cf536ad](https://github.com/ws-io/ws.io-rs/commit/cf536ad))

### 🏡 Chore

- disable or replace certain dependency features to reduce overall dependencies ([1d88ae3](https://github.com/ws-io/ws.io-rs/commit/1d88ae3))

### 💅 Refactors

- change all `status` fields to use `AtomicU8` and add operation lock for major actions like connect/disconnect ([5321b97](https://github.com/ws-io/ws.io-rs/commit/5321b97))
- *(server)* tidy up code ([2b7e382](https://github.com/ws-io/ws.io-rs/commit/2b7e382))
- *(server)* move `WsIoServerRuntime.handle_on_upgrade_request` into `WsIoServerNamespace` ([a7d1157](https://github.com/ws-io/ws.io-rs/commit/a7d1157))
- change return type of some `struct::new` functions to `Arc<Self>` ([a7ce497](https://github.com/ws-io/ws.io-rs/commit/a7ce497))
- *(server)* move spawn of request upgrade task in `dispatch_request` to runtime and register task in map for better management ([63bdb1a](https://github.com/ws-io/ws.io-rs/commit/63bdb1a))
- rename `xxxConnectionStatus` to `ConnectionStatus` ([3863d68](https://github.com/ws-io/ws.io-rs/commit/3863d68))
- update some format usage ([efdba68](https://github.com/ws-io/ws.io-rs/commit/efdba68))
- simplify status checking and transitions within `connection.close` ([d5c478e](https://github.com/ws-io/ws.io-rs/commit/d5c478e))
- replace `match` statements for extracting and converting `Option` values with chained `map` and `transpose` calls ([cf7f9b3](https://github.com/ws-io/ws.io-rs/commit/cf7f9b3))

### 🚀 Enhancements

- *(server)* add `WsIoServerConnectionExtensions` ([3dca472](https://github.com/ws-io/ws.io-rs/commit/3dca472))
- allow configuration of WebSocket settings such as `max_frame_size` ([0b2b491](https://github.com/ws-io/ws.io-rs/commit/0b2b491))
- *(server)* add `WsIoServerConnection.emit` method ([f6ff682](https://github.com/ws-io/ws.io-rs/commit/f6ff682))
- *(server)* add `WsIoServerConnection.spawn_task` method ([8a25fcf](https://github.com/ws-io/ws.io-rs/commit/8a25fcf))

## [0.3.0](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.2.1...wsio-server-v0.3.0) - 2025-10-20 17:48

### 🏀 Examples

- add client and server examples ([88a2fce](https://github.com/ws-io/ws.io-rs/commit/88a2fce))
- *(server)* add examples file ([ff1444b](https://github.com/ws-io/ws.io-rs/commit/ff1444b))

### 🏡 Chore

- *(server)* reduce default `auth_timeout` duration ([3bf00cd](https://github.com/ws-io/ws.io-rs/commit/3bf00cd))

### 💅 Refactors

- update `handle_incoming_packet` to require successful decoding before processing; return error to upper layer and exit `read_ws_stream_task` on failure ([76bf3dd](https://github.com/ws-io/ws.io-rs/commit/76bf3dd))
- *(server)* tidy up code ([90f94c5](https://github.com/ws-io/ws.io-rs/commit/90f94c5))
- tidy up code ([4e5a362](https://github.com/ws-io/ws.io-rs/commit/4e5a362))
- change `Connection` message `tx/rx` from `unbounded_channel` to bounded `channel` ([4e6a130](https://github.com/ws-io/ws.io-rs/commit/4e6a130))
- *(server)* remove `WsIoServerConnection.on` method and related code ([dfe85d8](https://github.com/ws-io/ws.io-rs/commit/dfe85d8))
- *(server)* remove unnecessary state checks ([153a9f4](https://github.com/ws-io/ws.io-rs/commit/153a9f4))

### 🚀 Enhancements

- add cbor packet codec ([f3e1fa9](https://github.com/ws-io/ws.io-rs/commit/f3e1fa9))
- *(server)* add `cancel_token` getter to `WsIoServerConnection` and invoke `cancel_token.cancel` in `cleanup` ([3b1076d](https://github.com/ws-io/ws.io-rs/commit/3b1076d))
- *(server)* add `namespace_count` method ([51d4867](https://github.com/ws-io/ws.io-rs/commit/51d4867))

### 🩹 Fixes

- *(server)* resolve status deadlock issue in `connection.handle_auth_packet` ([a36b54b](https://github.com/ws-io/ws.io-rs/commit/a36b54b))

## [0.2.1](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.2.0...wsio-server-v0.2.1) - 2025-10-20 05:35

### 💅 Refactors

- *(server)* refine error messages and prevent conflicting state transitions in `conn.handle_auth_packet` ([12feb87](https://github.com/ws-io/ws.io-rs/commit/12feb87))
- *(server)* extract `auth` match block in `connection.handle_incoming_packet` into a separate method and modify packet type handling to close connection on handler error ([f46f73c](https://github.com/ws-io/ws.io-rs/commit/f46f73c))
- *(server)* rename `cleanup_connection` to `remove_connection` ([8ebde37](https://github.com/ws-io/ws.io-rs/commit/8ebde37))
- *(server)* move all type handlers into their respective individual files instead of defining them in `types/file` ([9d3e9d5](https://github.com/ws-io/ws.io-rs/commit/9d3e9d5))

### 🚀 Enhancements

- *(server)* add `connection.off` method ([9a2ceac](https://github.com/ws-io/ws.io-rs/commit/9a2ceac))

### 🩹 Fixes

- add missing Tokio features ([0fa2c13](https://github.com/ws-io/ws.io-rs/commit/0fa2c13))

## [0.2.0](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.1.3...wsio-server-v0.2.0) - 2025-10-19 18:40

### 🏡 Chore

- *(server)* mark some functions is inline ([b238875](https://github.com/ws-io/ws.io-rs/commit/b238875))
- *(server)* tidy up code ([4f7d5e5](https://github.com/ws-io/ws.io-rs/commit/4f7d5e5))

### 💅 Refactors

- major code overhaul ([09c6773](https://github.com/ws-io/ws.io-rs/commit/09c6773))
- *(server)* use `= Some(...)` instead of `.replace(...)` when setting optional configuration values ([2feb398](https://github.com/ws-io/ws.io-rs/commit/2feb398))
- remove functionality that sends codec type data after connection establishment ([f8190ff](https://github.com/ws-io/ws.io-rs/commit/f8190ff))

## [0.1.3](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.1.2...wsio-server-v0.1.3) - 2025-10-19 03:28

### 💅 Refactors

- *(server)* change `connection.on` method event parameter type to `impl AsRef<str>` ([acb8e50](https://github.com/ws-io/ws.io-rs/commit/acb8e50))

## [0.1.2](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.1.1...wsio-server-v0.1.2) - 2025-10-19 00:35

### 🏡 Chore

- lint code ([945b186](https://github.com/ws-io/ws.io-rs/commit/945b186))

### 💅 Refactors

- *(server)* update `namespace builder.with_auth` to change handler `data` parameter to `Option<&D>` ([61179f7](https://github.com/ws-io/ws.io-rs/commit/61179f7))

### 🚀 Enhancements

- *(server)* add namespace middleware functionality ([4893bbc](https://github.com/ws-io/ws.io-rs/commit/4893bbc))
- *(server)* add connection.server method ([44d4c46](https://github.com/ws-io/ws.io-rs/commit/44d4c46))
- add `connection.on` method to register event handlers ([3e352f6](https://github.com/ws-io/ws.io-rs/commit/3e352f6))

## [0.1.1](https://github.com/ws-io/ws.io-rs/compare/wsio-server-v0.1.0...wsio-server-v0.1.1) - 2025-10-18 14:57

### 💅 Refactors

- *(server)* lint code ([b97bdda](https://github.com/ws-io/ws.io-rs/commit/b97bdda))

### 🚀 Enhancements

- *(server)* implement connection handling for `on_message` and `auth` packet reception ([3aefaab](https://github.com/ws-io/ws.io-rs/commit/3aefaab))
