import { setTimeout as sleep } from 'node:timers/promises';

import { Path } from '@kikiutils/shared/classes/path';

import { downloadVerified } from '../download';
import {
    execaParsed,
    run,
} from '../exec';
import { logger } from '../logger';

const keyringsDir = new Path('/etc/apt/keyrings');
const sourcesDir = new Path('/etc/apt/sources.list.d');

export interface AptRepository {
    architecture: string;
    components: string;
    keyChecksum: string;
    keyUrl: string;
    name: string;
    suite: string;
    uri: string;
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
            `Architectures: ${repository.architecture}`,
            `Signed-By: ${keyPath.value}`,
            '',
        ].join('\n'),
        0o644,
    );
}

/** Undoes configureAptRepository. */
export async function removeAptRepository(name: string) {
    await sourcesDir.join(`${name}.sources`).rm({ force: true });
    await keyringsDir.join(`${name}.asc`).rm({ force: true });
}

/** The installed ones of `names` that apt can purge without taking along a package outside `names`. A metapackage depending on one would go with it: ubuntu-minimal, which do-release-upgrade requires, or one that brings in what a release adds to its set. */
export async function selectPurgeable(names: readonly string[], installed: ReadonlySet<string>) {
    const purgeable: string[] = [];
    for (const name of names.filter((name) => installed.has(name))) {
        const { stdout } = await execaParsed`apt-get -s purge ${name}`;
        const dependents = [...stdout.matchAll(/^Purg (\S+)/gm)].map((match) => match[1]!).filter((purged) => !names.includes(purged));
        if (dependents.length === 0) purgeable.push(name);
        else logger.warn(`${name} is kept: removing it would also remove ${dependents.join(', ')}.`);
    }

    return purgeable;
}

/** A failed source fails here; otherwise the next install would silently use stale or distribution packages. */
export async function updateAptIndex() {
    // The distribution's timers run apt too, soon after a first boot among other times, and apt fails on a held lock instead of waiting: apt-daily.service holds the index lock, apt-daily-upgrade.service the dpkg lock the install that follows needs. A oneshot unit is `activating` for as long as it runs.
    while ((await execaParsed({ reject: false })`systemctl is-active apt-daily.service apt-daily-upgrade.service`).stdout.split('\n').includes('activating')) await sleep(2000);
    // eslint-disable-next-line scripts-kit/restricted-syntax -- This is the wrapper the rule points to.
    await run`apt-get update --error-on=any`;
}
