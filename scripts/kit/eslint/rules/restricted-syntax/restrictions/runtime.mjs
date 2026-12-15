import * as fs from 'node:fs';
import * as fsPromises from 'node:fs/promises';
import * as path from 'node:path';

import { Path } from '@kikiutils/shared/classes/path';

const nodePathExports = new Set([
    ...Object.keys(fs),
    ...Object.keys(fsPromises),
    ...Object.keys(path),
]);

// Read from Path, so its new methods are covered; the rest, such as constants or the Sync functions, stay importable. node:fs watch is left out, as Path#watch is the async iterator of node:fs/promises without the callback form, and so is resolve: Path.resolve appends a later absolute segment instead of starting over from it. symlink is Path#symlinkTo.
const pathMethods = [
    ...new Set([
        ...Object.getOwnPropertyNames(Path),
        ...Object.getOwnPropertyNames(Path.prototype),
    ]),
].filter((name) => nodePathExports.has(name) && name !== 'resolve' && name !== 'watch').concat('symlink').sort();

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
        message: 'Remove a tree with Path#remove(), which is rm with force and recursive, so every script removes one way.',
        // A recursive rm without force stays: it throws when the directory is missing. So does one with other options, such as maxRetries, which remove() does not take.
        selector: 'CallExpression[callee.property.name="rm"] > ObjectExpression[properties.length=2]:has(> Property[key.name="force"][value.value=true]):has(> Property[key.name="recursive"][value.value=true])',
    },
    {
        message: 'Create temporary directories with await using ... = await Path.mkdtempDisposable(...) in a block that ends with their use, which removes them then, even on a throw.',
        selector: 'CallExpression[callee.object.name="Path"][callee.property.name="mkdtemp"]',
    },
    {
        message: 'Ask with confirm or assertConfirmed, and read secrets with resolveValue({ secret: true }), from @kikiutils/scripts-kit/prompt; pass the --yes flag as yes and the variable name as env, and they stop before asking without a terminal.',
        // input and select stay: the kit has nothing in their place.
        selector: 'ImportDeclaration[source.value="@inquirer/prompts"]:has(> ImportSpecifier[imported.name=/^(?:confirm|password)$/])',
    },
    {
        message: 'Call assertInteractive(hint, yes) from @kikiutils/scripts-kit/prompt, so every script stops the same way before asking without a terminal.',
        // Only a throw, alone or after --yes and the like: a script that returns or takes another branch without a terminal is not about to ask.
        selector: [
            '> UnaryExpression.test',
            '> LogicalExpression.test[operator="&&"] > UnaryExpression',
        ].map((negation) => `IfStatement:matches([consequent.type="ThrowStatement"], [consequent.body.0.type="ThrowStatement"]) ${negation}[operator="!"][argument.object.object.name="process"][argument.object.property.name="stdin"][argument.property.name="isTTY"]`).join(', '),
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
        message: 'Resolve paths from kitPaths.projectDir or kitPaths.scriptsDir, or from import.meta.dir for files beside this module; the working directory depends on where the script was started, and changing it affects imported modules.',
        selector: 'MemberExpression[object.name="process"][property.name=/^(?:chdir|cwd)$/]',
    },
    {
        message: 'Look up a home directory with os.userInfo().homedir, or write it out; HOME still names the caller\'s under sudo -E or a preserved environment.',
        selector: [
            String.raw`ImportDeclaration[source.value=/^(?:node:)?os$/] > ImportSpecifier[imported.name="homedir"]`,
            // Called: the homedir of userInfo() is a string, which this message recommends.
            'CallExpression > MemberExpression.callee[property.name="homedir"]',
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
        message: 'Poll with waitUntil from @kikiutils/scripts-kit/wait instead of sleeping in a loop; it keeps the interval and the deadline in one place and tells whether the check held.',
        // Only a sleep that is itself a statement of the loop body: one in a callback, a nested loop or a branch may serve another purpose. Not for...of, for...in or a for over an array's indices, whose sleeps usually space out work on each item. The Promise form is the one whose executor only hands its own callback to setTimeout; one that also listens for an event, or runs work in the timer, does more than sleep.
        selector: [
            'BlockStatement.body > ExpressionStatement',
            'ExpressionStatement.body',
        ].flatMap((statement) => [
            'CallExpression.argument[callee.object.name="Bun"][callee.property.name="sleep"]',
            'CallExpression.argument[callee.name=/^(?:setTimeout|sleep)$/]',
            // Down to the setTimeout call, which is reported: esquery does not match a :has with more than one child step.
            'NewExpression.argument[callee.name="Promise"] > :function.arguments > CallExpression.body[callee.name="setTimeout"][arguments.0.type="Identifier"]',
            'NewExpression.argument[callee.name="Promise"] > :function.arguments > BlockStatement.body[body.length=1] > ExpressionStatement > CallExpression.expression[callee.name="setTimeout"][arguments.0.type="Identifier"]',
        ].map((sleep) => `:matches(DoWhileStatement, ForStatement:not([test.right.property.name="length"]), WhileStatement) > ${statement} > AwaitExpression.expression > ${sleep}`)).join(', '),
    },
    {
        message: 'Probe a port with canConnect from @kikiutils/scripts-kit/net, which times out and always closes the socket.',
        selector: String.raw`ImportDeclaration[source.value=/^(?:node:)?net$/] > ImportSpecifier[imported.name=/^(?:Socket|connect|createConnection)$/]`,
    },
    {
        message: 'Take the repository root and scripts/ from kitPaths.projectDir and kitPaths.scriptsDir (import * as kitPaths from @kikiutils/scripts-kit/constants/paths) instead of climbing from this file, which breaks when the file moves.',
        // Only climbing: a path to a file beside this one stays relative to it.
        selector: String.raw`NewExpression[callee.name="Path"][arguments.0.object.type="MetaProperty"][arguments.0.property.name="dir"]:has(> Literal[value=/(?:^|\/)\.\.(?:\/|$)/])`,
    },
    {
        message: 'Log through the logger from @kikiutils/scripts-kit/logger, so every script shares one output format.',
        selector: 'MemberExpression[object.name="console"]',
    },
];
