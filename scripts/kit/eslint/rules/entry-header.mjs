// How to run an entry file (sudo, run.sh, arguments) cannot be read from its code; everything else belongs in the command description, which --help shows.
const fileStart = {
    column: 0,
    line: 1,
};

export const entryHeader = {
    meta: {
        schema: [],
        type: 'problem',
    },
    create: (context) => ({
        Program: (node) => {
            const { sourceCode } = context;
            if (sourceCode.text.startsWith('#!')) {
                context.report({
                    loc: fileStart,
                    message: 'Remove the shebang; run the file through run.sh, which uses the pinned Bun instead of the one on PATH.',
                });

                return;
            }

            const [first, ...rest] = sourceCode.getCommentsBefore(sourceCode.getFirstToken(node) ?? node);
            if (first?.type !== 'Line' || first.loc.start.line !== 1 || !/^ Usage: \S/.test(first.value)) {
                context.report({
                    loc: fileStart,
                    message: 'Start the file with a "// Usage: ..." line that shows the whole command.',
                });
            } else if (rest[0]) {
                context.report({
                    message: 'Keep the header to the Usage line; describe the script in the command description.',
                    node: rest[0],
                });
            }
        },
    }),
};
