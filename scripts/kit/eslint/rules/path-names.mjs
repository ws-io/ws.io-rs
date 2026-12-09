import { getTypes } from './types.mjs';

export const pathNames = {
    meta: {
        schema: [],
        type: 'suggestion',
    },
    create: (context) => {
        const { nameOf } = getTypes(context);
        const check = (node) => {
            if (node.id.type !== 'Identifier' || /(?:Path|Dir)$/.test(node.id.name) || nameOf(node.id) !== 'Path') return;
            context.report({
                message: 'Name a module-level Path after what it points to: ...Path for a file, ...Dir for a directory.',
                node: node.id,
            });
        };

        return {
            'Program > ExportNamedDeclaration > VariableDeclaration > VariableDeclarator': check,
            'Program > VariableDeclaration > VariableDeclarator': check,
        };
    },
};
