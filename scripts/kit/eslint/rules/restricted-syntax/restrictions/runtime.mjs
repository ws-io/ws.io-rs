// Members Path has as methods; the rest, such as constants or the Sync functions, stay importable. node:fs watch is left out, as Path#watch is the async iterator of node:fs/promises without the callback form, and so is resolve: Path.resolve appends a later absolute segment instead of starting over from it.
const pathMethods = [
    'access',
    'appendFile',
    'basename',
    'chmod',
    'chown',
    'copyFile',
    'cp',
    'createReadStream',
    'createWriteStream',
    'dirname',
    'exists',
    'extname',
    'format',
    'glob',
    'isAbsolute',
    'join',
    'lstat',
    'mkdir',
    'mkdtemp',
    'normalize',
    'open',
    'opendir',
    'parse',
    'readFile',
    'readdir',
    'readlink',
    'realpath',
    'relative',
    'rename',
    'rm',
    'rmdir',
    'stat',
    'symlink',
    'toNamespacedPath',
    'truncate',
    'unlink',
    'utimes',
    'writeFile',
];

const fsModule = 'ImportDeclaration[source.value=/^(?:node:)?(?:fs|fs\\/promises|path)$/]';

export const runtimeRestrictions = [
    {
        message: 'Throw an Error that says what failed and what to do next; exiting hides the cause and skips the finally blocks still pending.',
        selector: [
            'CallExpression[callee.object.name="process"][callee.property.name="exit"]',
            'AssignmentExpression[left.object.name="process"][left.property.name="exitCode"]',
            'ImportDeclaration[source.value=/^(?:node:)?process$/] > ImportSpecifier[imported.name="exit"]',
        ].join(', '),
    },
    {
        message: 'The umask, or a default ACL on the parent, masks a mode given here, and without one they decide it alone; create directories with makeDirectory(mode) and write files with replaceFile(data, mode) from Path. A mkdir that must fail on an existing directory, such as a lock, chmods after it instead.',
        // A write with a flag, such as wx or a, must not become a replace.
        selector: [
            'CallExpression:matches([callee.property.name=/^(?:mkdir|writeFile)(?:Sync)?$/], [callee.name=/^(?:mkdir|writeFile)(?:Sync)?$/]) > ObjectExpression:not(:has(Property[key.name="flag"]:not([value.value="w"]))):has(> Property[key.name=/^(?:mode|recursive)$/]:not([value.value=false]))',
            'CallExpression:matches([callee.property.name=/^mkdir(?:Sync)?$/], [callee.name=/^mkdir(?:Sync)?$/]) > Literal[raw=/^\\d/]',
        ].join(', '),
    },
    {
        message: 'Use Path from @kikiutils/shared/classes/path, which has this as a method (Path.mkdtemp is static, symlink is symlinkTo), so every script handles paths one way.',
        selector: [
            `${fsModule} > ImportSpecifier[imported.name=/^(?:${pathMethods.join('|')})$/]`,
            'ImportDeclaration[source.value=/^(?:node:)?fs\\/promises$/] > ImportSpecifier[imported.name="watch"]',
        ].join(', '),
    },
    {
        message: 'Import what Path lacks by name, from node:fs, node:fs/promises or node:path, so the members Path has are reported; use Path from @kikiutils/shared/classes/path for the rest.',
        selector: `${fsModule} > :matches(ImportDefaultSpecifier, ImportNamespaceSpecifier, ImportSpecifier[imported.name="default"])`,
    },
    {
        message: 'Request with axios, which rejects on an HTTP error; fetch does not, so its error page is read as data.',
        selector: 'CallExpression[callee.name="fetch"], MemberExpression[object.name=/^(?:Bun|globalThis)$/][property.name="fetch"]',
    },
    {
        message: 'Hash with @kikiutils/shared/crypto-hash (cryptoSha256 and others), so every script hashes one way.',
        selector: String.raw`ImportDeclaration[source.value=/^(?:node:)?crypto$/] > ImportSpecifier[imported.name=/^(?:createHash|hash)$/]`,
    },
    {
        message: 'Resolve paths from import.meta.dir; the working directory depends on where the script was started, and changing it affects imported modules.',
        selector: 'MemberExpression[object.name="process"][property.name=/^(?:chdir|cwd)$/]',
    },
    {
        message: 'Look up a home directory with os.userInfo().homedir, or write it out; HOME still names the caller\'s under sudo -E or a preserved environment.',
        selector: [
            String.raw`ImportDeclaration[source.value=/^(?:node:)?os$/] > ImportSpecifier[imported.name="homedir"]`,
            'MemberExpression[property.name="homedir"]:not([object.type="CallExpression"])',
            'MemberExpression[property.name="HOME"]:matches([object.object.name="process"], [object.object.name="Bun"])[object.property.name="env"]',
        ].join(', '),
    },
    {
        message: 'Terminals print Markdown backticks as they are; write commands and names without them, quoting with "" where needed.',
        // Only the text arguments themselves: a parser callback or an interpolated command may need a backtick.
        selector: [
            'Literal[value=/`/]',
            'TemplateLiteral > TemplateElement[value.cooked=/`/]',
        ].map((text) => `:matches(NewExpression[callee.name=/Error$/], CallExpression[callee.object.name="logger"], CallExpression[callee.property.name=/^(?:argument|description|option|requiredOption)$/]) > ${text}`).join(', '),
    },
    {
        message: 'Log through the logger from @kikiutils/scripts-kit/logger, so every script shares one output format.',
        selector: 'MemberExpression[object.name="console"]',
    },
];
