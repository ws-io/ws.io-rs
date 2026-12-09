import { entryCommand } from './rules/entry-command.mjs';
import { entryHeader } from './rules/entry-header.mjs';
import { execa } from './rules/execa.mjs';
import { moduleDefinitionsOnly } from './rules/module-definitions-only.mjs';
import { noEntryImports } from './rules/no-entry-imports.mjs';
import { pathNames } from './rules/path-names.mjs';
import { restrictedSyntax } from './rules/restricted-syntax/index.mjs';

/** @type {import('eslint').ESLint.Plugin} */
export const plugin = {
    rules: {
        'entry-command': entryCommand,
        'entry-header': entryHeader,
        execa,
        'module-definitions-only': moduleDefinitionsOnly,
        'no-entry-imports': noEntryImports,
        'path-names': pathNames,
        'restricted-syntax': restrictedSyntax,
    },
};
