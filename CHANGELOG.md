# Changelog

## [0.4.0](https://github.com/nlamirault/ubac/compare/v0.3.0...v0.4.0) (2026-12-16)


### 🚀 Features

* **map:** use Mapterhorn elevation tiles for the 3D terrain ([#61](https://github.com/nlamirault/ubac/issues/61)) ([f73082a](https://github.com/nlamirault/ubac/commit/f73082acdcc563e51ffd82020616e8de833f6986)), closes [#54](https://github.com/nlamirault/ubac/issues/54)
* **station:** link the official piste map from Skimap.org ([#59](https://github.com/nlamirault/ubac/issues/59)) ([a56a3a6](https://github.com/nlamirault/ubac/commit/a56a3a65720859d7b0b01221b855c2e68deccb4a)), closes [#55](https://github.com/nlamirault/ubac/issues/55)

## [0.3.0](https://github.com/nlamirault/ubac/compare/v0.2.0...v0.3.0) (2026-12-16)


### 🚀 Features

* **cache:** cache forecasts, piste tiles and static assets ([#42](https://github.com/nlamirault/ubac/issues/42)) ([d601a62](https://github.com/nlamirault/ubac/commit/d601a626586bcbf66c9a04e0eb28099cfd3b8ab4)), closes [#8](https://github.com/nlamirault/ubac/issues/8)
* **map:** add MapTiler satellite imagery support ([#52](https://github.com/nlamirault/ubac/issues/52)) ([4772097](https://github.com/nlamirault/ubac/commit/47720972004992632b7a725e63ba07bbffec4261))
* **openskidata:** add OpenSkiData domain support ([#51](https://github.com/nlamirault/ubac/issues/51)) ([c5c2f58](https://github.com/nlamirault/ubac/commit/c5c2f587885026a2ed5667e50faad8b54e3c68db)), closes [#50](https://github.com/nlamirault/ubac/issues/50)
* serve piste and station summaries through the worker ([#47](https://github.com/nlamirault/ubac/issues/47)) ([30f9ea7](https://github.com/nlamirault/ubac/commit/30f9ea784eb2c6a97ce2651435e8c6ddf14ffdb8)), closes [#16](https://github.com/nlamirault/ubac/issues/16)


### 🐛 Bug Fixes

* **security:** enforce security headers and localize map assets ([#46](https://github.com/nlamirault/ubac/issues/46)) ([c9d007c](https://github.com/nlamirault/ubac/commit/c9d007c401c9de67124187ab2268f7e88f8dd736)), closes [#18](https://github.com/nlamirault/ubac/issues/18)
* use pinned Rust toolchain for Worker builds ([#45](https://github.com/nlamirault/ubac/issues/45)) ([b325810](https://github.com/nlamirault/ubac/commit/b3258102900b7d5c78543d750c2e00a576d00989))
* **web:** fix 3d terrain view transitions ([#49](https://github.com/nlamirault/ubac/issues/49)) ([e1d9fd1](https://github.com/nlamirault/ubac/commit/e1d9fd16edc308a16633b0ff90e70bbcdd49d3e1))

## [0.2.0](https://github.com/nlamirault/ubac/compare/v0.1.0...v0.2.0) (2026-12-15)


### 🚀 Features

* add dynamic page metadata ([#38](https://github.com/nlamirault/ubac/issues/38)) ([ec3faee](https://github.com/nlamirault/ubac/commit/ec3faeecb317602067389076d700a8e1cff6c7a9)), closes [#24](https://github.com/nlamirault/ubac/issues/24)
* add stable station slugs ([#32](https://github.com/nlamirault/ubac/issues/32)) ([d466e04](https://github.com/nlamirault/ubac/commit/d466e04977901925e468dc0ca1db0d6935417803)), closes [#11](https://github.com/nlamirault/ubac/issues/11)
* **bulletin:** make every figure follow one day and one measure ([#26](https://github.com/nlamirault/ubac/issues/26)) ([4342af7](https://github.com/nlamirault/ubac/commit/4342af7fa19cbaaf103f14ec685dedddc3773bc6))
* **carto:** keep the Carto key on the server ([#31](https://github.com/nlamirault/ubac/issues/31)) ([5a40dd8](https://github.com/nlamirault/ubac/commit/5a40dd86874613baf29cb65682bd0097e023e3ee))
* **design:** move every page to the Alpinist direction ([#39](https://github.com/nlamirault/ubac/issues/39)) ([e411041](https://github.com/nlamirault/ubac/commit/e411041d22c33015919c0c3e9a58c491b3b8eed6))
* **fonts:** self-host site fonts ([#40](https://github.com/nlamirault/ubac/issues/40)) ([46c4377](https://github.com/nlamirault/ubac/commit/46c437733b106341889b0d8e69869febd22c3c44)), closes [#19](https://github.com/nlamirault/ubac/issues/19)
* **stations:** support stations in any country ([#37](https://github.com/nlamirault/ubac/issues/37)) ([4b7a388](https://github.com/nlamirault/ubac/commit/4b7a3883ea7477b537d8b0d4e4d96704da146af7)), closes [#12](https://github.com/nlamirault/ubac/issues/12)


### 🐛 Bug Fixes

* improve forecast loading error handling ([#35](https://github.com/nlamirault/ubac/issues/35)) ([471ed86](https://github.com/nlamirault/ubac/commit/471ed86fe3542492167823b976f86137ef702b63)), closes [#17](https://github.com/nlamirault/ubac/issues/17)
* read snow depth by timestamp ([#36](https://github.com/nlamirault/ubac/issues/36)) ([736c476](https://github.com/nlamirault/ubac/commit/736c4765d7534263610bf2dcf1ff3a6af045fbab)), closes [#14](https://github.com/nlamirault/ubac/issues/14)
* **release:** keep release tags in the vX.Y.Z form ([#28](https://github.com/nlamirault/ubac/issues/28)) ([f79b872](https://github.com/nlamirault/ubac/commit/f79b872309596ac786c268ed98b5a372a75b8c08))
* validate tile coordinates ([#33](https://github.com/nlamirault/ubac/issues/33)) ([e089633](https://github.com/nlamirault/ubac/commit/e089633fce05d8759789bb9b0e64fc523065c25e)), closes [#9](https://github.com/nlamirault/ubac/issues/9)


### 🚨 Maintenance

* **prek:** exclude the generated changelog from rumdl hooks ([#29](https://github.com/nlamirault/ubac/issues/29)) ([be1a4fc](https://github.com/nlamirault/ubac/commit/be1a4fc4271abedf31b331700803bd6ab0b57662))

## 0.1.0 (2026-12-14)


### 🚀 Features

* add snow bulletin website and design system ([#2](https://github.com/nlamirault/ubac/issues/2)) ([22bebc9](https://github.com/nlamirault/ubac/commit/22bebc995c2ad774f5380ae6dbe56e4460b7f61b))
* deploy the site as a cloudflare worker ([#4](https://github.com/nlamirault/ubac/issues/4)) ([d162d18](https://github.com/nlamirault/ubac/commit/d162d1883a23f7464803acb478f78ab20bf4fc48))
* **logo:** add ubac logo variants ([#3](https://github.com/nlamirault/ubac/issues/3)) ([b4f387a](https://github.com/nlamirault/ubac/commit/b4f387ad93ad181f8e5774befa8a574ad62d1392))
* **logo:** show the mountain mark in the navigation and as tab icon ([#7](https://github.com/nlamirault/ubac/issues/7)) ([10feb88](https://github.com/nlamirault/ubac/commit/10feb88230eb74b5396c7f5f1b9ede28ed8f980b))


### 🚨 Maintenance

* bootstrap project structure and rust crate ([53d01ba](https://github.com/nlamirault/ubac/commit/53d01ba002dc2b33e902ec52851dd096c75d25cd))
* bootstrap project structure and rust crate ([8d2214d](https://github.com/nlamirault/ubac/commit/8d2214d9b15f36b502272c5ab66b565405409ff3))
