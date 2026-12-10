// Usage: scripts/kit/run.sh scripts/cargo-xwin.ts <cargo xwin arguments...>

import { Command } from '@commander-js/extra-typings';
import { runInherited } from '@kikiutils/scripts-kit/exec';

import { prepareWindowsMsvcEnv } from './libs/windows-msvc';

const program = new Command()
    .description('Runs cargo xwin with LLVM\'s Windows MSVC tools on PATH, e.g. "clippy --all-features --all-targets --target x86_64-pc-windows-msvc".')
    .argument('<args...>', 'arguments for cargo xwin')
    .allowUnknownOption()
    .passThroughOptions()
    .parse();

const env = await prepareWindowsMsvcEnv();
await runInherited({ env })`cargo xwin ${program.args}`;
