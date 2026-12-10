#!/usr/bin/env bash

set -euo pipefail
shopt -s inherit_errexit

SCRIPT_DIR="$(cd -P -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"

exec "${SCRIPT_DIR}/scripts/kit/run.sh" "${SCRIPT_DIR}/scripts/cargo-xwin.ts" "$@"
