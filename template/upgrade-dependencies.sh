#!/usr/bin/env bash

set -euo pipefail
shopt -s inherit_errexit

SCRIPT_DIR="$(cd -P -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
cd "${SCRIPT_DIR}"

[[ " $* " =~ ' -c ' ]] && rm -rf ./bun.lock ./node_modules

scripts/kit/run.sh update --latest
./modify-files-permissions.sh
