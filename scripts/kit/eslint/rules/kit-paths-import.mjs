import { relative } from 'node:path';
import { fileURLToPath } from 'node:url';

import { getTypes } from './types.mjs';

const pathsIndexFile = fileURLToPath(new URL('../../src/constants/paths/index.ts', import.meta.url));

export const kitPathsImport = {
    meta: {
        schema: [],
        type: 'problem',
    },
    create: (context) => {
        const { moduleFileOf } = getTypes(context);
        const isKitPaths = (source) => {
            const file = source?.type === 'Literal' ? moduleFileOf(source) : undefined;
            // relative compares case-insensitively on Windows, where the checker and this file may spell the drive letter differently.
            return file !== undefined && relative(pathsIndexFile, file) === '';
        };

        const report = (node, message) => context.report({
            message,
            node,
        });

        const reportReexport = (node) => {
            if (isKitPaths(node.source)) report(node, 'Do not re-export the kit paths; import them with import * as kitPaths where they are used.');
        };

        return {
            ExportAllDeclaration: reportReexport,
            ExportNamedDeclaration: reportReexport,
            ImportDeclaration: (node) => {
                if (!isKitPaths(node.source)) return;
                const [specifier, ...rest] = node.specifiers;
                if (specifier?.type !== 'ImportNamespaceSpecifier' || specifier.local.name !== 'kitPaths' || rest.length > 0) {
                    report(node, 'Import the kit paths with import * as kitPaths, so every use reads as kitPaths.<name>.');
                    return;
                }

                for (const { identifier } of context.sourceCode.getDeclaredVariables(specifier)[0].references) {
                    const { parent } = identifier;
                    if ((parent.type === 'MemberExpression' && parent.object === identifier && !parent.computed) || (parent.type === 'TSQualifiedName' && parent.left === identifier) || parent.type === 'TSTypeQuery') continue;
                    report(identifier, 'Read the kit paths as kitPaths.<name>, without destructuring, aliasing or re-exporting kitPaths.');
                }
            },
            ImportExpression: (node) => {
                if (isKitPaths(node.source)) report(node, 'Import the kit paths statically with import * as kitPaths.');
            },
        };
    },
};
