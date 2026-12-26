{
  pkgs,
  config,
  inputs,
  ...
}:

let
  inherit (pkgs.stdenv) isLinux;
  inherit (pkgs.stdenv) isDarwin;

  # `otelcol-contrib` 0.155.0 pins a `cockroachdb/swiss` revision that stopped
  # compiling with Go 1.27, nixpkgs' default. nixpkgs pins the older builder for
  # packages that have not caught up yet (see `teleport_18`); do the same until
  # the collector release bumps that dependency.
  otelcol = (pkgs.opentelemetry-collector-releases.override {
    buildGoModule = pkgs.buildGo126Module;
    go = pkgs.go_1_26;
  }).otelcol-contrib;

  # Single source for the Rust toolchain pin; Renovate's custom.regex manager
  # (renovate.jsonc) bumps it together with the CI `toolchain:` pins.
  rustVersion = "1.100.1";

  # Kumo release whose upstream `kumo-design` agent skill is installed on shell
  # enter. Must match the `@cloudflare/kumo` version in website/package.json;
  # Renovate bumps both together (renovate.jsonc, group `kumo`).
  kumoVersion = "2.22.0";

  # Fumadocs release whose upstream `fumadocs` agent skill is installed on shell
  # enter. Renovate bumps it with the website's fumadocs packages (renovate.jsonc,
  # group `fumadocs`). The skill first shipped in this release, so it can be
  # ahead of website/bun.lock.
  fumadocsVersion = "17.0.4";

  # Guide translation tool versions; Renovate keeps these in sync with
  # website/scripts/install-translate-toolkit.sh (renovate.jsonc, group
  # `translate-toolkit`).
  translateToolkitVersion = "3.21.4";
  markdownItPyVersion = "4.4.0";

  # WireMock state extension jar used by the reader.dict mock.
  # Renovate bumps the version only; after a bump, refresh `hash` from the nix
  # error; the build fails until it matches.
  wiremockStateExtensionVersion = "0.11.1";
  wiremockStateExtensionJar = pkgs.fetchurl {
    url = "https://repo1.maven.org/maven2/org/wiremock/extensions/wiremock-state-extension-standalone/${wiremockStateExtensionVersion}/wiremock-state-extension-standalone-${wiremockStateExtensionVersion}.jar";
    hash = "sha256-uNaLbFpYH9xPO439Ig1snq2JKk/+CLSD8PhKMAquMfs=";
  };

  openHtml =
    path:
    if isLinux then
      "xdg-open ${path}"
    else if isDarwin then
      "open ${path}"
    else
      "echo \"Open ${path} in a browser\"";

  # Shared with CI (.github/workflows/actions-lint.yml) so the ignore list
  # only needs to be updated in one place.
  actionlintIgnorePatterns = builtins.filter (line: line != "" && !pkgs.lib.hasPrefix "#" line) (
    pkgs.lib.splitString "\n" (builtins.readFile ./.github/lint/actionlint-ignore.txt)
  );

  # Rust 1.94+ ships `lib/` in the component tarballs as a symlink rather than
  # a directory. `symlinkJoin` merges with `lndir`, which cannot write into a
  # symlinked destination: it warns "lib: is a link instead of a directory" and
  # leaves the link in place, so the remaining components' `lib` contents are
  # never merged. mk-aggregated's `postBuild` then runs
  # `cp --remove-destination` on paths under `$out/lib`, which resolves to the
  # same store path as the source and fails with "are the same file".
  #
  # Resolve `$out/lib` into a real directory at the top of each merge
  # iteration, so every later component is merged normally. It has to happen
  # inside the loop rather than in `postBuild`, which nixpkgs appends after the
  # merge: by then `lndir` has already skipped the other components.
  #
  # The anchor below is nixpkgs' merge loop and must track it. `replaceStrings`
  # returns its input unchanged when the pattern is absent, so a stale anchor
  # makes this a silent no-op rather than an error — that is how the fix came
  # to be "present but inert" on macOS. The assert turns that silent no-op into
  # a hard evaluation error.
  fixRustToolchainLibSymlink =
    drv:
    drv.overrideAttrs (old: {
      buildCommand =
        let
          mergeLoop = "for i in \"\${paths[@]}\"; do\n";
          patched =
            builtins.replaceStrings
              [ mergeLoop ]
              [
                (
                  mergeLoop
                  + "  if [ -L \"$out/lib\" ]; then\n"
                  + "    libTarget=$(${pkgs.coreutils}/bin/readlink -f \"$out/lib\")\n"
                  + "    rm \"$out/lib\"\n"
                  + "    mkdir \"$out/lib\"\n"
                  + "    ${pkgs.lndir}/bin/lndir -silent \"$libTarget\" \"$out/lib\"\n"
                  + "  fi\n"
                )
              ]
              old.buildCommand;
        in
        assert patched != old.buildCommand
          || throw "fixRustToolchainLibSymlink: nixpkgs symlinkJoin no longer contains the merge loop this patch anchors on; update mergeLoop";
        patched;
    });

  # Build the stable Rust toolchain the way devenv does, with the lib-symlink
  # fix applied. Replicates devenv's `channel != "nixpkgs"` wiring so the fix
  # can wrap the derivation before devenv sees it.
  darwinRustToolchainFix = pkgs.lib.optionalAttrs isDarwin (
    let
        rustOverlaySrc = inputs.rust-overlay;
        rustBin = rustOverlaySrc.lib.mkRustBin { } pkgs.buildPackages;

        mkAggregatedFn = import (rustOverlaySrc + "/lib/mk-aggregated.nix");
        mkAggregatedArgs = builtins.functionArgs mkAggregatedFn;
        mkAggregated = mkAggregatedFn (
          {
            inherit (pkgs)
              lib
              stdenv
              symlinkJoin
              bash
              curl
              ;
            inherit (pkgs.buildPackages) rustc;
            pkgsTargetTarget = pkgs.targetPackages;
          }
          // pkgs.lib.optionalAttrs (mkAggregatedArgs ? makeWrapper) { inherit (pkgs) makeWrapper; }
          // pkgs.lib.optionalAttrs (mkAggregatedArgs ? pkgsHostHost) { inherit (pkgs) pkgsHostHost; }
        );

        toolchain = rustBin.stable.${rustVersion};
        nativeTarget = pkgs.stdenv.hostPlatform.rust.rustcTargetSpec;
        allTargets = pkgs.lib.unique ([ nativeTarget ] ++ [ "arm-unknown-linux-gnueabihf" ]);
        components = [
          "cargo"
          "clippy"
          "llvm-tools-preview"
          "rust-src"
          "rustc"
          "rustfmt"
        ];

        availableComponents = toolchain._manifest.profiles.complete or [ ];
        allComponents = toolchain._components or { };

        targetComponents = builtins.map (
          target:
          let
            targetComponentSet = allComponents.${target} or { };
            targetRustStd = targetComponentSet.rust-std or null;
          in
          targetRustStd
        ) allTargets;

        resolvedComponents = builtins.map (
          c:
          let
            resolvedName =
              if builtins.elem c availableComponents then
                c
              else if builtins.elem "${c}-preview" availableComponents then
                "${c}-preview"
              else
                throw "Component '${c}' not found";
            toolchainComponents = builtins.removeAttrs toolchain [ "rust" ];
          in
          toolchainComponents.${resolvedName}
        ) components;

        allSelectedComponents = resolvedComponents ++ targetComponents;

        profile = mkAggregated {
          pname = "rust-stable-${toolchain._manifest.version}";
          inherit (toolchain._manifest) version date;
          selectedComponents = allSelectedComponents;
        };
    in
    {
      rustToolchain = fixRustToolchainLibSymlink profile;
      rustSrcPath = "${toolchain.rust-src}/lib/rustlib/src/rust/library";
    }
  );

  # cargo-diff-tools with Rust 1.70 for clap v2 compatibility.
  # Pinned nixpkgs still defaults fetchCrate to the crates.io API, which
  # returns 403 to Nix's curl User-Agent. Fetch from the static CDN instead
  # (NixOS/nixpkgs#525067).
  cargo-diff-tools =
    let
      rustPlatform170 = pkgs.makeRustPlatform {
        rustc = pkgs.rust-bin.stable."1.70.0".default;
        cargo = pkgs.rust-bin.stable."1.70.0".default;
      };
    in
    rustPlatform170.buildRustPackage rec {
      pname = "cargo-diff-tools";
      version = "0.1.2";

      src = pkgs.fetchCrate {
        inherit pname version;
        sha256 = "1a6878v73zx9kx31jcyzf9gks8dfb1074xk4qhy3xr2gfx2pkmv4";
        registryDl = "https://static.crates.io/crates";
      };

      cargoHash = "sha256-sy1b/bIIsG5eyR0medE5Ztv39jI2HtWeiVc207ViYCA=";
      doCheck = false;
    };

  # Translate Toolkit and markdown-it-py for the guide translation scripts.
  # Renovate bumps the version variables above only; after a bump, refresh each
  # `hash` from the nix error. The fetcher `name` includes the version so Nix
  # cannot silently reuse a cached `source` when a bump keeps a stale hash.
  markdown-it-py = pkgs.python3Packages.markdown-it-py.overridePythonAttrs (old: {
    version = markdownItPyVersion;
    src = pkgs.fetchFromGitHub {
      owner = "executablebooks";
      repo = "markdown-it-py";
      tag = "v${markdownItPyVersion}";
      name = "markdown-it-py-${markdownItPyVersion}-source";
      hash = "sha256-h4j7N8Rorqgs9mS/7hMdkFawCIbuw59fhfx96CmxrEo=";
    };
  });

  translate-toolkit = pkgs.python3Packages.toPythonApplication (
    pkgs.python3Packages.translate-toolkit.overridePythonAttrs (old: {
      version = translateToolkitVersion;
      src = pkgs.fetchFromGitHub {
        owner = "translate";
        repo = "translate";
        tag = translateToolkitVersion;
        name = "translate-toolkit-${translateToolkitVersion}-source";
        hash = "sha256-C6+QPspW50z/LGvPXbLrBBBOdlO+3C4Y4v4TH0gHY6M=";
      };
      dependencies = (old.dependencies or [ ]) ++ [ markdown-it-py ];
      optional-dependencies = (old.optional-dependencies or { }) // {
        markdown = [ markdown-it-py ];
        yaml = (old.optional-dependencies.yaml or [ ]) ++ [ pkgs.python3Packages.babel ];
      };
    })
  );

  # Linaro GCC toolchain for Kobo - same as used by Kobo Reader
  # https://github.com/kobolabs/Kobo-Reader/blob/master/toolchain/gcc-linaro-4.9.4-2017.01-x86_64_arm-linux-gnueabihf.tar.xz
  # On macOS, we download the Darwin-compatible Linaro compiler from Google Drive.
  linaroToolchain = pkgs.stdenv.mkDerivation {
    pname = "gcc-linaro";
    version = "4.9.4-2017.01";

    src =
      if isLinux then
        pkgs.fetchurl {
          url = "https://developer.arm.com/-/cdn-downloads/permalink/legacy-linaro-gnu-toolchains/4.9-2017.01/gcc-linaro-4.9.4-2017.01-x86_64_arm-linux-gnueabihf.tar.xz";
          sha256 = "22914118fd963f953824b58107015c6953b5bbdccbdcf25ad9fd9a2f9f11ac07";
        }
      else
        pkgs.fetchurl {
          name = "gcc-linaro-darwin.tar.bz2";
          url = "https://drive.usercontent.google.com/download?id=1ggMLM3VBwCYQuFTpJEC0OmyMkiDtYMju&export=download&confirm=t";
          sha256 = "rSP4JS/KsK8dxPwvdY7Cnb5zxbKbFYnVuKe/VIOIf/Q=";
        };

    nativeBuildInputs = pkgs.lib.optionals isLinux [ pkgs.autoPatchelfHook ];
    buildInputs = pkgs.lib.optionals isLinux [
      pkgs.stdenv.cc.cc.lib
      pkgs.zlib
      pkgs.ncurses5
      pkgs.expat
      pkgs.xz
    ];

    dontConfigure = true;
    dontBuild = true;

    installPhase = ''
      mkdir -p $out
      cp -r * $out/
    '';

    # Pre-built binaries only need patching/stripping on Linux
    autoPatchelfIgnoreMissingDeps = pkgs.lib.optionals isLinux [ "libpython2.7.so.1.0" ];
    dontFixup = isDarwin;
    dontPatchELF = isDarwin;
    dontStrip = isDarwin;
  };

  # Base ports only; devenv allocates upward from these when the manager runs
  # (and falls back to the base port otherwise). Every config, probe, env var
  # and banner below reads the resolved `.value`, so a port taken by another
  # worktree moves the service and its consumers together.
  tempoPorts = config.processes.tempo.ports;
  lokiPorts = config.processes.loki.ports;
  pyroscopePorts = config.processes.pyroscope.ports;
  grafanaPorts = config.processes.grafana.ports;
  prometheusPorts = config.processes.prometheus.ports;
  otelPorts = config.processes.opentelemetry-collector.ports;
  websitePorts = config.processes.website.ports;
  storybookPorts = config.processes.storybook.ports;
  docsPreviewPorts = config.processes.docs-preview.ports;
  readerDictMockPorts = config.processes.reader-dict-mock.ports;

  # The native manager publishes its pid here; a different pid means the
  # stack was replaced and every allocated port may have moved.
  managerPidFile = pkgs.lib.escapeShellArg "${config.devenv.runtime}/processes/native-manager.pid";

  # `devenv processes wait` checks `--timeout` only after a request error, so
  # a process stuck in `starting` holds the wait open; bound it by wall clock.
  waitForStack = "${pkgs.coreutils}/bin/timeout 120 devenv processes wait --timeout 120";

  # protoc-gen-connect-openapi is not in nixpkgs. Built from source so the
  # build.rs OpenAPI generation has a pinned plugin.
  #
  # Renovate bumps `rev` only. After a bump, refresh `hash` and `vendorHash`
  # from the nix error; the build fails until both match.
  protoc-gen-connect-openapi =
    let
      rev = "v0.31.0";
    in
    pkgs.buildGoModule {
      pname = "protoc-gen-connect-openapi";
      version = pkgs.lib.removePrefix "v" rev;
      src = pkgs.fetchFromGitHub {
        owner = "sudorandom";
        repo = "protoc-gen-connect-openapi";
        inherit rev;
        hash = "sha256-FRqg/izqKZ4NhkdRGyJH8U9mmHCiL1jo/Fud8NeapEM=";
      };
      vendorHash = "sha256-cQxgrvzMl6thOII5UQXL8pxfrqaZrvMZi9GByBqgeoU=";
      proxyVendor = true;
      subPackages = [ "." ];
    };

  # Grafana datasource provisioning
  grafanaDatasources = pkgs.writeText "datasources.yaml" ''
    apiVersion: 1
    datasources:
      - name: Tempo
        type: tempo
        access: proxy
        url: http://localhost:${toString tempoPorts.http.value}
        isDefault: false
        editable: true

      - name: Loki
        type: loki
        access: proxy
        url: http://localhost:${toString lokiPorts.http.value}
        isDefault: false
        editable: true

      - name: Prometheus
        type: prometheus
        access: proxy
        url: http://localhost:${toString prometheusPorts.main.value}
        isDefault: true
        editable: true

      - name: Pyroscope
        type: grafana-pyroscope-datasource
        access: proxy
        url: http://localhost:${toString pyroscopePorts.http.value}
        isDefault: false
        editable: true
  '';
