import { existsSync } from 'node:fs';
import {
    dirname,
    matchesGlob,
    relative,
    resolve,
} from 'node:path';

// Importing an entry file runs it. An entry is a script that the modules globs do not cover.
export const noEntryImports = {
    meta: {
        schema: [
            {
                additionalProperties: false,
                properties: {
                    files: { type: 'array' },
                    modules: { type: 'array' },
                },
                type: 'object',
            },
        ],
        type: 'problem',
    },
    create: (context) => {
        const [{ files, modules }] = context.options;
        const matches = (globs, path) => globs.some((glob) => matchesGlob(path, glob));
        // The globs are relative to the directory of the ESLint config, which is the working directory or, when ESLint was started below it, one of its parents: the one from which this file matches them.
        let baseDir = context.cwd;
        while (!matches(files, relative(baseDir, context.filename)) && dirname(baseDir) !== baseDir) baseDir = dirname(baseDir);
        const check = (source) => {
            if (typeof source?.value !== 'string' || !source.value.startsWith('.')) return;
            const base = resolve(dirname(context.filename), source.value);
            const target = [
                base,
                `${base}.ts`,
                resolve(base, 'index.ts'),
            ].find((candidate) => /\.[cm]?[jt]s$/.test(candidate) && existsSync(candidate));

            if (!target) return;
            const path = relative(baseDir, target);
            if (!matches(files, path) || matches(modules, path)) return;
            context.report({
                message: 'Entry files run when imported; move what is shared to a module.',
                node: source,
            });
        };

        return {
            ExportAllDeclaration: (node) => check(node.source),
            ExportNamedDeclaration: (node) => check(node.source),
            ImportDeclaration: (node) => check(node.source),
            ImportExpression: (node) => check(node.source),
        };
    },
};
