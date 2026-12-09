const moduleStatements = [
    'ClassDeclaration',
    'ExportAllDeclaration',
    'ExportDefaultDeclaration',
    'ExportNamedDeclaration',
    'FunctionDeclaration',
    'ImportDeclaration',
    'TSDeclareFunction',
    'TSEnumDeclaration',
    'TSInterfaceDeclaration',
    'TSModuleDeclaration',
    'TSTypeAliasDeclaration',
    'VariableDeclaration',
].join(', ');

export const moduleDefinitionsOnly = {
    meta: {
        schema: [],
        type: 'problem',
    },
    create: (context) => ({
        [`Program > :not(${moduleStatements})`]: (node) => context.report({
            message: 'Modules only declare and export; importing one must not run code. Move statements into the entry file.',
            node,
        }),
    }),
};
