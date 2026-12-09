import { execa } from 'execa';

import { execaParsed } from '../exec';

export async function isPackageInstalled(name: string) {
    const { stdout } = await execaParsed({ reject: false })`dpkg-query --status ${name}`;
    return /^Status: \S+ ok installed$/m.test(stdout);
}

export async function isPackageOwnedPath(path: string) {
    return (await execa({ reject: false })`dpkg-query --search ${path}`).exitCode === 0;
}

export async function listInstalledPackages() {
    // The installed state, not the selection: a held package is selected as "hold" but still installed. Only installed counts, as callers take membership to mean ready to use. binary:Package keeps the architecture suffix of multiarch packages, as dpkg --get-selections does.
    const { stdout } = await execaParsed`dpkg-query --show --showformat ${`\${binary:Package}\t\${db:Status-Status}\n`}`;
    return new Set(stdout.split('\n').filter((line) => line.endsWith('\tinstalled')).map((line) => line.split('\t')[0]!));
}
