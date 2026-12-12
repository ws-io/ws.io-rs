// Plain JavaScript because ESLint loads it through Node, which does not run TypeScript from node_modules.

import { plugin } from './plugin.mjs';

/**
 * Rules for scripts run by `run.sh`. A script that the module globs do not cover is an entry file, which is run and never imported; a module is imported and only holds definitions.
 *
 * @param {string[]} [files] - Globs of every script, entry files and modules alike.
 * @param {string[]} [modules] - Globs of the scripts that are imported instead of run.
 * @returns {import('eslint').Linter.Config[]} The scripts config.
 */
export function createScriptsConfigs(
    files = ['scripts/**/*.ts'],
    modules = [
        'scripts/constants/**/*.ts',
        'scripts/libs/**/*.ts',
    ],
) {
    return [
        {
            name: 'scripts-kit/plugin',
            files: [
                ...files,
                ...modules,
            ],
            plugins: { 'scripts-kit': plugin },
        },
        {
            name: 'scripts-kit/scripts',
            files,
            rules: {
                'scripts-kit/constants-paths': 'error',
                'scripts-kit/execa': 'error',
                'scripts-kit/kit-paths-import': 'error',
                'scripts-kit/no-entry-imports': [
                    'error',
                    {
                        files,
                        modules,
                    },
                ],
                'scripts-kit/path-names': 'error',
                'scripts-kit/read-file-if-exists': 'error',
                'scripts-kit/restricted-syntax': 'error',
            },
        },
        {
            name: 'scripts-kit/modules',
            files: modules,
            rules: { 'scripts-kit/module-definitions-only': 'error' },
        },
        {
            name: 'scripts-kit/entries',
            files,
            ignores: modules,
            rules: {
                'scripts-kit/entry-command': 'error',
                'scripts-kit/entry-header': 'error',
            },
        },
    ];
}
