import { Path } from '@kikiutils/shared/classes/path';
import { execa } from 'execa';

import { logger } from './logger';

/**
 * For commands whose output is parsed: forces untranslated messages, since tools such as ufw follow the system locale. Output shown to the user keeps the user's locale.
 */
export const execaParsed = execa({
    env: {
        LANGUAGE: 'C',
        LC_ALL: 'C.UTF-8',
    },
});

/**
 * For commands run for their effect. Standard output is held back and appears only in the error of a failed command; standard error reaches the terminal. Nothing reads the terminal, so a command that would prompt fails instead of waiting unseen, and debconf takes its defaults for the same reason.
 */
export const run = execa({
    env: { DEBIAN_FRONTEND: 'noninteractive' },
    stderr: 'inherit',
    stdin: 'ignore',
});

// Downstream, kit sits at scripts/kit.
const scriptsDir = new Path(import.meta.dir, '..', '..');

/** Runs another entry script with the same Bun, given relative to scripts/. */
export async function runScript(script: string, ...args: string[]) {
    logger.info(`Running ${script}...`);
    // Inherited in full: the script logs and may ask.
    await execa({ stdio: 'inherit' })`${process.execPath} ${scriptsDir.join(script).value} ${args}`;
}
