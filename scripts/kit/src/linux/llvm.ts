import { Path } from '@kikiutils/shared/classes/path';

import { logger } from '../logger';

import {
    configureAptRepository,
    hasAptCandidate,
    removeAptRepository,
    updateAptIndex,
} from './apt';
import { readSupportedOsRelease } from './os';

/**
 * Makes clang-<major> and the rest of LLVM <major> installable, adding apt.llvm.org's repository and updating the index only when no configured source offers them. An administrator's own apt.llvm.org source stays the only one: a second one with another key fails apt-get update. Returns whether the repository was added and its name, for removeAptRepository; the index must be current.
 */
export async function configureLlvmRepository(major: number) {
    const name = `apt-llvm-org-${major}`;
    if (await hasAptCandidate(`clang-${major}`)) {
        return {
            added: false,
            name,
        };
    }

    const { release, versionCodename } = await readSupportedOsRelease();
    // apt.llvm.org has no repository for Ubuntu 26.10 yet, and the packages for 26.04 install on it.
    const codename = release === 'ubuntu:26.10' ? 'resolute' : versionCodename;
    // The caller gets no name to remove a partly configured repository by.
    try {
        await configureAptRepository({
            components: 'main',
            keyChecksum: '8b2a587ffd672c4687e7581dad4b2f6c1bb2ad6b480cd9771ba2ff48e0b8c75d',
            keyUrl: 'https://apt.llvm.org/llvm-snapshot.gpg.key',
            name,
            suite: `llvm-toolchain-${codename}-${major}`,
            uri: `https://apt.llvm.org/${codename}/`,
        });

        await updateAptIndex();
    } catch (error) {
        await removeAptRepository(name);
        throw error;
    }

    logger.info(`Added the apt.llvm.org LLVM ${major} repository.`);
    return {
        added: true,
        name,
    };
}

/** Where the Debian and Ubuntu packages, apt.llvm.org's included, put the tools of LLVM <major> under their unversioned names. */
export function getLlvmBinDir(major: number) {
    return new Path(`/usr/lib/llvm-${major}/bin`);
}
