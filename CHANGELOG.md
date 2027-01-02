# Changelog

## [0.14.0](https://github.com/OGKevin/cadmus/compare/v0.13.0...v0.14.0) (2027-01-02)


### ⚠ BREAKING CHANGES

* **dictionary:** manage dictionaries through the Companion API ([#1343](https://github.com/OGKevin/cadmus/issues/1343))
* contributors need Bun instead of npm; run bun install in the root and in website/.
* **docs:** `cadmuscli docs --mdbook-only` is now `--epub-only`, and `cadmus-translate` and `cadmus-docs-mdbook` are gone.

### Features

* **companion:** make the Logs page more compact ([#1349](https://github.com/OGKevin/cadmus/issues/1349)) ([f327d37](https://github.com/OGKevin/cadmus/commit/f327d37e18485fa9a5bfa3f91831f8b8da37cb30))
* **dictionary:** buy, restore and update paid dictionaries ([#1366](https://github.com/OGKevin/cadmus/issues/1366)) ([a75c1b0](https://github.com/OGKevin/cadmus/commit/a75c1b041c0f1dbbbeb1a78b610481c98da7841f))
* **dictionary:** list paid reader.dict dictionaries ([#1365](https://github.com/OGKevin/cadmus/issues/1365)) ([3194aa0](https://github.com/OGKevin/cadmus/commit/3194aa0a482e2fc7fa7fdbbb9d09f940538d0d8a))
* **dictionary:** look words up and add dictionaries in Companion ([#1364](https://github.com/OGKevin/cadmus/issues/1364)) ([0f80499](https://github.com/OGKevin/cadmus/commit/0f80499b40892729a0bcf43db4d1125416bf8f93))
* **dictionary:** manage dictionaries through the Companion API ([#1343](https://github.com/OGKevin/cadmus/issues/1343)) ([cd76abe](https://github.com/OGKevin/cadmus/commit/cd76abe86802288cd4407b68d5bb278d9de1bb55))
* **docs:** replace mdBook with a Fumadocs site ([#1332](https://github.com/OGKevin/cadmus/issues/1332)) ([7c652ba](https://github.com/OGKevin/cadmus/commit/7c652bab8a8a4ff335cb3d08e510c7d83c6885ee))
* **i18n:** make library and page labels translatable ([#1339](https://github.com/OGKevin/cadmus/issues/1339)) ([28735a6](https://github.com/OGKevin/cadmus/commit/28735a68e1d2b099838632dbbd3d88e323092039))
* **website:** add device demo and one shared top bar ([#1340](https://github.com/OGKevin/cadmus/issues/1340)) ([bbe924a](https://github.com/OGKevin/cadmus/commit/bbe924af37e94e6d6f004f9862b34062392902d4))
* **website:** add the Dictionaries page to Companion ([#1363](https://github.com/OGKevin/cadmus/issues/1363)) ([3d9ff05](https://github.com/OGKevin/cadmus/commit/3d9ff05469f012a6a89ad5d7a2b6ae6096ffb6cd))
* **website:** buy and restore dictionaries in Companion ([#1367](https://github.com/OGKevin/cadmus/issues/1367)) ([34f24a9](https://github.com/OGKevin/cadmus/commit/34f24a98f1bb254cbd0e7e270971335eebdaf2ed))


### Bug Fixes

* **core:** sort series volumes numerically ([#1326](https://github.com/OGKevin/cadmus/issues/1326)) ([9949e7e](https://github.com/OGKevin/cadmus/commit/9949e7e7e92e7b6bfefd9a71300217a752c4d3af))
* **dictionary:** install archives over 512 MiB ([#1376](https://github.com/OGKevin/cadmus/issues/1376)) ([0069360](https://github.com/OGKevin/cadmus/commit/00693607375e8f88c6e235e05e22ecf4e786d00c))
* **html:** place lines with several images correctly ([#1333](https://github.com/OGKevin/cadmus/issues/1333)) ([e6fc020](https://github.com/OGKevin/cadmus/commit/e6fc020d8d200b556680344f2ed962b0c4d0c436))
* **http:** return a response that asks for a long wait ([#1361](https://github.com/OGKevin/cadmus/issues/1361)) ([1a3a239](https://github.com/OGKevin/cadmus/commit/1a3a23947aafb6d1594701d56fbe0b627a362f5d))
* **http:** stop a cancelled download at once ([#1362](https://github.com/OGKevin/cadmus/issues/1362)) ([2e871a4](https://github.com/OGKevin/cadmus/commit/2e871a4551a51dc884aa7db7cb4ac39b1388b9c7))
* **kobo:** keep MTK devices awake on external power ([#1330](https://github.com/OGKevin/cadmus/issues/1330)) ([3742d04](https://github.com/OGKevin/cadmus/commit/3742d042f97fc134335891d2f2634f230dad0eb5))
* **library:** roll back a failed re-rank at once ([#1370](https://github.com/OGKevin/cadmus/issues/1370)) ([494a979](https://github.com/OGKevin/cadmus/commit/494a97911d2293cbcf4f12e7c3cc362bfed638ab))
* **website:** keep the Logs page still while pages load ([#1378](https://github.com/OGKevin/cadmus/issues/1378)) ([b71806a](https://github.com/OGKevin/cadmus/commit/b71806a297a8e63dfcaef2b737626270114dca8a))
* **website:** retry a guide diagram when Chromium times out ([#1375](https://github.com/OGKevin/cadmus/issues/1375)) ([6277bf8](https://github.com/OGKevin/cadmus/commit/6277bf84056bef73152e0018c051f74593d2e4ff))


### Build System

* move JS tooling to Bun, Biome and oxlint ([#1337](https://github.com/OGKevin/cadmus/issues/1337)) ([70a5e9d](https://github.com/OGKevin/cadmus/commit/70a5e9d14db3cd41effc6234991c193d645829fe))

## [0.13.0](https://github.com/OGKevin/cadmus/compare/v0.12.0...v0.13.0) (2026-12-21)

### ⚠ BREAKING CHANGES

- **ui:** The main menu's Rotate, Gyroscope, and Button Scheme submenus are gone; they are merged into one Rotation submenu. Button Scheme moved inside the Rotation submenu as "Buttons". The Gyroscope options are renamed: "Portrait" is now "Auto Portrait", "Landscape" is "Auto Landscape", and "Ignore" is replaced by picking a fixed angle, which now locks rotation for gyroscope devices.

### Features

- **api:** add the backend API layer ([#1174](https://github.com/OGKevin/cadmus/issues/1174)) ([f4f7658](https://github.com/OGKevin/cadmus/commit/f4f7658e31242a34892568e45ef85da9f8965554))
- **api:** resolve Build statuses per Pull request ([c842a3b](https://github.com/OGKevin/cadmus/commit/c842a3bd55dd55fc6d55071ca0256ed694ded433))
- **build-deps:** generate FFI bindings with bindgen ([#1278](https://github.com/OGKevin/cadmus/issues/1278)) ([2a8e610](https://github.com/OGKevin/cadmus/commit/2a8e6108a3eccf7660d1ef995c99cf57b29f67c7))
- **companion:** add OTA page ([#1256](https://github.com/OGKevin/cadmus/issues/1256)) ([c842a3b](https://github.com/OGKevin/cadmus/commit/c842a3bd55dd55fc6d55071ca0256ed694ded433))
- **companion:** add the Logs page ([#1250](https://github.com/OGKevin/cadmus/issues/1250)) ([909718d](https://github.com/OGKevin/cadmus/commit/909718df6d8186173b6eb89303f689779cebbdac))
- **core:** add Sleep inhibit for test top menu ([#1125](https://github.com/OGKevin/cadmus/issues/1125)) ([3c18fd2](https://github.com/OGKevin/cadmus/commit/3c18fd25ccb945478842e1b8b9198112bafc7ddd))
- **core:** show third-party versions on System Info ([#1129](https://github.com/OGKevin/cadmus/issues/1129)) ([7ce9bad](https://github.com/OGKevin/cadmus/commit/7ce9badd180cc38832ea9dd121ef05f741916af5))
- **core:** Unix signals for quit and restart ([#1119](https://github.com/OGKevin/cadmus/issues/1119)) ([acf39b8](https://github.com/OGKevin/cadmus/commit/acf39b8c7969b1ab525567d3997df222cbf210fa))
- **dictionary:** store the index in its own database ([3f6a950](https://github.com/OGKevin/cadmus/commit/3f6a9504522631aa8015a19655a7d7930f85215f))
- **encryption:** add device-bound encryption module ([#1321](https://github.com/OGKevin/cadmus/issues/1321)) ([3e2ddd2](https://github.com/OGKevin/cadmus/commit/3e2ddd232f6036d06b895c7ee11788660ee02e03))
- **epub:** prefer the nav table of contents ([#1073](https://github.com/OGKevin/cadmus/issues/1073)) ([d052bd0](https://github.com/OGKevin/cadmus/commit/d052bd045a69a45cc0744b3fc260a61646992b17))
- **fonts:** support variable fonts and OpenType Collections ([#1259](https://github.com/OGKevin/cadmus/issues/1259)) ([4b08467](https://github.com/OGKevin/cadmus/commit/4b08467e36f5bdb08696b5acc5981dd434a802d4))
- **HTML:** replace manual XmlParser with xml5ever ([#599](https://github.com/OGKevin/cadmus/issues/599)) ([3a66835](https://github.com/OGKevin/cadmus/commit/3a668353be70525e2cfab866db996823bf740611))
- **importer:** import ComicInfo.xml metadata ([#1134](https://github.com/OGKevin/cadmus/issues/1134)) ([ee39593](https://github.com/OGKevin/cadmus/commit/ee39593769330a7e32f962e4ea2f3364e27a0aa4)), closes [#824](https://github.com/OGKevin/cadmus/issues/824)
- **input:** Hotplug all input devices ([#1140](https://github.com/OGKevin/cadmus/issues/1140)) ([6c9a6f0](https://github.com/OGKevin/cadmus/commit/6c9a6f0c31d10460d9b5890a1f12d621755b79f9))
- **kobo:** record deep-idle wake sources ([#1183](https://github.com/OGKevin/cadmus/issues/1183)) ([84a5457](https://github.com/OGKevin/cadmus/commit/84a5457c9b6df38cf3c312feaa6f13ffd0b60a82))
- **mdns:** advertise Cadmus on the LAN at boot ([#1109](https://github.com/OGKevin/cadmus/issues/1109)) ([5add8da](https://github.com/OGKevin/cadmus/commit/5add8daeffd115807a6de8d0938b5d451648906b))
- **ota:** install xz-compressed OTA updates ([#1226](https://github.com/OGKevin/cadmus/issues/1226)) ([cf7b069](https://github.com/OGKevin/cadmus/commit/cf7b069a8176e34a01789498e15efaf80f85fbd9))
- **runtime:** name Tokio threads cadmus-rt ([#1083](https://github.com/OGKevin/cadmus/issues/1083)) ([fbdecb4](https://github.com/OGKevin/cadmus/commit/fbdecb4efd475c205a5731e86a9fa23d70e1691b))
- **settings:** expose import metadata-kinds in UI ([#1132](https://github.com/OGKevin/cadmus/issues/1132)) ([980192a](https://github.com/OGKevin/cadmus/commit/980192a4ef9029df5f6e3abdf4ea19a1a76938d5))
- **sketch:** add eraser, undo, and redo ([#1177](https://github.com/OGKevin/cadmus/issues/1177)) ([dbb6187](https://github.com/OGKevin/cadmus/commit/dbb6187cdc7224a9bd4adf7e17f7878a9aec5698))
- **web:** add the companion site and API explorer ([#1223](https://github.com/OGKevin/cadmus/issues/1223)) ([6ed4ec9](https://github.com/OGKevin/cadmus/commit/6ed4ec98ffd3273f37d301789c4dd52feb74ddb6))

### Bug Fixes

- **companion:** OTA page loading, layout and short commits ([c842a3b](https://github.com/OGKevin/cadmus/commit/c842a3bd55dd55fc6d55071ca0256ed694ded433))
- **core:** drop panics added by the FFI bindings cutover ([#1320](https://github.com/OGKevin/cadmus/issues/1320)) ([7238eb6](https://github.com/OGKevin/cadmus/commit/7238eb66089bc2ad84237890be9827dbb3633afd))
- **deps:** update rust crate getrandom to 0.4.4 ([#1298](https://github.com/OGKevin/cadmus/issues/1298)) ([a04b4d4](https://github.com/OGKevin/cadmus/commit/a04b4d4075101e3d5e5b122e3090bba007312713))
- **deps:** update rust crate nix to 0.32.0 ([#1302](https://github.com/OGKevin/cadmus/issues/1302)) ([7cf5c7b](https://github.com/OGKevin/cadmus/commit/7cf5c7bd2d312ef4e9ce889625986244d971a0d9))
- **deps:** update rust crate zip to v9 [security] ([#1101](https://github.com/OGKevin/cadmus/issues/1101)) ([339c230](https://github.com/OGKevin/cadmus/commit/339c230669b765be95e6b6b850320761ef37b64c))
- **deps:** update rust non-major dependencies ([#1284](https://github.com/OGKevin/cadmus/issues/1284)) ([121da18](https://github.com/OGKevin/cadmus/commit/121da18506cf0d43d99f90c2826bd002eb184bdb))
- **docs:** serve locale API and Storybook from one shared tree ([#1227](https://github.com/OGKevin/cadmus/issues/1227)) ([8f8b2a9](https://github.com/OGKevin/cadmus/commit/8f8b2a9fd4bf6e8565d1c77fb97bcea38d8dbf1c))
- **html:** keep punctuation attached after hyphenation ([#1145](https://github.com/OGKevin/cadmus/issues/1145)) ([2a586e7](https://github.com/OGKevin/cadmus/commit/2a586e7160be2ae64d2e7ff883052f1e81484e99))
- **import:** re-extract metadata on forced import ([#1133](https://github.com/OGKevin/cadmus/issues/1133)) ([c1e11a4](https://github.com/OGKevin/cadmus/commit/c1e11a42bc66d24d1c2aa32b124d71501a72171d)), closes [#824](https://github.com/OGKevin/cadmus/issues/824)
- **input:** remap touch dims after rotation ([#1108](https://github.com/OGKevin/cadmus/issues/1108)) ([9bed877](https://github.com/OGKevin/cadmus/commit/9bed877f63f61311ad423ff4c1306eadcfa88273))
- **kobo:** recover rotation after a kx122 interrupt latch ([#1266](https://github.com/OGKevin/cadmus/issues/1266)) ([67998a0](https://github.com/OGKevin/cadmus/commit/67998a0595a82911a86b97637461b6adbfb784ad))
- **logging:** scope logging.level to Cadmus crates ([#1225](https://github.com/OGKevin/cadmus/issues/1225)) ([a33e042](https://github.com/OGKevin/cadmus/commit/a33e0420f3857e0d4df0930bbb704c95b84df6d2))
- **ota:** check free space with real sizes ([#1228](https://github.com/OGKevin/cadmus/issues/1228)) ([49c36da](https://github.com/OGKevin/cadmus/commit/49c36dae64e83a4de991a08abc526afb81ccdf21))
- **ota:** close the view when cancel lands during wifi acquire ([#1079](https://github.com/OGKevin/cadmus/issues/1079)) ([847fb24](https://github.com/OGKevin/cadmus/commit/847fb24a41b38e6c030a34b524a89c37b16826c3))
- **ota:** log why no PR workflow run qualifies ([#1234](https://github.com/OGKevin/cadmus/issues/1234)) ([ea1b51e](https://github.com/OGKevin/cadmus/commit/ea1b51efd57b602f729e6fe136fb7e0016e38f89))
- **RTC:** handle rtc scheduling limits ([#1254](https://github.com/OGKevin/cadmus/issues/1254)) ([695a9c8](https://github.com/OGKevin/cadmus/commit/695a9c85b4aef0f447635db8edcf3197efe5d3e8))
- **rtc:** log the no-IRQ trace once per idle period ([#1255](https://github.com/OGKevin/cadmus/issues/1255)) ([8ded635](https://github.com/OGKevin/cadmus/commit/8ded635f80c2058916ddc3c0916ccc34ea95c634))
- **sd card:** right storage path ([#1151](https://github.com/OGKevin/cadmus/issues/1151)) ([18cb4a7](https://github.com/OGKevin/cadmus/commit/18cb4a723dbfc66c160ef4919d28b21ea328e23e))
- **storybook:** inject Next 16 parentRenderTree ([#1112](https://github.com/OGKevin/cadmus/issues/1112)) ([5e0bd62](https://github.com/OGKevin/cadmus/commit/5e0bd62d1661d9f1b09e333dcdd306a64f93e7b1))
- **suspend:** cap deep-idle retries and fall back to classic ([#1203](https://github.com/OGKevin/cadmus/issues/1203)) ([43f184e](https://github.com/OGKevin/cadmus/commit/43f184e4bf047b3dc8c5e9f378562e46fa8a45c9))
- **suspend:** release kernel wake lock during suspend cycles ([#1219](https://github.com/OGKevin/cadmus/issues/1219)) ([8b025dd](https://github.com/OGKevin/cadmus/commit/8b025dd78472dc1d7b4fae14bf13aa54606e0a85))
- **suspend:** run a deferred Auto Suspend on Sleep release ([#1248](https://github.com/OGKevin/cadmus/issues/1248)) ([f67aba7](https://github.com/OGKevin/cadmus/commit/f67aba748ba78b05c4fa11b7613a6e4b3d42dd34))
- **sysinfo:** show available memory and idle-adjusted load ([#1277](https://github.com/OGKevin/cadmus/issues/1277)) ([0d0f2f4](https://github.com/OGKevin/cadmus/commit/0d0f2f4256536cbbe05f7a1470564967d85c25fc))
- **thirdparty:** pin html5ever submodule to cadmus branch ([#1143](https://github.com/OGKevin/cadmus/issues/1143)) ([d24fe49](https://github.com/OGKevin/cadmus/commit/d24fe49f8593b5e252af3f467db879c2741f973f))
- **usb-share:** exit directly when the host unplugs ([#1249](https://github.com/OGKevin/cadmus/issues/1249)) ([6b0a616](https://github.com/OGKevin/cadmus/commit/6b0a616cbd7d13a5236e136bfa95afc212783bec)), closes [#1215](https://github.com/OGKevin/cadmus/issues/1215)
- **web:** show the API explorer playground only on a device ([#1281](https://github.com/OGKevin/cadmus/issues/1281)) ([6180e73](https://github.com/OGKevin/cadmus/commit/6180e737bf39e74b66d5d4c92259d0044411faa8))
- **wifi:** go online on dhcpcd lease events ([#1237](https://github.com/OGKevin/cadmus/issues/1237)) ([50d4a27](https://github.com/OGKevin/cadmus/commit/50d4a273a3b3247cd297ad898334feba10e6d228))

### Performance Improvements

- **dictionary:** batch index inserts into multi-row statements ([#1205](https://github.com/OGKevin/cadmus/issues/1205)) ([26ec5f1](https://github.com/OGKevin/cadmus/commit/26ec5f1a06df75b413eb433a47c5c577a64c4cc8))
- **startup:** start up is now faster for users with indexed dictionaries ([3f6a950](https://github.com/OGKevin/cadmus/commit/3f6a9504522631aa8015a19655a7d7930f85215f))

### Code Refactoring

- **ui:** unify orientation settings into one Rotation submenu ([#1185](https://github.com/OGKevin/cadmus/issues/1185)) ([df2692f](https://github.com/OGKevin/cadmus/commit/df2692f57c46e2942d3118a72912452853358a66))

## [0.12.0](https://github.com/OGKevin/cadmus/compare/v0.11.0...v0.12.0) (2026-10-05)

### ⚠ BREAKING CHANGES

- **settings:** Power settings moved out of General into a new Power category; UI category layout changed.
- **all:** The pen setting's unit has been changed to `mm` instead of pixels. It should be auto migrated, but keep an eye out in case things go wrong.

### Features

- **app:** main-loop soft-suspend lease + TRACE ([#845](https://github.com/OGKevin/cadmus/issues/845)) ([dbd5165](https://github.com/OGKevin/cadmus/commit/dbd5165162dab895498d60bbd23724ae2d737e3d))
- **async:** migrate Cadmus onto one Tokio runtime ([#1019](https://github.com/OGKevin/cadmus/issues/1019)) ([4940ee3](https://github.com/OGKevin/cadmus/commit/4940ee3c32e1fc3047728c2e1ae96b95c3aee854))
- **core:** add fl_or! for runtime Fluent lookup ([2cb6509](https://github.com/OGKevin/cadmus/commit/2cb6509f62e4c2a31a08006a7f489003d594050f))
- **core:** show dictionary names in the dictionaries settings ([90533b7](https://github.com/OGKevin/cadmus/commit/90533b767d6b58ccbd454d2a107bfb10e523e64e)), closes [#1017](https://github.com/OGKevin/cadmus/issues/1017)
- **device:** add DeviceLeds and Kobo LED control ([#803](https://github.com/OGKevin/cadmus/issues/803)) ([06ad0d5](https://github.com/OGKevin/cadmus/commit/06ad0d51460e3664febf07dec20a0ec652be1b59))
- **dictionary:** show names in the settings editor ([#1061](https://github.com/OGKevin/cadmus/issues/1061)) ([90533b7](https://github.com/OGKevin/cadmus/commit/90533b767d6b58ccbd454d2a107bfb10e523e64e))
- **fonts:** ship NV Disleksio ([#1003](https://github.com/OGKevin/cadmus/issues/1003)) ([647e2a5](https://github.com/OGKevin/cadmus/commit/647e2a5797ff52580f24f9bedf00c507e39b0af8))
- **fonts:** ship NV fonts and make Libron default ([#700](https://github.com/OGKevin/cadmus/issues/700)) ([aaf4b9b](https://github.com/OGKevin/cadmus/commit/aaf4b9bce2dbe854c405b4e384e7479062759734))
- **Frontlight:** increment, decrement buttons for finegrain control ([#706](https://github.com/OGKevin/cadmus/issues/706)) ([6cc65b5](https://github.com/OGKevin/cadmus/commit/6cc65b5ba99c841085b958b6ef066d4af7287ce0))
- **http:** add in-memory downloads with whole-file-first chunked fallback ([4940ee3](https://github.com/OGKevin/cadmus/commit/4940ee3c32e1fc3047728c2e1ae96b95c3aee854))
- **i18n:** add fl_or! for runtime Fluent lookup ([#1059](https://github.com/OGKevin/cadmus/issues/1059)) ([2cb6509](https://github.com/OGKevin/cadmus/commit/2cb6509f62e4c2a31a08006a7f489003d594050f))
- **inhibitor:** add Full kind implementation to block exit ([#930](https://github.com/OGKevin/cadmus/issues/930)) ([d029cc5](https://github.com/OGKevin/cadmus/commit/d029cc54f3fcdede931767cdf04deb47db85a9a6))
- **inhibitor:** route SoftSuspend through Inhibitor ([#925](https://github.com/OGKevin/cadmus/issues/925)) ([ed7cdb4](https://github.com/OGKevin/cadmus/commit/ed7cdb41b3f0a6bdd75d40a6512814ac311232f1))
- **intermissions:** add global fill-color setting ([#895](https://github.com/OGKevin/cadmus/issues/895)) ([2492209](https://github.com/OGKevin/cadmus/commit/249220953f744aed6209109a55100f99941667ad)), closes [#484](https://github.com/OGKevin/cadmus/issues/484)
- **keyboard:** add terminal keyboard layout ([#724](https://github.com/OGKevin/cadmus/issues/724)) ([97f6042](https://github.com/OGKevin/cadmus/commit/97f6042c1c51c6ae2dc58eec1a9093c6813375f5))
- **kobo:** detect model from device tree and version file ([#1055](https://github.com/OGKevin/cadmus/issues/1055)) ([fc3381e](https://github.com/OGKevin/cadmus/commit/fc3381e9862e953a8c3b288f4e045b6c2b7510d6))
- **kobo:** switch between main and test installs ([#771](https://github.com/OGKevin/cadmus/issues/771)) ([5c2ce9e](https://github.com/OGKevin/cadmus/commit/5c2ce9e41429f2f8dfb6406e573e29daf8e0d668))
- **library:** add BookStatus lifecycle column ([#867](https://github.com/OGKevin/cadmus/issues/867)) ([eb32b98](https://github.com/OGKevin/cadmus/commit/eb32b98490f5cdad149b57ba57d5d22f3ac81aad))
- **ota:** cancel in-progress downloads ([#900](https://github.com/OGKevin/cadmus/issues/900)) ([db5e20c](https://github.com/OGKevin/cadmus/commit/db5e20c9d6481237d23e90408eed22e469919f83))
- **ota:** deploy KoboRoot via atomic rename ([09e23a0](https://github.com/OGKevin/cadmus/commit/09e23a098fd5b1f80a461301ebf9f56b5474f1fd))
- **power:** add SoftSuspendSession and wake_lock ([#810](https://github.com/OGKevin/cadmus/issues/810)) ([61eabe6](https://github.com/OGKevin/cadmus/commit/61eabe693809f2fb83b034374b9dde100ea6c113))
- **power:** deep idle via soft-suspend mem ([#835](https://github.com/OGKevin/cadmus/issues/835)) ([c0e981a](https://github.com/OGKevin/cadmus/commit/c0e981a8be5c9af3f73549ed42711f50bbb3bce5))
- **runtime:** drive Cadmus from one capped Tokio runtime with owned Jobs ([4940ee3](https://github.com/OGKevin/cadmus/commit/4940ee3c32e1fc3047728c2e1ae96b95c3aee854))
- **settings:** add AutosleepMode under Power ([#842](https://github.com/OGKevin/cadmus/issues/842)) ([9e7c373](https://github.com/OGKevin/cadmus/commit/9e7c37380e1c63597d853e5d8821f8a0910ceebe))
- **settings:** expose default font family in the settings editor ([#891](https://github.com/OGKevin/cadmus/issues/891)) ([ede7b43](https://github.com/OGKevin/cadmus/commit/ede7b435276deb4848808c96a19f0dc901612831))
- **settings:** make NTP server configurable ([#766](https://github.com/OGKevin/cadmus/issues/766)) ([b4012ce](https://github.com/OGKevin/cadmus/commit/b4012ce3a5b1fed2ca324e8d6b8ec443f5a9332a))
- **soft-suspend:** lease hub messages for in-flight input ([#848](https://github.com/OGKevin/cadmus/issues/848)) ([afab447](https://github.com/OGKevin/cadmus/commit/afab447938b837e9888a5fd079aecbb7af786900))
- **soft-suspend:** wire wifi and task holders ([#852](https://github.com/OGKevin/cadmus/issues/852)) ([1753f9a](https://github.com/OGKevin/cadmus/commit/1753f9ad556a3b89f835e0396812e8939de3dd63))
- **stats:** add reading event tracking ([#905](https://github.com/OGKevin/cadmus/issues/905)) ([ca4b321](https://github.com/OGKevin/cadmus/commit/ca4b32173ed8e5398ffd101645f4ab85502bf0bd))
- **System Info:** display enabled Cargo features ([#662](https://github.com/OGKevin/cadmus/issues/662)) ([e5c438a](https://github.com/OGKevin/cadmus/commit/e5c438a3c84b57d1721172184e78db53d43fc5e6))
- **website:** add Planning card to home page ([#641](https://github.com/OGKevin/cadmus/issues/641)) ([e95635a](https://github.com/OGKevin/cadmus/commit/e95635a538c4af481a421e3dc8b9949d8b9a9833))
- **website:** add translation support ([#647](https://github.com/OGKevin/cadmus/issues/647)) ([621d669](https://github.com/OGKevin/cadmus/commit/621d669b0518fc5e1400daa3b9ac19aad0521e26))
- **website:** migrate to Next.js + Kumo ([#626](https://github.com/OGKevin/cadmus/issues/626)) ([694f630](https://github.com/OGKevin/cadmus/commit/694f630e28fb70d47b328dc0aa93fec4c3f20cfe))
- **wifi:** add modes, named leases, and idle auto-disable ([#784](https://github.com/OGKevin/cadmus/issues/784)) ([3a9a1d9](https://github.com/OGKevin/cadmus/commit/3a9a1d9855d04589ad168677ae1516e52a72fe00))
- **wifi:** migrate network consumers onto leases ([#786](https://github.com/OGKevin/cadmus/issues/786)) ([0be4f76](https://github.com/OGKevin/cadmus/commit/0be4f76bc0641a4472815097ad95e87c83706853))
- **wifi:** query IP/ESSID via dhcpcd-dbus ([#763](https://github.com/OGKevin/cadmus/issues/763)) ([6ea5901](https://github.com/OGKevin/cadmus/commit/6ea590142e2371d2b13e6599f31c0f85da10d14e))

### Bug Fixes

- **Auto Frontlight:** use absolute solar event times ([#701](https://github.com/OGKevin/cadmus/issues/701)) ([de18ba9](https://github.com/OGKevin/cadmus/commit/de18ba9ebe3da0ab97860fc7055fb872fb33329a))
- **build-deps:** kobo getentropy for mupdf 1.28.5 ([#1026](https://github.com/OGKevin/cadmus/issues/1026)) ([8c61544](https://github.com/OGKevin/cadmus/commit/8c615443518bb5e5aa22b863b0a8b6c5ec90e3da))
- **build-deps:** patch harfbuzz 14.5.0 for the kobo gcc 4.9 toolchain ([#1030](https://github.com/OGKevin/cadmus/issues/1030)) ([15fe0dd](https://github.com/OGKevin/cadmus/commit/15fe0dd4e3e6a9371a1c184a45f9b2d3ea3e99c4))
- **cadmus:** route shutdown drain events through AppDevice handling ([4940ee3](https://github.com/OGKevin/cadmus/commit/4940ee3c32e1fc3047728c2e1ae96b95c3aee854))
- **db:** verify WAL checkpoint completion before backup copy ([90a1bae](https://github.com/OGKevin/cadmus/commit/90a1bae6608c489da7d7cacf31940903c3bcd096))
- **deps:** update rust crate syn to v3 ([#800](https://github.com/OGKevin/cadmus/issues/800)) ([d8d8bfc](https://github.com/OGKevin/cadmus/commit/d8d8bfcf4394eff1be4c48a1e2b37467ca1ead17))
- **dictionary:** backfill fingerprints and stamp only matching files ([4940ee3](https://github.com/OGKevin/cadmus/commit/4940ee3c32e1fc3047728c2e1ae96b95c3aee854))
- **dictionary:** honour cancellation when purging stale dictionary indexes ([4940ee3](https://github.com/OGKevin/cadmus/commit/4940ee3c32e1fc3047728c2e1ae96b95c3aee854))
- **dict:** stage install then trust registry ([#994](https://github.com/OGKevin/cadmus/issues/994)) ([bb461cc](https://github.com/OGKevin/cadmus/commit/bb461cca545b492486775d9f0197e04a7fd83996))
- **emulator:** migrate to SDL3 and Linux graphics deps ([#863](https://github.com/OGKevin/cadmus/issues/863)) ([9884029](https://github.com/OGKevin/cadmus/commit/9884029e82fa6a525a4161bbf421fc06f74fdebb)), closes [#855](https://github.com/OGKevin/cadmus/issues/855)
- **gesture:** ignore tap when hold timestamps disagree across paths ([4940ee3](https://github.com/OGKevin/cadmus/commit/4940ee3c32e1fc3047728c2e1ae96b95c3aee854))
- **home:** relayout navigation bar and shelf together after resize ([4940ee3](https://github.com/OGKevin/cadmus/commit/4940ee3c32e1fc3047728c2e1ae96b95c3aee854))
- **html:** keep start_command_index in sync after page split ([#996](https://github.com/OGKevin/cadmus/issues/996)) ([38edee8](https://github.com/OGKevin/cadmus/commit/38edee81e80e5aeb3c85647db32c5a08f916d4b2))
- **HTML:** promote inline elements with block descendants to blocks ([#588](https://github.com/OGKevin/cadmus/issues/588)) ([14f96ad](https://github.com/OGKevin/cadmus/commit/14f96ad35c9cbf6bb48b785b16c145635aa3dac5))
- **kobo:** hold a startup lease ([#1049](https://github.com/OGKevin/cadmus/issues/1049)) ([4986b4e](https://github.com/OGKevin/cadmus/commit/4986b4ec682aec39eac29cfaa9253ef0ff1a3d9e))
- **library:** announce import only when it completes ([#979](https://github.com/OGKevin/cadmus/issues/979)) ([119f3cb](https://github.com/OGKevin/cadmus/commit/119f3cba86e392bd61117a7df18eaa5bf7d85bd8))
- **library:** exclude empty file_path from shelf queries ([29261f1](https://github.com/OGKevin/cadmus/commit/29261f14ec6fb8d01eae432432fd0d33a98da3f4))
- **library:** flush import scan in one transaction ([#969](https://github.com/OGKevin/cadmus/issues/969)) ([4fd7510](https://github.com/OGKevin/cadmus/commit/4fd7510c1004aa0e2f220f4c858799a52a87ecc6))
- **library:** purge books and thumbs atomically ([#953](https://github.com/OGKevin/cadmus/issues/953)) ([a6d0131](https://github.com/OGKevin/cadmus/commit/a6d0131c2d0fa240c3dbffbe0b92e795404ec85a))
- **metadata:** don't panic when file is an empty path ([#1066](https://github.com/OGKevin/cadmus/issues/1066)) ([29261f1](https://github.com/OGKevin/cadmus/commit/29261f14ec6fb8d01eae432432fd0d33a98da3f4))
- **ota:** skip cancelled PR Cargo runs ([#789](https://github.com/OGKevin/cadmus/issues/789)) ([da6768d](https://github.com/OGKevin/cadmus/commit/da6768d62de9d9d86c087eb6cdffe4c89480e945))
- **rtc:** clear alarms and release FDs on exit ([#896](https://github.com/OGKevin/cadmus/issues/896)) ([48008f6](https://github.com/OGKevin/cadmus/commit/48008f605db32114bc73526a5798f6da4328388e)), closes [#361](https://github.com/OGKevin/cadmus/issues/361)
- **settings:** fall back to older manifest entries ([29261f1](https://github.com/OGKevin/cadmus/commit/29261f14ec6fb8d01eae432432fd0d33a98da3f4))
- **soft-suspend:** no-op when sysfs is unusable ([#882](https://github.com/OGKevin/cadmus/issues/882)) ([ab786b3](https://github.com/OGKevin/cadmus/commit/ab786b3ec9ac32419329e07dfb5117d2c098efd8)), closes [#361](https://github.com/OGKevin/cadmus/issues/361)
- **tasks:** reject restarting a finished unreaped task ([4940ee3](https://github.com/OGKevin/cadmus/commit/4940ee3c32e1fc3047728c2e1ae96b95c3aee854))
- **time:** apply system and RTC clocks together ([#984](https://github.com/OGKevin/cadmus/issues/984)) ([7e47503](https://github.com/OGKevin/cadmus/commit/7e47503fb3a34ad91c412c6e421764defaa5798e))
- **website:** apply dark theme on first locale redirect ([#992](https://github.com/OGKevin/cadmus/issues/992)) ([b2fd296](https://github.com/OGKevin/cadmus/commit/b2fd296e308729ec5e8b2d106ffcdfb31a822d22))
- **wifi:** keep Auto radio intent while a session lease is held ([4940ee3](https://github.com/OGKevin/cadmus/commit/4940ee3c32e1fc3047728c2e1ae96b95c3aee854))
- **wifi:** reconcile radio at startup ([#796](https://github.com/OGKevin/cadmus/issues/796)) ([7cf9048](https://github.com/OGKevin/cadmus/commit/7cf90488ec50ca42f5088bae3fa2cd9f461af99d))
- **wifi:** retry idle disable after transient radio failure ([#801](https://github.com/OGKevin/cadmus/issues/801)) ([50e88a4](https://github.com/OGKevin/cadmus/commit/50e88a452aa4834b19aa424a5ee92144ad35861c))
- **wifi:** use noop manager in emulator ([#899](https://github.com/OGKevin/cadmus/issues/899)) ([82ba429](https://github.com/OGKevin/cadmus/commit/82ba429f1f994cc3f0f37ce92f2e5cb1ef96dfb9)), closes [#475](https://github.com/OGKevin/cadmus/issues/475) [#352](https://github.com/OGKevin/cadmus/issues/352)

### Performance Improvements

- **db:** use FS copy for startup backups ([#792](https://github.com/OGKevin/cadmus/issues/792)) ([e11d711](https://github.com/OGKevin/cadmus/commit/e11d711ea1e7d28662f9b2d7d99b97116ddf89c8))
- **dictionary:** use index range for fuzzy lookup ([#1048](https://github.com/OGKevin/cadmus/issues/1048)) ([c48a9d1](https://github.com/OGKevin/cadmus/commit/c48a9d1cc2ed325c4bb9fd849c64cba5a993149f))
- **dictionary:** use single whole-file HTTP request before chunked resume ([4940ee3](https://github.com/OGKevin/cadmus/commit/4940ee3c32e1fc3047728c2e1ae96b95c3aee854))
- **ota:** use single whole-file HTTP request before chunked resume ([4940ee3](https://github.com/OGKevin/cadmus/commit/4940ee3c32e1fc3047728c2e1ae96b95c3aee854))

### Code Refactoring

- **all:** move codebase to a device-agnostic architecture ([#646](https://github.com/OGKevin/cadmus/issues/646)) ([9b91d69](https://github.com/OGKevin/cadmus/commit/9b91d69a42ae14f32183ac915b716390fa6769b9))
- **settings:** move power settings to Power ([#802](https://github.com/OGKevin/cadmus/issues/802)) ([3f893e2](https://github.com/OGKevin/cadmus/commit/3f893e21ebec00f56c277e44e356334a2b708c48))

## [0.11.0](https://github.com/OGKevin/cadmus/compare/v0.10.1...v0.11.0) (2026-06-22)

### ⚠ BREAKING CHANGES

- **Import:** The database options from the library menu have been removed. There is no longer a need to manually flush data. To manually trigger a full import scan, there is a new button in the settings menu under the import category.
- **Library:** Unsupported files are no longer fingerprinted and indexed into the sqlite DB. This is configured via the `allowed_kinds` setting.

### Features

- **Core:** add automatic date and time sync via NTP ([#576](https://github.com/OGKevin/cadmus/issues/576)) ([a7fa6e8](https://github.com/OGKevin/cadmus/commit/a7fa6e89ea9c63578eebb676859d206035d57e12))
- **Core:** build SQLite from source with DELETE … LIMIT support ([#584](https://github.com/OGKevin/cadmus/issues/584)) ([ac5daf0](https://github.com/OGKevin/cadmus/commit/ac5daf0042e4af045a5f6ce7f531e35592ae3330))
- **Device:** route data files to SD card ([#553](https://github.com/OGKevin/cadmus/issues/553)) ([f19d901](https://github.com/OGKevin/cadmus/commit/f19d901640c6945272d43bfba30fd60021b4363d))
- **Frontlight:** auto brightness and warmth ([#590](https://github.com/OGKevin/cadmus/issues/590)) ([7e1414d](https://github.com/OGKevin/cadmus/commit/7e1414d5fe5ccb9494d593060d112a08aa6c1191))
- **Import:** add incremental library import ([1ee4218](https://github.com/OGKevin/cadmus/commit/1ee421815a229679067ba7a0036e3ad02c01866d))
- **Kobo:** enable multi-core when possible ([#542](https://github.com/OGKevin/cadmus/issues/542)) ([8817d6e](https://github.com/OGKevin/cadmus/commit/8817d6e3cc3b8217f3d953d2653d93173bc245db))
- **Library:** async thumbnail extraction ([#517](https://github.com/OGKevin/cadmus/issues/517)) ([86a0a36](https://github.com/OGKevin/cadmus/commit/86a0a3687ffa90034ca5bd839a5961ca6dfbf3e7))
- **Reader:** support webp via MuPDF ([#456](https://github.com/OGKevin/cadmus/issues/456)) ([bf96995](https://github.com/OGKevin/cadmus/commit/bf9699588a2aaae707de72482b2d1eda65c05fba))
- **Settings Editor:** add allowed and dithered file kinds ([#545](https://github.com/OGKevin/cadmus/issues/545)) ([ab4e408](https://github.com/OGKevin/cadmus/commit/ab4e4086134c6240e787d026adeeaf00a353d1ce))
- **Settings Editor:** confirmation before dictionary downloads ([#533](https://github.com/OGKevin/cadmus/issues/533)) ([2ba249b](https://github.com/OGKevin/cadmus/commit/2ba249bf201a3c10c6eab30629f1e4f84058f697))
- show build provenance in About ([#534](https://github.com/OGKevin/cadmus/issues/534)) ([28642f6](https://github.com/OGKevin/cadmus/commit/28642f60efea27a22ffad42151530e3a961118ba))
- **SQLite:** auto database backup and restore ([#605](https://github.com/OGKevin/cadmus/issues/605)) ([ddd29c9](https://github.com/OGKevin/cadmus/commit/ddd29c9b35b2acd45264094cd7f38b33c59c00ce))
- **Startup:** open last read file on startup ([#592](https://github.com/OGKevin/cadmus/issues/592)) ([a2f89ef](https://github.com/OGKevin/cadmus/commit/a2f89ef0098e67cb6b080750dd8d967aa8a3678a))
- **Translation:** init for French ([#509](https://github.com/OGKevin/cadmus/issues/509)) ([786b651](https://github.com/OGKevin/cadmus/commit/786b651c545c4a5659d91e4571862b4780430e86))

### Bug Fixes

- **Import:** stop renaming legacy library data files ([#538](https://github.com/OGKevin/cadmus/issues/538)) ([b4b106f](https://github.com/OGKevin/cadmus/commit/b4b106f148842575dd026511efb8b49b08ab474b))
- **Library:** only import allowed_kinds ([45b03c6](https://github.com/OGKevin/cadmus/commit/45b03c68253f29b3529827acd35b3c63b0147704))
- **Notifications:** transfer on back navigation ([#550](https://github.com/OGKevin/cadmus/issues/550)) ([63349b1](https://github.com/OGKevin/cadmus/commit/63349b1b9ccb4a2c58f7c8ed3a326bdb564954f3))
- **OTA:** clean bundled assets before ota install ([#511](https://github.com/OGKevin/cadmus/issues/511)) ([cf89a70](https://github.com/OGKevin/cadmus/commit/cf89a70b15f08aff88c23cd776ffacb6bcf9312d))
- **ota:** increase artifacts per_page to 50 to avoid pagination truncation ([#560](https://github.com/OGKevin/cadmus/issues/560)) ([a5c78cf](https://github.com/OGKevin/cadmus/commit/a5c78cf951b762147d7768543c7001963832beb5))
- **Settings Editor:** Reset dictionary display on download failure ([#532](https://github.com/OGKevin/cadmus/issues/532)) ([9415fe5](https://github.com/OGKevin/cadmus/commit/9415fe5cb00602821ddf36a4492f058cd51b39f3))

### Performance Improvements

- **Library:** due to book cover extraction is part of the indexing process now, you should no longer see app stuttering when navigating the library view. ([86a0a36](https://github.com/OGKevin/cadmus/commit/86a0a3687ffa90034ca5bd839a5961ca6dfbf3e7))
- **Library:** emit import progress in 5% steps ([#561](https://github.com/OGKevin/cadmus/issues/561)) ([3184937](https://github.com/OGKevin/cadmus/commit/31849371c05eb66965ffc0fa372b59df37e39168))

## [0.10.1](https://github.com/OGKevin/cadmus/compare/v0.10.0...v0.10.1) (2026-05-23)

### ⚠ BREAKING CHANGES

- **dictionary:** Fuzzy dictionary search no longer corrects first-character typos Fuzzy word lookup now uses a 3-character prefix pre-filter for performance. Searches where the query and the target word differ in the first three characters will no longer return results. For example, searching `"bas"` will not suggest `"bar"`.
- **library:** hashes are now calculated using BLAKE3 instead of the custom implementation using mtime which caused inconsistent hashing. BLAKE3 is more CPU and battery intensive, and slower.

### Features

- add suspend and power off to exit menu ([#330](https://github.com/OGKevin/cadmus/issues/330)) ([6cb9052](https://github.com/OGKevin/cadmus/commit/6cb905244e8edebdd227c17d8743c5c6bc5b8cf0))
- add WiFi status monitor for Kobo devices ([#324](https://github.com/OGKevin/cadmus/issues/324)) ([d89ccaa](https://github.com/OGKevin/cadmus/commit/d89ccaaa5302b1c1f80454f00abccccdc3f82bca))
- **cadmus:** exit to nickel after 3 consecutive crashes ([#295](https://github.com/OGKevin/cadmus/issues/295)) ([253edbe](https://github.com/OGKevin/cadmus/commit/253edbe8958a44d108676d57b85942f21bb7c899)), closes [#272](https://github.com/OGKevin/cadmus/issues/272)
- **dictionaries:** Add download state tracking ([#396](https://github.com/OGKevin/cadmus/issues/396)) ([da509ae](https://github.com/OGKevin/cadmus/commit/da509aef81d0a0a55b39d336919a633dc4c5a419))
- **dictionaries:** add native monolingual dictionary support ([#378](https://github.com/OGKevin/cadmus/issues/378)) ([9a901a5](https://github.com/OGKevin/cadmus/commit/9a901a5e22dbc78ff4e88186cafa4a4957c8c5f5))
- **dictionary:** index files into SQLite ([#447](https://github.com/OGKevin/cadmus/issues/447)) ([ef75769](https://github.com/OGKevin/cadmus/commit/ef75769e8285f231c4af188cc6aa195b22c72c3a))
- **dictionary:** track installed version with cache invalidation ([#395](https://github.com/OGKevin/cadmus/issues/395)) ([8de943d](https://github.com/OGKevin/cadmus/commit/8de943d7bbff001445333bc624e086e7b5653235))
- **i18n:** add i18n support for UI strings ([#289](https://github.com/OGKevin/cadmus/issues/289)) ([235c494](https://github.com/OGKevin/cadmus/commit/235c4943e17398988b4652298f0b61771cad885e))
- **Intermission:** add blank screens ([#483](https://github.com/OGKevin/cadmus/issues/483)) ([75add0d](https://github.com/OGKevin/cadmus/commit/75add0d9822eef0510afdc0905a5b72f33c56fe9))
- **intermission:** add calendar intermission screen ([#402](https://github.com/OGKevin/cadmus/issues/402)) ([3f36f25](https://github.com/OGKevin/cadmus/commit/3f36f258673267305fc5326154f4140f4742a448))
- **library:** Library import is no async. ([7fbf304](https://github.com/OGKevin/cadmus/commit/7fbf304fdfb84df1d4c6fcd661adc80ef12c66bc))
- **library:** switch fingerprints to BLAKE3 content hash ([#385](https://github.com/OGKevin/cadmus/issues/385)) ([7b03de3](https://github.com/OGKevin/cadmus/commit/7b03de3cac4f79451e7d56b8e0a63d325556454d)), closes [#184](https://github.com/OGKevin/cadmus/issues/184)
- **Settigns Editor:** add refresh rate settings ([#478](https://github.com/OGKevin/cadmus/issues/478)) ([58cb13e](https://github.com/OGKevin/cadmus/commit/58cb13e17cc50d866ad3fa276f6c549b92049dd9))
- **settings editor:** add pagination to CategoryEditor ([#377](https://github.com/OGKevin/cadmus/issues/377)) ([037c24c](https://github.com/OGKevin/cadmus/commit/037c24cef9a433b59d523665ced3384e7a564948))
- **Settings Editor:** all settings fields are now translatable ([51fa0e9](https://github.com/OGKevin/cadmus/commit/51fa0e9f130ab03dccd61a9c57a3b3e5c2f0b437))
- **settings editor:** expose import settings ([#341](https://github.com/OGKevin/cadmus/issues/341)) ([5dc926e](https://github.com/OGKevin/cadmus/commit/5dc926e34c142a88feafd5b2cefb3a1bff58b581))

### Bug Fixes

- **kobo:** wake the touch layer on resume ([025a013](https://github.com/OGKevin/cadmus/commit/025a0137921fd935073b8d2f0c9b255078782aa9))
- **Library:** remove books with empty paths on import ([#485](https://github.com/OGKevin/cadmus/issues/485)) ([eb6f2a8](https://github.com/OGKevin/cadmus/commit/eb6f2a880206829888d73d0aadc536f8b8d20d67))
- **library:** use natural sort order ([#370](https://github.com/OGKevin/cadmus/issues/370)) ([f053a28](https://github.com/OGKevin/cadmus/commit/f053a287dbbd74c3195241401347d6d09401b319)), closes [#297](https://github.com/OGKevin/cadmus/issues/297)
- **OTA:** use Cadmus tmp dir for OTA downloads ([#460](https://github.com/OGKevin/cadmus/issues/460)) ([6fab681](https://github.com/OGKevin/cadmus/commit/6fab6819ceda574c4c95910fabf0887d5612254d))
- **settings editor:** add hold gesture for library delete ([#365](https://github.com/OGKevin/cadmus/issues/365)) ([dbd5f1b](https://github.com/OGKevin/cadmus/commit/dbd5f1beaa22c80648a8f6c2068727b2bf908091)), closes [#353](https://github.com/OGKevin/cadmus/issues/353)
- **settings editor:** wrap category nav bar buttons onto 2 rows ([#379](https://github.com/OGKevin/cadmus/issues/379)) ([0848a71](https://github.com/OGKevin/cadmus/commit/0848a719235140ced28d2d5f13c220cff470f9b2))
- **Top Menu:** make restart and reboot clearer ([#293](https://github.com/OGKevin/cadmus/issues/293)) ([402e42d](https://github.com/OGKevin/cadmus/commit/402e42d7b7f63e5403a3f197d8c334d5f92863a2)), closes [#292](https://github.com/OGKevin/cadmus/issues/292)
- **WiFi:** going from Nickel to Cadmus does not interrupt WiFi connection ([6bfd7b4](https://github.com/OGKevin/cadmus/commit/6bfd7b4783fa69486b56d07d1568675fcb7a106e))
- **WiFi:** previous DHCP leases will now be re-used, resulting in stable IP addresses. ([6bfd7b4](https://github.com/OGKevin/cadmus/commit/6bfd7b4783fa69486b56d07d1568675fcb7a106e))

### Performance Improvements

- Library sorting is now precomputed instead of calculated on demand. Should benefit big libraries. ([93cb8a1](https://github.com/OGKevin/cadmus/commit/93cb8a1c5fcdd38566649798e5dfc4a5d8a79d55))
- Memory usage should reduce a tiny bit, as the whole library is no longer loaded in memory. Memory pressure reduction depends on how big the library is to begin with. This will benefit folks with huge libraries. ([93cb8a1](https://github.com/OGKevin/cadmus/commit/93cb8a1c5fcdd38566649798e5dfc4a5d8a79d55))
- optimize dictionary loading ([#364](https://github.com/OGKevin/cadmus/issues/364)) ([5b23c62](https://github.com/OGKevin/cadmus/commit/5b23c62629a96e7c250e476713f651a41567b06b))
- **startup:** Library import is now async, this means that it no longer blocks startup. ([7fbf304](https://github.com/OGKevin/cadmus/commit/7fbf304fdfb84df1d4c6fcd661adc80ef12c66bc))
- **Startup:** Wifi management on startup is now async, instead of sync. This should improve startup speeds. ([6bfd7b4](https://github.com/OGKevin/cadmus/commit/6bfd7b4783fa69486b56d07d1568675fcb7a106e))

## [0.10.0](https://github.com/OGKevin/cadmus/compare/v0.9.46...v0.10.0) (2026-03-21)

### ⚠ BREAKING CHANGES

- **Library:** With the introduction of SQLite for managing library data, there is no longer a need to set library mode to filesystem or (fake) database. It is all now stored into SQLite. This means this field is obsolete and has been removed.

### Features

- add global SQLite database ([#189](https://github.com/OGKevin/cadmus/issues/189)) ([6e98d66](https://github.com/OGKevin/cadmus/commit/6e98d66820f46ccaab3bbcc08dd995bdb5aa5649)), closes [#151](https://github.com/OGKevin/cadmus/issues/151)
- Embed documentation in binary ([#150](https://github.com/OGKevin/cadmus/issues/150)) ([d865103](https://github.com/OGKevin/cadmus/commit/d86510393c2ec73cdffa17f91c869db522f5546f)), closes [#112](https://github.com/OGKevin/cadmus/issues/112)
- **Kobo:** edit settings file during USB sharing ([#227](https://github.com/OGKevin/cadmus/issues/227)) ([c34a202](https://github.com/OGKevin/cadmus/commit/c34a202e0dc5ced467afa63dccb08d7b743c1a7d))
- **Library:** migrate library storage to SQLite ([#189](https://github.com/OGKevin/cadmus/issues/189)) ([6e98d66](https://github.com/OGKevin/cadmus/commit/6e98d66820f46ccaab3bbcc08dd995bdb5aa5649))
- **OTA:** adaptive chunk sizing based on observed throughput ([#228](https://github.com/OGKevin/cadmus/issues/228)) ([d0c9934](https://github.com/OGKevin/cadmus/commit/d0c9934ccc2d49eed12ddb374ce2cf58a5cf0c87))
- **OTA:** add default branch download support ([#131](https://github.com/OGKevin/cadmus/issues/131)) ([0c14f6c](https://github.com/OGKevin/cadmus/commit/0c14f6c953e2c14504d90f5632457d016fb0788b)), closes [#114](https://github.com/OGKevin/cadmus/issues/114)
- **OTA:** add GitHub device auth flow ([#170](https://github.com/OGKevin/cadmus/issues/170)) ([f934733](https://github.com/OGKevin/cadmus/commit/f934733ce4b727804b839281f66530d19dbdcb83)), closes [#169](https://github.com/OGKevin/cadmus/issues/169)
- **OTA:** support downloading stable releases ([#135](https://github.com/OGKevin/cadmus/issues/135)) ([377a087](https://github.com/OGKevin/cadmus/commit/377a087ac6453ecb4462e4cffd929721584a3283)), closes [#40](https://github.com/OGKevin/cadmus/issues/40)
- **OTA:** version check for stable releases [[#256](https://github.com/OGKevin/cadmus/issues/256)] ([85a4ae4](https://github.com/OGKevin/cadmus/commit/85a4ae45943add14b09be7c14152f950fd0fb1bf)), closes [#234](https://github.com/OGKevin/cadmus/issues/234)
- **Reader:** add go-to-next variant to FinishedAction ([#225](https://github.com/OGKevin/cadmus/issues/225)) ([2594a31](https://github.com/OGKevin/cadmus/commit/2594a3133e202bdf6348ededb6c57c0a7cffe1f2)), closes [#152](https://github.com/OGKevin/cadmus/issues/152)
- **Settings Editor:** add Telemetry category ([#251](https://github.com/OGKevin/cadmus/issues/251)) ([b9fb10c](https://github.com/OGKevin/cadmus/commit/b9fb10ca2bf995f8b905663a8e6e8d614af99663))
- **settings:** add versioning system ([#155](https://github.com/OGKevin/cadmus/issues/155)) ([70d402b](https://github.com/OGKevin/cadmus/commit/70d402bdf6713fbe5240eec68c3ef156292a3877)), closes [#56](https://github.com/OGKevin/cadmus/issues/56)
- **Telemetry:** test builds can log kernel logs ([#253](https://github.com/OGKevin/cadmus/issues/253)) ([c2d51a1](https://github.com/OGKevin/cadmus/commit/c2d51a17480c2558886a75c55db2eecac839694e))

### Bug Fixes

- **Kobo:** restart app on USB unplug after sharing ([#227](https://github.com/OGKevin/cadmus/issues/227)) ([c34a202](https://github.com/OGKevin/cadmus/commit/c34a202e0dc5ced467afa63dccb08d7b743c1a7d)), closes [#157](https://github.com/OGKevin/cadmus/issues/157)
- **Kobo:** set correct CWD in cadmus.sh restart loop ([#227](https://github.com/OGKevin/cadmus/issues/227)) ([c34a202](https://github.com/OGKevin/cadmus/commit/c34a202e0dc5ced467afa63dccb08d7b743c1a7d))
- **Library:** navigation bar when switching library ([#223](https://github.com/OGKevin/cadmus/issues/223)) ([b421f2b](https://github.com/OGKevin/cadmus/commit/b421f2b527d7e758b4fc0b7bd6e0df44a9181cce)), closes [#218](https://github.com/OGKevin/cadmus/issues/218)
- **OTA:** change UpdateMode from Gui to Full ([#174](https://github.com/OGKevin/cadmus/issues/174)) ([698c1ae](https://github.com/OGKevin/cadmus/commit/698c1ae9cfca51e10adf1a6442e7c0432fcb37c5))
- **OTA:** check if network is up before showing view ([#232](https://github.com/OGKevin/cadmus/issues/232)) ([1e6d7ef](https://github.com/OGKevin/cadmus/commit/1e6d7ef57a392b52d59cb0be0dde817eb2e00818)), closes [#68](https://github.com/OGKevin/cadmus/issues/68)
- **OTA:** close view when tapping outside of dialog ([#147](https://github.com/OGKevin/cadmus/issues/147)) ([ddfb738](https://github.com/OGKevin/cadmus/commit/ddfb7389d1447da1b658286d1d8729c5ec51747d))
- **OTA:** downloads on slow networks should be more reliable ([#228](https://github.com/OGKevin/cadmus/issues/228)) ([d0c9934](https://github.com/OGKevin/cadmus/commit/d0c9934ccc2d49eed12ddb374ce2cf58a5cf0c87))
- reported version in about dialog ([#160](https://github.com/OGKevin/cadmus/issues/160)) ([5973c84](https://github.com/OGKevin/cadmus/commit/5973c84833546e3879d9d8d3ea90d1baa4a11ed8))
- **settings editor:** library editor ([#205](https://github.com/OGKevin/cadmus/issues/205)) ([2739894](https://github.com/OGKevin/cadmus/commit/2739894c8651ca299291ae82a3a02c1141ea5d1a)), closes [#203](https://github.com/OGKevin/cadmus/issues/203)
- **USB:** redirect log writer to /tmp during USB share ([#265](https://github.com/OGKevin/cadmus/issues/265)) ([6ebf2f8](https://github.com/OGKevin/cadmus/commit/6ebf2f83ff786338f4515cbdce84449bdfb7c197)), closes [#246](https://github.com/OGKevin/cadmus/issues/246)

## [0.9.46](https://github.com/OGKevin/cadmus/compare/v0.9.45...v0.9.46) (2026-02-04)

### Features

- initial settings editor interface ([#41](https://github.com/OGKevin/cadmus/issues/41)) ([54267f0](https://github.com/OGKevin/cadmus/commit/54267f053253c0e8b708dcca3a22bc8ea55ecc06))
- PR test builds can be installed via OTA ([#57](https://github.com/OGKevin/cadmus/issues/57)) ([0dacb95](https://github.com/OGKevin/cadmus/commit/0dacb95512312277917c2f323760e79700b4c3a4))

## Cadmus Fork

This project is now maintained as **Cadmus**, a fork of the [Plato](https://github.com/baskerville/plato) document reader.

## [0.9.45](https://github.com/OGKevin/cadmus/compare/v0.9.44...v0.9.45) (2026-01-12)

### Features

- add restart application menu option ([#8](https://github.com/OGKevin/cadmus/issues/8)) ([4cf8af1](https://github.com/OGKevin/cadmus/commit/4cf8af12a03ecd7c74e86c575c7c84dfe51df358))

### Bug Fixes

- **fetcher:** add https support ([#39](https://github.com/OGKevin/cadmus/issues/39)) ([58b64f9](https://github.com/OGKevin/cadmus/commit/58b64f9a666cf52300a70a4331960b6e4e94abcc))
