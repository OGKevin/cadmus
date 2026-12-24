{ config, lib, pkgs, ... }:

let
  inherit (lib) mkIf mkMerge mkOption types;

  cadmuscli = lib.escapeShellArg "${config.env.DEVENV_STATE}/bin/cadmuscli";
  repoRoot = lib.escapeShellArg config.devenv.root;
  sqlitePc = lib.escapeShellArg (
    "${config.devenv.root}/target/cadmus-build-deps/${
      pkgs.stdenv.hostPlatform.rust.rustcTargetSpec
    }/sqlite/lib/pkgconfig/sqlite3.pc"
  );

  # Setup tasks must never block shell entry: report the failure on stderr and
  # through devenv's task messages, then exit successfully so the shell opens.
  report = message: ''
    message=${lib.escapeShellArg message}
    printf '%s\n' "$message" >&2
    if [ -n "''${DEVENV_TASK_OUTPUT_FILE:-}" ]; then
      ${pkgs.jq}/bin/jq -n --arg message "$message" \
        '{devenv: {messages: [$message]}}' > "$DEVENV_TASK_OUTPUT_FILE" || true
    fi
  '';

  setupExec = step: args: ''
    cd ${repoRoot}
    if ! ${cadmuscli} ${args}; then
      ${report "${step} failed; rerun with: cadmuscli ${args}"}
      exit 0
    fi
  '';

  setupDocsExec = ''
    cd ${repoRoot}
    if [ ! -f ${sqlitePc} ]; then
      ${report "setup:docs skipped: native libraries are missing; run: cadmuscli build-libs && cadmuscli docs"}
      exit 0
    fi
    if ! ${cadmuscli} docs; then
      ${report "setup:docs failed; rerun with: cadmuscli docs"}
      exit 0
    fi
  '';
in
{
  options.cadmus.setup.enable = mkOption {
    type = types.bool;
    default = true;
    description = ''
      Run the one-time Cadmus setup tasks before the devenv shell opens.
    '';
  };

  config = mkMerge [
    {
      profiles.slim.module = {
        cadmus.setup.enable = false;
      };

      profiles.ci.extends = [ "slim" ];
    }

    (mkIf config.cadmus.setup.enable {
      tasks = {
        "setup:copy" = {
          exec = setupExec "setup:copy" "copy-from-main";
          after = [ "cadmuscli:install" ];
          before = [ "devenv:enterShell" ];
        };

        "setup:submodules" = {
          exec = setupExec "setup:submodules" "init-submodules";
          after = [ "setup:copy" ];
          before = [ "devenv:enterShell" ];
        };

        "setup:assets" = {
          exec = setupExec "setup:assets" "download-assets";
          after = [ "setup:copy" ];
          before = [ "devenv:enterShell" ];
        };

        "setup:libs" = {
          exec = setupExec "setup:libs" "build-libs";
          after = [ "setup:submodules" ];
          before = [ "devenv:enterShell" ];
        };

        "setup:fonts" = {
          exec = setupExec "setup:fonts" "download-fonts";
          after = [ "setup:submodules" "setup:libs" ];
          before = [ "devenv:enterShell" ];
        };

        "setup:docs" = {
          exec = setupDocsExec;
          after = [
            "setup:libs"
            "setup:fonts"
            "setup:assets"
            "root:install"
            "website:install"
          ];
          before = [ "devenv:enterShell" ];
          status = ''
            test -d ${lib.escapeShellArg "${config.devenv.root}/website/out"} &&
              test -f ${lib.escapeShellArg "${config.devenv.root}/docs/book/epub/Cadmus Documentation.epub"}
          '';
        };

        "website:install".after = [ "setup:copy" ];
        "agent-plugins:install".after = [ "setup:copy" ];
      };
    })
  ];
}
