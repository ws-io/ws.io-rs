import { Path } from '@kikiutils/shared/classes/path';
import { execa } from 'execa';

import { runParsed } from '../exec';

interface ListPasswdEntriesOptions {
    /** Leaves out the accounts a directory service provides, which userdel cannot remove. */
    localOnly?: boolean;
    regularOnly?: boolean;
}

export interface PasswdEntry {
    gid: number;
    home: Path;
    name: string;
    shell: string;
    uid: number;
}

export async function getGroupEntry(name: string) {
    const { failed, stdout } = await runParsed({ reject: false })`getent group ${name}`;
    if (failed) return;
    const [
        groupName, ,
        gid,
        members,
    ] = stdout.split(':');

    return {
        gid: Number(gid),
        members: members ? members.split(',') : [],
        name: groupName!,
    };
}

export async function getPasswdEntry(name: string) {
    const { failed, stdout } = await runParsed({ reject: false })`getent passwd ${name}`;
    return failed ? undefined : parsePasswdLine(stdout);
}

// The range Debian's adduser gives regular accounts.
function isRegularUid(uid: number) {
    return uid >= 1000 && uid < 60000;
}

/** root and the regular accounts whose shell is not nologin or false and whose home directory exists. */
export async function listLoginUsers() {
    const users: PasswdEntry[] = [];
    for (const entry of await listPasswdEntries()) {
        if (entry.uid !== 0 && !isRegularUid(entry.uid)) continue;
        if (entry.shell.endsWith('/nologin') || entry.shell.endsWith('/false')) continue;
        if (await entry.home.isDirectory()) users.push(entry);
    }

    return users;
}

export async function listPasswdEntries({ localOnly, regularOnly }: ListPasswdEntriesOptions = {}) {
    const { stdout } = await runParsed`getent ${localOnly ? ['--service=files'] : []} passwd`;
    const entries = stdout.split('\n').map(parsePasswdLine);
    return regularOnly ? entries.filter(({ uid }) => isRegularUid(uid)) : entries;
}

function parsePasswdLine(line: string): PasswdEntry {
    const [
        name, ,
        uid,
        gid, ,
        home,
        shell,
    ] = line.split(':');

    return {
        gid: Number(gid),
        home: new Path(home!),
        name: name!,
        shell: shell!,
        uid: Number(uid),
    };
}

/**
 * As the user: a new file gets its ownership, and nothing in its home directory can redirect a write made as root. New files and directories are private to the user; `mode` also applies to an existing file, which keeps its own otherwise. cat reads standard input directly: execa connects it through a socket, which /dev/stdin cannot reopen.
 */
export async function writeFileAsUser(name: string, path: Path, data: string | Uint8Array, mode?: number) {
    await execa({
        input: data,
        stdio: [
            'pipe',
            'inherit',
            'inherit',
        ],
    })`runuser -u ${name} -- sh -c ${`umask 077 && mkdir -p -- "$(dirname -- "$1")" && cat >"$1"${mode === undefined ? '' : ` && chmod ${mode.toString(8)} -- "$1"`}`} sh ${path.value}`;
}
