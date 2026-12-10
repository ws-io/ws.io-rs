import {
    run,
    runParsed,
} from '../exec';

interface ListUnitsOptions {
    /** Also the units loaded but inactive, and those only referenced. */
    all?: boolean;
    failed?: boolean;
    type?: string;
}

/** An unknown unit reads as inactive, with empty properties. */
export async function getUnitProperty(unit: string, property: string) {
    return (await runParsed`systemctl show --property=${property} --value ${unit}`).stdout;
}

/** A unit that is starting, reloading or failed is not active. */
export async function isUnitActive(unit: string) {
    return (await runParsed({ reject: false })`systemctl is-active ${unit}`).stdout === 'active';
}

export async function isUnitEnabled(unit: string) {
    return (await runParsed({ reject: false })`systemctl is-enabled ${unit}`).stdout === 'enabled';
}

/** The units systemd has loaded; `load` is not-found for one whose file is gone but that is still remembered, such as a failed one. */
export async function listUnits({
    all,
    failed,
    type,
}: ListUnitsOptions = {}) {
    const { stdout } = await runParsed`systemctl list-units --plain --no-legend --no-pager ${all ? ['--all'] : []} ${failed ? ['--failed'] : []} ${type ? [`--type=${type}`] : []}`;
    return stdout.split('\n').filter(Boolean).map((line) => {
        const [
            name,
            load,
            active,
            sub,
        ] = line.split(/\s+/);

        return {
            active: active!,
            load: load!,
            name: name!,
            sub: sub!,
        };
    });
}

/** Stops and masks the units; one a package does not ship on this release is skipped, as stopping a unit that does not exist fails. */
export async function maskUnits(units: readonly string[]) {
    // Without units, list-unit-files would list every one.
    if (units.length === 0) return;
    const { stdout } = await runParsed({ reject: false })`systemctl list-unit-files --no-legend ${units}`;
    const present = stdout.split('\n').map((line) => line.split(/\s+/)[0]!).filter(Boolean);
    if (present.length > 0) await run`systemctl --quiet mask --now ${present}`;
}
