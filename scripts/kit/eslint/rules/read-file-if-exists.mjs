import { getTypes } from './types.mjs';

const calledMethod = (node, name) => node.type === 'CallExpression' && node.callee.type === 'MemberExpression' && !node.callee.computed && node.callee.property.name === name ? node.callee.object : undefined;

// The type of the statement a branch ends with.
const lastStatementType = (node) => node.type === 'BlockStatement' ? node.body.length > 0 && lastStatementType(node.body.at(-1)) : node.type;

function rootIdentifier(node) {
    while (true) {
        if (node.type === 'MemberExpression') node = node.object;
        else if (node.type === 'CallExpression') node = node.callee;
        else if (node.type === 'ChainExpression' || node.type === 'TSNonNullExpression') node = node.expression;
        else break;
    }

    return node.type === 'Identifier' ? node : undefined;
}

export const readFileIfExists = {
    meta: {
        schema: [],
        type: 'problem',
    },
    create: (context) => {
        const { nameOf } = getTypes(context);
        const { sourceCode } = context;
        // `await X.exists()` or `await X.isFile()` on a Path, possibly negated.
        const parseCheck = (test) => {
            const negated = test.type === 'UnaryExpression' && test.operator === '!';
            const awaited = negated ? test.argument : test;
            if (awaited.type !== 'AwaitExpression') return;
            const path = calledMethod(awaited.argument, 'exists') ?? calledMethod(awaited.argument, 'isFile');
            if (path && nameOf(path) === 'Path') {
                return {
                    negated,
                    path,
                };
            }
        };

        // The same path written the same way: a read of another path behind the check is not this race.
        const variableOf = (node) => {
            const identifier = rootIdentifier(node);
            if (!identifier) return;
            for (let scope = sourceCode.getScope(identifier); scope; scope = scope.upper) {
                const variable = scope.set.get(identifier.name);
                if (variable) return variable;
            }
        };

        const reportReads = (path, nodes) => {
            const text = sourceCode.getText(path);
            const variable = variableOf(path);
            const visit = (child) => {
                if (!child || typeof child.type !== 'string') return;
                const reader = calledMethod(child, 'readFile');
                if (reader && sourceCode.getText(reader) === text && variableOf(reader) === variable && nameOf(reader) === 'Path') {
                    context.report({
                        message: 'Read with Path#readFileIfExists, which returns undefined for a missing file; checking exists or isFile first races with its removal. Keep the check only where the path may be a directory, on which readFileIfExists throws.',
                        node: child,
                    });
                }

                for (const key of sourceCode.visitorKeys[child.type] ?? []) [child[key]].flat().forEach(visit);
            };

            nodes.forEach(visit);
        };

        return {
            ConditionalExpression: (node) => {
                const check = parseCheck(node.test);
                if (check) reportReads(check.path, [check.negated ? node.alternate : node.consequent]);
            },
            IfStatement: (node) => {
                const check = parseCheck(node.test);
                if (!check) return;
                if (!check.negated) return reportReads(check.path, [node.consequent]);
                const exit = lastStatementType(node.consequent);
                // A throw is left alone: its error message for a missing file is deliberate.
                if (exit === 'ThrowStatement') return;
                const { body } = node.parent;
                const following = [
                    'ContinueStatement',
                    'ReturnStatement',
                ].includes(exit) && Array.isArray(body)
                    ? body.slice(body.indexOf(node) + 1)
                    : [];

                reportReads(
                    check.path,
                    [
                        node.alternate,
                        ...following,
                    ],
                );
            },
        };
    },
};
