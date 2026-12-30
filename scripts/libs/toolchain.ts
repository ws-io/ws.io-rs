import * as kitPaths from '@kikiutils/scripts-kit/constants/paths';
import { runParsed } from '@kikiutils/scripts-kit/exec';

/** Adds the toolchain's own libraries to LIBRARY_PATH, which linking host-side tools such as Dylint's lint libraries needs. */
export async function withToolchainLibraries(env: Record<string, string | undefined>) {
    // From the repository root, for the toolchain in rust-toolchain.toml.
    const { stdout: sysroot } = await runParsed({
        cwd: kitPaths.projectDir.value,
        env,
    })`rustc --print sysroot`;

    return {
        ...env,
        LIBRARY_PATH: `${sysroot}/lib${env.LIBRARY_PATH ? `:${env.LIBRARY_PATH}` : ''}`,
    };
}
