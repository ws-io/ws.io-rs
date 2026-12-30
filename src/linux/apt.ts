import { Path } from '@kikiutils/shared/classes/path';
import { execa } from 'execa';

import { downloadVerified } from '../download';
import {
    run,
    runParsed,
} from '../exec';
import { logger } from '../logger';
import { waitUntil } from '../wait';

import { getArch } from './os';

const keyringsDir = new Path('/etc/apt/keyrings');
const preferencesDir = new Path('/etc/apt/preferences.d');
const sourcesDir = new Path('/etc/apt/sources.list.d');

export interface AptRepository {
    /** The host's by default. */
    architecture?: string;
    components: string;
    keyChecksum: string;
    keyUrl: string;
    name: string;
    /** Prefers the repository's versions of these packages, given as in a Package: line, over the distribution's even when they are lower. */
    pin?: { packages: string; priority: number };
    suite: string;
    uri: string;
}

interface InstallPackagesOptions {
    /** Recommended packages are left out unless asked for: they pull in what the host does not need. */
    recommends?: boolean;
    reinstall?: boolean | undefined;
}

interface PurgeOptions {
    /** Also the dependencies nothing else needs any more, and whatever was unused already. */
    autoremove?: boolean;
}

class InstalledPackages extends Set<string> {
    readonly #nativeSuffix: string;

    constructor(names: Iterable<string>, nativeArch: string) {
        super(names);
        this.#nativeSuffix = `:${nativeArch}`;
    }

