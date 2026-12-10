// Usage: scripts/kit/run.sh scripts/install-cargo-tools.ts

import { Command } from '@commander-js/extra-typings';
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

// Pin Mordant and its build toolchain together; it links against rustc internals of that exact nightly.
const mordantRev = '6cc00ea760233b179e8d443488632772cae01040';
const mordantToolchain = 'nightly-2026-11-14';

new Command()
    .description('Installs or updates the cargo subcommands used by the aliases in .cargo/config.toml and by upgrade-dependencies.sh: Dylint, cargo-llvm-cov, cargo-xwin and cargo-edit through cargo-binstall where upstream publishes binaries, and Mordant from its pinned commit.')
    .parse();

// rustup also provides cargo, and installs the toolchains and components below.
requireCommand('rustup', 'install Rust with rustup (https://rustup.rs) first');
// The C compiler builds the crates without prebuilt binaries; on Windows, the MSVC linker does instead.
if (process.platform !== 'win32') requireCommand('cc', 'install a C compiler (build-essential on Debian/Ubuntu, Xcode Command Line Tools on macOS) first');

const runInRoot = run({ cwd: new Path(import.meta.dir, '..').value });

if (Bun.which('cargo-binstall')) {
    logger.info('Updating cargo-binstall...');
    await run`cargo binstall --no-confirm --disable-strategies quick-install cargo-binstall`;
} else {
    // Built once from crates.io: its releases carry minisign signatures, not checksums this script could verify.
    logger.info('Building cargo-binstall...');
    await run`cargo install --locked cargo-binstall`;
}

logger.info('Installing the tools with release binaries...');
// quick-install serves binaries built by a third party; without an upstream binary, binstall builds from source.
await run`cargo binstall --no-confirm --locked --disable-strategies quick-install ${prebuiltCrates}`;

logger.info('Building the tools without release binaries...');
await run`cargo install --locked ${sourceCrates}`;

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
