// Usage: bun <kit>/bin/lint-shell.ts [--fix] [--exclude <path>...]

import { Command } from '@commander-js/extra-typings';
import { Path } from '@kikiutils/shared/classes/path';
import { execa } from 'execa';

// The same test as the no-wrapped-comment rule of @kikiutils/eslint-config, which covers the TypeScript: a comment line that stops mid-sentence past where a hand wrap at 80 columns would break.
const continuationPattern = /[\p{L}\p{N},'"`，、]$/u;
const directivePattern = /^\s*(?:shellcheck\s|shfmt:)/;
const labelPattern = /^\s*(?:[A-Z][\w-]*(?:\([^)]*\))?:(?:\s|$)|@\w)/;
const listItemPattern = /^\s*(?:[-*+]|\d+[.)])\s/;
const sentenceEndPattern = /[!.:;?。！：；？][)"'`]?$/;
const wideCharPattern = /[\u1100-\u115F\u2E80-\uA4CF\uAC00-\uD7A3\uF900-\uFAFF\uFE30-\uFE4F\uFF00-\uFF60\uFFE0-\uFFE6]/;
// Optional checks: check-unassigned-uppercase catches an uppercase variable used but never set, which the default checks skip and set -u aborts on; the others keep the ${var} and [[ ]] style. Left off on purpose: add-default-case, check-extra-masked-returns and check-set-e-suppressed mostly report deliberate code.
const shellcheck = [
    'shellcheck',
    '--enable=avoid-nullary-conditions,check-unassigned-uppercase,deprecate-which,quote-safe-variables,require-double-brackets,require-variable-braces',
];

const options = new Command()
    .description('Checks every shell script Git does not ignore with shellcheck and shfmt, and the Bash ones for the shebang and options they must set.')
    .option('--fix', 'format the scripts with shfmt before checking them')
    .option('--exclude <paths...>', 'paths to skip, relative to the repository root', [])
    .parse()
    .opts();

/** Lines inside heredocs become empty: they are data, whose # lines are not comments. */
function blankHeredocs(lines: string[]) {
    let terminator: RegExp | undefined;
    return lines.map((line) => {
        if (terminator) {
            if (terminator.test(line)) terminator = undefined;
            return '';
        }

        // Not a here-string (<<<), a shift inside arithmetic or a quoted string such as "name<<EOF" for GITHUB_OUTPUT; a delimiter may itself be quoted or escaped.
        const code = line.replace(/^\s*#.*/, '').replaceAll(/\(\(.*?\)\)/g, '').replaceAll(/(?<!<<-?\s*)(?:"(?:[^"\\]|\\.)*"|'[^']*')/g, '');
        const heredoc = /(?<!<)<<(-?)\s*\\?(["']?)([A-Z_][\w-]*)\2/i.exec(code);
        if (heredoc) terminator = new RegExp(`^${heredoc[1] ? '\\t*' : ''}${heredoc[3]}$`);
        return line;
    });
}

function continues(lines: string[], index: number) {
    const [
        , indent,
        text,
    ] = /^(\s*)#(?!!)(.*)$/.exec((lines[index] ?? '').trimEnd()) ?? [];

    const [
        , nextIndent,
        nextText,
    ] = /^(\s*)#(?!!)(.*)$/.exec(lines[index + 1] ?? '') ?? [];

    if (indent === undefined || indent !== nextIndent || !text!.trim() || !nextText!.trim()) return false;
    if (directivePattern.test(text!) || directivePattern.test(nextText!) || labelPattern.test(nextText!) || listItemPattern.test(nextText!) || /https?:\/\/\S+$/.test(text!)) return false;
    const leadingSpaces = (value: string) => value.length - value.trimStart().length;
    // A line ending a sentence does not continue it, and one with a # of its own is commented-out code.
    if (leadingSpaces(text!) !== leadingSpaces(nextText!) || !continuationPattern.test(text!) || sentenceEndPattern.test(text!) || /\s#(?:\s|$)/.test(text!) || /\s#(?:\s|$)/.test(nextText!)) return false;
    return getWidth(`${lines[index]!.trimEnd()} ${nextText!.trim().split(/\s/)[0]}`) > 80;
}

function getWidth(text: string) {
    let width = 0;
    for (const char of text) width += char === '\t' ? 4 : wideCharPattern.test(char) ? 2 : 1;
    return width;
}

// The repository that holds the kit, wherever it is mounted and whatever directory the command was started from.
const { stdout: rootDir } = await execa({ cwd: import.meta.dir })`git rev-parse --show-toplevel`;
const run = execa({
    cwd: rootDir,
    reject: false,
    stdio: 'inherit',
});

const { stdout: listed } = await execa({ cwd: rootDir })`git ls-files -z --cached --others --exclude-standard -- *.sh ${options.exclude.map((path) => `:!${path}`)}`;
const files: string[] = [];
// A tracked file deleted from the working tree is still listed.
for (const file of listed.split('\0').filter(Boolean)) if (await new Path(rootDir, file).exists()) files.push(file);

const commands = options.fix
    ? [
        [
            'shfmt',
            '-w',
        ],
        shellcheck,
    ]
    : [
        shellcheck,
        [
            'shfmt',
            '-d',
        ],
    ];

for (const command of files.length > 0 ? commands : []) {
    // The tool has already printed its findings.
    if ((await run`${command} ${files}`).failed) throw new Error(`${command[0]} failed on the shell scripts.`);
}

// Scripts for another shell, such as the POSIX sh run.sh, set their own options.
const unsafe: string[] = [];
const wrapped: string[] = [];
for (const file of files) {
    const lines = (await new Path(rootDir, file).readFile('utf8')).split('\n');
    const codeLines = blankHeredocs(lines);
    for (const index of codeLines.keys()) {
        // As in the ESLint rule, the paragraph must end with a sentence; a short line after it is a label of its own.
        if (continues(codeLines, index) && (sentenceEndPattern.test(codeLines[index + 1]!.trimEnd()) || continues(codeLines, index + 1))) wrapped.push(`${file}:${index + 1}`);
    }

    if (!/^#!.*\bbash\b/.test(lines[0]!)) continue;
    if (lines[0] !== '#!/usr/bin/env bash' || !codeLines.includes('set -euo pipefail') || !codeLines.includes('shopt -s inherit_errexit')) unsafe.push(file);
}

if (wrapped.length > 0) throw new Error(`Write each comment paragraph on one line; editors wrap it: ${wrapped.join(', ')}.`);

if (unsafe.length > 0) {
    throw new Error(`Bash scripts must start with "#!/usr/bin/env bash", which finds the Homebrew Bash on macOS, and run "set -euo pipefail" and "shopt -s inherit_errexit": ${unsafe.join(', ')}.`);
}
