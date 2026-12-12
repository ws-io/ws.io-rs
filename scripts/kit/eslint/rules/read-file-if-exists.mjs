import { getTypes } from './types.mjs';

const calledMethod = (node, name) => node.type === 'CallExpression' && node.callee.type === 'MemberExpression' && !node.callee.computed && node.callee.property.name === name ? node.callee.object : undefined;

export const readFileIfExists = {
    meta: {
        schema: [],
        type: 'problem',
    },
    create: (context) => {
        const { nameOf } = getTypes(context);
        const { sourceCode } = context;
        return {
            'ConditionalExpression[test.type="AwaitExpression"]': (node) => {
                const path = calledMethod(node.test.argument, 'exists');
                if (!path || nameOf(path) !== 'Path') return;
                // The same path written the same way: a read of another path behind the check is not this race.
                const text = sourceCode.getText(path);
                const visit = (child) => {
                    if (!child || typeof child.type !== 'string') return;
                    const reader = calledMethod(child, 'readFile');
                    if (reader && sourceCode.getText(reader) === text && nameOf(reader) === 'Path') {
                        context.report({
                            message: 'Read with Path#readFileIfExists, which returns undefined for a missing file; checking exists first races with its removal.',
                            node: child,
                        });
                    }

                    for (const key of sourceCode.visitorKeys[child.type] ?? []) [child[key]].flat().forEach(visit);
                };

                visit(node.consequent);
            },
        };
    },
};
