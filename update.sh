#!/usr/bin/env bash

set -euo pipefail
shopt -s inherit_errexit

SCRIPT_DIR="$(cd -P -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
cd "${SCRIPT_DIR}"

# Pulls the latest dist into the downstream repository, wherever the subtree is mounted. git reports the mount point itself: under Git Bash, pwd gives /c/... while git gives C:/..., so the two paths cannot be compared.
PREFIX="$(git rev-parse --show-prefix)"
cd "$(git rev-parse --show-toplevel)"
if ! git diff --cached --quiet; then
    printf 'scripts-kit: Commit or unstage the staged changes first; the update adds commits to the current branch.\n' >&2
    exit 1
fi

# git subtree refuses any modified tracked file, so it runs in a clean temporary worktree and this one only fast-forwards to the result. Git stops that when an unstaged change touches a file the update changes.
worktree_dir="$(mktemp -d)"
trap 'git worktree remove --force "${worktree_dir}"' EXIT
git worktree add --quiet --detach "${worktree_dir}" HEAD
# git subtree has no --no-edit; this keeps the default merge message without opening an editor.
GIT_MERGE_AUTOEDIT=no git -C "${worktree_dir}" subtree pull \
    --prefix "${PREFIX%/}" https://github.com/kikiutils/scripts-kit dist --squash

git merge --ff-only "$(git -C "${worktree_dir}" rev-parse HEAD)"
