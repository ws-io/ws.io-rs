export function assertRoot() {
    if (process.getuid?.() !== 0) throw new Error('Root is required; rerun with sudo.');
}

/** `hint` says how to get the command, such as "install Rust with rustup first". */
export function requireCommand(name: string, hint: string) {
    if (!Bun.which(name)) throw new Error(`${name} is missing; ${hint}.`);
}
