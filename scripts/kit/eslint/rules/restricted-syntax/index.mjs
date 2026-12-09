import { entryRestrictions } from './restrictions/entry.mjs';
import { executionRestrictions } from './restrictions/execution.mjs';
import { runtimeRestrictions } from './restrictions/runtime.mjs';

const restrictions = [
    ...executionRestrictions,
    ...entryRestrictions,
    ...runtimeRestrictions,
];

// A separate rule, so these restrictions do not replace the shared config's no-restricted-syntax options.
export const restrictedSyntax = {
    meta: {
        schema: [],
        type: 'problem',
    },
    create: (context) => Object.fromEntries(restrictions.map(({ message, selector }) => [
        selector,
        (node) => context.report({
            message,
            node,
        }),
    ])),
};
