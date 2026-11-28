#!/usr/bin/env bash

# shellcheck disable=SC1091

set -euo pipefail

SCRIPT_DIR="$(cd -P -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
readonly SCRIPT_DIR
source "${SCRIPT_DIR}/libs/common.sh"
source "${SCRIPT_DIR}/libs/windows/msvc.sh"

# Functions
parse_args() {
    while [[ $# -gt 0 ]]; do
        case "$1" in
        # Keep imports used only by other cfg targets until every target has been fixed.
        -k | --keep-unused-imports) keep_unused_imports=true ;;
        -w | --windows-msvc) windows_msvc=true ;;
        *)
            log_error "Unknown argument: $1"
            exit 1
            ;;
        esac
        shift
    done
}

# Run
# Keep the cross-compilation environment isolated from the calling shell.
main() (
    local keep_unused_imports=false
    local windows_msvc=false
    local log_suffix=''
    local sysroot
    local -a target_args=()

    parse_args "$@"
    cd -- "${REPO_ROOT}"

    if [[ "${windows_msvc}" == true ]]; then
        ensure_cargo_target x86_64-pc-windows-msvc
        load_windows_msvc_env
        target_args=(--target x86_64-pc-windows-msvc)
        log_suffix=' for Windows MSVC'
    else
        prepend_cargo_bin_to_path
        sysroot="$(rustc --print sysroot)"
        export LIBRARY_PATH="${sysroot}/lib${LIBRARY_PATH:+:${LIBRARY_PATH}}"
    fi

    # cargo xwin env resets RUSTFLAGS, so apply this after loading the environment.
    if [[ "${keep_unused_imports}" == true ]]; then
        export RUSTFLAGS="${RUSTFLAGS:+${RUSTFLAGS} }-Aunused_imports"
    fi

    log_info "Applying Dylint fixes${log_suffix}..."
    cargo dlint-fix "${target_args[@]}" --allow-dirty --allow-staged

    log_info "Applying Clippy fixes${log_suffix}..."
    cargo lint-fix "${target_args[@]}" --allow-dirty --allow-staged

    # Mordant cross-target support has not been verified; keep it out of the Windows MSVC flow.
    if [[ "${windows_msvc}" == false ]]; then
        log_info 'Applying Mordant fixes...'
        cargo mlint-fix --allow-dirty --allow-staged
    fi

    log_info 'Formatting Rust sources...'
    exec cargo format-fix
)

main "$@"
