#!/usr/bin/env bash

# shellcheck disable=SC1091

set -euo pipefail

SCRIPT_DIR="$(cd -P -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
readonly SCRIPT_DIR
source "${SCRIPT_DIR}/libs/common.sh"
source "${SCRIPT_DIR}/libs/windows/msvc.sh"

# Constants/Variables
readonly WINDOWS_TARGET='x86_64-pc-windows-msvc'
# Dylint and Mordant exit successfully on warnings, so checks look for compiler diagnostics instead.
readonly DIAGNOSTIC_PATTERN='^[^ ]+:[0-9]+:[0-9]+: (warning|error)'
readonly UNUSED_IMPORT_PATTERN='^[^ ]+:[0-9]+:[0-9]+: (warning|error): unused imports?:'

# Functions
parse_args() {
    local option

    while getopts ':ack' option; do
        case "${option}" in
        # Also cover Windows MSVC; imports are removed only when no target uses them.
        a) all_targets=true ;;
        # Report remaining findings without changing files.
        c) check_only=true ;;
        # Keep imports reported as unused, e.g. while cfg-specific code is still being written.
        k) keep_unused_imports=true ;;
        *)
            log_error "Unknown option: -${OPTARG}"
            exit 1
            ;;
        esac
    done

    shift $((OPTIND - 1))
    if [[ $# -gt 0 ]]; then
        log_error "Unexpected argument: $1"
        exit 1
    fi

    if [[ "${check_only}" == true && "${keep_unused_imports}" == true ]]; then
        log_error '-c and -k cannot be combined'
        exit 1
    fi
}

# Sets target_args and the toolchain environment; callers run it in a subshell so the Windows MSVC environment never
# leaks into another target. Failures are returned explicitly because some callers run where errexit does not apply.
setup_target() {
    local sysroot

    if [[ "$1" == windows ]]; then
        ensure_cargo_target "${WINDOWS_TARGET}" || return
        load_windows_msvc_env || return
        target_args=(--target "${WINDOWS_TARGET}")
    else
        prepend_cargo_bin_to_path
        sysroot="$(rustc --print sysroot)" || return
        export LIBRARY_PATH="${sysroot}/lib${LIBRARY_PATH:+:${LIBRARY_PATH}}"
        target_args=()
    fi
}

fix_target() (
    local target="$1"
    local keep_imports="$2"
    local -a target_args
    local -a fix_args

    setup_target "${target}" || return
    fix_args=("${target_args[@]}" --allow-dirty --allow-staged)

    # cargo xwin env resets RUSTFLAGS, so apply this after loading the environment.
    if [[ "${keep_imports}" == true ]]; then
        export RUSTFLAGS="${RUSTFLAGS:+${RUSTFLAGS} }-Aunused_imports"
    fi

    log_info "Applying Dylint fixes for ${target}..."
    cargo dlint-fix "${fix_args[@]}"

    log_info "Applying Clippy fixes for ${target}..."
    cargo lint-fix "${fix_args[@]}"

    # Mordant cross-target support has not been verified; keep it to the host, where target_args is empty.
    if [[ "${target}" == host ]]; then
        log_info 'Applying Mordant fixes...'
        cargo mlint-fix "${fix_args[@]}"
    fi

    log_info 'Formatting Rust sources...'
    cargo format-fix
)

# Prints the command's output and fails when it fails or reports any compiler diagnostic.
run_check() {
    local output
    local status=0

    output="$("$@" 2>&1)" || status=$?
    if [[ -n "${output}" ]]; then
        printf '%s\n' "${output}" >&2
    fi

    [[ "${status}" -eq 0 ]] && ! grep -Eq "${DIAGNOSTIC_PATTERN}" <<<"${output}"
}

check_target() (
    local target="$1"
    local failed=false
    local -a target_args

    setup_target "${target}" || return

    log_info "Running Dylint for ${target}..."
    run_check cargo dlint "${target_args[@]}" || failed=true

    log_info "Running Clippy for ${target}..."
    run_check cargo lint "${target_args[@]}" || failed=true

    if [[ "${target}" == host ]]; then
        log_info 'Running Mordant...'
        run_check cargo mlint || failed=true
    fi

    [[ "${failed}" == false ]]
)

# Prints the target's unused-import diagnostics, one per line. Whole lines are compared because a grouped `use` is
# reported at one position with a per-target list of unused names.
unused_imports() (
    local output
    local -a target_args

    setup_target "$1" || return
    output="$(cargo check "${target_args[@]}" --all-features --all-targets --message-format=short --quiet 2>&1)" || {
        printf '%s\n' "${output}" >&2
        return 1
    }

    { grep -E "${UNUSED_IMPORT_PATTERN}" <<<"${output}" || true; } | sort -u
)

# Prints the lines of the first newline-separated list that are missing from the second.
lines_only_in() {
    comm -23 <(printf '%s\n' "$1") <(printf '%s\n' "$2")
}

fix_all_targets() {
    local host_unused
    local windows_unused
    local host_only
    local windows_only

    fix_target host true
    fix_target windows true
    if [[ "${keep_unused_imports}" == true ]]; then
        return
    fi

    log_info 'Comparing unused imports across targets...'
    host_unused="$(unused_imports host)"
    windows_unused="$(unused_imports windows)"
    host_only="$(lines_only_in "${host_unused}" "${windows_unused}")"
    windows_only="$(lines_only_in "${windows_unused}" "${host_unused}")"

    # Removing on the host is safe once every host-unused import is also unused on Windows.
    if [[ -n "${host_unused}" && -z "${host_only}" ]]; then
        fix_target host false
    fi

    if [[ -n "${host_only}" ]]; then
        log_warn "Imports unused only on host need cfg gating:"$'\n'"${host_only}"
    fi

    if [[ -n "${windows_only}" ]]; then
        log_warn "Imports unused only on Windows need cfg gating:"$'\n'"${windows_only}"
    fi

    [[ -z "${host_only}" && -z "${windows_only}" ]]
}

check_targets() {
    local failed=false

    check_target host || failed=true
    if [[ "${all_targets}" == true ]]; then
        check_target windows || failed=true
    fi

    log_info 'Checking formatting...'
    run_check cargo format || failed=true
    if [[ "${failed}" == true ]]; then
        log_error 'Checks reported findings'
        return 1
    fi

    log_success 'No findings'
}

# Run
main() {
    local all_targets=false
    local check_only=false
    local keep_unused_imports=false

    parse_args "$@"
    cd -- "${REPO_ROOT}"

    if [[ "${check_only}" == true ]]; then
        check_targets
    elif [[ "${all_targets}" == true ]]; then
        fix_all_targets
    else
        fix_target host "${keep_unused_imports}"
    fi
}

main "$@"
