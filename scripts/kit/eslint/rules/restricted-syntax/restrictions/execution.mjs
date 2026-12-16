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
        // Only a command that starts with apt: one run elsewhere, such as through chroot, updates another system than updateAptIndex would. Options may be interpolated, so any part of the template may hold the operation.
        selector: String.raw`TaggedTemplateExpression[quasi.quasis.0.value.raw=/^\s*apt(?:-get)?\s/] > TemplateLiteral > TemplateElement[value.raw=/(?:^|\s)update(?:\s|$)/]`,
    },
    {
        message: 'Install, purge and simulate purges with installPackages, installMissingPackages, purgePackages and simulatePurge from @kikiutils/scripts-kit/linux/apt: they leave out recommended packages unless asked, and stop the units of a package before purging it, whose timers otherwise fail until the next boot.',
        // Every apt-get command with these operations goes through the kit, so there is no form to tell apart; options are often interpolated, so any part of the template may hold the operation. remove --purge is a purge; remove without it keeps the configuration, which purgePackages would not.
        selector: String.raw`TaggedTemplateExpression[quasi.quasis.0.value.raw=/^\s*apt(?:-get)?\s/] > TemplateLiteral > TemplateElement[value.raw=/(?:^|\s)(?:install|purge|--purge)(?:\s|$)/]`,
    },
];
