#!/usr/bin/env bash

set -euo pipefail
shopt -s inherit_errexit

SCRIPT_DIR="$(cd -P -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
cd "${SCRIPT_DIR}"

# Cleaned before Bun starts, since run.sh installs from bun.lock first; the script then needs fresh dependencies to load.
if [[ " $* " =~ ' -c ' ]]; then
    rm -rf ./Cargo.lock ./bun.lock ./node_modules ./target
    scripts/kit/run.sh install
fi

exec "${SCRIPT_DIR}/scripts/kit/run.sh" "${SCRIPT_DIR}/scripts/upgrade-dependencies.ts"
