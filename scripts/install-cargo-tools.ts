// Usage: scripts/kit/run.sh scripts/install-cargo-tools.ts

import { tmpdir } from 'node:os';

import { Command } from '@commander-js/extra-typings';
import { installCargoTools } from '@kikiutils/scripts-kit/cargo';
import * as kitPaths from '@kikiutils/scripts-kit/constants/paths';
import { run } from '@kikiutils/scripts-kit/exec';
import { logger } from '@kikiutils/scripts-kit/logger';
import { requireCommand } from '@kikiutils/scripts-kit/system';
import { Path } from '@kikiutils/shared/classes/path';

import { windowsMsvcTarget } from './constants/windows-msvc';

// Each publishes binaries with its releases.
const prebuiltCrates = [
    'cargo-dylint',
    'cargo-llvm-cov',
    'cargo-xwin',
    'dylint-link',
];

// No release binaries binstall can use.
const sourceCrates = ['cargo-edit'];

// Mordant lives in tools/mordant of the Bun repository, so the rev is a Bun commit.
// Pin it with its build toolchain; it links against rustc internals of that exact nightly (tools/mordant/rust-toolchain).
const mordantRepo = 'https://github.com/oven-sh/bun';
const mordantRev = 'e48351a2b386ace05f0f30d330a0de3b5391d8c0';
const mordantToolchain = 'nightly-2026-11-14';

new Command()
    .description('Installs or updates the cargo subcommands used by the aliases in .cargo/config.toml and by upgrade-dependencies.sh: Dylint, cargo-llvm-cov, cargo-xwin and cargo-edit through cargo-binstall where upstream publishes binaries, and Mordant from its pinned commit.')
    .parse();

async function installMordant() {
    await run`rustup toolchain install ${mordantToolchain} --profile minimal --component llvm-tools-preview --component rustc-dev`;

    // `cargo install --git` would clone the whole Bun repository (~1.8 GB); a shallow sparse fetch of tools/mordant is ~20 MB.
    await using checkoutDir = await Path.mkdtempDisposable(`${tmpdir()}/mordant-`);
    const git = run({ cwd: checkoutDir.value });
    await git`git init --quiet`;
    await git`git sparse-checkout set --no-cone /tools/mordant/`;
    await git`git fetch --quiet --depth 1 --filter=blob:none ${mordantRepo} ${mordantRev}`;
    await git`git checkout --quiet FETCH_HEAD`;
    // Cargo asks git which files the build script depends on, and git then needs the .gitignore blobs the partial clone left out.
    await checkoutDir.join('.git').remove();
    await run`cargo +${mordantToolchain} install --locked --path ${checkoutDir.join('tools/mordant').value}`;
}

// Installs the toolchains and components below.
requireCommand('rustup', 'install Rust with rustup (https://rustup.rs) first');

const runInRoot = run({ cwd: kitPaths.projectDir.value });

await installCargoTools({
    prebuilt: prebuiltCrates,
    source: sourceCrates,
});

// Run from the repository root so rustup adds it to the toolchain in rust-toolchain.toml.
logger.info('Adding llvm-tools for cargo-llvm-cov...');
await runInRoot`rustup component add llvm-tools-preview`;

// cargo-xwin checks and lints this target from Linux.
logger.info(`Adding the ${windowsMsvcTarget} target...`);
await runInRoot`rustup target add ${windowsMsvcTarget}`;

logger.info('Building Mordant...');
await installMordant();

logger.success('Cargo tools installed.');
