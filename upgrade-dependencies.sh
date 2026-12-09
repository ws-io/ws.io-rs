#!/usr/bin/env bash

set -euo pipefail
shopt -s inherit_errexit

SCRIPT_DIR="$(cd -P -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
cd "${SCRIPT_DIR}"

[[ " $* " =~ ' -c ' ]] && rm -rf ./Cargo.lock ./bun.lock ./node_modules ./target

scripts/kit/run.sh update --latest

# cargo upgrade ignores registry.global-min-publish-age, so pass the newest eligible version of each dependency.
min_publish_age="$(cargo -Zunstable-options config get --format json-value registry.global-min-publish-age 2>/dev/null || true)"
upgrade_args_text="$(
    cargo metadata --no-deps --format-version 1 | python3 -I -c '
import json
import re
import sys
import tomllib
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timedelta, timezone
from itertools import chain
from time import monotonic, sleep
from urllib.parse import urlencode

BATCH_SIZE = 100
UNITS = {"second": 1, "minute": 60, "hour": 3600, "day": 86400, "week": 604800, "month": 2629800}

def parse_age(text):
    if not text:
        return timedelta(0)
    match = re.fullmatch(r"\s*(\d+)\s*([a-z]+?)s?\s*", json.loads(text))
    if not match or match[2] not in UNITS:
        sys.exit(f"unsupported registry.global-min-publish-age: {text}")
    return timedelta(seconds=int(match[1]) * UNITS[match[2]])

def index_path(name):
    if len(name) <= 2:
        return f"{len(name)}/{name}"
    if len(name) == 3:
        return f"3/{name[0]}/{name}"
    return f"{name[:2]}/{name[2:4]}/{name}"

def version_key(version):
    return tuple(int(part) for part in version.split("+")[0].split("."))

def fetch(url):
    request = urllib.request.Request(url, headers={"User-Agent": "upgrade-dependencies.sh (https://github.com/kiki-kanri)"})
    return urllib.request.urlopen(request, timeout=30)

def registry_versions(name, summary):
    if summary and "max_stable_version" in summary:
        latest = summary["max_stable_version"]
        if latest is None:
            return
        # The last crate update bounds the publish time of every version.
        if latest in locked.get(name, ()) or datetime.fromisoformat(summary["updated_at"]) <= cutoff:
            yield latest
            return

    with fetch(f"https://index.crates.io/{index_path(name.lower())}") as response:
        for line in response:
            if not line.strip():
                continue
            entry = json.loads(line)
            version = entry["vers"]
            if entry.get("yanked") or "-" in version.split("+")[0]:
                continue
            if not entry.get("pubtime") or datetime.fromisoformat(entry["pubtime"]) <= cutoff:
                yield version

def newest_version(name, summary):
    candidates = chain(registry_versions(name, summary), locked.get(name, ()))
    return max(candidates, key=version_key, default=None)

cutoff = datetime.now(timezone.utc) - parse_age(sys.argv[1])
metadata = json.load(sys.stdin)
# Cargo keeps versions already in Cargo.lock even when they are newer than the cutoff, so they count as old enough.
locked = {}
try:
    with open(sys.argv[2], "rb") as file:
        for package in tomllib.load(file).get("package", []):
            if package.get("source", "").startswith("registry+") and "-" not in package["version"]:
                locked.setdefault(package["name"], []).append(package["version"])
except FileNotFoundError:
    pass

requirements = {}
for package in metadata["packages"]:
    for dependency in package["dependencies"]:
        requirement = dependency["req"]
        # Pinned (=), prerelease and non-crates.io requirements are left to the user, as cargo upgrade does by default.
        if dependency["source"] != "registry+https://github.com/rust-lang/crates.io-index" or requirement.startswith("=") or "-" in requirement:
            continue
        floor = version_key(re.sub(r"^[\^~>= ]+", "", requirement).split(",")[0].strip().rstrip(".*") or "0")
        requirements[dependency["name"]] = max(floor, requirements.get(dependency["name"], ()))

names = sorted(requirements)
next_batch_at = 0
for offset in range(0, len(names), BATCH_SIZE):
    batch = names[offset:offset + BATCH_SIZE]
    query = urlencode({"ids[]": batch, "per_page": BATCH_SIZE}, doseq=True)
    # crates.io limits its API to one request per second.
    if (delay := next_batch_at - monotonic()) > 0:
        sleep(delay)
    next_batch_at = monotonic() + 1
    try:
        with fetch(f"https://crates.io/api/v1/crates?{query}") as response:
            summaries = {crate["name"]: crate for crate in json.load(response)["crates"]}
    except OSError:
        summaries = {}
    with ThreadPoolExecutor(max_workers=4) as workers:
        versions = workers.map(newest_version, batch, map(summaries.get, batch))
        for name, newest in zip(batch, versions):
            if newest and version_key(newest) >= requirements[name]:
                print(f"--package={name}@{newest}")
' "${min_publish_age}" ./Cargo.lock
)"

mapfile -t upgrade_args <<<"${upgrade_args_text}"
[[ -n "${upgrade_args_text}" ]] || upgrade_args=()

((${#upgrade_args[@]})) && cargo upgrade -i allow "${upgrade_args[@]}"
cargo update
./modify-files-permissions.sh
