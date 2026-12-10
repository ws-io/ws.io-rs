// Groups are files re-exported with export * as, so each path is a module-level constant, which path-names checks.
const objectDeclarator = 'VariableDeclarator:matches([init.type="ObjectExpression"], [init.expression.type="ObjectExpression"], [init.expression.expression.type="ObjectExpression"])';

export const constantsPaths = {
    meta: {
        schema: [],
        type: 'problem',
    },
    create: (context) => {
        if (/(?:^|[/\\])constants[/\\]paths\.[cm]?[jt]s$/.test(context.filename)) {
            return {
                Program: () => context.report({
                    loc: {
                        column: 0,
                        line: 1,
                    },
                    message: 'Move the paths into a constants/paths/ directory: index.ts exports each path as its own constant and each group as export * as <group> from \'./<group>\'.',
                }),
            };
        }

        if (!/(?:^|[/\\])constants[/\\]paths[/\\]/.test(context.filename)) return {};
        return {
            [`Program > VariableDeclaration > ${objectDeclarator}, Program > ExportNamedDeclaration > VariableDeclaration > ${objectDeclarator}`]: (node) => context.report({
                message: 'Export each path as its own constant; move a group into constants/paths/<group>.ts and re-export it from index.ts with export * as <group> from \'./<group>\'.',
                node,
            }),
        };
    },
};