    override has(name: string) {
        return super.has(name.endsWith(this.#nativeSuffix) ? name.slice(0, -this.#nativeSuffix.length) : name);
    }
}

export async function configureAptRepository(repository: AptRepository) {
    const key = await downloadVerified(repository.keyUrl, repository.keyChecksum, `the ${repository.name} key`);

    const keyPath = keyringsDir.join(`${repository.name}.asc`);
    await keyPath.parent.makeDirectory(0o755);
    await keyPath.replaceFile(key, 0o644);
    // Vendor setup scripts leave a one-line .list, which would duplicate the source.
    await sourcesDir.join(`${repository.name}.list`).rm({ force: true });
    await sourcesDir.join(`${repository.name}.sources`).replaceFile(
        [
            'Types: deb',
            `URIs: ${repository.uri}`,
            `Suites: ${repository.suite}`,
            `Components: ${repository.components}`,
            `Architectures: ${repository.architecture ?? getArch('debian')}`,
            `Signed-By: ${keyPath.value}`,
            '',
        ].join('\n'),
        0o644,
    );

    // Only written, never removed here: without a pin, a preferences file of that name is the administrator's.
    if (repository.pin) {
        await preferencesDir.join(repository.name).replaceFile(`Package: ${repository.pin.packages}\nPin: origin ${new URL(repository.uri).hostname}\nPin-Priority: ${repository.pin.priority}\n`, 0o644);
    }
}

export async function getPackageVersion(name: string) {
    return (await runParsed`dpkg-query --show --showformat ${`\${Version}`} ${name}`).stdout;
}

/** Whether a configured source offers the package; the index must be current. */
export async function hasAptCandidate(name: string) {
    const { stdout } = await runParsed`apt-cache policy ${name}`;
    // An installed version counts as the candidate even when no source offers it any more, listed only under /var/lib/dpkg/status. Source lines are indented deeper than version lines.
    return /Candidate: \d/.test(stdout) && /^ {6,}-?\d+ (?!\/var\/lib\/dpkg\/status$)/m.test(stdout);
}

/** Installs those of `names` that are not, updating the index first only then; returns them. */
export async function installMissingPackages(names: readonly string[], options?: Pick<InstallPackagesOptions, 'recommends'>) {
    const installed = await listInstalledPackages();
    const missing = names.filter((name) => !installed.has(name));
    if (missing.length > 0) {
        logger.info(`Installing ${missing.join(', ')}...`);
        await updateAptIndex();
        await installPackages(missing, options);
    }

    return missing;
}

/** The index must be current; batching the installs behind one updateAptIndex saves a refresh each. */
export async function installPackages(names: readonly string[], { recommends, reinstall }: InstallPackagesOptions = {}) {
    // eslint-disable-next-line scripts-kit/restricted-syntax -- This is the wrapper the rule points to.
    await run`apt-get install -y ${recommends ? [] : ['--no-install-recommends']} ${reinstall ? ['--reinstall'] : []} ${names}`;
}

export async function isPackageInstalled(name: string) {
    return (await listInstalledPackages()).has(name);
}

export async function isPackageOwnedPath(path: Path) {
    return (await runParsed({ reject: false })`dpkg-query --search ${path.value}`).exitCode === 0;
}

/**
 * The installed state, not the selection: a held package is selected as "hold" but still installed. By default only installed counts, as callers take membership to mean ready to use; `includePartial` adds the packages an interrupted installation left unpacked or half-configured, which still have files to purge.
 * Named as apt takes them, so the names can be looked up and passed on alike: bare for the native architecture and arch-independent packages, with the suffix for another architecture, as libc6:i386. A native name with its suffix, as libc6:amd64, is found too.
 */
export async function listInstalledPackages({ includePartial = false } = {}) {
    const [{ stdout: nativeArch }, { stdout }] = await Promise.all([
        runParsed`dpkg --print-architecture`,
        runParsed`dpkg-query --show --showformat ${`\${Package}\t\${Architecture}\t\${db:Status-Status}\n`}`,
    ]);

    const names = new Set<string>();
    for (const line of stdout.split('\n')) {
        const [
            name,
            arch,
            status,
        ] = line.split('\t');

        if (includePartial ? status === 'config-files' || status === 'not-installed' : status !== 'installed') continue;
        names.add(arch === nativeArch || arch === 'all' ? name! : `${name}:${arch}`);
    }

    return new InstalledPackages(names, nativeArch);
}

/** Purges the packages and their configuration. Their units are stopped first: a timer left running, such as sysstat's on Ubuntu 24.04, fails once its service is gone and stays failed until the next boot. */
export async function purgePackages(names: readonly string[], { autoremove }: PurgeOptions = {}) {
    const { stdout: files } = await runParsed`dpkg-query --listfiles ${names}`;
    const units = files.split('\n').map((file) => /\/systemd\/system\/([^/@]+\.(?:path|service|socket|timer))$/.exec(file)?.[1]).filter((unit) => unit !== undefined);
    if (units.length > 0) await run`systemctl stop ${units}`;
    // eslint-disable-next-line scripts-kit/restricted-syntax -- This is the wrapper the rule points to.
    await run`apt-get purge -y ${autoremove ? ['--autoremove'] : []} ${names}`;
}

/** Undoes configureAptRepository. */
export async function removeAptRepository(name: string) {
    await sourcesDir.join(`${name}.sources`).rm({ force: true });
    await keyringsDir.join(`${name}.asc`).rm({ force: true });
    await preferencesDir.join(name).rm({ force: true });
}

/** The installed ones of `names` that apt can purge without taking along a package outside `names` or installing one in its place. A metapackage depending on one would go with it: ubuntu-minimal, which do-release-upgrade requires, or one that brings in what a release adds to its set. An alternative dependency would be swapped: apport, kept by ubuntu-cloud-minimal, takes systemd-coredump for apport-core-dump-handler. */
export async function selectPurgeable(names: readonly string[]) {
    const installed = await listInstalledPackages();
    const purgeable: string[] = [];
    const swapped: Array<{ name: string; replacements: string[] }> = [];
    // With the ones already chosen: alternatives such as two providers of what a kept package needs can each go alone, but not both.
    for (const name of names.filter((name) => installed.has(name))) {
        const plan = await simulatePurgePlan([
            ...purgeable,
            name,
        ]);

        const dependents = plan.purged.filter((purged) => !names.includes(purged));
        if (dependents.length > 0) logger.warn(`${name} is kept: removing it would also remove ${dependents.join(', ')}.`);
        else if (plan.installed.length > 0) {
            swapped.push({
                name,
                replacements: plan.installed,
            });
        } else purgeable.push(name);
    }

    // Retried once the rest are chosen: purged together with the package that depends on it, as apport-core-dump-handler with apport, nothing takes its place.
    for (const { name, replacements } of swapped) {
        const plan = await simulatePurgePlan([
            ...purgeable,
            name,
        ]);

        if (plan.installed.length === 0 && plan.purged.every((purged) => names.includes(purged))) purgeable.push(name);
        else logger.warn(`${name} is kept: removing it would install ${replacements.join(', ')} in its place.`);
    }

    return purgeable;
}

/** Answers for the questions a package asks while installing, one "<package> <question> <type> <value>" per line, so it does not take its defaults. */
export async function setDebconfSelections(selections: string) {
    // Not run: its standard input is closed.
    await execa({ input: selections })`debconf-set-selections`;
}

/** What purgePackages with the same options would purge. */
export async function simulatePurge(names: readonly string[], options: PurgeOptions = {}) {
    return (await simulatePurgePlan(names, options)).purged;
}

async function simulatePurgePlan(names: readonly string[], { autoremove }: PurgeOptions = {}) {
    // eslint-disable-next-line scripts-kit/restricted-syntax -- This is the wrapper the rule points to.
    const { stdout } = await runParsed`apt-get -s purge ${autoremove ? ['--autoremove'] : []} ${names}`;
    return {
        installed: [...stdout.matchAll(/^Inst (\S+)/gm)].map((match) => match[1]!),
        purged: [...stdout.matchAll(/^Purg (\S+)/gm)].map((match) => match[1]!),
    };
}

/** A failed source fails here; otherwise the next install would silently use stale or distribution packages. */
export async function updateAptIndex() {
    // The distribution's timers run apt too, soon after a first boot among other times, and apt fails on a held lock instead of waiting: apt-daily.service holds the index lock, apt-daily-upgrade.service the dpkg lock the install that follows needs. A oneshot unit is activating for as long as it runs.
    // Without a running systemd, as in a chroot, the check fails and there are no timers to wait for.
    await waitUntil(async () => !(await runParsed({ reject: false })`systemctl is-active apt-daily.service apt-daily-upgrade.service`).stdout.split('\n').includes('activating'), { intervalMs: 2000 });

    // eslint-disable-next-line scripts-kit/restricted-syntax -- This is the wrapper the rule points to.
    await run`apt-get update --error-on=any`;
}
