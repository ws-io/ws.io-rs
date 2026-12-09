export const executionRestrictions = [
    {
        message: 'Use execa: Bun Shell is not POSIX sh, and Bun.spawn and node:child_process do not run .cmd shims on Windows.',
        selector: [
            String.raw`ImportDeclaration[source.value="bun"] > ImportSpecifier[imported.name=/^(?:\$|spawn|spawnSync)$/]`,
            'ImportDeclaration[source.value=/^(?:node:)?child_process$/]',
            String.raw`MemberExpression[object.name="Bun"][property.name=/^(?:\$|spawn|spawnSync)$/]`,
        ].join(', '),
    },
    {
        message: 'Update the package index with updateAptIndex from @kikiutils/scripts-kit/linux/apt: it waits for the apt timers, which hold the lock, and fails on a failed source, which apt-get update otherwise leaves at exit 0 for the next install to use stale or distribution packages.',
        // Only a command that starts with apt: one run elsewhere, such as through chroot, updates another system than updateAptIndex would.
        selector: String.raw`TaggedTemplateExpression > TemplateLiteral > TemplateElement[value.raw=/^\s*apt(?:-get)?(?:\s+\S+)*?\s+update(?:\s|$)/]`,
    },
];
