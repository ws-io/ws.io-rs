// Usage: sudo scripts/kit/run.sh scripts/install-llvm.ts

import { Command } from '@commander-js/extra-typings';
import {
    execaParsed,
    run,
} from '@kikiutils/scripts-kit/exec';
import {
    configureAptRepository,
    updateAptIndex,
} from '@kikiutils/scripts-kit/linux/apt';
import {
    getDebianArch,
    readSupportedOsRelease,
} from '@kikiutils/scripts-kit/linux/system';
import { logger } from '@kikiutils/scripts-kit/logger';
import { assertRoot } from '@kikiutils/scripts-kit/system';

import { llvmMajor } from './constants/windows-msvc';

new Command()
    .description(`Installs Clang, LLD and LLVM ${llvmMajor} from apt.llvm.org, plus Ninja, for cargo-xwin to compile C/C++ dependencies and link for Windows MSVC on Linux.`)
    .parse();

assertRoot();
const osRelease = await readSupportedOsRelease();
// apt.llvm.org has no repository for Ubuntu 26.10 yet, and the packages for 26.04 install on it.
const codename = osRelease.release === 'ubuntu:26.10' ? 'resolute' : osRelease.versionCodename;

await updateAptIndex();
// An existing apt.llvm.org source stays the only one: a second one with another key fails apt-get update.
if (!/Candidate: \d/.test((await execaParsed`apt-cache policy clang-${llvmMajor}`).stdout)) {
    logger.info(`Adding the apt.llvm.org LLVM ${llvmMajor} repository...`);
    await configureAptRepository({
        architecture: getDebianArch(),
        components: 'main',
        keyChecksum: '8b2a587ffd672c4687e7581dad4b2f6c1bb2ad6b480cd9771ba2ff48e0b8c75d',
        keyUrl: 'https://apt.llvm.org/llvm-snapshot.gpg.key',
        name: `apt-llvm-org-${llvmMajor}`,
        suite: `llvm-toolchain-${codename}-${llvmMajor}`,
        uri: `https://apt.llvm.org/${codename}/`,
    });

    await updateAptIndex();
}

logger.info(`Installing LLVM ${llvmMajor} and Ninja...`);
// cargo-xwin generates CMake toolchains for the Ninja generator.
await run`apt-get install -y --no-install-recommends clang-${llvmMajor} lld-${llvmMajor} llvm-${llvmMajor} ninja-build`;
logger.success(`LLVM ${llvmMajor} installed.`);
