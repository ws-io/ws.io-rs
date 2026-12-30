import { runParsed } from '@kikiutils/scripts-kit/exec';
import { Path } from '@kikiutils/shared/classes/path';

import {
    llvmMajor,
    windowsMsvcTarget,
} from '../constants/windows-msvc';

const llvmBinDir = new Path(`/usr/lib/llvm-${llvmMajor}/bin`);

/**
 * For cargo commands cargo-xwin cannot wrap, such as Dylint: the variables `cargo xwin env` would export, applied to prepareWindowsMsvcEnv. Unset
 * variables stay as undefined keys, so a caller's execa, which merges in the parent environment, still drops them.
 */
export async function loadWindowsMsvcEnv() {
    const env: Record<string, string | undefined> = await prepareWindowsMsvcEnv();
    const { stdout } = await runParsed({ env })`cargo xwin env --target ${windowsMsvcTarget}`;
    for (const line of stdout.split('\n')) {
        const unset = /^unset (\w+);$/.exec(line);
        if (unset) {
            env[unset[1]!] = undefined;
            continue;
        }

        const exported = /^export (\w+)=(.*);$/.exec(line);
        if (exported) env[exported[1]!] = unquoteShellWord(exported[2]!);
    }

    // Linking host-side tools such as Dylint's lint libraries needs the toolchain's own libraries, which cargo xwin env leaves out.
    const { stdout: sysroot } = await runParsed({ env })`rustc --print sysroot`;
    env.LIBRARY_PATH = `${sysroot}/lib${env.LIBRARY_PATH ? `:${env.LIBRARY_PATH}` : ''}`;
    return env;
}

/** The environment for cargo-xwin: LLVM's clang-cl, lld-link and llvm-lib first on PATH, ahead of other versions or compiler wrappers. */
export async function prepareWindowsMsvcEnv() {
    if (process.platform !== 'linux') throw new Error(`Cross-compiling for Windows MSVC is supported on Linux only, not ${process.platform}; on Windows, build for ${windowsMsvcTarget} natively.`);
    for (const name of [
        'clang',
        'lld-link',
        'llvm-lib',
    ]) {
        if (!await llvmBinDir.join(name).exists()) throw new Error(`${llvmBinDir.join(name).value} is missing; run sudo scripts/kit/run.sh scripts/install-llvm.ts first.`);
    }

    const env = {
        ...process.env,
        PATH: `${llvmBinDir.value}:${process.env.PATH ?? ''}`,
    };

    if (!Bun.which('cargo-xwin', { PATH: env.PATH })) throw new Error('cargo-xwin is missing; run scripts/kit/run.sh scripts/install-cargo-tools.ts first.');
    return env;
}

/** Reads one word quoted by shlex, as cargo xwin env prints it: unquoted, single-quoted and double-quoted chunks, concatenated. */
function unquoteShellWord(word: string) {
    let result = '';
    for (const [
        ,
        unquoted,
        singleQuoted,
        doubleQuoted,
    ] of word.matchAll(/([^'"]+)|'([^']*)'|"((?:[^"\\]|\\.)*)"/g)) result += unquoted ?? singleQuoted ?? doubleQuoted!.replaceAll(/\\(.)/g, '$1');

    return result;
}
