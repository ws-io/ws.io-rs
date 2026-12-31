// eslint-disable-next-line scripts-kit/restricted-syntax -- This is the wrapper the rule points to.
import {
    checkbox,
    input,
    password,
    select,
} from '@inquirer/prompts';

interface ConfirmOptions {
    default?: boolean;
    message: string;
    /** As --yes: agrees without asking. */
    yes?: boolean | undefined;
}

interface PickNamedOptions<T> {
    /** The name of an item; the item itself for strings. */
    key?: (item: T) => string;
    /** Names what is picked in errors, such as "Repositories". */
    message: string;
}

interface ResolveValueOptions {
    /** The only accepted values, listed in the prompt. */
    choices?: readonly string[];
    /** Offered in the prompt, and used as is when there is no terminal to ask on. */
    default?: string | undefined;
    env?: string;
    message: string;
    /** With false, nothing given and an empty answer resolve to undefined instead of failing; a prompt with `choices` always gives an answer. */
    required?: boolean;
    secret?: boolean;
    validate?: (value: string) => string | undefined;
    value?: string | undefined;
}

interface SelectItemsOptions {
    all?: boolean | undefined;
    /** Checked from the start, so Enter takes every choice. */
    checked?: boolean;
    choices: readonly string[];
    message: string;
    names: readonly string[];
    /** At least one must be picked in the prompt. */
    required?: boolean;
}

/** Call before the first change when choices are known only later, so that a wrong invocation, or a run with no terminal and neither -a nor names, stops before doing anything. `message` is the prompt's. */
export function assertCanSelect(all: boolean | undefined, names: readonly string[], message: string) {
    if (all && names.length) throw new Error(`${message}: pass either -a or names, not both.`);
    // eslint-disable-next-line scripts-kit/restricted-syntax -- This is the wrapper the rule points to.
    if (!all && !names.length && !process.stdin.isTTY) throw new Error(`${message}: no terminal to ask on; pass -a or names.`);
}

export async function assertConfirmed(options: ConfirmOptions) {
    if (!await confirm(options)) throw new Error('Cancelled; nothing changed.');
}

/**
 * Call before the first change of a script that will ask, so that a run with no terminal stops before doing anything. `hint` says what to do instead, such as "pass --yes to remove the user". With `yes`, as --yes, nothing will be asked and any run passes.
 */
export function assertInteractive(hint: string, yes?: boolean) {
    // eslint-disable-next-line scripts-kit/restricted-syntax -- This is the wrapper the rule points to.
    if (!yes && !process.stdin.isTTY) throw new Error(`No terminal to ask on; ${hint}.`);
}

export async function confirm({
    default: defaultAnswer = true,
    message,
    yes,
}: ConfirmOptions) {
    if (yes) return true;
    assertInteractive(`pass --yes to agree to: ${message}`);
    return await select({
        default: defaultAnswer,
        choices: [
            {
                name: 'Yes',
                value: true,
            },
            {
                name: 'No',
                value: false,
            },
        ],
        message,
    });
}

/** The items with the given names, each once, in the order named. */
export function pickNamed<T>(items: readonly T[], names: readonly string[], { key = String, message }: PickNamedOptions<T>) {
    const unknown = names.filter((name) => !items.some((item) => key(item) === name));
    if (unknown.length) throw new Error(`${message}: unknown ${unknown.join(', ')}; choose from ${items.map(key).join(', ') || 'none'}.`);
    return [...new Set(names)].map((name) => items.find((item) => key(item) === name)!);
}

export async function resolveValue(options: ResolveValueOptions & { required: false }): Promise<string | undefined>;
export async function resolveValue(options: ResolveValueOptions & { required?: true }): Promise<string>;
export async function resolveValue(options: ResolveValueOptions): Promise<string | undefined>;
export async function resolveValue({
    choices,
    default: defaultValue,
    env,
    message,
    required = true,
    secret,
    validate,
    value,
}: ResolveValueOptions) {
    const check = (answer: string) => choices && !choices.includes(answer) ? `Choose one of ${choices.join(', ')}.` : validate?.(answer);
    const ask = async () => {
        if (choices) {
            return await select({
                default: defaultValue ?? choices[0]!,
                choices,
                message,
            });
        }

        const validateAnswer = (answer: string) => answer ? check(answer) ?? true : required ? 'Required.' : true;
        if (secret) {
            return await password({
                message,
                validate: validateAnswer,
            });
        }

        return await input({
            default: defaultValue,
            message,
            validate: validateAnswer,
        });
    };

    // One path for every source, so each is checked alike and an empty one means none.
    const answer = value || (env ? process.env[env] : undefined) || (process.stdin.isTTY ? await ask() : defaultValue) || undefined;
    if (answer === undefined) {
        if (required) throw new Error(`${message} is required${env ? `; set ${env}` : ''}.`);
        return;
    }

    // Without the value, which may be a secret.
    const error = check(answer);
    if (error) throw new Error(`${message}: ${error}`);
    return answer;
}

/** The named choices, every choice with `all`, or the ones picked in a prompt; always in the order of `choices`. */
export async function selectItems({
    all,
    checked = false,
    choices,
    message,
    names,
    required = false,
}: SelectItemsOptions) {
    assertCanSelect(all, names, message);
    if (names.length) {
        const picked = pickNamed(choices, names, { message });
        return choices.filter((choice) => picked.includes(choice));
    }

    // A prompt without choices throws.
    if (all || !choices.length) return [...choices];
    return await checkbox({
        choices: choices.map((value) => ({
            checked,
            value,
        })),
        message,
        required,
    });
}
