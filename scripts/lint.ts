// Usage: scripts/kit/run.sh scripts/lint.ts [-a] [-f [-k]] [-p <crate...>]

import { Command } from '@commander-js/extra-typings';
import * as kitPaths from '@kikiutils/scripts-kit/constants/paths';
import {
    runInherited,
    runParsed,
} from '@kikiutils/scripts-kit/exec';
import { logger } from '@kikiutils/scripts-kit/logger';
import { Path } from '@kikiutils/shared/classes/path';
import { execa } from 'execa';

import { windowsMsvcTarget } from './constants/windows-msvc';
import { loadWindowsMsvcEnv } from './libs/windows-msvc';

type Env = Record<string, string | undefined>;
type Target = 'host' | 'windows';

interface CompilerMessage {
    message?: {
        code: null | { code: string };
        spans: Array<{
            column_start: number;
            file_name: string;
            is_primary: boolean;
            line_start: number;
            text: Array<{
                highlight_end: number;
                highlight_start: number;
                text: string;
            }>;
        }>;
    };
}

// Dylint and Mordant exit successfully on warnings, so checks look for compiler diagnostics instead.
const diagnosticPattern = /^.+?:\d+:\d+: (?:warning|error)/m;
const rootDir = kitPaths.projectDir.value;

const program = new Command()
    .description('Checks formatting, Clippy, Dylint, Mordant and the scripts\' lints; with -f, applies their fixes instead.')
    .option('-a', `also cover ${windowsMsvcTarget} through cargo-xwin; with -f, imports are removed only when no target uses them`)
    .option('-f', 'apply fixes instead of reporting')
    .option('-k', 'with -f, keep imports reported as unused, e.g. while cfg-specific code is still being written')
    .option('-p <crate...>', 'limit Rust checks and fixes to these workspace crates, e.g. while others do not compile')
    .parse();

const options = program.opts();
// The cargo aliases select no crates themselves.
const packageArgs = options.p?.flatMap((name) => [
    '-p',
    name,
]) ?? ['--workspace'];

// `cargo fmt` spells the whole workspace `--all`.
const formatArgs = options.p ? packageArgs : ['--all'];

/** Comparing contents also catches checkouts without symlink support, where the link is a text file holding its target path. */
async function checkCrateLicenses() {
    const { stdout } = await runParsed({ cwd: rootDir })`cargo metadata --no-deps --format-version 1`;
    const { packages } = JSON.parse(stdout) as { packages: Array<{ manifest_path: string; name: string; publish: null | string[] }> };
    // An empty list is `publish = false`.
    const published = packages.filter(({ publish }) => publish?.length !== 0);
    // Unpublished workspaces may have no root LICENSE at all.
    if (!published.length) return true;
    const rootLicense = await kitPaths.projectDir.join('LICENSE').readFile('utf8');
    const unlicensed: string[] = [];
    for (const {
        manifest_path: manifestPath,
        name,
    } of published) {
        const license = await new Path(manifestPath).dirname().join('LICENSE').readFileIfExists('utf8');
        if (license !== rootLicense) unlicensed.push(name);
    }

    if (unlicensed.length) logger.error(`Crates not shipping the workspace LICENSE, link it in with "ln -s ../../LICENSE crates/<name>/LICENSE": ${unlicensed.join(', ')}`);
    return !unlicensed.length;
}

async function checkTarget(target: Target) {
    const {
        env,
        targetArgs,
    } = await setupTarget(target);

    const args = [
        ...targetArgs,
        ...packageArgs,
    ];

    const passed = [
        await runCheck(`Dylint for ${target}`, env, 'dlint', args),
        await runCheck(`Clippy for ${target}`, env, 'lint', args),
    ];

    // Mordant cross-target support has not been verified; keep it to the host.
    if (target === 'host') passed.push(await runCheck('Mordant', env, 'mlint', args));

    return !passed.includes(false);
}

async function fixAllTargets(keepUnusedImports: boolean) {
    await fixTarget('host', true);
    await fixTarget('windows', true);
    if (keepUnusedImports) return;

    logger.info('Comparing unused imports across targets...');
    const hostUnused = await listUnusedImports('host');
    const windowsUnused = await listUnusedImports('windows');
    const hostOnly = hostUnused.difference(windowsUnused);
    const windowsOnly = windowsUnused.difference(hostUnused);
    // Removing on the host is safe once every host-unused import is also unused on Windows.
    if (hostUnused.size && !hostOnly.size) await fixTarget('host', false);
    if (hostOnly.size) logger.warn(`Imports unused only on host need cfg gating:\n${[...hostOnly].join('\n')}`);
    if (windowsOnly.size) logger.warn(`Imports unused only on Windows need cfg gating:\n${[...windowsOnly].join('\n')}`);
    if (hostOnly.size || windowsOnly.size) throw new Error('Some imports are unused on only one target; gate them with cfg as listed above, then rerun.');
}

