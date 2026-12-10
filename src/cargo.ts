import { run } from './exec';
import { logger } from './logger';
import { requireCommand } from './system';

interface CargoTools {
    /** Crates whose releases carry binaries for cargo-binstall. */
    prebuilt: readonly string[];
    /** Crates built from crates.io. */
    source: readonly string[];
}

/** Installs or updates the crates for the current user, along with cargo-binstall, which fetches the release binaries. */
export async function installCargoTools({ prebuilt, source }: CargoTools) {
    requireCommand('cargo', 'install Rust with rustup (https://rustup.rs) first');
    // The C compiler builds the crates without prebuilt binaries; on Windows, the MSVC linker does instead.
    if (process.platform !== 'win32') requireCommand('cc', 'install a C compiler (build-essential on Debian/Ubuntu, Xcode Command Line Tools on macOS) first');

    if (Bun.which('cargo-binstall')) {
        logger.info('Updating cargo-binstall...');
        await run`cargo binstall --no-confirm --disable-strategies quick-install cargo-binstall`;
    } else {
        // Built once from crates.io: its releases carry minisign signatures, not checksums this could verify.
        logger.info('Building cargo-binstall...');
        await run`cargo install --locked cargo-binstall`;
    }

    if (prebuilt.length > 0) {
        logger.info('Installing the tools with release binaries...');
        // quick-install serves binaries built by a third party; without an upstream binary, binstall builds from source.
        await run`cargo binstall --no-confirm --locked --disable-strategies quick-install ${prebuilt}`;
    }

    if (source.length > 0) {
        logger.info('Building the tools without release binaries...');
        await run`cargo install --locked ${source}`;
    }
}
