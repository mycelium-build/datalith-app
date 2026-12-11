# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.2.0](https://github.com/mycelium-build/datalith-app/compare/v1.1.2...v1.2.0) (2026-12-11)


### Features

* **base/cards:** body height ([7eb71d8](https://github.com/mycelium-build/datalith-app/commit/7eb71d8ef9ca06ef150a1c5a295b53cd9c8ed870))
* **base:** pan a graph view with the arrow keys ([00ed73e](https://github.com/mycelium-build/datalith-app/commit/00ed73eb4c9f76655bea800aef0209a9dc08022b))
* **bases:** editable table cell and list line ([1cad514](https://github.com/mycelium-build/datalith-app/commit/1cad51474e9c86d8af2e0f0fe12b582e71b93a90))
* **base:** switch views and zoom the graph from the keyboard ([0049cb4](https://github.com/mycelium-build/datalith-app/commit/0049cb47748e854d351678c0475f4b56b27ca9af))
* **catalog:** fn guarantee db updated ([ccc13f3](https://github.com/mycelium-build/datalith-app/commit/ccc13f3c115a2ebcb20d0ad840ccaa05d384b83e))
* **document/base:** kanban ([4606c26](https://github.com/mycelium-build/datalith-app/commit/4606c267c151ba56e176f018d3732d70e4b9cd95))
* **file_ops:** update frontmatter ([06dcb51](https://github.com/mycelium-build/datalith-app/commit/06dcb51b04dbeb7987ebbce6196786442d5490b3))
* **file:** add New todo list and New base commands ([df0c028](https://github.com/mycelium-build/datalith-app/commit/df0c0281cca9ac747da1193e9e9ec5f90b861268))
* **fonts:** bundle the design system fonts and make Plex Sans and JetBrains Mono the defaults ([be0d2fe](https://github.com/mycelium-build/datalith-app/commit/be0d2feacebf79b302470404505ca0ce9580461b))
* **icons:** add chest, folder-plus and chevrons-down-up ([91e973d](https://github.com/mycelium-build/datalith-app/commit/91e973d292bf054b7bfbfae3620ea37a1b9b8a6f))
* **icons:** redraw the warning icon and add trash and calendar ([8442fe9](https://github.com/mycelium-build/datalith-app/commit/8442fe9d6cb7ef0632670833f797bbbc6759b609))
* **keymap:** add shortcuts for Open vault, Open themes and Documentation ([d1c58c5](https://github.com/mycelium-build/datalith-app/commit/d1c58c56344331b7bac20e8959cadeca86052d13))
* **keymap:** bind each shortcut in its zone ([5666fc2](https://github.com/mycelium-build/datalith-app/commit/5666fc29b0c1f19bd7e2d9f07af245a084f67f9b))
* **keymap:** keep character keys out of text fields ([cad903a](https://github.com/mycelium-build/datalith-app/commit/cad903a6c294461e71f519965d8aea0ed0573988))
* **keymap:** replace the Interface zone with a Sidebar zone ([e2b56d2](https://github.com/mycelium-build/datalith-app/commit/e2b56d262811e60ca0e39ad97d678d0a0c4d7a32))
* **keymap:** use file manager keys for Delete and bind the New commands ([088ae6d](https://github.com/mycelium-build/datalith-app/commit/088ae6de8c4a509bcbc614800bc87c9af0aa7241))
* **note:** add Bold, Italic and Insert wiki link ([81764ba](https://github.com/mycelium-build/datalith-app/commit/81764ba16c2a20010acf73adf25c9c81e7023f03))
* **settings:** store a zone with each shortcut override ([28aa750](https://github.com/mycelium-build/datalith-app/commit/28aa7509effd2162f0ba722ab4f927fc7790acf1))
* **shortcuts:** choose the zone of a shortcut ([68e0fdd](https://github.com/mycelium-build/datalith-app/commit/68e0fdd8d8f9068988840c9f08727fccde64d35d))
* **shortcuts:** flag shortcuts that another binding shadows ([f528e9f](https://github.com/mycelium-build/datalith-app/commit/f528e9f30d998a52b647f4936a59338f2611777a))
* **shortcuts:** open the vault selector with Ctrl+Alt+V ([052e5d7](https://github.com/mycelium-build/datalith-app/commit/052e5d79be7ae4c8bf74b8f0e7af9a18cd5f01eb))
* **shortcuts:** use Ctrl+Shift+T to create a todo list ([64a955f](https://github.com/mycelium-build/datalith-app/commit/64a955f3b7de01c9fb18e54e00ed13b80f777b9f))
* **sidebar:** jump through the file tree with Home, End and page keys ([aeb0a45](https://github.com/mycelium-build/datalith-app/commit/aeb0a459905d5a0d6d593c153b9608a90a659be1))
* **sidebar:** show and keep the file tree focus ([a47948e](https://github.com/mycelium-build/datalith-app/commit/a47948e3fa86582de1e49ad61e469aa68c9d199b))
* **tabs:** switch to the next or previous tab ([ce0c121](https://github.com/mycelium-build/datalith-app/commit/ce0c12140d39ce66de1a8fcc2c8f5c2a6fe0e535))
* **todo:** add keyboard commands for tasks ([4d66188](https://github.com/mycelium-build/datalith-app/commit/4d661887abd5615b2b5f0776a875efbe68058e52))
* **todo:** turn todo list keys into shortcuts ([6633e15](https://github.com/mycelium-build/datalith-app/commit/6633e154379ea22a59d5aeb0e4669ac5183ad896))
* **ui/viewers:** kanban base ([bfeed67](https://github.com/mycelium-build/datalith-app/commit/bfeed677074d1b3b93bc11b8d538640e3da3eeea))
* **ui:** add key contexts for the workspace and document zones ([ef4aec1](https://github.com/mycelium-build/datalith-app/commit/ef4aec192e5612254aa916e436912f1e2becc000))


### Bug Fixes

* **base/cards:** card align at the start ([a79f18c](https://github.com/mycelium-build/datalith-app/commit/a79f18c71ff41e697f0d7e5fc8e9ad33f53cdd86))
* **base:** close a full-screen card image with Escape ([cd3eaba](https://github.com/mycelium-build/datalith-app/commit/cd3eaba31268497ab965daec0c3639bd77cacdc4))
* **base:** in kanban dropping note in same folder doesnt rename, ([25e6233](https://github.com/mycelium-build/datalith-app/commit/25e6233b4bcde692ead2694baabd2284caa3fa2a))
* **base:** scroll list, table and cards views with the keyboard ([f178e54](https://github.com/mycelium-build/datalith-app/commit/f178e54b6092396f5c3768e680b0eeb3c7f757ea))
* **bases:** evaluate prefix and suffix expressions per document ([ed9aa8e](https://github.com/mycelium-build/datalith-app/commit/ed9aa8e488b168cccb87e4efe5ee31ef98238368))
* **ci:** apply Rust 1.100 clippy fixes and regenerate notices ([b0b43d7](https://github.com/mycelium-build/datalith-app/commit/b0b43d760581b156288e2ed4424b5a502c0e881c))
* **deps:** adapt to gpui 0.9.1 API ([1881615](https://github.com/mycelium-build/datalith-app/commit/18816153ddd3850304913fcf0c1b4d3a77529042))
* **deps:** adapt to gpui-kit 0.13 ([cc74b71](https://github.com/mycelium-build/datalith-app/commit/cc74b715c6c79e017bf1a53ea9a42ce0d8d7569e))
* **deps:** update gpui ([8d26436](https://github.com/mycelium-build/datalith-app/commit/8d264365b1bd930c20730037bf9ea950d6ec66fc))
* **deps:** update gpui ([7ab4b61](https://github.com/mycelium-build/datalith-app/commit/7ab4b61ae1d1c5ac338828b68d583d53ac81b658))
* **deps:** update minor dependencies ([aaf66a2](https://github.com/mycelium-build/datalith-app/commit/aaf66a2273f9731759fa7b5f7e3c8de25f35a576))
* **deps:** update patch dependencies ([a3ff5a3](https://github.com/mycelium-build/datalith-app/commit/a3ff5a39940653a709a9ea7d0a882951edeffcc0))
* **deps:** update patch dependencies ([f5ba267](https://github.com/mycelium-build/datalith-app/commit/f5ba2677232fde4836a6d380c00733571cec0d07))
* **deps:** update Rust crate dirs to v7 ([f1c4a00](https://github.com/mycelium-build/datalith-app/commit/f1c4a00fd563465ace65c5b1d6b92ad0b032619d))
* **deps:** update Rust crate notify to v9 ([b373338](https://github.com/mycelium-build/datalith-app/commit/b3733383520fc4c4d548e6ef90cd9d2baa453ed7))
* drop Rows before execute_batch for turso 0.8 ([6d1be1b](https://github.com/mycelium-build/datalith-app/commit/6d1be1b21ea958b6e0c5d32629e143f18c108c39))
* **editors/todotxt:** global search shortcuts dont work ([e1ec9ac](https://github.com/mycelium-build/datalith-app/commit/e1ec9ace677c507124514c19a965d6c8cbab0a78))
* **focus:** restore keyboard focus after closing the palette ([4f82260](https://github.com/mycelium-build/datalith-app/commit/4f82260a125310b6a2a4fcdf5bb4dd01524f9d87))
* hex-encode sha2 0.11 digest output ([9fa7c10](https://github.com/mycelium-build/datalith-app/commit/9fa7c105b15114b41a708e53988d39a0b9bf1809))
* **keymap:** match document shortcuts outside text fields ([fc03bc4](https://github.com/mycelium-build/datalith-app/commit/fc03bc4c8c280d7d39b6c686642d1894dbb9c21d))
* **keymap:** suspend workspace shortcuts in modals ([bdc9f15](https://github.com/mycelium-build/datalith-app/commit/bdc9f1527a1985a209a8eb429bd6e54d1deda61e))
* **macos:** route scoped menu shortcuts through the keymap ([1603bd2](https://github.com/mycelium-build/datalith-app/commit/1603bd2f950051f97d98bbdbc9477f472053b4fe))
* **macos:** satisfy visibility lints for menu registration ([64d0eaf](https://github.com/mycelium-build/datalith-app/commit/64d0eafe44874fb2699d1fb2f3a339e689e633ff))
* **markdown:** format only the active selection ([59413be](https://github.com/mycelium-build/datalith-app/commit/59413beecccccbf66dd881062a594215b8389f17))
* **note:** scroll a note being read with the keyboard ([eaad774](https://github.com/mycelium-build/datalith-app/commit/eaad77483d4f1e0ef497bfc255ef62248f83b069))
* **release:** check the GPUI crates that Cargo.lock resolves in the SBOM ([f65bf58](https://github.com/mycelium-build/datalith-app/commit/f65bf588b13cdb260f269540c37e23ec12b57bd1))
* **release:** publish preview packages to Linux repositories ([336749e](https://github.com/mycelium-build/datalith-app/commit/336749e812ce712906f34a2207101b6733013ab2))
* **release:** publish the update manifests from their own job ([9c5309a](https://github.com/mycelium-build/datalith-app/commit/9c5309a2a0df81f40d1bdeb928a1676dca429a12))
* **shortcuts:** align the zone column and rename the Interface zone ([3eaa013](https://github.com/mycelium-build/datalith-app/commit/3eaa013cc2a799805b248c5a5309909e25481180))
* **shortcuts:** ctrl+alt+t for new todos ([6e1dd34](https://github.com/mycelium-build/datalith-app/commit/6e1dd340eea7e4cde81690699fee3296b5815c58))
* **shortcuts:** keep sidebar focus and mode switching consistent ([ffad7f0](https://github.com/mycelium-build/datalith-app/commit/ffad7f0163b3fa3e4ea71671edbc7d07f2cf9381))
* **shortcuts:** resolve menu targets and restore keyboard focus ([5c1a388](https://github.com/mycelium-build/datalith-app/commit/5c1a388d3beaf27ff8aab2da26213b5382e7621d))
* **shortcuts:** restore the centered tables in the virtual list ([e060ca9](https://github.com/mycelium-build/datalith-app/commit/e060ca9501d1337c9e570b902092f73bf5513ede))
* **sidebar:** keep the active note selected in the file tree ([aa3059b](https://github.com/mycelium-build/datalith-app/commit/aa3059bd0236a21ac4c724e9dc5f61a7c37ef93a))
* **sidebar:** keep the open file highlighted during navigation ([2e35f7e](https://github.com/mycelium-build/datalith-app/commit/2e35f7efc8f431c174e66fe4c37b76070d2f6b06))
* **sidebar:** keep the selection visible and frame it on keyboard focus ([a7e4708](https://github.com/mycelium-build/datalith-app/commit/a7e4708d4edd3c89c01b5091bbc1a4469fedb673))
* **sidebar:** outline the selection while the file tree has focus ([53439bb](https://github.com/mycelium-build/datalith-app/commit/53439bba4f04b31d1871845844399f85dabd0f0e))
* **sidebar:** preserve the file extension while typing a name ([bb91ef6](https://github.com/mycelium-build/datalith-app/commit/bb91ef6de4519addc8e2a7128ff4f30518ddaef5))
* **sidebar:** right click ([9083625](https://github.com/mycelium-build/datalith-app/commit/9083625862c1065f90b2090a55311065e86fee9f))
* **ui:** open in a new tab with the secondary modifier ([76edb3a](https://github.com/mycelium-build/datalith-app/commit/76edb3ae81fc8c2e67feeffc8f5129e40147b38a))
* **ui:** stop shortcuts from firing when dismissing the startup screen ([76f75e3](https://github.com/mycelium-build/datalith-app/commit/76f75e3708613dcf171148bea54eb1b0a9339666))
* **window:** reopen a window from the macOS Dock after the red button closes it ([e8d2b67](https://github.com/mycelium-build/datalith-app/commit/e8d2b67fb901962c6bfc9cf1f3fd4203ac435efa))


### Performance Improvements

* **shortcuts:** render only the visible shortcut rows ([8800e8f](https://github.com/mycelium-build/datalith-app/commit/8800e8f04fa85f59947ea849033aa9db88efb212))
* **sidebar:** reveal active documents in the cached tree ([b8f7eb3](https://github.com/mycelium-build/datalith-app/commit/b8f7eb3beed34f7289fe060a225f8c0d6d6144f0))

## [1.1.2](https://github.com/mycelium-build/datalith-app/compare/v1.1.1...v1.1.2) (2026-11-09)


### Bug Fixes

* **packaging:** notify Homebrew and remove installer license prompts ([#65](https://github.com/mycelium-build/datalith-app/issues/65)) ([22eec3e](https://github.com/mycelium-build/datalith-app/commit/22eec3eb1bebd0bc53f400272f1de7d0bdcce641))
* **packaging:** notify Linux packaging after stable releases ([#66](https://github.com/mycelium-build/datalith-app/issues/66)) ([7ba82db](https://github.com/mycelium-build/datalith-app/commit/7ba82db36253a1f4ada1eeca12d27c93a6eb962a))
* **packaging:** use shared Datalith contact email ([#63](https://github.com/mycelium-build/datalith-app/issues/63)) ([178907a](https://github.com/mycelium-build/datalith-app/commit/178907a6d9528fe326691eb8ade5ada71ffe28e1))
* **windows:** link the C runtime statically ([9640e74](https://github.com/mycelium-build/datalith-app/commit/9640e744a0f7b46cc02c24deffe59cb8bcbdab9c))

## [1.1.1](https://github.com/mycelium-build/datalith-app/compare/v1.1.0...v1.1.1) (2026-11-08)


### Bug Fixes

* **server:** expose the local API contract version ([1a5f380](https://github.com/mycelium-build/datalith-app/commit/1a5f380c2da428d5855ff34c0fd62399e0a91dfa))
* **server:** keep the API version field in snake case ([d6046d5](https://github.com/mycelium-build/datalith-app/commit/d6046d5077eb4d6df053e5df9ba0cf0735126889))

## [1.1.0](https://github.com/mycelium-build/datalith-app/compare/v1.0.0...v1.1.0) (2026-11-07)


### Features

* **linux:** give cargo run Dev builds their green icon ([1ed85d5](https://github.com/mycelium-build/datalith-app/commit/1ed85d50690ba7d1c7b8f6d80c290907d2c33438))
* **macos:** show the channel icon in the Dock for unbundled runs ([d164178](https://github.com/mycelium-build/datalith-app/commit/d164178c3ca038997ce07adbb0234bf3024226a8))
* move website and update endpoints to datalith.work ([a5d2d10](https://github.com/mycelium-build/datalith-app/commit/a5d2d10a5d5b896187c314a2be851ddc9d4ac69b))
* **packaging:** brand the macOS DMG window ([452f1bf](https://github.com/mycelium-build/datalith-app/commit/452f1bfc9757646d1490c126e3f233a5d1ec8f32))
* **packaging:** build the macOS icons with Icon Composer ([01076d5](https://github.com/mycelium-build/datalith-app/commit/01076d58860e570bd8873c4d3c03bd8f177e91d5))
* **packaging:** enlarge the macOS monolith to 94% of the icon height ([7114597](https://github.com/mycelium-build/datalith-app/commit/7114597c77c3e36f3bee1b59b419ade41e96adcb))
* **packaging:** keep one monolith row of margin in the macOS icon ([7b6b656](https://github.com/mycelium-build/datalith-app/commit/7b6b6562de2cd1bb05c5ba2f1f57830566ffd01c))
* **packaging:** layered Liquid Glass macOS icons built with Icon Composer ([2658355](https://github.com/mycelium-build/datalith-app/commit/2658355e4b1e9233c141a79944e1029252a784f5))
* **release:** sign and notarize macOS builds ([5ed126a](https://github.com/mycelium-build/datalith-app/commit/5ed126a82e2e2a4075c3eb89fb6940efb6e4eed1))


### Bug Fixes

* **deps:** update pulldown-cmark and async-executor ([8d0d39e](https://github.com/mycelium-build/datalith-app/commit/8d0d39ef30a0e87058ab46126eae10182c6d3656))
* **macos:** pad the unbundled Dock icon and embed only the current channel's ([0b85845](https://github.com/mycelium-build/datalith-app/commit/0b85845c5382eaa3d40b2c94ad95832c614062a2))
* **packaging:** keep the DMG's hidden files out of view ([3c0fcfd](https://github.com/mycelium-build/datalith-app/commit/3c0fcfd1bfd54fc2a809c289eb15ae890f0d0d31))
* **release:** tag drafts and release without waiting for CI ([e314d8a](https://github.com/mycelium-build/datalith-app/commit/e314d8aa1d2bc6e15dbf7d9f6323ea388e5120d6))

## [1.0.0](https://github.com/mycelium-build/datalith-app/compare/v0.1.0...v1.0.0) (2026-10-29)


### ⚠ BREAKING CHANGES

* **vault/catalog/database:** label and path key, optimize wikilinks
* **graph:** remove graph file from register
* **base:** save if link embed and time file created

### Features

* accept any type respecting iterator trait in resolve vault ID ([292a2f6](https://github.com/mycelium-build/datalith-app/commit/292a2f695b377bbfbe823f8e4dca74f456dfb3dc))
* accept RUSTSEC from quick XML from Poem ([a3ca3cb](https://github.com/mycelium-build/datalith-app/commit/a3ca3cbe1ad2219534b38104cf9576174cc81d17))
* add http client ([1c14671](https://github.com/mycelium-build/datalith-app/commit/1c14671347dfa6e715a3b3c3ee3104ed3d04b41b))
* add native theme customization and shortcut remapping ([c2cb1c7](https://github.com/mycelium-build/datalith-app/commit/c2cb1c75ef82203627ef723cf1a521d96025b041))
* **app:** clipper settings ([dc2c56c](https://github.com/mycelium-build/datalith-app/commit/dc2c56c9f914aebac2a38358a782d9eb09cb0f03))
* **app:** const fn ([4b4f763](https://github.com/mycelium-build/datalith-app/commit/4b4f7630a9f3ded1efeac466780083ebd7d0a830))
* **app:** copy text ([40786ed](https://github.com/mycelium-build/datalith-app/commit/40786ed1e1576c02202cf4ebdcb3eae9b6a8b6c8))
* **app:** deeplink ([f4d6ee7](https://github.com/mycelium-build/datalith-app/commit/f4d6ee73aeed8cc777337c3388a96073ac5a61c6))
* **base:** better casting in cards ([99b8597](https://github.com/mycelium-build/datalith-app/commit/99b8597b46b1f6ac432d712edf8818dcbc0eb2b6))
* **base:** better casting in list ([a3d0de1](https://github.com/mycelium-build/datalith-app/commit/a3d0de1d48d00d091efd8cedd7ff5132f7101747))
* **base:** cards bg image darker ([9eb6498](https://github.com/mycelium-build/datalith-app/commit/9eb6498f7b425b5ac617cd3286915d8f263ab55f))
* **base:** cards query all image path in one go ([7462a51](https://github.com/mycelium-build/datalith-app/commit/7462a51de4a1baf2a4560d00543914e8fee0b051))
* **base:** doc typing ([d5d3c66](https://github.com/mycelium-build/datalith-app/commit/d5d3c6683bf90997b38ed3522dce37cf9572f479))
* **base:** editor ([956fbbd](https://github.com/mycelium-build/datalith-app/commit/956fbbd5a286814c5893a26530c3d680fb451126))
* **base:** execute ([642626d](https://github.com/mycelium-build/datalith-app/commit/642626dfe15592315d70d3a1fb81c11035694133))
* **base:** glue summaries logic for everyone ([5c36315](https://github.com/mycelium-build/datalith-app/commit/5c3631585a36eec21ba2fabd557b7f30df2f166d))
* **base:** glue viewer ([eda6ef3](https://github.com/mycelium-build/datalith-app/commit/eda6ef38dc7ea7c252cbdfd4df3657de03d80944))
* **base:** graph always restart simulation ([d46a8e6](https://github.com/mycelium-build/datalith-app/commit/d46a8e63384fde6805db6ea2f01c118e2972f31d))
* **base:** graph legend ([a9a45eb](https://github.com/mycelium-build/datalith-app/commit/a9a45ebcd8f36c4358a70d2d3ea06dcf0b8c03d9))
* **base:** graph remove useless raw type ([047545d](https://github.com/mycelium-build/datalith-app/commit/047545d507be81bc90fbd995471740cde32ec4ae))
* **base:** group by in list rendered as list item ([6948279](https://github.com/mycelium-build/datalith-app/commit/694827912af1e286bebddd0af3082d1aea7fcb90))
* **base:** import base editor and delete graph one ([ed5eaec](https://github.com/mycelium-build/datalith-app/commit/ed5eaec6bdfe7d99a72946a64ae799e3ee0cbbd3))
* **base:** limit, id for caching ([0bc51fc](https://github.com/mycelium-build/datalith-app/commit/0bc51fcb900c5138370a6c7bdf28909242f8d914))
* **base:** list group by ([52063a0](https://github.com/mycelium-build/datalith-app/commit/52063a0de3d019b5fc2cb7a405fd20b2966b98b5))
* **base:** list items ([60d2cc0](https://github.com/mycelium-build/datalith-app/commit/60d2cc01ac0c4fb0e4b6dc03cff769b8b23255f9))
* **base:** parse tests and anyhow errors ([4f34385](https://github.com/mycelium-build/datalith-app/commit/4f34385108000fe444a10814a4355cf8c89e90a4))
* **base:** parsing ([7613ed4](https://github.com/mycelium-build/datalith-app/commit/7613ed4740c37327b81a9a1b62d7a5d1bfdf8138))
* **base:** remove useless let _ ([6e11537](https://github.com/mycelium-build/datalith-app/commit/6e11537b6b4eb5dce7ab7e551b8d173d576a7c75))
* **base:** render special cell ([6a24ea9](https://github.com/mycelium-build/datalith-app/commit/6a24ea940515ab67f462fe2b05d30fe80958ce59))
* **bases:** add Bases support ([b8d1771](https://github.com/mycelium-build/datalith-app/commit/b8d177147bfa9177deaee197e57d0e1360517b2d))
* **bases:** base icon ([436d126](https://github.com/mycelium-build/datalith-app/commit/436d1269e16fe7d2f8b2fa1917faf06677497b13))
* **bases:** card display image ([0c33667](https://github.com/mycelium-build/datalith-app/commit/0c3366747d0a1870822ff30592d57846e5d89245))
* **bases:** card doc ([50758a0](https://github.com/mycelium-build/datalith-app/commit/50758a0f39b3d4b5845c6898b0635179b59fe34d))
* **bases:** card render ([71932dc](https://github.com/mycelium-build/datalith-app/commit/71932dc7ee8ffd654f3d175693f0c28f5f4f4bbb))
* **bases:** doc ([f050934](https://github.com/mycelium-build/datalith-app/commit/f0509340bab74a60b02b813d036f553bac99a81c))
* **bases:** editor ([7091be5](https://github.com/mycelium-build/datalith-app/commit/7091be51f2f2f18d02b6e31b4235cf4ad0a9a411))
* **bases:** list render ([6716b56](https://github.com/mycelium-build/datalith-app/commit/6716b5621c6e2cf083034c681d52d9cf3d50f165))
* **bases:** list with true sublist render ([a742bca](https://github.com/mycelium-build/datalith-app/commit/a742bca0898e54d1f32e81048678eecde5b985f7))
* **bases:** main card logic ([211abcf](https://github.com/mycelium-build/datalith-app/commit/211abcf3324ab4efde16595bc7b36f01211ea1e0))
* **bases:** main UI logic ([6b0d730](https://github.com/mycelium-build/datalith-app/commit/6b0d7306640a3031d9761415c9b8f915f02201a7))
* **base:** snapshot ([0bf13d3](https://github.com/mycelium-build/datalith-app/commit/0bf13d38edc059449ab92fefb81a20649e4675b2))
* **bases:** new base btn on home page ([f4a2871](https://github.com/mycelium-build/datalith-app/commit/f4a287114295fb145f03ec92036f3e218091e778))
* **base:** specific card parsing/typing ([b56f2c6](https://github.com/mycelium-build/datalith-app/commit/b56f2c660f6f2182e6e68b3ebccaaa5e6ad25b68))
* **base:** specific list parsing/typing ([8d4dd1f](https://github.com/mycelium-build/datalith-app/commit/8d4dd1f843428a8d7b21999af706d9328a544070))
* **base:** specific table parsing/typing ([525c4c2](https://github.com/mycelium-build/datalith-app/commit/525c4c20d992e7d278342b6a598fdbaac44233e0))
* **bases:** register ([88483ee](https://github.com/mycelium-build/datalith-app/commit/88483ee2ab4dce18576c40b4df915e521dd5e4e5))
* **bases:** register viewer ([626ca1d](https://github.com/mycelium-build/datalith-app/commit/626ca1d96cabc3e8d4f78aec7334677f018a0301))
* **bases:** scroll bar truly on the edge for card and list view ([913451c](https://github.com/mycelium-build/datalith-app/commit/913451c66ad1787f87621cb121372a76c6ebfb51))
* **bases:** specialized view state option ([fc020f3](https://github.com/mycelium-build/datalith-app/commit/fc020f34c1b347c16caceff8968573bbb8faacad))
* **bases:** table column min width, horizontal scroll ([809418c](https://github.com/mycelium-build/datalith-app/commit/809418c5ffa2a12468168f3863b58e72bba9b668))
* **bases:** table dynamic column size ([36e284c](https://github.com/mycelium-build/datalith-app/commit/36e284ca9afab37fc646f52ca0a7156fb5550c26))
* **bases:** table only display underline in link cell when hovered ([0df09f6](https://github.com/mycelium-build/datalith-app/commit/0df09f64cdf4b33b72ce958da996ba67977d0531))
* **bases:** table render ([4a265cd](https://github.com/mycelium-build/datalith-app/commit/4a265cd3c170a5598ce9a53ec13084e9a0f9ff2d))
* **base:** summaries in cards ([82d6e78](https://github.com/mycelium-build/datalith-app/commit/82d6e789336c86c1655430194b23efc3c59a0bcb))
* **base:** summaries in graph ([642bccd](https://github.com/mycelium-build/datalith-app/commit/642bccd75d5a5e7150d92001bce2e42356f08a0e))
* **base:** summaries in list ([7d91aaf](https://github.com/mycelium-build/datalith-app/commit/7d91aaf4fd9dc51783dd1567dc77c26aa3e656b4))
* **base:** table cache column width ([8795ced](https://github.com/mycelium-build/datalith-app/commit/8795cedb8c231aa0346e2923107db8764d892249))
* **base:** table header, footer and group by ([9c59c43](https://github.com/mycelium-build/datalith-app/commit/9c59c43c0c42458df6c3f4b9354b390aa7a00366))
* **base:** table summary for each group ([8c93214](https://github.com/mycelium-build/datalith-app/commit/8c9321400b3909db9dcc54daf4597dec3fc37a87))
* **channels:** add distinct Stable, Preview, and Dev identities ([6d6a127](https://github.com/mycelium-build/datalith-app/commit/6d6a1273f6c4cc0e9c6cafe6ca860fc30efb5cf7))
* **clipper:** deepling take vault, refactor resolve vault ID ([57c578a](https://github.com/mycelium-build/datalith-app/commit/57c578af4d5776a99eb89fbed13c3764cf21ef57))
* **clipper:** local server and deep links ([f1b8c5b](https://github.com/mycelium-build/datalith-app/commit/f1b8c5bbc8760bf3f8c1c6413526bca132a66024))
* **clipper:** notification if deeplink open a vault that dont exist ([877bc06](https://github.com/mycelium-build/datalith-app/commit/877bc06c9e40d9ca6346f5979571ffc879c8d65b))
* copy and link icon ([5ca3ef7](https://github.com/mycelium-build/datalith-app/commit/5ca3ef7439940931303855f0d0deef0986961cff))
* **db:** accept abs sql fn ([9086c6e](https://github.com/mycelium-build/datalith-app/commit/9086c6ee75a69603ff490c1a3463b47615fc564f))
* **db:** batch query link ([a975c8d](https://github.com/mycelium-build/datalith-app/commit/a975c8d3370b8e80fe8a436f04b047ff879a320c))
* **db:** delete filter compiler, not used anymore ([e6f340a](https://github.com/mycelium-build/datalith-app/commit/e6f340adec7440a2d033cafb0a3f1f7ddfd5676a))
* **db:** direction and frozen now in execute ([31c223e](https://github.com/mycelium-build/datalith-app/commit/31c223eb61164126f79512e5240027fa8de3428c))
* **db:** doc with outgoing link, register type has tag or link filter, ([a92da91](https://github.com/mycelium-build/datalith-app/commit/a92da919dcd8adad8f70cde1f124ee55ccb2f447))
* **db:** expose all outgoing link and file meta data ([96c8cfa](https://github.com/mycelium-build/datalith-app/commit/96c8cfa8b18a3d570a40c25ea86574c10ae0b799))
* **db:** handle summaries ([bde68f3](https://github.com/mycelium-build/datalith-app/commit/bde68f305fdeb356b6003f7d6cf25fada22888d9))
* **db:** has tag or link in filter ([23f1d34](https://github.com/mycelium-build/datalith-app/commit/23f1d344c53878384cdde003dcbe6f3ca785f1b8))
* **db:** query compiler ([8762fd1](https://github.com/mycelium-build/datalith-app/commit/8762fd16649c9ac26dcca7f494a0bbd04b8e348c))
* **db:** reduce number of parenthesis in query ([acf0f44](https://github.com/mycelium-build/datalith-app/commit/acf0f44c759a818deb62f1419a5d92985c098da8))
* **db:** schema ([9eb391e](https://github.com/mycelium-build/datalith-app/commit/9eb391e110dd296e92791e6aee9af7969613dd19))
* **db:** test document, remove query from document ([0d24856](https://github.com/mycelium-build/datalith-app/commit/0d248562320a6308a106d2a6a0eb8c283b115f45))
* **document:** all key in frontmatter in str ([6a9f3c0](https://github.com/mycelium-build/datalith-app/commit/6a9f3c0440de9ead40de887ae215e72552d88a6e))
* **document:** filter anyhow error on str expr ([c12a33c](https://github.com/mycelium-build/datalith-app/commit/c12a33c422e9190a4fafda5bfca7723d21a69b42))
* **document:** give catalog access to MD editor ([bc12368](https://github.com/mycelium-build/datalith-app/commit/bc1236816d30a116792371b4e84cf13ad9a902a2))
* **document:** MD frontmatter serialize ([cdfd02c](https://github.com/mycelium-build/datalith-app/commit/cdfd02c380ab4cdf2ed0c4a1a20f3f8ee3f93a09))
* **expr:** accept abs ([4555c19](https://github.com/mycelium-build/datalith-app/commit/4555c197202da0fd931ef39d6be3063e980c915b))
* **expr:** import ([7f74ea5](https://github.com/mycelium-build/datalith-app/commit/7f74ea56e3dda1afea20cf528b5205790a7e45dd))
* **expr:** lexer ([f4cbe87](https://github.com/mycelium-build/datalith-app/commit/f4cbe87baa1b2f409d2de333231509296a67c600))
* **expr:** parser ([9ce8fff](https://github.com/mycelium-build/datalith-app/commit/9ce8fff59e2588ee93d91287a9cbc5bcce1e9fe6))
* **expr:** parser error message and depth protect logic ([5c45f96](https://github.com/mycelium-build/datalith-app/commit/5c45f9609e0666a060840c13b402e8e44bd1498f))
* **expr:** typing and glue ([08692d2](https://github.com/mycelium-build/datalith-app/commit/08692d27b708d2f97d1a76ac0e7aecdfd78139a2))
* **expr:** validate ([8ae6bbe](https://github.com/mycelium-build/datalith-app/commit/8ae6bbeef4e9affdded175a00c9a9706eb444534))
* **filter:** use expr ([f8867af](https://github.com/mycelium-build/datalith-app/commit/f8867af302c9458c45601a1acfaef4d323e76083))
* glue server and deeplink into app ([f84df93](https://github.com/mycelium-build/datalith-app/commit/f84df932420b0c717277f4795ca42c89a5844508))
* **gpui:** migrate to gpui-kit ([80b1206](https://github.com/mycelium-build/datalith-app/commit/80b12064271448b794a10dab4ca398592931bead))
* **graph:** filter can surface error ([26fdf35](https://github.com/mycelium-build/datalith-app/commit/26fdf35dd2e75fbf96d099bf09b1dd8c49f29234))
* **graph:** remove editor now included in base ([57c45d4](https://github.com/mycelium-build/datalith-app/commit/57c45d446eece3dfe51517c38b7af3cc2083f8b0))
* **graph:** remove open viewer logic ([b8462af](https://github.com/mycelium-build/datalith-app/commit/b8462afcb615e166036666fd387672d75e50adbc))
* **graph:** use new filter API ([fb49102](https://github.com/mycelium-build/datalith-app/commit/fb4910298877afc6520313484488aa4804fc3519))
* **icons:** add pixel contrast and ellipsis icons ([4ab62e6](https://github.com/mycelium-build/datalith-app/commit/4ab62e6e0974c66d74adce38edf3ab3e8e94a000))
* **icons:** clipper, grip, maximize, minimize, refresh, variables ([d4ae38c](https://github.com/mycelium-build/datalith-app/commit/d4ae38cd31ddb9f0f72d53ccaf0b43c9a149ba1e))
* improve search relevance, link resolution and markdown spacing ([034bb06](https://github.com/mycelium-build/datalith-app/commit/034bb064c2a2ec5467f06246f4a0d1356d7793f2))
* **licence:** update cargo deny ([88f44ee](https://github.com/mycelium-build/datalith-app/commit/88f44ee2d9110d88399134d1213ea315bf099f6c))
* **md:** render image on web ([34b6a8f](https://github.com/mycelium-build/datalith-app/commit/34b6a8f59c7afb4d8f1ea2838bcc6851e3334ce6))
* **notifications:** clipper server and copy failed ([803b6a0](https://github.com/mycelium-build/datalith-app/commit/803b6a0895fde5bfb4b84a9922adadb32c3e259d))
* register URI ([09de413](https://github.com/mycelium-build/datalith-app/commit/09de413dbb2dc8587d99ad03459feb50f93b0ef7))
* **scripts/licenses:** check now work with uncommited file ([c2ff513](https://github.com/mycelium-build/datalith-app/commit/c2ff5134386e713ce0c4a2dfee97d3aebcfc8991))
* **server:** API ([910718f](https://github.com/mycelium-build/datalith-app/commit/910718fcd8e285e209f826b9e3c8c5643d3d3b5b))
* **server:** clearer doc, optimistic query bounded ([dd5766b](https://github.com/mycelium-build/datalith-app/commit/dd5766b04202527e3212a33c2757736f414460f9))
* **server:** errors ([50bb86c](https://github.com/mycelium-build/datalith-app/commit/50bb86c5366a9c2666e8862315dcdf31947088d6))
* **server:** reject XML to prevent use of quick XML in Poem which have ([5019ea3](https://github.com/mycelium-build/datalith-app/commit/5019ea31ab8b194adab60eeaf8d302ef90dd8e0a))
* **server:** state, start, glue ([957fca0](https://github.com/mycelium-build/datalith-app/commit/957fca0ffc04c3a89a4b60fcee55c699e86bd8d3))
* **server:** vaults API logic ([4bc8abb](https://github.com/mycelium-build/datalith-app/commit/4bc8abb7eea35867bfb70dd232fd1ff144a0e5fc))
* **settings:** clipper ([7bf5b05](https://github.com/mycelium-build/datalith-app/commit/7bf5b05c6c99b967a6220233daebf439a02698e8))
* **settings:** update description in server ([be17275](https://github.com/mycelium-build/datalith-app/commit/be1727577065ef6f9ab4f04b1395af39ba5b2de8))
* **shortcuts:** remap shortcuts from a workspace tab ([7007241](https://github.com/mycelium-build/datalith-app/commit/700724173d929b3a2e64ecb64ba1fee094fdbf13))
* **themes:** customize themes in an editor tab ([9fd5cdf](https://github.com/mycelium-build/datalith-app/commit/9fd5cdf08f03286b569e02d699043d12c57e3f04))
* **themes:** import and export theme families ([8055ad3](https://github.com/mycelium-build/datalith-app/commit/8055ad3e601380b73d1b1f79e1eed06105b2126a))
* **themes:** preview edited themes on sample documents ([9fc6a2e](https://github.com/mycelium-build/datalith-app/commit/9fc6a2ee9f5b3b3dd0e41f9a9ac13a3e9f72735f))
* **themes:** select themes from a persisted theme library ([439d24b](https://github.com/mycelium-build/datalith-app/commit/439d24b5de48215362e3e19be342a9f8d6c87f95))
* **title-bar:** move to mod, logo right size ([86be171](https://github.com/mycelium-build/datalith-app/commit/86be171572ef6bb202a02cc4a114f0065c4abc19))
* **todotxt:** add task at the bottom of the list and stick to edge if ([fb5eadc](https://github.com/mycelium-build/datalith-app/commit/fb5eadc6961a117968de85ea0fe9222e504cdbea))
* **ui/editors/md:** wikiling suggestion box ([0351eb4](https://github.com/mycelium-build/datalith-app/commit/0351eb4568a8e327fda5a2df15061299ff3181d2))
* **ui/palette:** display search score and snippet ([29ed050](https://github.com/mycelium-build/datalith-app/commit/29ed050b39a9540bb47adc16499bfa7d2e7b940f))
* **ui/sidebar:** delete button on hover, remove Datalith doc icon ([30c1a12](https://github.com/mycelium-build/datalith-app/commit/30c1a121ab63f42933329f828632f141ed6c7642))
* **ui/tabs:** notification when no vault on link open, link target func ([ce8c21c](https://github.com/mycelium-build/datalith-app/commit/ce8c21ce8f13464f089ad317341bef181079d557))
* **ui/tabs:** read only badge ([d641512](https://github.com/mycelium-build/datalith-app/commit/d641512fe6ffdadb872d58b1f46b774999240ffb))
* **ui:** add collapsible title bar menus and themed branding ([ad5b88a](https://github.com/mycelium-build/datalith-app/commit/ad5b88ad10212a320facfe24fcf0df23e4ae51c7))
* **ui:** add platform-aware title bar and collapsible menus ([5383074](https://github.com/mycelium-build/datalith-app/commit/538307497dd1a4393526690804dc0e46f1e50b90))
* **ui:** default windows size maximize ([2611718](https://github.com/mycelium-build/datalith-app/commit/261171809677a68938507c85ebabc0aab51d456c))
* **ui:** drop zone in sidebar when drag and dropping on the whole ([12ab44c](https://github.com/mycelium-build/datalith-app/commit/12ab44c9a7286dfcf3184e07a1b34d19e46e84af))
* **ui:** if click on file name in openened file path open inline rename ([518bd99](https://github.com/mycelium-build/datalith-app/commit/518bd994ba04a8006b306e2ef594abb9184ce514))
* **ui:** integrate window title bar and application controls ([bb4eee2](https://github.com/mycelium-build/datalith-app/commit/bb4eee24ddca665bf701a89aac4ebb0c30428942))
* **ui:** rename session to worspace ([ebae44f](https://github.com/mycelium-build/datalith-app/commit/ebae44feb963fbbaf410c43ef5f96b47508a4703))
* **ui:** render opened file path breadcrumb ([08a4710](https://github.com/mycelium-build/datalith-app/commit/08a4710a3e239e6521de7066e2ff9f765f64b8fc))
* **ui:** use dedicated sidebar, title bar and tab colors ([1932904](https://github.com/mycelium-build/datalith-app/commit/1932904324eb96fb4f11525be691deabbba238f4))
* **ui:** use option path instead of checking if empty ([6d3bf8a](https://github.com/mycelium-build/datalith-app/commit/6d3bf8a43c11a6145fa681b27d18343a2e271d2b))
* **ui:** use some path instead of path and check manually ([4023a32](https://github.com/mycelium-build/datalith-app/commit/4023a32c279fe4a335def275bed940ec012ed9bd))
* **updater:** add signed auto-updates and release channels ([9bc19f6](https://github.com/mycelium-build/datalith-app/commit/9bc19f6b5081b5c6498a7bd58ed8e8318b984333))
* **updater:** automate signed releases and manifest publication ([db4d888](https://github.com/mycelium-build/datalith-app/commit/db4d888b7ec93f45582efda0193bc67d364d1427))
* **updater:** implement automatic update module ([573b511](https://github.com/mycelium-build/datalith-app/commit/573b511e3526f5bc56c4680afcef9ed20616fbbc))
* **updater:** integrate update controls and local testing ([081818d](https://github.com/mycelium-build/datalith-app/commit/081818d6b936e4e500d35df944916051f3ba5617))
* **updater:** publish independent Stable and Preview update streams ([dc398c5](https://github.com/mycelium-build/datalith-app/commit/dc398c538df7ca073d0f07a1b2a8d1807c797906))
* **vault/catalog:** log wikilink suggestion error ([f834f12](https://github.com/mycelium-build/datalith-app/commit/f834f122c7552c611a66ddf36ee0d9528e1cf44f))
* **vault/catalog:** suggest wiki links ([5c5dde2](https://github.com/mycelium-build/datalith-app/commit/5c5dde210ae49fb771e6837c3492ac2633a6ec30))
* **vault/search:** boost exact match, decrease edits match ([9920aed](https://github.com/mycelium-build/datalith-app/commit/9920aed0a7fdf12b8a5255b59bd10248db3c3029))
* **vault:** embed read-only documentation and isolate its workspace ([26c5f0a](https://github.com/mycelium-build/datalith-app/commit/26c5f0a8364376e1d6ecf642658cbf51a86d4198))
* **vault:** now detect embed link in DB ([ccd5e0b](https://github.com/mycelium-build/datalith-app/commit/ccd5e0bee1ddaee8aed4da16dc743d7db3316dd2))
* **vault:** undo file and folder deletion ([9e0c909](https://github.com/mycelium-build/datalith-app/commit/9e0c90925f91f1ae6d5e4814bdd4810d233f0eb9))
* **version:** add single build version source ([500f8fc](https://github.com/mycelium-build/datalith-app/commit/500f8fc5f4e28c812fe50dae6945ccf9e752a32d))


### Bug Fixes

* **app/actions:** delete first right click element ([db0883e](https://github.com/mycelium-build/datalith-app/commit/db0883ebcbe544065c36b11d5b9a132223fcd541))
* **app/machine:** import ([53ad09a](https://github.com/mycelium-build/datalith-app/commit/53ad09a7a50ff2ab0781e005abac1d889f4a5931))
* **app/settings:** if there is last vault no need for on boarding, apply ([11b9b3e](https://github.com/mycelium-build/datalith-app/commit/11b9b3e84758bdbbb5f94feaa5b89731d3b9b610))
* **base:** cards displayed only after render once to get correct width ([e37dfcf](https://github.com/mycelium-build/datalith-app/commit/e37dfcfd4ab23a70dfbf41ce14f3f68eab7b741e))
* **base:** cards fullscreen image ([e951b18](https://github.com/mycelium-build/datalith-app/commit/e951b189323bb3ac17f82e4e8ca61de403c32678))
* **base:** cards image ratio ([600b46c](https://github.com/mycelium-build/datalith-app/commit/600b46ce2849088040f6cd7915e528767cca4a08))
* **base:** cards radius ([a42f86e](https://github.com/mycelium-build/datalith-app/commit/a42f86e71c2a4f696cf43aee17905f9a89ac3963))
* **base:** cards update instantly ([d733c47](https://github.com/mycelium-build/datalith-app/commit/d733c47060493e65e4c7c311482f8605250f5faf))
* **bases:** render scrollbar ([9a61042](https://github.com/mycelium-build/datalith-app/commit/9a610422c86a4335d63cb6463d0f8d376288830f))
* **bases:** scroll work now in render ([8ea8879](https://github.com/mycelium-build/datalith-app/commit/8ea88795abe223c0f14e52d8c86f6e3d0b727e2c))
* **bases:** table link cell with ... ([9dc2e95](https://github.com/mycelium-build/datalith-app/commit/9dc2e956049239567326cc2fa440878e562afb77))
* **bases:** table vertical scroll bar always visible ([e598478](https://github.com/mycelium-build/datalith-app/commit/e598478f241b98487c40cac428d209c15215d008))
* **base:** table horizontal scroll on windows ([189a5cf](https://github.com/mycelium-build/datalith-app/commit/189a5cf5a89395707f61b861ceba47a2283b1a4e))
* **base:** table summary with title and correct horizontal scroll ([1964363](https://github.com/mycelium-build/datalith-app/commit/19643635a1617743f25846d823f0189344a2232b))
* **base:** table text wrap on column because not big enough ([415834b](https://github.com/mycelium-build/datalith-app/commit/415834b94199ce40b1e5e088206ebb9725e8ee11))
* **benches:** import ([294ec3f](https://github.com/mycelium-build/datalith-app/commit/294ec3f274b87427ab2fbb1933e41b7bbf6e3ccb))
* **bench:** import due to new refactors ([63f0cb6](https://github.com/mycelium-build/datalith-app/commit/63f0cb62d597905ee4a9b4112748c27e2e24e9ee))
* **ci:** prepare releases without packaging git dependencies ([053302e](https://github.com/mycelium-build/datalith-app/commit/053302eca9a86a47c01569bd1ae4c67a7124aebe))
* **ci:** update yanked chacha20 and satisfy clippy on benches ([27ad1df](https://github.com/mycelium-build/datalith-app/commit/27ad1df0fd595582dddbad2e695e601142d26cf7))
* clippy ([2d5b5eb](https://github.com/mycelium-build/datalith-app/commit/2d5b5ebeddd182fabc6ae32f74e18df7f471d378))
* clippy & test ([10c35b9](https://github.com/mycelium-build/datalith-app/commit/10c35b984494beb3d6a131c28b61db30bb6ee4ea))
* **db:** link resolution work now with link with folder inside ([e21da83](https://github.com/mycelium-build/datalith-app/commit/e21da83d466cc8c39625a6b5a20e0d07f6660508))
* **db:** make all connection pooled in DB even read and write (for flaky ([ccd4341](https://github.com/mycelium-build/datalith-app/commit/ccd4341ef4c9a10921d35add3ef5533143707532))
* **db:** stack size for query ([1334fdb](https://github.com/mycelium-build/datalith-app/commit/1334fdb838f13b3458add37286200cd1fbb17a40))
* **deps:** update yanked chacha20 to 0.10.2 ([df11eed](https://github.com/mycelium-build/datalith-app/commit/df11eedada64c32a5ab9aec3497183761e587fc3))
* **docs:** test ([e789e43](https://github.com/mycelium-build/datalith-app/commit/e789e43569ae18112c144231c3c8571062aff200))
* **document/markdown:** links encoding missing ? char in vault path ([f0df631](https://github.com/mycelium-build/datalith-app/commit/f0df6313474cb39626454db5be05cfd53f148a11))
* **document/registry:** editor factory readonly ([91e9048](https://github.com/mycelium-build/datalith-app/commit/91e9048701f0d456ef5ee0f1a6669b01e265293f))
* generate licenses and update third party notice ([fb67cac](https://github.com/mycelium-build/datalith-app/commit/fb67cac4ba830169b26d6143deff77874dfaf0e8))
* **images:** restore HTTP client after gpui-kit migration ([2ff4b9e](https://github.com/mycelium-build/datalith-app/commit/2ff4b9e6d519c10b845c4b04e532230970de526b))
* **licenses:** normalize generated notices output ([11a2684](https://github.com/mycelium-build/datalith-app/commit/11a26849fa601ec57eb15e955f600278d854b58c))
* **licenses:** render license text with the theme monospace font ([73a54fa](https://github.com/mycelium-build/datalith-app/commit/73a54fa6e7cf00b498b351236eefef27859c57a5))
* merge clippy lint errors ([201b488](https://github.com/mycelium-build/datalith-app/commit/201b488166e026bc1e2f4143a45aeae5e9a53b5b))
* new version GPUI component ([0f7aac3](https://github.com/mycelium-build/datalith-app/commit/0f7aac3308d57aa6c690d6270248259a7f88c2db))
* non blocking UI, debounce and optimizing suggest wiki links query ([5a8388e](https://github.com/mycelium-build/datalith-app/commit/5a8388e12265350e10293305fc087eea4e408744))
* now just copy datalith doc to target directory ([f25d346](https://github.com/mycelium-build/datalith-app/commit/f25d346d7e4aecf5833d4e2d49fbb4e478dbeec2))
* **release:** bump major for pre-1.0 breaking changes ([19a059e](https://github.com/mycelium-build/datalith-app/commit/19a059ee1ddad50b92b365c199c7f00cba7fa07b))
* **release:** finalize draft releases without rebuilding ([1fad42a](https://github.com/mycelium-build/datalith-app/commit/1fad42a40058aac94c6f79b7db6e9d787abbb80d))
* **release:** synchronize version in license notices ([bf0a3a0](https://github.com/mycelium-build/datalith-app/commit/bf0a3a0271bb0182da669d0d5d29774b1d1597fc))
* **script:** generate licenses on multiplatform ([bce974e](https://github.com/mycelium-build/datalith-app/commit/bce974eeaa96768ac92ec8f69fc7ae5cd94c9762))
* **search:** use BM25 typo resistant scoring, return score and snippet ([a0d996e](https://github.com/mycelium-build/datalith-app/commit/a0d996eb959f1aa62e98513abe47730bb78c6008))
* **session:** preserve restored tabs and document mode ([85be925](https://github.com/mycelium-build/datalith-app/commit/85be9252b5a09f42c9c8a851f4a7bb0862fb9253))
* **settings:** default new tabs to editing ([ad5305a](https://github.com/mycelium-build/datalith-app/commit/ad5305ac6baf13d024f40d7ecd7ee5ee0c1dbe23))
* **settings:** isolate the preferences modal from the workspace ([5dfd1bb](https://github.com/mycelium-build/datalith-app/commit/5dfd1bb98c44bdc8d7167f0283e2752ea9add1c5))
* **shortcuts:** ctrl+click ([1c1eb84](https://github.com/mycelium-build/datalith-app/commit/1c1eb847129c3e9fa531ff20e93f1572f55c9d77))
* **startup:** restore sessions and open welcome in reading mode ([929a7f6](https://github.com/mycelium-build/datalith-app/commit/929a7f61132addf82d6b02cbac44317dcf98dc7d))
* **startup:** restore workspaces and bundle onboarding docs ([8b5aa62](https://github.com/mycelium-build/datalith-app/commit/8b5aa62c4d7ee1e9085119769f17927762f5f452))
* **themes:** create button in custom list now work, notification if ([98110a1](https://github.com/mycelium-build/datalith-app/commit/98110a1abf22b748e87dd93f7ffaa69c07fb8cb3))
* **themes:** keep hand-edited theme files untouched at launch ([52800a4](https://github.com/mycelium-build/datalith-app/commit/52800a4c3b4d93c04c68e2230a1d97568df0d7eb))
* **ui/editors/markdown:** wikilink clamping flipped correctly positioned ([7b2d89c](https://github.com/mycelium-build/datalith-app/commit/7b2d89c3359c16dcff4261c3b0464665e10a4038))
* **ui/modal:** isolate scrolling from background notes ([4764992](https://github.com/mycelium-build/datalith-app/commit/4764992c417832ba1c4220a2dabf7e635211666e))
* **ui/sidebar:** crash on right click ([1ce6933](https://github.com/mycelium-build/datalith-app/commit/1ce6933f1f56ead341ebb27550e5a5a010f60fcf))
* **ui/sidebar:** not file open and state not stable when action done ([31e270e](https://github.com/mycelium-build/datalith-app/commit/31e270e7c34bf504154a6ef0fc3c05ea727659fe))
* **ui/sidebar:** prevent enter fire in sidebar when renaming ([a8b9331](https://github.com/mycelium-build/datalith-app/commit/a8b9331d1057ff99ca9b85084d30569255d26d57))
* **ui/tabs:** simpler hover hint on button ([bcc71ab](https://github.com/mycelium-build/datalith-app/commit/bcc71ab833710f0af528a04c4f8cca2794c771be))
* **ui/title:** remove macOS traffic light inset when in fullscreen ([1e001df](https://github.com/mycelium-build/datalith-app/commit/1e001df36a8d80618a3c02513fd2602023e2d57b))
* **ui/workspace:** clippy ([b87aea0](https://github.com/mycelium-build/datalith-app/commit/b87aea089af4bcd4620201297d3f1fd59990f60e))
* **ui:** add spacing between empty workspace sections ([71438d1](https://github.com/mycelium-build/datalith-app/commit/71438d183fb8d7333197229bbcb594c1267ed9db))
* **ui:** reload viewer if content change on disk ([ddcca84](https://github.com/mycelium-build/datalith-app/commit/ddcca8404af767cd360f65988565c69d56d38909))
* **ui:** set catalog only on db ready event ([618835c](https://github.com/mycelium-build/datalith-app/commit/618835cdf1e4e8d00d575011e0baab16549bc6c5))
* **ui:** update empty workspace logo and creation shortcuts ([4cc1348](https://github.com/mycelium-build/datalith-app/commit/4cc1348271bfdde821f1415672a7c5332bf6248e))
* **ui:** use a 7x7 pixel-art menu icon ([d2519f0](https://github.com/mycelium-build/datalith-app/commit/d2519f048505c089d8d5ff0130ae2ab46f916f2b))
* **updater:** exclude macOS metadata from test archives ([969a550](https://github.com/mycelium-build/datalith-app/commit/969a550b3b1793aa8d386b332cee3f36c1fe511a))
* **updater:** make update controls visually consistent ([6a8ecc2](https://github.com/mycelium-build/datalith-app/commit/6a8ecc28ea52a33e3993852cb76780fcce3b3369))
* **updater:** repair Windows update test launcher ([36a2601](https://github.com/mycelium-build/datalith-app/commit/36a2601149abc7109b0410cdca5d97746b15d738))
* **updater:** resolve platform-specific clippy warnings ([ec89735](https://github.com/mycelium-build/datalith-app/commit/ec8973534817c4e9603951c777d015f5e6c3e2e7))
* **vault/catalog:** suggest wikilinks give all the necessary info ([af2db05](https://github.com/mycelium-build/datalith-app/commit/af2db05859f1f4df0362105a74f629442b3eeae2))
* **vault/search:** fall back on no fragment, fmt ([cc540ec](https://github.com/mycelium-build/datalith-app/commit/cc540ec11d894e0739ce1a9cd1cb0cffcd6e59e5))
* **vault:** refresh open tabs when reusing a catalog ([bd4cb9b](https://github.com/mycelium-build/datalith-app/commit/bd4cb9bd99844841c86ea5e9b433ff8a391a42dd))
* **viewers/markdown:** bottom frontmatter margin ([5b91236](https://github.com/mycelium-build/datalith-app/commit/5b91236b3ffd9e1f6a0eba92371419ce2041a943))
* **workspace:** persist per-machine vaults and per-tab modes ([ab5a092](https://github.com/mycelium-build/datalith-app/commit/ab5a092c45a8108db36a2cf87c54b4367cc83f63))

## [Unreleased]

## [0.1.0](https://github.com/mycelium-build/datalith-app/releases/tag/v0.1.0) - 2026-08-19

### Added

- add intel mac, arm windows and arm linux release targets
- more eprint instead of dropping error
- use eprint instead of dropping the error
- open link in graph notification
- replace dropping error to notification
- *(benches)* eprint errors
- notification documentation open failed
- help app menu item actually forward to Datalith doc
- bottom border to app menu
- add link to privacy policy and ToS
- use into in UI to convert theme type
- use apply theme preference in setting
- apply theme preference
- convert from WindowAppearance to ThemeMode and inverse
- notification if error on toggling the theme
- *(theme)* system mode and mode parameter
- *(licensing)* add scrollbar to licenses page
- *(licensing)* sync cargo deny and cargo about
- *(licensing)* now check assets use allowed licensing in cargo deny
- *(licensing)* correct description for assets
- *(licensing)* add license compliance pipeline and notices
- *(packaging)* ship PNG icon sizes and StartupWMClass, assert icons in smoke test
- *(packaging)* declare native package deps and add distrobox smoke
- better icons
- package native Linux formats with nFPM
- change parameters icon
- *(design)* notification if failed to open bundled font
- *(design)* short startup faster, dissolve work with any phase
- *(design)* change shading
- *(design)* add depth to arrow and check
- *(design)* settings button in header
- *(design)* gear icon
- *(design)* about item in OS menu
- *(design)* tweak startup timing
- *(design)* short and long startup (for first time)
- *(design)* apply Pixeloid fonts to all MD title
- *(design)* Pixeloid font files
- *(design)* render file name as title
- *(design)* import font
- *(design)* tweak timing strat up
- *(design)* new folder icon
- *(design)* optimized start up
- *(design)* notification when use fallback theme
- *(design)* notification when failed to quick create file
- *(design)* shortcuts to open settings and shortcuts list
- *(design)* light ring pulsing with white, no mid start for falling
- *(design)* smooth falling wave color on inscriptions
- *(design)* tweaking border pulse cycle
- *(design)* flash work in dark theme
- *(design)* new text for empty state MD
- *(design)* tweak folder open and layout icons
- *(design)* skip start up if press any key or click
- *(design)* inscriptions + glow turn to light before flashing user
- *(design)* unify logo from monolith and startup + clearer comments
- *(design)* new logo with correct whiten
- *(design)* glue startup to UI
- *(design)* render the datalith in app
- *(design)* add inscription char
- *(design)* start up animation
- *(design)* add shortcuts and about in settings
- *(design)* new keymaps logic
- *(design)* create with name file ops
- *(design)* quick start when tab empty
- *(design)* use new icons in palette and display message if empty
- *(design)* no node graph render
- *(design)* use Datalith icon in app
- *(design)* new path to app icon
- *(design)* use new Datalith theme as default
- *(design)* new theme Datalith
- *(design)* register file icon
- *(design)* Datalith icon script generator
- *(design)* Datalith logo
- *(design)* assets import new icons
- *(design)* icons
- *(design)* script to generate all icons
- *(design)* app logo in ASCII
- *(design)* pixel art icons
- *(turso-db)* multiple read connection when needed
- *(markdown)* correctly render **text [[link]] text**
- *(graph)* now render even if exceed limit and put a notice to warm
- *(welcome-docs)* always display Datalith Docs to vault list
- *(welcome-docs)* cleaner and more realiable code for 1st start up
- *(turso-db)* opti sync by only sync changed file
- *(clippy)* display bail errors in notification
- *(clippy)* enforce no panic code
- *(clippy)* add clippy to tool chain
- *(graph)* remove default limit and up hard limit
- *(md-preview)* border on table
- *(md-preview)* render table
- *(md-preview)* render MD todo
- *(opti-startup)* batch delete
- *(opti-startup)* DB connection singleton, precise not need to have
- *(opti-startup)* batch upsert, read meta only, filter link in SQL
- *(opti-startup)* add deps rayon and dev deps criterion and rand for
- *(turso-db)* optimistc catalog load
- *(notification)* render
- *(notification)* state and vault DB
- *(notification)* rename
- *(notification)* prebuild
- rename style same as when no rename
- *(turso-db)* only update link concerned by the change when updating
- dont update file tree in side bar when file content change
- *(turso-db)* load in background
- *(turso-db)* now search use catalog paths instead walking the whole
- *(turso-db)* palette now use catalog
- *(turso-db)* reconcile fs events, public DB fn (resolve and
- *(turso-db)* new db sync, links/baclinks resolver
- *(turso-db)* simpler file ops and import/use of it
- *(tuso-db)* links utils with new resolve fn
- *(turso-db)* use new interface to interact with catalog
- *(turso-db)* link utils
- *(turso-db)* catalog strug with public functions
- *(turso-db)* init, reconcile, upsert/remove file, query documents
- *(turso-db)* accept any file extension
- *(turso-db)* new link service with normalize and extract
- *(turso-db)* rename service, now can update files with same link,
- *(turso-db)* graph filter conversion to catalog compatible type
- *(turso-db)* add yaml frontmatter file type capability
- *(graph)* group now use same node style
- *(graph)* different hover styling on outgoing, incoming and both edge
- *(graph)* display node name when zoom in
- *(grap)* hover styling node + border
- *(graph)* hover and border style, custom forces
- *(graph)* viewer
- reload viewer for some viewer type
- add a depedency viewer for optional extra params for viewer
- now when file catalog finish loading
- *(markdown)* use YAML serde in parser, display YAML error in preview
- *(graph)* use Rust serde Deserialize struct to handle parsing
- *(graph)* change link cache to wiki link index, now save edges
- *(graph)* register render
- *(graph)* .graph parser
- *(graph)* editor
- *(graph)* add YAML serde deps
- *(markdown)* render adjacent images on same row
- *(settings)* remove backward compatibility with last folder
- *(live-update)* reload from disk interface and reloader for text,
- *(live-update)* vault catalog handler for event on fs
- *(live-update)* file type utils with capabilities and registered list
- *(live-update)* add deps notify
- *(todo-txt)* use txtodo lib logic to handle update and save
- *(todo-txt)* simplify priority handling
- *(todo-txt)* simplify styling task
- *(todo-txt)* checkbox now a checkbox not a btn
- *(todo-txt)* icon arrow up and down a to x, funnel
- *(todo-txt)* add better icon for sort order, add icon for filter, add
- *(todo-txt)* del task shortcut
- *(todo-txt)* can move from search to add task if no task (and
- *(todo-txt)* shift+enter to create subtask
- *(todo-txt)* press enter to toggle complete
- *(todo-txt)* move around with arrow key
- *(todo-txt)* make expand, check box, priority button and sort order
- *(todo-txt)* search shortcut
- *(todo-txt)* all elements on task focusable
- *(todo-txt)* empty display
- *(todo-txt)* editor
- reorg const
- register todo txt editor
- *(todo-txt)* map todo txt editor
- simplify logic in MD view no need for events queue
- allow dead code on events in md viewer
- move path handle to editor
- remove useless function
- input state in editor
- md viewer
- image viewer
- plain text editor
- md editor
- registry file handler
- viewer struct
- editor struct
- file handler
- simplify md preview logic
- icon for preview and edit mode

### Fixed

- *(release)* remove publish=false so release-plz creates git tags
- udpate Datalith repo link
- todo scrollbar
- scroll in content
- scroll bar in render MD
- app menu on Windows and Linux
- shortcuts on Windows and Linux
- *(ci)* recover SBOM finalization for rc.4
- *(licensing)* pin Datalith license file
- *(licensing)* typo in assets licenses file
- *(release)* correct typing in nfpm yaml
- *(licensing)* document alduin removal in bundled-theme review
- *(ui)* licensing display in about
- *(licensing)* complete release compliance artifacts
- *(licensing)* harden release compliance gates
- *(ci)* wait for release PR branch propagation before verify step
- *(packaging)* regenerate transparent hicolor icons, add 512/1024 sizes
- *(packaging)* use prebuilt icns for macOS so DMG packaging doesn't fail
- *(design)* notification after start up
- merge
- *(design)* make one GPUI bug less visible in Datalith docs
- *(graph)* color alpha parsed correctly
- *(design)* RC icon path
- *(design)* missing trailing space
- *(design)* pen wrong pixel art
- apply Windows application icon
- *(test)* flakky because not retrying receiving the event
- *(markdown)* correctly not convert link in code block
- *(welcome-docs)* clean shortcut and more link
- *(benches)* all file truly uniq and clear code
- *(clippy)* display correctly error message on graph render canvas
- *(clippy)* missing import viewer graph model
- *(clippy)* rest of vault
- *(clippy)* vault search
- *(clippy)* catalog
- *(clippy)* rest of UI
- *(clippy)* rest of viewers
- *(clippy)* forget one thing in viewer graph
- *(clippy)* viewers markdown
- *(clippy)* viewers graph
- *(clippy)* ui themes
- *(clippy)* ui tabs
- *(clippy)* ui sidebar
- *(clippy)* rest of editors
- *(clippy)* use conv to remove clippy in app and document
- *(clippy)* editor todo txt
- *(clippy)* document
- *(clippy)* document todo txt
- *(clippy)* document markdown
- *(clippy)* document graph
- *(clippy)* app folder
- *(clippy)* benches
- *(notification)* only one vault db ready notification
- *(md-preview)* display every styling in one line withou new line
- *(md-preview)* dont edit in code block links
- *(md-preview)* sub list dont have margin in addition
- *(md-preview)* display [not this|but this]
- *(md-preview)* tweak spacing, remove spacing between list item
- *(todo-txt)* now after opening a todotxt file search shortcuts work
- *(notification)* not link but sources, add tests
- *(notification)* in render rename _window to window
- *(turso-db)* not properties when missing include file, escape special
- UI rename not at the right place can have dangling state
- rename first then edit files with old link
- *(turso-db)* remove useless multiple update links when reconcile DB
- *(graph)* limit recursion
- *(markdown)* image max size window
- *(live-update)* hot reload only if external chage
- *(live-update)* dont reload from disk if same content
- render list, bool and text in yaml frontmatter better
- nested block quote in md preview
- block quote md preview
- md preview coding block adding an empty line inside
- *(todo-txt)* hover color on priority
- *(todo-txt)* focus styling on btn priority
- *(todo-txt)* use btn instead of custom div
- *(todo-txt)* sub tree filtered, creation date save
- *(todo-txt)* move cursor to upper task or search when del a task
- *(todo-txt)* border when element focus dont push element around
- upgrade txtodo deps
- display toggle editor/viewer only when can toggle
- link in list for MD viewer
- linux support optional features
- redo text wrap and link now work
- text wrap md preview (in dev)
- text wrapping on preview mode
- pin gpui-components to latest version
- *(sidebar)* restore compatible tree and context menus

### Other

- *(deny)* relax wildcard deps to warn
- Revert "Merge pull request #27 from mycelium-build/release/2026-08-15T09-25-08Z"
- release v0.1.0
- run clippy in CI and fix too_many_lines lint
- *(ci)* bump actions, Rust 1.97.1 and cargo-deny 0.20.2
- wrong capitalisation
- merge shortcut rows
- shortcut display
- update deploy doc
- redeploy website on release
- shortcuts updated
- typo in CONTRIBUTING
- tweak README
- reorder README
- fix link to contributing in PR template
- proper README
- mention how third party notice work in contributing
- contributing
- bug report template
- feature request template
- PR template
- deny warning
- clean up release hotfix
- publish release after final validation
- remove package legal document gate
- apply rustfmt
- *(licensing)* print difference in third party notice if one
- *(licensing)* update third party notices
- *(licensing)* gpui component assets license
- *(licensing)* move themes to asset along side their real license
- *(licensing)* clearer comment in cargo deny
- *(licensing)* update third party notice
- *(licensing)* clearer comment in cargo deny
- *(licensing)* move bundled theme note to a dedicated file
- readme fmt
- correct app description
- comments fmt
- *(licensing)* adopt best-effort release policy
- *(licensing)* resolve ambiguous bundled-theme licenses
- fmt comment
- apply rustfmt
- remove useless test
- *(design)* clarify where come from whiten value in app icon script
- *(vault)* update shortcuts and setting access
- update GPUI and GPUI component
- Merge branch 'main' into feat/design
- update gpui component
- *(vault)* remove H1 since display file name as title and update all
- *(design)* explicit setting page typing
- *(design)* icon path cannot drift
- create_with_name
- apply rustfmt
- package native desktop releases
- fix error no branch on release plz
- *(clippy)* simplify clippy allow for tests
- *(clippy)* add deps conv
- *(clippy)* future todo
- *(clippy)* reorg import in editors
- *(clippy)* more clear allow clippy in app preferences
- *(clippy)* todo to fix
- apply rustfmt
- Merge branch 'main' into fix/md-preview
- *(opti-startup)* benches
- *(opti-startup)* import and use new DB connection method
- *(notification)* plans folder
- todotxt editor
- graph viewer
- DB catalog
- todotxt document
- MD document
- graph document
- *(turso-db)* adr
- *(turso-db)* .datalith convert to a const
- *(turso-db)* nuke old code
- *(turso-db)* optimize rename and apply patch with more precise DB
- *(turso-db)* import and use new catalog functions
- *(turso-db)* remove now useless properties form MD
- *(turso-db)* add pollster and turso deps
- mark graph as done in todo
- *(graph)* explain why no live update
- *(graph)* move arrow to edge and rename orphan
- *(graph)* clearer
- *(graph)* tweak render cooling
- *(graph)* tweak render values
- *(graph)* Barnes-Hut ADR
- *(graph)* format
- update todo
- gpui and gpui components skills
- *(settings)* move config to settings, classify light and dark
- *(markdown)* move all parser logic to document folder and only
- *(tabs)* split tab logic and render
- *(todo-txt)* split UI and logic
- main code into app folder
- move themes to ui
- move const in dedicated files
- code base
- explain why refresh_item_sizes in todo txt editor
- *(live-update)* note about full reload in todo txt view when reload
- *(live-update)* use new file types utils and vault catalog
- separate frontmatter logic and md rendering
- *(todo-txt)* remove duplicated logic into a fn
- todo update
- update cargo deps
- add txtodo and time deps
- todo
- move editor/viewer global logic to their folder
- remove useless code
- use new file handler with new viewer/editor struct
- md preview wrap line, p, render list and flush inline
- format
- todo add base view cards
- todo
- Initial commit
# Changelog

All notable changes to Datalith will be documented in this file.
