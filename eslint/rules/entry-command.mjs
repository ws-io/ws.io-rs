import { getTypes } from './types.mjs';

export const entryCommand = {
    meta: {
        schema: [],
        type: 'problem',
    },
    create: (context) => {
        const { nameOf, returnsPromise } = getTypes(context);
        let hasAsyncAction = false;
        let hasCommand = false;
        let hasDescription = false;
        let isParsed = false;
        const unawaitedParses = [];
        const messages = [
            [
                () => hasCommand,
                'Parse the arguments with new Command() from @commander-js/extra-typings, even without options, so --help never runs the script.',
            ],
            [
                () => isParsed,
                'Call .parse() or await .parseAsync() on the command; until then --help and wrong arguments still run the script.',
            ],
            [
                () => hasDescription,
                'Describe the script with .description(), which --help shows: what it does and what to watch out for.',
            ],
        ];

        // A method of a Command, told by type from those of the same name on Path, JSON and the like.
        const isCommandCall = (node, method) => node.callee.type === 'MemberExpression' && !node.callee.computed && method.test(node.callee.property.name) && nameOf(node.callee.object) === 'Command';
        return {
            'CallExpression': (node) => {
                if (isCommandCall(node, /^description$/)) hasDescription = true;
                if (isCommandCall(node, /^action$/) && node.arguments[0] && returnsPromise(node.arguments[0])) hasAsyncAction = true;
                // Arguments given to parse replace the command line, which --help would then never reach.
                if (node.arguments.length > 0 || !isCommandCall(node, /^parse(?:Async)?$/)) return;
                isParsed = true;
                if (node.callee.property.name === 'parse' || node.parent.operator === 'void') unawaitedParses.push(node);
            },
            'NewExpression[callee.name="Command"]': () => {
                hasCommand = true;
            },
            'Program:exit': (node) => {
                // .parse() starts an async action without waiting for it, so the code after it runs first and a failure becomes an unhandled rejection. So does a .parseAsync() thrown away with void, which ts/no-floating-promises allows; other unawaited ones are left to it.
                if (hasAsyncAction) {
                    for (const parse of unawaitedParses) {
                        context.report({
                            message: 'Call await .parseAsync() instead; .parse() and a voided .parseAsync() do not wait for an async action, so the code after it runs first and a failure becomes an unhandled rejection.',
                            node: parse,
                        });
                    }
                }

                const message = messages.find(([isMet]) => !isMet())?.[1];
                if (message) {
                    context.report({
                        loc: node.loc.start,
                        message,
                    });
                }
            },
        };
    },
};