in
{
  imports = [ ./nix/setup-tasks.nix ];

  # Overlays for platform-specific fixes
  overlays = [
    # macOS: Fix GDB 17.1 build failure with Clang (nixpkgs https://github.com/NixOS/nixpkgs/issues/483562)
    (
      final: prev:
      prev.lib.optionalAttrs prev.stdenv.hostPlatform.isDarwin {
        gdb = prev.gdb.overrideAttrs (old: {
          configureFlags = builtins.filter (f: f != "--enable-werror") (old.configureFlags or [ ]);
        });
      }
    )
    inputs.rust-overlay.overlays.default
  ];

  packages = [
    # Basic tools required by build scripts
    pkgs.git
    pkgs.wget
    pkgs.curl
    pkgs.pkg-config
    pkgs.unzip
    pkgs.jq
    pkgs.yamllint
    pkgs.check-jsonschema

    protoc-gen-connect-openapi

    cargo-diff-tools
    pkgs.cargo-nextest
    pkgs.reviewdog
    pkgs.cargo-expand
    pkgs.sccache
    pkgs.protobuf

    # C/C++ build tools for compiling thirdparty libraries
    pkgs.gnumake
    pkgs.cmake
    pkgs.meson
    pkgs.ninja
    pkgs.autoconf
    pkgs.automake
    pkgs.libtool
    pkgs.gperf
    pkgs.python3
    pkgs.tcl

    # Libraries for native builds (emulator/tests)
    pkgs.djvulibre
    pkgs.freetype
    pkgs.harfbuzz

    # Emulator dependency
    pkgs.sdl3

    # Native build dependencies (development headers)
    pkgs.zlib
    pkgs.bzip2
    pkgs.libpng
    pkgs.libjpeg
    pkgs.openjpeg
    pkgs.jbig2dec
    pkgs.gumbo

    # SQLx CLI for database migrations and compile-time query verification
    pkgs.sqlx-cli
    pkgs.sqlite
    pkgs.sqlitebrowser

    pkgs.wrangler

    pkgs.cargo-llvm-cov
    pkgs.python3Packages.diff-cover
    translate-toolkit
    pkgs.xdg-utils

    # Linaro ARM cross-compilation toolchain (provides arm-linux-gnueabihf-* commands)
    linaroToolchain

    # patchelf is used to patch ELF binaries
    pkgs.patchelf
  ]
  # Linux-only packages
  ++ pkgs.lib.optionals isLinux [
    # GCC - on macOS we use clang from Xcode
    pkgs.gcc

    # criterion plots; macOS skips it (the plotters backend is used instead)
    pkgs.gnuplot

    # SDL3 runtime backends (Wayland / X11 / GL)
    pkgs.libGL
    pkgs.libglvnd
    pkgs.mesa
    pkgs.wayland
    pkgs.libxkbcommon
    pkgs.libdecor
    pkgs.xorg.libX11
    pkgs.xorg.libXext
    pkgs.xorg.libXcursor
    pkgs.xorg.libXi
    pkgs.xorg.libXrandr
    pkgs.xorg.libXfixes
    pkgs.xorg.libXrender
    pkgs.vulkan-loader
  ]
  # macOS-specific packages
  ++ pkgs.lib.optionals isDarwin [
    # macOS uses Apple's clang from Xcode Command Line Tools
    # Frameworks are provided by the system SDK, no need to add them explicitly
  ];

  # Enable Rust with cross-compilation support
  languages = {
    javascript = {
      enable = true;
      bun = {
        enable = true;
        install.enable = false;
      };
    };
    rust = {
      enable = true;
      channel = "stable";
      version = rustVersion;
      targets = [ "arm-unknown-linux-gnueabihf" ];
      components = [
        "cargo"
        "clippy"
        "llvm-tools-preview"
        "rustc"
        "rustfmt"
      ];
      rustdocflags = "-D warnings";
      # The lib-symlink merge failure is macOS-only; on Linux leaving this
      # alone lets devenv build the toolchain itself. Enforced by the
      # macos-latest job in .github/workflows/devenv-test.yml.
      toolchainPackage = pkgs.lib.mkIf isDarwin (pkgs.lib.mkForce darwinRustToolchainFix.rustToolchain);
    };
  };

  dotenv.enable = true;

  env = {
    TEST_ROOT_DIR = config.devenv.root;
    CADMUS_WORKSPACE_ROOT = config.devenv.root;
    # Match `RUST_MIN_STACK_BYTES` in xtask `test.rs` (3 * 1024 * 1024 bytes).
    RUST_MIN_STACK = toString (3 * 1024 * 1024);

    RUST_LOG = "cadmus_core=trace,cadmus_fs=trace,cadmus_http=trace,cadmus=trace";
    RUST_BACKTRACE = "1";
    # Resolved from `processes.*.ports` so the shell and the running stack
    # agree even when a base port is taken. Docs point at these, not literals.
    OTEL_EXPORTER_OTLP_ENDPOINT = "http://127.0.0.1:${toString otelPorts.http.value}";
    PYROSCOPE_SERVER_URL = "http://127.0.0.1:${toString pyroscopePorts.http.value}";
    LOKI_URL = "http://127.0.0.1:${toString lokiPorts.http.value}";
    TEMPO_URL = "http://127.0.0.1:${toString tempoPorts.http.value}";
    PROMETHEUS_URL = "http://127.0.0.1:${toString prometheusPorts.main.value}";
    GRAFANA_URL = "http://127.0.0.1:${toString grafanaPorts.http.value}";
    WEBSITE_URL = "http://127.0.0.1:${toString websitePorts.http.value}";
    STORYBOOK_URL = "http://127.0.0.1:${toString storybookPorts.http.value}";
    DOCS_PREVIEW_URL = "http://127.0.0.1:${toString docsPreviewPorts.http.value}";
    READER_DICT_MOCK_URL = "http://127.0.0.1:${toString readerDictMockPorts.http.value}";
    NEXTEST_NO_TESTS = "pass";

    # Biome's launcher cannot execute its prebuilt binary on NixOS; point it
    # at the nixpkgs build instead.
    BIOME_BINARY = "${pkgs.biome}/bin/biome";

    # Default branch for patch coverage (cadmus-coverage-diff). Override in devenv.local.nix.
    CADMUS_DEFAULT_BRANCH = "master";
    CARGO_TARGET_DIR = "${config.devenv.root}/target";

    # jemalloc configure uses -O0 in debug builds, which triggers _FORTIFY_SOURCE warnings
    # treated as errors under Nix hardening. Disable hardening for jemalloc's build script.
    NIX_HARDENING_ENABLE = "";

    # pkg-config configuration for cross-compilation
    PKG_CONFIG_ALLOW_CROSS = "1";

    # Cargo linker for ARM target (only used when building for ARM)
    CARGO_TARGET_ARM_UNKNOWN_LINUX_GNUEABIHF_LINKER = "arm-linux-gnueabihf-gcc";

    # C compiler for ARM target (used by cc crate for build scripts)
    CC_arm_unknown_linux_gnueabihf = "arm-linux-gnueabihf-gcc";
    AR_arm_unknown_linux_gnueabihf = "arm-linux-gnueabihf-ar";

    # Point libsqlite3-sys at the custom SQLite build (cadmuscli setup).
    # Absolute paths are required: build scripts run in the crate registry
    # directory, not the workspace root, so relative paths don't resolve.
    #
    # SQLITE3_LIB_DIR is the non-target-aware fallback used by native builds.
    # For cross-compilation, PKG_CONFIG_PATH_<target> gives each build
    # (host proc-macro + ARM target) its own sqlite via pkg-config.
    SQLITE3_STATIC = "1";
    "PKG_CONFIG_PATH_${builtins.replaceStrings ["-"] ["_"] pkgs.stdenv.hostPlatform.rust.rustcTargetSpec}" =
      "${config.devenv.root}/target/cadmus-build-deps/${pkgs.stdenv.hostPlatform.rust.rustcTargetSpec}/sqlite/lib/pkgconfig";
    PKG_CONFIG_PATH_arm_unknown_linux_gnueabihf =
      "${config.devenv.root}/target/cadmus-build-deps/arm-unknown-linux-gnueabihf/sqlite/lib/pkgconfig";
    PKG_CONFIG_arm_unknown_linux_gnueabihf = "${pkgs.pkg-config-unwrapped}/bin/pkg-config";

    # bindgen (used by libsqlite3-sys) requires LIBCLANG_PATH to locate
    # libclang. In the Nix devenv the clang wrapper on PATH does not have a
    # sibling lib/ directory, so we point directly at the clang-tools package
    # that ships libclang.dylib / libclang.so.
    LIBCLANG_PATH = "${pkgs.llvmPackages.libclang.lib}/lib";

    RUSTC_WRAPPER = "${pkgs.sccache}/bin/sccache";
    SCCACHE_CACHE_SIZE = "50G";

    # sccache does not cache incremental compiles, and cargo enables incremental
    # compilation for the dev profile by default.
    CARGO_INCREMENTAL = "0";

    # Keep the daemon private to this devenv: clients without this variable look
    # for a TCP server on 127.0.0.1:4226 instead of this socket, so nothing
    # outside the shell can reach it and other projects cannot collide with it.
    SCCACHE_SERVER_UDS = "${config.devenv.state}/sccache.sock";

    # sccache does not create parent directories, and an unopenable log path
    # makes server startup fail, which fails the build.
    SCCACHE_ERROR_LOG = "${config.devenv.state}/sccache-server.log";
  }
  // pkgs.lib.optionalAttrs isDarwin {
    # devenv only derives this when it builds the toolchain itself, so an
    # overridden `toolchainPackage` (see `darwinRustToolchainFix`) leaves it
    # null; use the `rust-src` component merged into our toolchain.
    RUST_SRC_PATH = pkgs.lib.mkForce darwinRustToolchainFix.rustSrcPath;
  };

  services.opentelemetry-collector = {
    enable = true;
    package = otelcol;
    settings = {
      # Literal base ports: the module reads these to allocate the listener
      # ports, so they must not reference the resolved values.
      receivers.otlp.protocols = {
        grpc.endpoint = "0.0.0.0:4317";
        http.endpoint = "0.0.0.0:4318";
      };

      processors.batch = { };

      exporters = {
        "otlp/tempo" = {
          endpoint = "localhost:${toString tempoPorts.otlpGrpc.value}";
          tls.insecure = true;
        };

        "otlphttp/loki" = {
          endpoint = "http://localhost:${toString lokiPorts.http.value}/otlp";
        };

        prometheus = {
          endpoint = "0.0.0.0:${toString otelPorts.exporter.value}";
        };

        debug = {
          verbosity = "basic";
        };
      };

      service.pipelines = {
        traces = {
          receivers = [ "otlp" ];
          processors = [ "batch" ];
          exporters = [
            "otlp/tempo"
            "debug"
          ];
        };

        logs = {
          receivers = [ "otlp" ];
          processors = [ "batch" ];
          exporters = [ "otlphttp/loki" ];
        };

        metrics = {
          receivers = [ "otlp" ];
          processors = [ "batch" ];
          exporters = [ "prometheus" ];
        };
      };
    };
  };

  services.prometheus = {
    enable = true;
    port = 9090;

    storage = {
      path = "${config.devenv.state}/prometheus";
      retentionTime = "1h";
    };

    globalConfig = {
      scrape_interval = "15s";
      evaluation_interval = "15s";
    };

    scrapeConfigs = [
      {
        job_name = "otel-collector";
        static_configs = [
          {
            targets = [ "localhost:${toString otelPorts.exporter.value}" ];
          }
        ];
      }
      {
        job_name = "prometheus";
        static_configs = [
          {
            targets = [ "localhost:${toString prometheusPorts.main.value}" ];
          }
        ];
      }
    ];
  };

  # Dev-stack processes; every listener port is allocated so concurrent
  # worktrees move instead of failing.
  processes = {
    # The module allocates the health, OTLP and self-metrics listener ports
    # from the base ports in `settings`, and derives its own readiness probe.
    opentelemetry-collector = {
      ports.exporter.allocate = 8889;

      after = [
        "devenv:processes:tempo"
        "devenv:processes:loki"
      ];
    };

    tempo = {
      ports = {
        http.allocate = 3200;
        grpc.allocate = 9096;
        otlpGrpc.allocate = 4327;
        otlpHttp.allocate = 4328;
      };

      ready = {
        initial_delay = 3;
        period = 5;
        probe_timeout = 3;
        http.get = {
          port = tempoPorts.http.value;
          path = "/ready";
        };
      };

      shutdown.grace = 20;

      exec = ''
        mkdir -p ${config.devenv.state}/tempo/{traces,wal,live-store,shutdown-marker}

        exec ${pkgs.tempo}/bin/tempo \
          -config.file=${pkgs.writeText "tempo.yaml" ''
            server:
              http_listen_port: ${toString tempoPorts.http.value}
              grpc_listen_port: ${toString tempoPorts.grpc.value}
              grpc_server_max_recv_msg_size: 104857600
              grpc_server_max_send_msg_size: 104857600

            distributor:
              receivers:
                otlp:
                  protocols:
                    grpc:
                      endpoint: 0.0.0.0:${toString tempoPorts.otlpGrpc.value}
                    http:
                      endpoint: 0.0.0.0:${toString tempoPorts.otlpHttp.value}

            live_store:
              wal:
                path: ${config.devenv.state}/tempo/live-store
              shutdown_marker_dir: ${config.devenv.state}/tempo/shutdown-marker
              max_trace_idle: 10s
              max_block_duration: 5m

            memberlist:
              bind_addr:
                - 127.0.0.1
              abort_if_cluster_join_fails: false

            backend_scheduler:
              local_work_path: ${config.devenv.state}/tempo/work

            backend_worker:
              compaction:
                block_retention: 1h

            storage:
              trace:
                backend: local
                local:
                  path: ${config.devenv.state}/tempo/traces
                wal:
                  path: ${config.devenv.state}/tempo/wal

            overrides:
              defaults:
                global:
                  max_bytes_per_trace: 104857600

            querier:
              frontend_worker:
                grpc_client_config:
                  max_send_msg_size: 104857600

            query_frontend:
              search:
                max_duration: 1h
          ''} \
          -target=all
      '';
    };

    loki = {
      ports = {
        http.allocate = 3100;
        grpc.allocate = 9097;
      };

      # The first probe after an idle period gets 503 ("Ingester not ready:
      # waiting for 15s after being ready"), so allow time and retries.
      ready = {
        initial_delay = 10;
        period = 5;
        probe_timeout = 3;
        failure_threshold = 6;
        http.get = {
          port = lokiPorts.http.value;
          path = "/ready";
        };
      };

      shutdown.grace = 20;

      exec = ''
        mkdir -p ${config.devenv.state}/loki/{index,cache,chunks,wal,compactor}

        exec ${pkgs.grafana-loki}/bin/loki \
          -config.file=${pkgs.writeText "loki.yaml" ''
            auth_enabled: false

            server:
              http_listen_port: ${toString lokiPorts.http.value}
              grpc_listen_port: ${toString lokiPorts.grpc.value}

            common:
              path_prefix: ${config.devenv.state}/loki
              replication_factor: 1
              ring:
                kvstore:
                  store: inmemory

            ingester:
              lifecycler:
                ring:
                  kvstore:
                    store: inmemory
                  replication_factor: 1
              chunk_idle_period: 5m
              chunk_retain_period: 30s
              wal:
                enabled: true
                dir: ${config.devenv.state}/loki/wal

            schema_config:
              configs:
                - from: 2024-01-01
                  store: tsdb
                  object_store: filesystem
                  schema: v13
                  index:
                    prefix: index_
                    period: 24h

            storage_config:
              tsdb_shipper:
                active_index_directory: ${config.devenv.state}/loki/index
                cache_location: ${config.devenv.state}/loki/cache
              filesystem:
                directory: ${config.devenv.state}/loki/chunks

            compactor:
              working_directory: ${config.devenv.state}/loki/compactor
              compaction_interval: 10m

            limits_config:
              retention_period: 1h
              max_query_lookback: 1h
          ''}
      '';
    };

    pyroscope = {
      ports = {
        http.allocate = 4040;
        # dskit binds gRPC unconditionally; without an allocated port two
        # worktrees collide on the 9095 default and the second one gives up.
        # The raft metastore (localhost:9099) and gossip port (7946) are other
        # fixed defaults two worktrees collide on.
        grpc.allocate = 9095;
        raft.allocate = 9099;
        memberlist.allocate = 7946;
      };

      # /ready reports real component health: the metastore, segment-writer and
      # ingester min-ready waits are disabled (single instance) and the raft
      # state is wiped on start (ports move), so it turns 200 within seconds
      # and fails when the metastore does.
      ready = {
        initial_delay = 3;
        period = 5;
        probe_timeout = 3;
        failure_threshold = 10;
        http.get = {
          port = pyroscopePorts.http.value;
          path = "/ready";
        };
      };

      shutdown.grace = 20;

      exec = ''
        set -e

        pyro_state=${pkgs.lib.escapeShellArg "${config.devenv.state}/pyroscope"}
        metastore_dir="$pyro_state/metastore"
        raft_dir="$metastore_dir/raft"
        # Not inside $pyro_state: the filesystem storage backend scans its
        # direct children as tenants, and a stray file there breaks
        # store-gateway block synchronization.
        raft_addr_file=${pkgs.lib.escapeShellArg "${config.devenv.state}/pyroscope-raft-address"}
        # The raft voter config persisted under $raft_dir includes the bound
        # port; when the allocator moves the port the stored config can never
        # match again and no leader is elected. Track the address outside the
        # metastore and wipe it only when it changed, so same-address
        # restarts and startup retries keep the index.
        raft_addr='localhost:${toString pyroscopePorts.raft.value}'

        # An unreadable marker must not read as a changed address: that would
        # delete a metastore that may still match.
        recorded_addr=
        if [ -e "$raft_addr_file" ] && ! recorded_addr=$(cat -- "$raft_addr_file"); then
          echo "pyroscope: cannot read $raft_addr_file; refusing to reset the metastore" >&2
          exit 1
        fi

        if [ "$recorded_addr" = "$raft_addr" ]; then
          :
        elif [ ! -e "$metastore_dir" ]; then
          mkdir -p "$pyro_state"
          printf '%s\n' "$raft_addr" > "$raft_addr_file"
        else
          # No address on record (state from the old always-wipe layout) or a
          # changed address: the metastore index/raft state is incompatible,
          # so migrate it away once. Profile data under data/ is unrelated
          # and stays.
          rm -rf -- "$metastore_dir"
          mkdir -p "$pyro_state"
          printf '%s\n' "$raft_addr" > "$raft_addr_file"
        fi

        mkdir -p "$pyro_state"/{data,data-compactor}
        mkdir -p "$metastore_dir"/{data,raft}
        mkdir -p "$pyro_state/pyroscope-sync"

        # Pyroscope's dskit tracing init fails on conflicting OTel schema URLs
        # (1.43.0 vs 1.41.0) when it inherits the shell-wide OTLP endpoint and
        # falls back to the SDK; it does not need to trace itself.
        unset OTEL_EXPORTER_OTLP_ENDPOINT

        exec ${pkgs.pyroscope}/bin/pyroscope \
          -config.file=${pkgs.writeText "pyroscope.yaml" ''
            server:
              http_listen_port: ${toString pyroscopePorts.http.value}
              grpc_listen_port: ${toString pyroscopePorts.grpc.value}

            metastore:
              # The metastore client dials this address; it must track the
              # moved gRPC port, not the 9095 default.
              address: 127.0.0.1:${toString pyroscopePorts.grpc.value}
              raft:
                server_id: localhost:${toString pyroscopePorts.raft.value}
                bind_address: localhost:${toString pyroscopePorts.raft.value}
                advertise_address: localhost:${toString pyroscopePorts.raft.value}

            storage:
              backend: filesystem
              filesystem:
                dir: ${config.devenv.state}/pyroscope

            pyroscopedb:
              data_path: ${config.devenv.state}/pyroscope/data

            compactor:
              data_dir: ${config.devenv.state}/pyroscope/data-compactor

            memberlist:
              bind_addr:
                - 127.0.0.1
              bind_port: ${toString pyroscopePorts.memberlist.value}
              abort_if_cluster_join_fails: false
          ''} \
          -blocks-storage.bucket-store.sync-dir="$pyro_state/pyroscope-sync" \
          -metastore.data-dir="$metastore_dir/data" \
          -metastore.raft.dir="$raft_dir" \
          -metastore.raft.snapshots-dir="$raft_dir" \
          -metastore.min-ready-duration=0 \
          -segment-writer.min-ready-duration=0 \
          -ingester.min-ready-duration=0 \
          -target=all \
          -self-profiling.disable-push=true
      '';
    };


    grafana = {
      ports.http.allocate = 3000;

      ready = {
        initial_delay = 3;
        probe_timeout = 5;
        failure_threshold = 10;
        http.get = {
          port = grafanaPorts.http.value;
          path = "/api/health";
        };
      };

      after = [
        "devenv:processes:tempo"
        "devenv:processes:loki"
        "devenv:processes:prometheus"
        "devenv:processes:pyroscope"
      ];

      exec = ''
        mkdir -p ${config.devenv.state}/grafana/data
        mkdir -p ${config.devenv.state}/grafana/logs
        mkdir -p ${config.devenv.state}/grafana/plugins
        mkdir -p ${config.devenv.state}/grafana/provisioning/datasources

        rm -f ${config.devenv.state}/grafana/provisioning/datasources/datasources.yaml
        cat ${grafanaDatasources} > ${config.devenv.state}/grafana/provisioning/datasources/datasources.yaml
        chmod 644 ${config.devenv.state}/grafana/provisioning/datasources/datasources.yaml

        export GF_PATHS_DATA=${config.devenv.state}/grafana/data
        export GF_PATHS_LOGS=${config.devenv.state}/grafana/logs
        export GF_PATHS_PLUGINS=${config.devenv.state}/grafana/plugins
        export GF_PATHS_PROVISIONING=${config.devenv.state}/grafana/provisioning
        export GF_SERVER_HTTP_PORT=${toString grafanaPorts.http.value}
        export GF_AUTH_ANONYMOUS_ENABLED=true
        export GF_AUTH_ANONYMOUS_ORG_ROLE=Admin
        export GF_SECURITY_ADMIN_PASSWORD=admin

        exec ${pkgs.grafana}/bin/grafana server \
          --homepath ${pkgs.grafana}/share/grafana \
          --config ${pkgs.grafana}/share/grafana/conf/defaults.ini
      '';
    };

    website = {
      cwd = "${config.devenv.root}/website";
      ports.http.allocate = 3001;

      ready = {
        initial_delay = 10;
        failure_threshold = 10;
        http.get = {
          port = websitePorts.http.value;
          path = "/";
        };
      };

      after = [ "website:install" ];

      exec = "exec bun run dev -- --port ${toString websitePorts.http.value}";
    };

    # `bun run storybook` pins `-p 6006`, so pass the allocated port to the
    # binary directly after running its locale prerequisite.
    storybook = {
      cwd = "${config.devenv.root}/website";
      ports.http.allocate = 6006;

      ready = {
        initial_delay = 15;
        failure_threshold = 20;
        timeout = 300;
        http.get = {
          port = storybookPorts.http.value;
          path = "/";
        };
      };

      after = [ "website:install" ];

      exec = ''
        bun run prestorybook &&
          exec bun --bun ./node_modules/.bin/storybook dev -p ${toString storybookPorts.http.value}
      '';
    };

    # The full export as Cloudflare serves it, started only by name. The build
    # is part of `exec` because devenv also runs the `after` tasks of disabled
    # processes, so a build task would run on every plain `devenv up`.
    docs-preview = {
      start.enable = false;
      cwd = config.devenv.root;
      ports.http.allocate = 8787;

      # Allows 30 minutes for a first build without a Cargo cache.
      ready = {
        failure_threshold = 180;
        http.get = {
          port = docsPreviewPorts.http.value;
          path = "/en/";
        };
      };

      # A restart would repeat a failed build.
      restart.on = "never";

      after = [ "root:install" "website:install" "cadmuscli:install" ];

      exec = ''
        cadmuscli docs &&
          exec wrangler dev --ip 127.0.0.1 --port ${toString docsPreviewPorts.http.value} --show-interactive-dev-session=false
      '';
    };

    # WireMock for the reader.dict purchase API, started only by name.
    # The nixpkgs wiremock launcher runs `java -jar`, which ignores the class
    # path, so java is started by hand to load the state extension.
    reader-dict-mock = {
      start.enable = false;
      ports.http.allocate = 8089;

      ready = {
        initial_delay = 2;
        period = 2;
        failure_threshold = 15;
        http.get = {
          port = readerDictMockPorts.http.value;
          path = "/__admin/health";
        };
      };

      # Listens on every interface so a Kobo with a test build can reach it.
      # State lasts a week because the extension forgets it after 60 minutes,
      # which would drop purchases during a session.
      exec = ''
        export WIREMOCK_STATE_EXTENSION_CONTEXT_EXPIRATION_SEC=604800
        exec ${pkgs.jre_headless}/bin/java -cp ${wiremockStateExtensionJar}:${pkgs.wiremock}/share/wiremock/wiremock.jar wiremock.Run \
          --port ${toString readerDictMockPorts.http.value} \
          --bind-address 0.0.0.0 \
          --root-dir ${config.devenv.root}/nix/reader-dict-mock \
          --global-response-templating \
          --disable-banner
      '';
    };

  };

  # Tasks for building components with proper dependencies
  tasks = {
    # Install root dependencies (mmdc/puppeteer for guide diagrams)
    "root:install" = {
      exec = "cd ${config.devenv.root} && bun install";
      execIfModified = [
        "package.json"
        "bun.lock"
      ];
      before = [ "devenv:enterShell" ];
    };

    # Build the embedded documentation EPUB from the Markdown sources
    # Only rebuilds when its inputs have changed (tracked via content hash)
    "docs:build" = {
      exec = "cadmuscli docs --epub-only";
      execIfModified = [
        "docs/**"
        "CHANGELOG.md"
        "build-scripts/**/*.md"
        "contrib/Settings-sample.toml"
        "crates/core/tests/encryption_examples/**"
        "website/lib/guide/**"
        "website/scripts/build-epub.mjs"
        "website/scripts/build-guide-diagrams.mjs"
        "website/components/guide/media/diagram-id.mjs"
        "website/package.json"
        "website/bun.lock"
        "package.json"
        "bun.lock"
        "scripts/install-chrome-headless-shell.mjs"
        "Cargo.lock"
        "xtask/src/tasks/docs.rs"
      ];
      after = [ "root:install" "website:install" ];
    };

    # Build for Kobo with cross-compilation
    "build:kobo" = {
      exec = "cadmuscli build-kobo";
      after = [ "docs:build" ];
    };

    # Install website dependencies (only when package files change)
    "website:install" = {
      exec = "cd ${config.devenv.root}/website && bun install";
      execIfModified = [
        "website/package.json"
        "website/bun.lock"
      ];
      before = [ "devenv:enterShell" ];
    };

    # Install shared agent plugin dependencies when package files or node_modules change.
    "agent-plugins:install" = {
      exec = "cd ${config.devenv.root}/.agents/plugins && bun install";
      execIfModified = [
        ".agents/plugins/package.json"
        ".agents/plugins/bun.lock"
        ".agents/plugins/node_modules"
      ];
      before = [ "devenv:enterShell" ];
    };

    # Install the upstream `kumo-design` skill (not shipped in the `@cloudflare/kumo` package)
    # from the Kumo release tag matching the website's Kumo version. Output is
    # gitignored. A fetch failure warns instead of blocking shell entry.
    "kumo-skill:install" = {
      exec = ''
        dir="${config.devenv.root}/.agents/skills/kumo-design"
        mkdir -p "$dir"
        tmp="$(mktemp)"
        if ${pkgs.curl}/bin/curl -fsSL --retry 2 -o "$tmp" \
          "https://raw.githubusercontent.com/cloudflare/kumo/%40cloudflare/kumo%40${kumoVersion}/skills/kumo-design/SKILL.md"; then
          mv "$tmp" "$dir/SKILL.md"
          chmod 644 "$dir/SKILL.md"
          echo "${kumoVersion}" > "$dir/.version"
        else
          rm -f "$tmp"
          echo "warning: could not install the kumo-design skill (${kumoVersion})" >&2
        fi
      '';
      status = ''
        test -f "${config.devenv.root}/.agents/skills/kumo-design/SKILL.md" &&
          test "$(cat "${config.devenv.root}/.agents/skills/kumo-design/.version" 2>/dev/null)" = "${kumoVersion}"
      '';
      before = [ "devenv:enterShell" ];
    };

    # Install the upstream `fumadocs` skill from the Fumadocs release tag
    # matching fumadocsVersion. Output is gitignored. A fetch failure warns
    # instead of blocking shell entry.
    "fumadocs-skill:install" = {
      exec = ''
        dir="${config.devenv.root}/.agents/skills/fumadocs"
        mkdir -p "$dir"
        tmp="$(mktemp)"
        if ${pkgs.curl}/bin/curl -fsSL --retry 2 -o "$tmp" \
          "https://raw.githubusercontent.com/fuma-nama/fumadocs/fumadocs%40${fumadocsVersion}/skills/fumadocs/SKILL.md"; then
          mv "$tmp" "$dir/SKILL.md"
          chmod 644 "$dir/SKILL.md"
          echo "${fumadocsVersion}" > "$dir/.version"
        else
          rm -f "$tmp"
          echo "warning: could not install the fumadocs skill (${fumadocsVersion})" >&2
        fi
      '';
      status = ''
        test -f "${config.devenv.root}/.agents/skills/fumadocs/SKILL.md" &&
          test "$(cat "${config.devenv.root}/.agents/skills/fumadocs/.version" 2>/dev/null)" = "${fumadocsVersion}"
      '';
      before = [ "devenv:enterShell" ];
    };

    # Release cadmuscli on PATH; rebuild when xtask or a crate it uses changes.
    "cadmuscli:install" = {
      exec = ''
        cargo build -p xtask --release
        target_dir="''${CARGO_TARGET_DIR:-$DEVENV_ROOT/target}"
        case "$target_dir" in
        /*) ;;
        *) target_dir="$DEVENV_ROOT/$target_dir" ;;
        esac
        mkdir -p "$DEVENV_STATE/bin" "$DEVENV_STATE/completions"
        ln -sfn "$target_dir/release/cadmuscli" "$DEVENV_STATE/bin/cadmuscli"
        test -e "$DEVENV_STATE/bin/cadmuscli"
        "$DEVENV_STATE/bin/cadmuscli" completions zsh --output-dir "$DEVENV_STATE/completions"
        "$DEVENV_STATE/bin/cadmuscli" completions bash --output-dir "$DEVENV_STATE/completions"
      '';
      execIfModified = [
        "xtask/**"
        "crates/build-deps/**"
        "crates/fs/**"
        "crates/http/**"
        "Cargo.lock"
        "Cargo.toml"
        "${config.env.DEVENV_STATE}/bin/cadmuscli"
      ];
      before = [
        "devenv:enterShell"
        "docs:build"
      ];
    };

  };

  # Scripts are simple aliases that invoke cadmuscli commands
  scripts = {
    # Build complete documentation website (Cargo docs + Next.js)
    cadmus-docs-build.exec = ''
      cadmuscli docs
    '';

    # `devenv up` supervises these (readiness, restart on crash); running the
    # dev command by hand gets neither.
    cadmus-docs-serve.exec = ''
      exec devenv --profile slim up website
    '';

    cadmus-storybook.exec = ''
      exec devenv --profile slim up storybook
    '';

    # `--wait` returns when processes are settled; check phases below to gate
    # work on actual readiness.
    cadmus-process-status.exec = ''
      set -e

      manager_pid() { cat ${managerPidFile} 2>/dev/null || true; }

      # The calling shell may predate the running manager and still carry the
      # base ports; re-evaluate this script against the live manager so the
      # URLs below are the ones the stack actually listens on. The manager pid
      # is captured before that evaluation so a replacement is caught below.
      if [ "''${CADMUS_DEVENV_LIVE_ENV:-}" != 1 ]; then
        exec devenv --profile slim shell -- env CADMUS_DEVENV_LIVE_ENV=1 \
          CADMUS_DEVENV_MANAGER_PID="$(manager_pid)" cadmus-process-status "$@"
      fi

      # `devenv processes wait` reports settled — it also counts never-started,
      # exited and given-up processes — not readiness, and `set -e` must not
      # cut the report short when it fails.
      status=0
      if [ "''${1:-}" = "--wait" ]; then
        ${waitForStack} || {
          status=1
          echo "cadmus-process-status: wait did not settle within 120s; see process phases below" >&2
        }
      fi

      echo "URLs:"
      for name in \
        OTEL_EXPORTER_OTLP_ENDPOINT PYROSCOPE_SERVER_URL LOKI_URL TEMPO_URL \
        PROMETHEUS_URL GRAFANA_URL WEBSITE_URL STORYBOOK_URL DOCS_PREVIEW_URL \
        READER_DICT_MOCK_URL; do
        printf '  %-26s %s\n' "$name" "$(printenv "$name" || true)"
      done
      echo ""

      echo "Processes:"
      for name in \
        opentelemetry-collector tempo loki prometheus pyroscope grafana \
        website storybook; do
        if detail=$(devenv processes status "$name" 2>&1); then
          phase=$(printf '%s\n' "$detail" | sed -n 's/^Phase: *//p')
          printf '  %-26s %s\n' "$name" "$phase"
          if [ "$phase" != "ready" ]; then
            status=1
          fi
        else
          printf '  %-26s not running (%s; logs: $DEVENV_STATE/logs/%s.stdout.log)\n' \
            "$name" "$detail" "$name"
          status=1
        fi
      done

      # docs-preview and reader-dict-mock start only by name; when not started
      # their status is not a failure and their health check is skipped.
      docs_preview_health=0
      reader_dict_mock_health=0
      for name in docs-preview reader-dict-mock; do
        if detail=$(devenv processes status "$name" 2>&1); then
          phase=$(printf '%s\n' "$detail" | sed -n 's/^Phase: *//p')
          printf '  %-26s %s\n' "$name" "$phase"
          case "$phase" in
            not_started|stopped) ;;
            *)
              case "$name" in
                docs-preview) docs_preview_health=1 ;;
                reader-dict-mock) reader_dict_mock_health=1 ;;
              esac
              if [ "$phase" != "ready" ]; then
                status=1
              fi
              ;;
          esac
        else
          printf '  %-26s not running (%s; logs: $DEVENV_STATE/logs/%s.stdout.log)\n' \
            "$name" "$detail" "$name"
        fi
      done
      echo ""

      echo "Health:"
      check() {
        label=$1
        url=$2
        if curl -fsS --max-time 5 "$url" >/dev/null; then
          printf '  %-26s ok\n' "$label"
        else
          printf '  %-26s FAILED (%s; logs: $DEVENV_STATE/logs/%s.stdout.log)\n' \
            "$label" "$url" "$label"
          status=1
        fi
      }

      check opentelemetry-collector "http://127.0.0.1:${toString otelPorts.health.value}/"
      check tempo "$TEMPO_URL/ready"
      check loki "$LOKI_URL/ready"
      check prometheus "$PROMETHEUS_URL/-/ready"
      check pyroscope "$PYROSCOPE_SERVER_URL/ready"
      check grafana "$GRAFANA_URL/api/health"
      check website "$WEBSITE_URL/"
      check storybook "$STORYBOOK_URL/"
      if [ "$docs_preview_health" = 1 ]; then
        check docs-preview "$DOCS_PREVIEW_URL/en/"
      fi
      if [ "$reader_dict_mock_health" = 1 ]; then
        check reader-dict-mock "$READER_DICT_MOCK_URL/__admin/health"
      fi

      if [ "$(manager_pid)" != "''${CADMUS_DEVENV_MANAGER_PID-}" ]; then
        echo "cadmus-process-status: the process manager was replaced while reporting, so the URLs above may be stale; rerun cadmus-process-status" >&2
        exit 1
      fi

      exit "$status"
    '';

    cadmus-docs-preview.exec = ''
      exec devenv --profile slim up docs-preview
    '';

    # Build for Kobo device
    cadmus-build-kobo.exec = ''
      cadmuscli build-kobo "$@"
      cadmuscli docs
      cadmuscli dist
    '';

    # Typecheck, test, and format-check the shared agent plugin core and its
    # OpenCode/OMP adapters.
    cadmus-agent-plugins-check.exec = ''
      cd ${config.devenv.root}/.agents/plugins
      bun run typecheck
      bun run test
      bun run format
    '';

    # Inspect and recover the sccache daemon. `restart` clears a server left
    # behind by an sccache upgrade ("Mismatch of client/server versions?") and
    # applies changed server-side settings such as SCCACHE_CACHE_SIZE.
    #
    # `--stop-server` returns as soon as shutdown is requested, and a lone
    # `--stop-server` failure means no server was running. Repeat the request
    # until it can no longer reach the server, so a replacement never runs
    # alongside a draining one sharing the same cache directory.
    cadmus-sccache.exec = ''
      set -e

      case "''${1:-stats}" in
        stats) exec sccache --show-adv-stats ;;
        reset) exec sccache --zero-stats ;;
        restart)
          if sccache --stop-server >/dev/null 2>&1; then
            stopped=0
            for _ in $(seq 1 100); do
              if ! sccache --stop-server >/dev/null 2>&1; then
                stopped=1
                break
              fi
              sleep 0.1
            done
            if [ "$stopped" -ne 1 ]; then
              echo "cadmus-sccache: sccache still accepts requests after 10s; not starting a second server" >&2
              exit 1
            fi
          fi
          exec sccache --start-server
          ;;
        log) exec tail -n "''${2:-50}" -f "$SCCACHE_ERROR_LOG" ;;
        *)
          echo "usage: cadmus-sccache [stats|reset|restart|log [lines]]" >&2
          exit 2
          ;;
      esac
    '';

    # Run clippy filtered to lines changed relative to master
    cadmus-clippy.exec = ''
      cadmuscli clippy --github-report --diff-branch master "$@"
    '';

    # Run emulator with OTEL instrumentation
    cadmus-dev-otel.exec = ''
      set -e

      manager_pid() { cat ${managerPidFile} 2>/dev/null || true; }

      # Same as `cadmus-process-status`: the emulator must be launched with
      # the OTLP endpoint the running manager resolved, not a stale shell's.
      if [ "''${CADMUS_DEVENV_LIVE_ENV:-}" != 1 ]; then
        exec devenv --profile slim shell -- env CADMUS_DEVENV_LIVE_ENV=1 \
          CADMUS_DEVENV_MANAGER_PID="$(manager_pid)" cadmus-dev-otel "$@"
      fi

      echo ""
      echo "Stack URLs and health: run 'cadmus-process-status'."
      echo ""

      if ! ${waitForStack}; then
        echo "Observability stack did not settle within 120s. Start it with 'devenv up' in another terminal." >&2
        exit 1
      fi

      # `devenv processes wait` also treats never-started, exited and given-up
      # processes as settled, so gate on each process actually reporting ready.
      for name in \
        opentelemetry-collector tempo loki prometheus pyroscope grafana; do
        if ! detail=$(devenv processes status "$name" 2>&1); then
          echo "cadmus-dev-otel: $name is not running ($detail; logs: $DEVENV_STATE/logs/$name.stdout.log)." >&2
          exit 1
        fi
        phase=$(printf '%s\n' "$detail" | sed -n 's/^Phase: *//p')
        if [ "$phase" != "ready" ]; then
          echo "cadmus-dev-otel: $name is ''${phase:-unknown} (logs: $DEVENV_STATE/logs/$name.stdout.log)." >&2
          exit 1
        fi
      done
      echo ""

      echo "Ensuring documentation is built..."
      devenv tasks run docs:build
      echo ""

      # The docs build can take minutes; a manager replaced meanwhile may have
      # moved the collector, and the emulator would export to the old port.
      if [ "$(manager_pid)" != "''${CADMUS_DEVENV_MANAGER_PID-}" ]; then
        echo "cadmus-dev-otel: the process manager was replaced since startup, so the OTLP endpoint may be stale; rerun cadmus-dev-otel" >&2
        exit 1
      fi

      echo "Starting instrumented emulator..."
      echo "   Traces will be visible in Grafana → Explore → Tempo"
      echo "   Heap profiles will be visible in Grafana → Explore → Pyroscope"
      echo ""

      cadmuscli run-emulator --features telemetry,test
    '';

    # Run instrumented tests; writes target/coverage/lcov.info
    cadmus-test-coverage.exec = ''
      cd "$DEVENV_ROOT"
      if [ $# -eq 0 ]; then
        set -- --features emulator
      fi
      cadmuscli test --coverage "$@"
    '';

    # Project-wide HTML from last coverage run (no re-test)
    cadmus-coverage-show.exec = ''
      set -e
      cd "$DEVENV_ROOT"
      if ! cargo llvm-cov report --html \
        --ignore-filename-regex '(thirdparty/|mupdf_wrapper/|build\.rs)'; then
        echo "No coverage data. Run 'cadmus-test-coverage' first." >&2
        exit 1
      fi
      ${openHtml "target/llvm-cov/html/index.html"}
    '';

    # Patch HTML vs base branch (no re-test). Branch from $1 or $CADMUS_DEFAULT_BRANCH.
    cadmus-coverage-diff.exec = ''
      set -e
      cd "$DEVENV_ROOT"
      BRANCH="''${1:-$CADMUS_DEFAULT_BRANCH}"
      LCOV="target/coverage/lcov.info"
      if [ ! -f "$LCOV" ]; then
        echo "No coverage data. Run 'cadmus-test-coverage' first." >&2
        exit 1
      fi
      case "$BRANCH" in
        origin/*) COMPARE_BRANCH="$BRANCH" ;;
        *) COMPARE_BRANCH="origin/$BRANCH" ;;
      esac
      mkdir -p target/coverage
      diff-cover "$LCOV" \
        --compare-branch "$COMPARE_BRANCH" \
        --format "html:target/coverage/diff-coverage.html"
      ${openHtml "target/coverage/diff-coverage.html"}
    '';
  };

  enterShell = ''
    echo "Cadmus development environment"
    echo ""
    echo "Available commands:"
    echo "  cadmus-docs-build     - Build complete documentation portal"
    echo "  cadmus-docs-preview   - Build the full site and serve it like production"
    echo "  cadmus-docs-serve     - Serve website locally ($WEBSITE_URL)"
    echo "  cadmuscli run-emulator - Run the emulator${pkgs.lib.optionalString (!config.cadmus.setup.enable) " (after setup)"}"
    echo "  cargo test            - Run tests${pkgs.lib.optionalString (!config.cadmus.setup.enable) " (after setup)"}"
    echo ""
    echo "Coverage (diff base: $CADMUS_DEFAULT_BRANCH):"
    echo "  cadmus-test-coverage  - Run tests with llvm-cov instrumentation"
    echo "  cadmus-coverage-show  - Project-wide HTML report (after test-coverage)"
    echo "  cadmus-coverage-diff  - Patch HTML vs origin/\$CADMUS_DEFAULT_BRANCH or [branch] arg"
    echo ""
    echo "cadmuscli commands (cadmuscli <cmd> --help for options):"
    echo "  cadmus-clippy             - Lint lines changed vs master (reviewdog)"
    echo "  cadmuscli bundle          - Package KoboRoot.tgz"
    echo "  cadmuscli clippy          - Lint across feature matrix"
    echo "  cadmuscli dist            - Assemble Kobo distribution"
    echo "  cadmuscli docs            - Build documentation portal"
    echo "  cadmuscli fmt             - Check formatting"
    echo "  cadmuscli list-devices    - List Cadmus devices on the LAN"
    echo "  cadmuscli test            - Test across feature matrix"
    echo "  cargo xtask still works as a debug cargo run alias."
    echo ""
  ''
  + ''
    export PATH="${config.env.DEVENV_STATE}/bin:${linaroToolchain}/bin:$PATH"

    _cadmuscli_completions="${config.env.DEVENV_STATE}/completions"
    if [ -d "$_cadmuscli_completions" ]; then
      if [ -n "''${BASH_VERSION:-}" ] && [ -f "$_cadmuscli_completions/cadmuscli.bash" ]; then
        . "$_cadmuscli_completions/cadmuscli.bash"
      fi
      _cadmuscli_zshrc="${config.env.DEVENV_DOTFILE}/zsh/.zshrc"
      _cadmuscli_zsh_marker="# cadmuscli shell completions"
      if [ -f "$_cadmuscli_zshrc" ] && ! grep -q "$_cadmuscli_zsh_marker" "$_cadmuscli_zshrc"; then
        printf '%s\n' \
          "" \
          '# cadmuscli shell completions' \
          'if [[ -n "$DEVENV_STATE" && -f "$DEVENV_STATE/completions/_cadmuscli" ]]; then' \
          '  fpath=("$DEVENV_STATE/completions" $fpath)' \
          '  autoload -Uz compinit' \
          '  compinit -C' \
          '  autoload -Uz _cadmuscli' \
          '  compdef _cadmuscli cadmuscli' \
          'fi' \
          >> "$_cadmuscli_zshrc"
      fi
    fi

    echo "Cross-compilation:"
    echo "  cadmus-build-kobo         - Build for Kobo (cross-compile + dist)"
    echo "  cadmuscli build-kobo      - Cross-compile Cadmus for Kobo"
    echo "  Linaro toolchain: $(which arm-linux-gnueabihf-gcc 2>/dev/null || echo 'not found')"
    echo ""
  ''
  + ''
    echo "Observability (OTEL):"
    echo "  devenv up                - Start all services (inc. observability stack)"
    echo "  cadmus-process-status    - Print URLs, process state and health"
    echo "  cadmus-dev-otel          - Build & run emulator with OTEL enabled"
    echo ""
    echo "  Grafana:    $GRAFANA_URL (admin/admin)"
    echo "  Tempo:      $TEMPO_URL"
    echo "  Loki:       $LOKI_URL"
    echo "  Prometheus: $PROMETHEUS_URL"
    echo "  Pyroscope:  $PYROSCOPE_SERVER_URL"
    echo "  OTLP:       $OTEL_EXPORTER_OTLP_ENDPOINT"
    echo ""
    echo "  Ports are allocated: with a manager running, 'devenv up' and this"
    echo "  shell print the same resolved ports; otherwise the base ports apply."
    echo ""
    echo "Docs site:"
    echo "  cadmus-docs-serve        - Next dev server ($WEBSITE_URL)"
    echo "  cadmus-storybook         - Storybook ($STORYBOOK_URL)"
    echo "  cadmus-docs-preview      - Full site, built first ($DOCS_PREVIEW_URL)"
    echo ""
    echo "reader.dict mock:"
    echo "  devenv up reader-dict-mock - Start the reader.dict mock ($READER_DICT_MOCK_URL)"
    echo ""
    echo "Build cache (sccache, incremental compilation disabled):"
    echo "  cadmus-sccache        - stats|reset|restart|log"
    echo ""
  ''
  # devenv leaves `RUST_SRC_PATH` unset when the toolchain has its own sysroot
  # and no known source path; nothing to link in that case.
  + pkgs.lib.optionalString (config.env.RUST_SRC_PATH != null) ''
    echo "Linking rust source for stable access"
    # rm first: `ln -fs` follows an existing symlink-to-directory and tries to
    # create the link inside it, which fails on the read-only nix store.
    rm -f ${config.env.DEVENV_STATE}/rust-lib-src
    ln -s ${config.env.RUST_SRC_PATH} ${config.env.DEVENV_STATE}/rust-lib-src
  '';

  # https://devenv.sh/tests/
  enterTest = ''
    set -e
    export PATH="${config.env.DEVENV_STATE}/bin:$PATH"
    cadmuscli test --features emulator
    cadmuscli test --features kobo
  '';

  treefmt = {
    enable = true;
    config = {
      programs = {
        rustfmt.enable = true;
        shellcheck.enable = true;
        # treefmt-nix sets no shfmt flags by default (tabs, no -s); match CI's
        # `shfmt -i 2 -ci` in .github/workflows/shell.yml.
        shfmt = {
          enable = true;
          indent_size = 2;
        };
        yamllint = {
          enable = true;
          settings.extends = "default";
          settings.rules = {
            line-length = "disable";
            comments = "disable";
            document-start = "disable";
            new-line-at-end-of-file = "disable";
            truthy = "disable";
          };
        };
        rumdl-check.enable = true;
      };

      settings = {
        excludes = [
          ".sqlx/**"
          "doc/**"
          "docs/i18n/**"
        ];
        formatter = {
          # Biome uses the repo's own biome.json; treefmt-nix's module would
          # pass a generated config instead. Markdown belongs to rumdl.
          biome = {
            command = "${pkgs.biome}/bin/biome";
            options = [
              "check"
              "--write"
              "--no-errors-on-unmatched"
              "--config-path"
              "biome.json"
            ];
            includes = [
              "*.ts"
              "*.tsx"
              "*.mts"
              "*.cts"
              "*.js"
              "*.jsx"
              "*.mjs"
              "*.cjs"
              "*.json"
              "*.jsonc"
              "*.yaml"
              "*.yml"
              "*.css"
            ];
          };

          # treefmt-nix supplies -w, -i (via programs.shfmt.indent_size) and
          # the file globs. Formatter settings are open submodules that merge
          # rather than replace, so this only adds what the module has no
          # option for: CI's -ci case indent.
          shfmt = {
            options = [ "-ci" ];
          };

          # actionlint does not support ignore patterns in its config file;
          # the -ignore flag must be passed on the command line, so we define
          # the formatter manually. Patterns live in
          # .github/lint/actionlint-ignore.txt, shared with CI (see
          # actions-lint.yml), rather than being duplicated here.
          actionlint = {
            command = "${pkgs.actionlint}/bin/actionlint";
            options = pkgs.lib.concatMap (pattern: [
              "-ignore"
              pattern
            ]) actionlintIgnorePatterns;
            includes = [
              ".github/workflows/*.yml"
              ".github/workflows/*.yaml"
            ];
          };
        };
      };
    };
  };

  git-hooks.hooks = {
    treefmt.enable = true;
    coderabbit-schema = {
      enable = true;
      name = "CodeRabbit schema";
      files = "^\\.coderabbit\\.yaml$";
      entry = "${pkgs.check-jsonschema}/bin/check-jsonschema --schemafile https://coderabbit.ai/integrations/schema.v2.json .coderabbit.yaml";
      pass_filenames = false;
    };
    biome = {
      enable = true;
      name = "biome";
      entry = "sh -c 'cd ${config.devenv.root} && bun --bun ./node_modules/.bin/biome lint .'";
      files = "^.*\\.(ts|tsx|mts|cts|js|jsx|mjs|cjs|json|jsonc|yaml|yml|css)$";
      types_or = pkgs.lib.mkForce [ ];
      language = "system";
      pass_filenames = false;
    };
    oxlint = {
      enable = true;
      name = "oxlint";
      entry = "sh -c 'cd ${config.devenv.root} && bun --bun ./node_modules/.bin/oxlint --config website/.oxlintrc.json website'";
      files = "^website/(.*\\.(ts|tsx|mts|cts|js|jsx|mjs|cjs)|\\.oxlintrc\\.json)$";
      types_or = pkgs.lib.mkForce [ ];
      language = "system";
      pass_filenames = false;
    };
  };
}
