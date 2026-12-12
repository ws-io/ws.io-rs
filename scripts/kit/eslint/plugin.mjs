import { constantsPaths } from './rules/constants-paths.mjs';
import { entryCommand } from './rules/entry-command.mjs';
import { entryHeader } from './rules/entry-header.mjs';
import { execa } from './rules/execa.mjs';
import { kitPathsImport } from './rules/kit-paths-import.mjs';
import { moduleDefinitionsOnly } from './rules/module-definitions-only.mjs';
import { noEntryImports } from './rules/no-entry-imports.mjs';
import { pathNames } from './rules/path-names.mjs';
import { readFileIfExists } from './rules/read-file-if-exists.mjs';
import { restrictedSyntax } from './rules/restricted-syntax/index.mjs';

/** @type {import('eslint').ESLint.Plugin} */
export const plugin = {
    rules: {
        'constants-paths': constantsPaths,
        'entry-command': entryCommand,
        'entry-header': entryHeader,
        execa,
        'kit-paths-import': kitPathsImport,
        'module-definitions-only': moduleDefinitionsOnly,
        'no-entry-imports': noEntryImports,
        'path-names': pathNames,
        'read-file-if-exists': readFileIfExists,
        'restricted-syntax': restrictedSyntax,
    },
};
