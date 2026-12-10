#!/bin/sh

# Usage: run.sh BUN_ARGS...
# Runs the Bun release pinned in bun/, downloading it into the user cache on first use. When the first argument is a script file or a directory, the project's dependencies are installed first if they are missing or differ from bun.lock.
# Supports Ubuntu 24.04+, Debian 12+ (PVE 8+), macOS, and Windows 10 19045+ on x64 through Git Bash or MSYS2.
# POSIX sh because macOS ships Bash 3.2.

set -eu

# Functions
error() {
    printf 'scripts-kit: %s\n' "$*" >&2
    exit 1
}

# Usage: require_cmds CMD...
# Installs missing commands with apt on Linux; elsewhere the system or the shell ships them, so a missing one is an error.
require_cmds() {
    missing=''
    for cmd in "$@"; do
        if ! command -v "${cmd}" >/dev/null 2>&1; then
            missing="${missing} ${cmd}"
        fi
    done
    if [ -z "${missing}" ]; then
        return 0
    fi

    case ${target} in
    darwin-* | windows-*) error "Missing commands:${missing}" ;;
    esac
    printf 'scripts-kit: Installing%s...\n' "${missing}" >&2
    sudo=''
    if [ "$(id -u)" != 0 ]; then
        sudo=sudo
    fi
    # The package names match the command names.
    # shellcheck disable=SC2086 # Both lists are meant to split into words.
    ${sudo} apt-get update
    # shellcheck disable=SC2086
    ${sudo} apt-get install -y --no-install-recommends ${missing}
}

sha256() {
    case ${target} in
    darwin-*) shasum -a 256 ;;
    *) sha256sum ;;
    esac
}

# Usage: install_bun BIN_DIR
# Runs in a subshell so its traps remove the staging directory even on failure.
install_bun() (
    asset="bun-${target}.zip"
    expected=$(awk -v name="${asset}" '$2 == name { print $1 }' "${kit_dir}/bun/SHASUMS256.txt")
    case ${expected} in
    *[!0-9a-f]* | '') error "No SHA-256 for ${asset} in ${kit_dir}/bun/SHASUMS256.txt" ;;
    esac

    # Staging next to BIN_DIR keeps the final moves on one file system, so each is an atomic rename.
    mkdir -p -- "${1%/*}"
    tmp=$(mktemp -d "${1%/*}/.tmp.XXXXXXXXXX")
    trap 'rm -rf -- "${tmp}"' EXIT
    trap 'exit 129' HUP
    trap 'exit 130' INT
    trap 'exit 143' TERM

    case ${target} in
    windows-*) require_cmds curl ;;
    *) require_cmds curl unzip ;;
    esac

    printf 'scripts-kit: Downloading Bun %s (%s)...\n' "${version}" "${target}" >&2
    url="https://github.com/oven-sh/bun/releases/download/bun-v${version}/${asset}"
    curl -fsSL --proto '=https' --tlsv1.2 --retry 3 -o "${tmp}/${asset}" "${url}"
    actual=$(sha256 <"${tmp}/${asset}")
    actual=${actual%% *}
    if [ "${actual}" != "${expected}" ]; then
        error "SHA-256 mismatch for ${asset}: expected ${expected}, got ${actual}"
    fi

    case ${target} in
    # Git for Windows ships no unzip, but the bsdtar of Windows reads zip; MSYS converts the paths given to it.
    windows-*) "$(cygpath -S)/tar.exe" -xf "${tmp}/${asset}" -C "${tmp}" ;;
    *) unzip -q "${tmp}/${asset}" -d "${tmp}" ;;
    esac

    bin="${tmp}/bun-${target}/bun${exe}"
    chmod 0755 "${bin}"
    # Also catches a build the CPU cannot run.
    actual=$("${bin}" --version) || error "Downloaded Bun does not run on this machine: ${target}"
    if [ "${actual}" != "${version}" ]; then
        error "Downloaded Bun reports version ${actual}, expected ${version}"
    fi

    # Bun acts as bunx when invoked by that name; on Windows through a hard link, as MSYS would make a symbolic link a full copy. bun is moved last because its presence marks a complete install.
    if [ -n "${exe}" ]; then
        ln -- "${bin}" "${tmp}/bunx${exe}"
    else
        ln -s bun "${tmp}/bunx"
    fi

    mkdir -p -- "$1"
    mv -f -- "${tmp}/bunx${exe}" "$1/bunx${exe}"
    mv -f -- "${bin}" "$1/bun${exe}"
)

