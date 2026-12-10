interface WaitUntilOptions {
    intervalMs: number;
    /** Without one, waits for as long as it takes. */
    timeoutMs?: number;
}

/** Polls `check` until it holds, and tells whether it did before the timeout; the caller decides whether a timeout fails. */
export async function waitUntil(check: () => Promise<boolean>, { intervalMs, timeoutMs = Infinity }: WaitUntilOptions) {
    const deadline = performance.now() + timeoutMs;
    while (!await check()) {
        if (performance.now() >= deadline) return false;
        // eslint-disable-next-line scripts-kit/restricted-syntax -- This is the wrapper the rule points to.
        await Bun.sleep(intervalMs);
    }

    return true;
}
