// Usage: scripts/kit/run.sh scripts/install-cargo-tools.ts

import { Command } from '@commander-js/extra-typings';
import { installCargoTools } from '@kikiutils/scripts-kit/cargo';
import * as kitPaths from '@kikiutils/scripts-kit/constants/paths';
import { run } from '@kikiutils/scripts-kit/exec';
import { logger } from '@kikiutils/scripts-kit/logger';
import { requireCommand } from '@kikiutils/scripts-kit/system';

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

// Pin Mordant and its build toolchain together; it links against rustc internals of that exact nightly.
const mordantRev = '6cc00ea760233b179e8d443488632772cae01040';
const mordantToolchain = 'nightly-2026-11-14';

new Command()
    .description('Installs or updates the cargo subcommands used by the aliases in .cargo/config.toml and by upgrade-dependencies.sh: Dylint, cargo-llvm-cov, cargo-xwin and cargo-edit through cargo-binstall where upstream publishes binaries, and Mordant from its pinned commit.')
    .parse();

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
await run`rustup toolchain install ${mordantToolchain} --profile minimal --component llvm-tools-preview --component rustc-dev`;
await run`cargo +${mordantToolchain} install --locked --git https://github.com/scarletindustries/mordant --rev ${mordantRev}`;

logger.success('Cargo tools installed.');