# Run
kit_dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd -P)
version=$(cat -- "${kit_dir}/bun/version")
case ${version} in
*[!0-9A-Za-z.-]* | '') error "Invalid Bun version in ${kit_dir}/bun/version: ${version}" ;;
esac

exe=''
case $(uname -ms) in
'Darwin arm64') target=darwin-aarch64 ;;
'Darwin x86_64')
    target=darwin-x64
    # A shell under Rosetta 2 can run the native build.
    if [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || :)" = 1 ]; then
        target=darwin-aarch64
    fi
    ;;
'Linux aarch64' | 'Linux arm64') target=linux-aarch64 ;;
'Linux x86_64') target=linux-x64 ;;
# Git Bash and MSYS2. Their x64 build also runs emulated on ARM64, which only the -ARM64 suffix of the system name reveals.
*_NT-*-ARM64' '*) error 'Windows on ARM64 is not supported' ;;
CLANG64_NT-* | MINGW64_NT-* | MSYS_NT-* | UCRT64_NT-*)
    target=windows-x64
    exe=.exe
    ;;
*) error "Unsupported platform: $(uname -ms)" ;;
esac

# The default x64 builds require AVX2, which older CPUs and some VM CPU types (such as PVE's default) lack.
case ${target} in
darwin-x64)
    if ! sysctl -n machdep.cpu.leaf7_features 2>/dev/null | grep -q AVX2; then
        target="${target}-baseline"
    fi
    ;;
# MSYS provides /proc/cpuinfo too.
linux-x64 | windows-x64)
    if ! grep -qw avx2 /proc/cpuinfo; then
        target="${target}-baseline"
    fi
    ;;
esac

case ${target} in
darwin-*)
    [ -n "${HOME:-}" ] || error 'HOME is not set'
    cache_dir="${HOME}/Library/Caches"
    ;;
windows-*)
    [ -n "${LOCALAPPDATA:-}" ] || error 'LOCALAPPDATA is not set'
    cache_dir=$(cygpath -u "${LOCALAPPDATA}")
    ;;
*)
    # The XDG spec ignores a relative path.
    case ${XDG_CACHE_HOME:-} in
    /*) cache_dir=${XDG_CACHE_HOME} ;;
    *)
        [ -n "${HOME:-}" ] || error 'HOME is not set'
        cache_dir="${HOME}/.cache"
        ;;
    esac
    ;;
esac

bin_dir="${cache_dir}/scripts-kit/bun/${version}-${target}"
if [ ! -x "${bin_dir}/bun${exe}" ]; then
    install_bun "${bin_dir}"
fi

# Only Bun's child processes see this PATH, so nested bun and bunx calls use the same release.
PATH="${bin_dir}${PATH:+:${PATH}}"
export PATH

# The search for bun.lock stops at the repository root, so a project above it is never used.
project_dir=${kit_dir}
while [ "${project_dir}" != / ] && [ ! -f "${project_dir}/bun.lock" ] && [ ! -e "${project_dir}/.git" ]; do
    project_dir=$(dirname -- "${project_dir}")
done

if [ -f "${project_dir}/bun.lock" ]; then
    # A copy of the lockfile the dependencies were installed from; node_modules has no reliable marker of its own.
    installed_lock="${project_dir}/node_modules/.scripts-kit-lock"
    # Bun also runs a directory through its index file.
    if [ ! -f "${1:-}" ] && [ ! -d "${1:-}" ]; then
        # Any other Bun command, such as install, may change the dependencies, so the copy no longer describes them.
        rm -f -- "${installed_lock}"
    elif ! cmp -s -- "${project_dir}/bun.lock" "${installed_lock}"; then
        printf 'scripts-kit: Installing dependencies...\n' >&2
        # To stderr, so the output of the script stays the only thing on stdout.
        (cd -- "${project_dir}" && "${bin_dir}/bun${exe}" install --frozen-lockfile) >&2
        # Removed first: a copy left by a run under sudo cannot be overwritten, only unlinked.
        rm -f -- "${installed_lock}"
        cp -- "${project_dir}/bun.lock" "${installed_lock}"
    fi
fi

exec "${bin_dir}/bun${exe}" "$@"
