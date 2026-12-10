const topLevelFunctionCall = 'CallExpression[callee.type=/^(?:Arrow)?FunctionExpression$/]';

export const entryRestrictions = [
    {
        message: 'Import Command from @commander-js/extra-typings, which types the options and arguments; commander itself types them as any.',
        selector: 'ImportDeclaration[source.value="commander"]',
    },
    {
        message: 'Parse arguments with Command from @commander-js/extra-typings, so --help never runs the script and unknown options are rejected.',
        selector: [
            'ImportDeclaration[source.value=/^(?:node:)?util$/] > ImportSpecifier[imported.name="parseArgs"]',
            'MemberExpression[property.name="parseArgs"]',
            'MemberExpression[object.name=/^(?:Bun|process)$/][property.name="argv"]',
            'VariableDeclarator[init.name=/^(?:Bun|process)$/] > ObjectPattern > Property[key.name="argv"]',
            'ImportDeclaration[source.value=/^(?:node:)?process$/] > ImportSpecifier[imported.name="argv"]',
        ].join(', '),
    },
    {
        message: 'Store the result of opts() whole as options, so every option reads as options.<name>.',
        selector: 'VariableDeclarator:not([id.type="Identifier"][id.name="options"]) > CallExpression.init[callee.property.name="opts"]',
    },
    {
        message: 'Write entry code at the top level; top-level await makes an IIFE unnecessary and its rejection unhandled.',
        selector: `Program > ExpressionStatement > ${topLevelFunctionCall}, Program > ExpressionStatement > :matches(AwaitExpression, UnaryExpression) > ${topLevelFunctionCall}`,
    },
    {
        message: 'Keep entry files out of imports instead of checking import.meta.main; move shared code to a module.',
        selector: 'MemberExpression[object.type="MetaProperty"][property.name="main"]',
    },
    {
        // A command without options is a statement too, but it belongs with the constants, where one with options is.
        message: 'Declare functions before the statements that run; the top level reads as imports, types, constants, functions, then execution.',
        selector: 'Program > :matches(DoWhileStatement, ExpressionStatement:not(:has(NewExpression[callee.name="Command"])), ForInStatement, ForOfStatement, ForStatement, IfStatement, SwitchStatement, ThrowStatement, TryStatement, WhileStatement) ~ FunctionDeclaration',
    },
];
