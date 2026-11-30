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
readonly WINDOWS_CFG_PATTERN='cfg(_attr)?\(.*\bwindows\b'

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

# Prints the repo-relative sources the target compiled, read from Cargo's dep-info files. Entries left by older builds
# only make the cross-target comparison more conservative.
compiled_sources() (
    local metadata
    local target_dir
    local deps_dir

    metadata="$(cargo metadata --format-version 1 --no-deps)" || return
    target_dir="$(grep -o '"target_directory":"[^"]*"' <<<"${metadata}" | cut -d '"' -f 4)"
    deps_dir="${target_dir}/debug/deps"
    if [[ "$1" == windows ]]; then
        deps_dir="${target_dir}/${WINDOWS_TARGET}/debug/deps"
    fi

    shopt -s nullglob
    local -a dep_files=("${deps_dir}"/*.d)
    if [[ ${#dep_files[@]} -eq 0 ]]; then
        return
    fi

    awk -v root="${REPO_ROOT}/" '{
        for (i = 1; i <= NF; i++) {
            sub(/:$/, "", $i)
            if (index($i, root) == 1 && $i ~ /\.rs$/) print substr($i, length(root) + 1)
        }
    }' "${dep_files[@]}" | sort -u
)

# Prints the unused-import lines of the first list that another target still needs: the other target compiles the file
# (third list) but does not report the same line (second list). A file compiled by one target only, such as a
# `windows.rs` module, is safe to clean up on that target.
blocked_unused_imports() {
    awk '
        FNR == 1 { list++ }
        NF == 0 { next }
        list == 1 { candidates[++count] = $0; next }
        list == 2 { other_unused[$0] = 1; next }
        { other_sources[$0] = 1 }
        END {
            for (i = 1; i <= count; i++) {
                file = substr(candidates[i], 1, index(candidates[i], ":") - 1)
                if ((file in other_sources) && !(candidates[i] in other_unused)) print candidates[i]
            }
        }
    ' <(printf '%s\n' "$1") <(printf '%s\n' "$2") <(printf '%s\n' "$3")
}

fix_all_targets() {
    local host_unused
    local host_sources
    local host_blocked
    local windows_unused
    local windows_sources
    local windows_blocked

    fix_target host true
    fix_target windows true
    if [[ "${keep_unused_imports}" == true ]]; then
        return
    fi

    log_info 'Comparing unused imports across targets...'
    host_unused="$(unused_imports host)"
    host_sources="$(compiled_sources host)"
    windows_unused="$(unused_imports windows)"
    windows_sources="$(compiled_sources windows)"
    host_blocked="$(blocked_unused_imports "${host_unused}" "${windows_unused}" "${windows_sources}")"
    windows_blocked="$(blocked_unused_imports "${windows_unused}" "${host_unused}" "${host_sources}")"

    # Each target removes its unused imports only when none of them is still used by the other target.
    if [[ -n "${host_unused}" && -z "${host_blocked}" ]]; then
        fix_target host false
    fi

    if [[ -n "${windows_unused}" && -z "${windows_blocked}" ]]; then
        fix_target windows false
    fi

    if [[ -n "${host_blocked}" ]]; then
        log_warn "Imports unused only on host need cfg gating:"$'\n'"${host_blocked}"
    fi

    if [[ -n "${windows_blocked}" ]]; then
        log_warn "Imports unused only on Windows need cfg gating:"$'\n'"${windows_blocked}"
    fi

    [[ -z "${host_blocked}" && -z "${windows_blocked}" ]]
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
        # A host-only pass cannot see imports that only `cfg(windows)` code uses, so removing them could break Windows.
        if [[ "${keep_unused_imports}" == false ]] \
            && grep -rqE --include='*.rs' --exclude-dir=target "${WINDOWS_CFG_PATTERN}" .; then
            log_warn 'Keeping unused imports because Windows-only code is present; run with -a to remove them'
            keep_unused_imports=true
        fi

        fix_target host "${keep_unused_imports}"
    fi
}

main "$@"
