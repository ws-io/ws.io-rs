// Usage: scripts/kit/run.sh scripts/upgrade-dependencies.ts

import { Command } from '@commander-js/extra-typings';
import * as kitPaths from '@kikiutils/scripts-kit/constants/paths';
import { httpGet } from '@kikiutils/scripts-kit/download';
import {
    runInherited,
    runParsed,
} from '@kikiutils/scripts-kit/exec';
import { logger } from '@kikiutils/scripts-kit/logger';

interface CargoPackage {
    dependencies: Array<{
        name: string;
        rename: null | string;
        req: string;
        source: null | string;
    }>;
}

interface IndexEntry {
    pubtime?: string;
    vers: string;
    yanked: boolean;
}

const crateIoSource = 'registry+https://github.com/rust-lang/crates.io-index';
const ageUnitSeconds: Record<string, number> = {
    day: 86_400,
    hour: 3600,
    minute: 60,
    month: 2_629_800,
    second: 1,
    week: 604_800,
};

const indexFetchConcurrency = 8;
const rootDir = kitPaths.projectDir;

new Command()
    .description('Upgrades Bun dependencies, then raises Cargo requirements to the newest versions old enough for registry.global-min-publish-age and updates Cargo.lock. Run upgrade-dependencies.sh -c to start from clean lockfiles.')
    .parse();

const inherited = runInherited({ cwd: rootDir.value });

function compareVersions(a: string, b: string) {
    const left = parseVersion(a);
    const right = parseVersion(b);
    for (let index = 0; index < Math.max(left.length, right.length); index++) {
        const difference = (left[index] ?? 0) - (right[index] ?? 0);
        if (difference) return difference;
    }

    return 0;
}

/** Versions already in Cargo.lock stay eligible inside the cooldown, as Cargo keeps them; yanked ones never are. */
async function fetchEligibleVersions(name: string, cutoff: number, locked: string[]) {
    const data = await httpGet<string>(
        `https://index.crates.io/${indexPath(name.toLowerCase())}`,
        `fetch the crates.io index entry of ${name}`,
        {
            responseType: 'text',
            timeout: 30_000,
        },
    );

    return data
        .split('\n')
        .filter(Boolean)
        .map((line) => JSON.parse(line) as IndexEntry)
        .filter((entry) => !entry.yanked && !isPrerelease(entry.vers))
        // Entries published before the index recorded pubtime are old enough.
        .filter((entry) => !entry.pubtime || Date.parse(entry.pubtime) <= cutoff || locked.includes(entry.vers))
        .map((entry) => entry.vers);
}

function indexPath(name: string) {
    if (name.length <= 2) return `${name.length}/${name}`;
    if (name.length === 3) return `3/${name[0]}/${name}`;
    return `${name.slice(0, 2)}/${name.slice(2, 4)}/${name}`;
}

function isPrerelease(version: string) {
    return version.split('+')[0]!.includes('-');
}

function parseVersion(version: string) {
    return version.split('+')[0]!.split('.').map(Number);
}

async function readCargoPackages() {
    const { stdout } = await runParsed({ cwd: rootDir.value })`cargo metadata --no-deps --format-version 1`;
    return (JSON.parse(stdout) as { packages: CargoPackage[] }).packages;
}

async function readLockedVersions() {
    const text = await rootDir.join('Cargo.lock').readFileIfExists('utf8');
    const locked = new Map<string, string[]>();
    if (!text) return locked;
    const lock = Bun.TOML.parse(text) as { package?: Array<{ name: string; source?: string; version: string }> };
    for (const {
        name,
        source,
        version,
    } of lock.package ?? []) {
        if (source !== crateIoSource) continue;
        locked.set(
            name,
            [
                ...locked.get(name) ?? [],
                version,
            ],
        );
    }

    return locked;
}

/** Missing setting means no cooldown, matching Cargo's default. */
async function readMinPublishAge() {
    const result = await runParsed({
        cwd: rootDir.value,
        reject: false,
    })`cargo -Zunstable-options config get --format json-value registry.global-min-publish-age`;

    if (result.failed) {
        if (result.stderr.includes('is not set')) return 0;
        throw new Error(`Failed to read registry.global-min-publish-age:\n${result.stderr}`);
    }

    const text = JSON.parse(result.stdout) as string;
    const match = /^\s*(\d+)\s*([a-z]+?)s?\s*$/.exec(text);
    const unitSeconds = match && ageUnitSeconds[match[2]!];
    if (!unitSeconds) throw new Error(`Unsupported registry.global-min-publish-age "${text}"; use "N seconds/minutes/hours/days/weeks/months".`);
    return Number(match[1]) * unitSeconds * 1000;
}

/** Returns the lowest version each crates.io requirement already allows, keyed by crate name. */
function readRequirementFloors(packages: CargoPackage[]) {
    const floors = new Map<string, string>();
    for (const { dependencies } of packages) {
        for (const {
            name,
            rename,
            req,
            source,
        } of dependencies) {
            // Pinned, renamed, prerelease and non-crates.io requirements are left to the user, as cargo upgrade does by default.
            if (source !== crateIoSource || rename || req.startsWith('=') || req.includes('-')) continue;
            const floor = req.split(',')[0]!.replace(/^[\^~>= ]+/, '').replace(/\.?\*$/, '').trim() || '0';
            const current = floors.get(name);
            if (!current || compareVersions(floor, current) > 0) floors.set(name, floor);
        }
    }

    return floors;
}

/** cargo upgrade ignores registry.global-min-publish-age (cargo-edit#977), so each crate is pinned to its newest eligible version. */
async function resolveUpgradeTargets(packages: CargoPackage[]) {
    const cutoff = Date.now() - await readMinPublishAge();
    const floors = readRequirementFloors(packages);
    const locked = await readLockedVersions();
    const names = [...floors.keys()];
    const targets: string[] = [];
    for (let offset = 0; offset < names.length; offset += indexFetchConcurrency) {
        const batch = names.slice(offset, offset + indexFetchConcurrency);
        const versions = await Promise.all(batch.map(async (name) => await fetchEligibleVersions(name, cutoff, locked.get(name) ?? [])));
        batch.forEach((name, index) => {
            const newest = versions[index]!.toSorted(compareVersions).at(-1);

            if (newest && compareVersions(newest, floors.get(name)!) >= 0) targets.push(`--package=${name}@${newest}`);
        });
    }

    return targets;
}

await inherited`sh scripts/kit/run.sh update --latest`;
const cargoPackages = await readCargoPackages();
// A workspace without packages, such as a fresh template, has nothing to upgrade, and cargo update refuses to create its lockfile.
if (cargoPackages.length) {
    const targets = await resolveUpgradeTargets(cargoPackages);
    // Without --package, cargo upgrade would raise every requirement regardless of publish age.
    if (targets.length) await inherited`cargo upgrade -i allow ${targets}`;
    await inherited`cargo update`;
} else {
    logger.info('Skipped the Cargo upgrade: the workspace has no packages');
}

await inherited`bash ./modify-files-permissions.sh`;
logger.success('Upgraded dependencies');
