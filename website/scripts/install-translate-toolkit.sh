#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
venv="$root/.cache/translate-toolkit"

# Keep these pins in sync with devenv.nix; Renovate bumps both files together
# (renovate.jsonc, group `translate-toolkit`).
translate_toolkit_version="3.21.4"
markdown_it_py_version="4.4.0"

if [ -x "$venv/bin/md2po" ]; then
  installed="$("$venv/bin/md2po" --version | awk '{print $2}')"
  if [ "$installed" = "$translate_toolkit_version" ]; then
    exit 0
  fi
fi

rm -rf "$venv"
python3 -m venv "$venv"
"$venv/bin/pip" install --disable-pip-version-check --quiet \
  "translate-toolkit==$translate_toolkit_version" \
  "markdown-it-py==$markdown_it_py_version"