async function fixTarget(target: Target, keepUnusedImports: boolean) {
    const {
        env,
        targetArgs,
    } = await setupTarget(target);

    // Profile rustflags from the environment are appended to the configured ones, unlike RUSTFLAGS, which would replace the target's linker flags.
    if (keepUnusedImports) {
        env.CARGO_PROFILE_DEV_RUSTFLAGS = `${env.CARGO_PROFILE_DEV_RUSTFLAGS ?? ''} -Aunused_imports`.trim();
        // Builds outside this workspace, such as Dylint's driver, do not read its `[unstable]` config.
        env.CARGO_UNSTABLE_PROFILE_RUSTFLAGS = 'true';
    }

    const cargo = runInherited({
        cwd: rootDir,
        env,
    });

    const fixArgs = [
        ...targetArgs,
        ...packageArgs,
        '--allow-dirty',
        '--allow-staged',
    ];

    logger.info(`Applying Dylint fixes for ${target}...`);
    await cargo`cargo dlint-fix ${fixArgs}`;
    logger.info(`Applying Clippy fixes for ${target}...`);
    await cargo`cargo lint-fix ${fixArgs}`;
    if (target === 'host') {
        logger.info('Applying Mordant fixes...');
        await cargo`cargo mlint-fix ${fixArgs}`;
    }

    logger.info('Formatting Rust sources...');
    await cargo`cargo format-fix ${formatArgs}`;
}

/** Keyed by the position of each unused item: a grouped use is reported as one message on one target and per item on another, but each item keeps its own span. */
async function listUnusedImports(target: Target) {
    const {
        env,
        targetArgs,
    } = await setupTarget(target);

    const { stdout } = await runParsed({
        cwd: rootDir,
        env,
    })`cargo check ${targetArgs} ${packageArgs} --all-features --all-targets --message-format=json --quiet`;

    const unused = new Set<string>();
    for (const line of stdout.split('\n')) {
        if (!line.startsWith('{')) continue;
        const { message } = JSON.parse(line) as CompilerMessage;
        if (message?.code?.code !== 'unused_imports') continue;
        for (const span of message.spans) if (span.is_primary) unused.add(`${span.file_name}:${span.line_start}:${span.column_start}: ${span.text[0]?.text.slice(span.text[0].highlight_start - 1, span.text[0].highlight_end - 1) ?? ''}`);
    }

    return unused;
}

/** Shows the command's output as it runs and reports whether it succeeded without any compiler diagnostic. */
async function runCheck(label: string, env: Env, alias: string, targetArgs: string[]) {
    logger.info(`Running ${label}...`);
    const result = await execa({
        all: true,
        cwd: rootDir,
        env: {
            ...env,
            CARGO_TERM_COLOR: 'never',
        },
        reject: false,
        stderr: [
            'pipe',
            'inherit',
        ],
        stdout: [
            'pipe',
            'inherit',
        ],
    })`cargo ${alias} ${targetArgs}`;

    return !result.failed && !diagnosticPattern.test(result.all);
}

async function setupTarget(target: Target): Promise<{ env: Env; targetArgs: string[] }> {
    if (target === 'windows') {
        return {
            env: await loadWindowsMsvcEnv(),
            targetArgs: [
                '--target',
                windowsMsvcTarget,
            ],
        };
    }

    // Linking Dylint's lint libraries needs the toolchain's own libraries.
    const { stdout: sysroot } = await runParsed({ cwd: rootDir })`rustc --print sysroot`;
    return {
        env: {
            ...process.env,
            LIBRARY_PATH: `${sysroot}/lib${process.env.LIBRARY_PATH ? `:${process.env.LIBRARY_PATH}` : ''}`,
        },
        targetArgs: [],
    };
}

if (options.k && !options.f) throw new Error('-k only applies with -f; add -f to apply fixes while keeping unused imports.');

const bun = runInherited({ cwd: rootDir });

if (options.f) {
    if (options.a) await fixAllTargets(options.k ?? false);
    else await fixTarget('host', options.k ?? false);

    logger.info('Applying the scripts\' lint fixes...');
    await bun`${process.execPath} run lint:fix`;
    logger.success('Fixes applied');
} else {
    const passed = [await checkTarget('host')];
    if (options.a) passed.push(await checkTarget('windows'));
    logger.info('Checking formatting...');
    passed.push(await runCheck('rustfmt', process.env, 'format', formatArgs));
    logger.info('Checking crate licenses...');
    passed.push(await checkCrateLicenses());
    logger.info('Running the scripts\' lints...');
    passed.push(!(await bun({ reject: false })`${process.execPath} run lint`).failed);
    if (passed.includes(false)) throw new Error('Checks reported findings; fix them, or rerun with -f to apply the automatic fixes.');
    logger.success('No findings');
}
