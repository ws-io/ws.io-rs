import {
    checkbox,
    confirm,
    input,
    password,
} from '@inquirer/prompts';

interface ResolveValueOptions {
    /** Offered in the prompt, and used as is when there is no terminal to ask on. */
    default?: string;
    env?: string;
    message: string;
    secret?: boolean;
    validate?: (value: string) => string | undefined;
    value?: string;
}

interface SelectItemsOptions {
    all?: boolean;
    /** Checked from the start, so Enter takes every choice. */
    checked?: boolean;
    choices: readonly string[];
    message: string;
    names: readonly string[];
    /** At least one must be picked in the prompt. */
    required?: boolean;
}

/** Call before the first change, so that a run with no terminal and no --yes stops before doing anything. `action` completes "pass --yes to …". */
export function assertCanConfirm(yes: boolean | undefined, action: string) {
    if (!yes && !process.stdin.isTTY) throw new Error(`No terminal to ask on; pass --yes to ${action}.`);
}

/** Call before the first change when the choices are known only later, so that a wrong invocation, or a run with no terminal and neither -a nor names, stops before doing anything. `message` is the prompt's. */
export function assertCanSelect(all: boolean | undefined, names: readonly string[], message: string) {
    if (all && names.length) throw new Error(`${message}: pass either -a or names, not both.`);
    if (!all && !names.length && !process.stdin.isTTY) throw new Error(`${message}: no terminal to ask on; pass -a or names.`);
}

export async function confirmUnlessYes(yes: boolean | undefined, message: string, defaultAnswer?: boolean) {
    return yes || await confirm({
        default: defaultAnswer,
        message,
    });
}

export async function resolveValue({
    default: defaultValue,
    env,
    message,
    secret,
    validate,
    value,
}: ResolveValueOptions) {
    const provided = value || (env ? process.env[env] : undefined);
    if (provided) {
        const error = validate?.(provided);
        if (error) throw new Error(`${message}: ${error}`);
        return provided;
    }

    if (!process.stdin.isTTY) {
        if (defaultValue) return defaultValue;
        throw new Error(`${message} is required${env ? `; set ${env}` : ''}.`);
    }

    const validateAnswer = (answer: string) => answer ? validate?.(answer) ?? true : 'Required.';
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
}

/** The named choices, every choice with `all`, or the ones picked in a prompt; always in the order of `choices`. */
export async function selectItems({
    all,
    checked,
    choices,
    message,
    names,
    required,
}: SelectItemsOptions) {
    assertCanSelect(all, names, message);
    if (names.length) {
        const unknown = names.filter((name) => !choices.includes(name));
        if (unknown.length) throw new Error(`${message}: unknown ${unknown.join(', ')}; choose from ${choices.join(', ') || 'none'}.`);
        return choices.filter((choice) => names.includes(choice));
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
