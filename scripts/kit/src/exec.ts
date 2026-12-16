import { execa } from 'execa';

import * as kitPaths from './constants/paths';
import { logger } from './logger';

/**
 * For commands run for their effect. Standard output is held back and appears only in the error of a failed command; standard error reaches the terminal. Standard input is closed, so a command that would prompt on it fails instead of waiting unseen, and debconf takes its defaults for the same reason.
 */
export const run = execa({
    env: { DEBIAN_FRONTEND: 'noninteractive' },
    stderr: 'inherit',
    stdin: 'ignore',
});

/** For commands the user watches or answers, such as builds, linters or ssh-add: the terminal is theirs throughout. */
export const runInherited = execa({ stdio: 'inherit' });

/**
 * For commands whose output is parsed: forces untranslated messages, since tools such as ufw follow the system locale. Output shown to the user keeps the user's locale.
 */
export const runParsed = execa({
    env: {
        LANGUAGE: 'C',
        LC_ALL: 'C.UTF-8',
    },
});

/** Runs another entry script with the same Bun, given relative to scripts/. */
export async function runScript(script: string, ...args: string[]) {
    logger.info(`Running ${script}...`);
    await runInherited`${process.execPath} ${kitPaths.scriptsDir.join(script).value} ${args}`;
}
