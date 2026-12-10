import { getTypes } from './types.mjs';

// execa, execaSync, execaNode, $ and every instance bound from them, whatever their names, recognized by type.
const execaMethod = /^Execa(?:Node|Script|Sync)?Method$/;

export const execa = {
    meta: {
        schema: [],
        type: 'problem',
    },
    create: (context) => {
        const { nameOf } = getTypes(context);
        const report = (node, message) => context.report({
            message,
            node,
        });

        return {
            'CallExpression': (node) => {
                if (!execaMethod.test(nameOf(node.callee))) return;
                // A call that runs a command; one with only options binds an instance instead.
                if (!execaMethod.test(nameOf(node))) report(node, 'Call execa as a template, which splits the command into arguments the way the checks on it expect.');
                // Written out only: shell: false is the default, so there is no reason to pass it through a variable.
                for (const property of node.arguments.flatMap((argument) => argument.type === 'ObjectExpression' ? argument.properties : [])) {
                    if ((property.key?.name ?? property.key?.value) === 'shell' && property.value.value !== false) report(property, 'Pass arguments in an execa template instead of running through a shell, which reinterprets them.');
                }
            },
            'TaggedTemplateExpression > TemplateLiteral > TemplateElement:first-child[value.raw=/^\\s*(?:doas|pkexec|su|sudo)(?:\\s|$)/]': (node) => {
                if (execaMethod.test(nameOf(node.parent.parent.tag))) report(node, 'Do not escalate from inside the script; call assertRoot() from @kikiutils/scripts-kit/system, so the whole script is run under sudo.');
            },
            'TaggedTemplateExpression > TemplateLiteral > TemplateElement[value.raw=/["\']/]': (node) => {
                if (execaMethod.test(nameOf(node.parent.parent.tag))) report(node, 'execa templates do not interpret quotes, which become part of the argument; pass a value that contains spaces as an interpolation instead.');
            },
        };
    },
};
