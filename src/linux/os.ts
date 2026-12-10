import { Path } from '@kikiutils/shared/classes/path';
import { arrayIncludes } from 'ts-extras';

import {
    run,
    runParsed,
} from '../exec';

// The releases RULES.md supports.
const supportedReleases = [
    'debian:12',
    'debian:13',
    'ubuntu:24.04',
    'ubuntu:26.04',
    'ubuntu:26.10',
] as const;

/** Loads a sysctl.d file now; it also applies at every boot from where it is. `--strict` fails on a setting this kernel does not have instead of skipping it. */
export async function applySysctl(path: Path) {
    await run`/usr/lib/systemd/systemd-sysctl --strict ${path.value}`;
}

/** The machine's architecture as Node names it, or as Debian and Go do. */
export function getArch(naming: 'debian'): 'amd64' | 'arm64';
export function getArch(naming: 'node'): 'arm64' | 'x64';
export function getArch(naming: 'debian' | 'node'): 'amd64' | 'arm64' | 'x64';
export function getArch(naming: 'debian' | 'node') {
    if (process.platform !== 'linux') throw new Error(`Only Linux is supported, not ${process.platform}.`);
    if (process.arch !== 'arm64' && process.arch !== 'x64') throw new Error(`Unsupported architecture: ${process.arch}.`);
    if (naming === 'node') return process.arch;
    return process.arch === 'x64' ? 'amd64' : 'arm64';
}

/** A container shares its host's kernel, so the host decides its swap, sysctl settings and the like. */
export async function isContainer() {
    return (await runParsed({ reject: false })`systemd-detect-virt --container --quiet`).exitCode === 0;
}

/** Proxmox VE keeps its cluster file system here. */
export async function isProxmox() {
    return await new Path('/etc/pve').exists();
}

/** Its rules filter the same traffic as UFW's, so only one of the two should be enabled. */
export async function isProxmoxFirewallEnabled() {
    return await isProxmox() && (await runParsed({ reject: false })`pve-firewall status`).stdout.startsWith('Status: enabled');
}

export async function readSupportedOsRelease() {
    const fields = new Map<string, string>();
    for (const line of (await new Path('/etc/os-release').readFile('utf8')).split('\n')) {
        const match = /^([A-Z_]+)=(.*)$/.exec(line);
        if (match) fields.set(match[1]!, match[2]!.replace(/^(["'])(.*)\1$/, '$2'));
    }

    const id = fields.get('ID') ?? '';
    const release = `${id}:${fields.get('VERSION_ID') ?? ''}`;
    if (!arrayIncludes(supportedReleases, release)) throw new Error(`Unsupported operating system release: ${fields.get('PRETTY_NAME') ?? release}.`);
    return {
        id,
        release,
        versionCodename: fields.get('VERSION_CODENAME') ?? '',
    };
}
