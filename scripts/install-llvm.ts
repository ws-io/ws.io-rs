// Usage: sudo scripts/kit/run.sh scripts/install-llvm.ts

import { Command } from '@commander-js/extra-typings';
import {
    installPackages,
    updateAptIndex,
} from '@kikiutils/scripts-kit/linux/apt';
import { configureLlvmRepository } from '@kikiutils/scripts-kit/linux/llvm';
import { logger } from '@kikiutils/scripts-kit/logger';
import { assertRoot } from '@kikiutils/scripts-kit/system';

import { llvmMajor } from './constants/windows-msvc';

new Command()
    .description(`Installs Clang, LLD and LLVM ${llvmMajor} from apt.llvm.org, plus Ninja, for cargo-xwin to compile C/C++ dependencies and link for Windows MSVC on Linux.`)
    .parse();

assertRoot();
await updateAptIndex();
const llvm = await configureLlvmRepository(llvmMajor);
if (llvm.added) logger.info(`Added the apt.llvm.org LLVM ${llvmMajor} repository.`);

logger.info(`Installing LLVM ${llvmMajor} and Ninja...`);
// cargo-xwin generates CMake toolchains for the Ninja generator.
await installPackages([
    `clang-${llvmMajor}`,
    `lld-${llvmMajor}`,
    `llvm-${llvmMajor}`,
    'ninja-build',
]);

logger.success(`LLVM ${llvmMajor} installed.`);
