import { Path } from '@kikiutils/shared/classes/path';
import { execa } from 'execa';

import { execaParsed } from '../exec';

export interface PasswdEntry {
    home: string;
    name: string;
    shell: string;
    uid: number;
}

/** Debian's adduser gives regular accounts UIDs 1000 to 59999. */
export function isRegularUid(uid: number) {
    return uid >= 1000 && uid < 60000;
}

/** root and the regular accounts whose shell is not nologin or false and whose home directory exists. */
export async function listLoginUsers() {
    const users: Array<{ home: Path; name: string }> = [];
    for (const {
        home,
        name,
        shell,
        uid,
    } of await listPasswdEntries()) {
        if (uid !== 0 && !isRegularUid(uid)) continue;
        if (shell.endsWith('/nologin') || shell.endsWith('/false')) continue;
        const homePath = new Path(home);
        if (await homePath.isDirectory()) {
            users.push({
                home: homePath,
                name,
            });
        }
    }

    return users;
}

/** `localOnly` leaves out the accounts a directory service provides, which userdel cannot remove. */
export async function listPasswdEntries(localOnly = false) {
    const { stdout } = await execaParsed`getent ${localOnly ? ['--service=files'] : []} passwd`;
    return stdout.split('\n').map((line): PasswdEntry => {
        const [
            name, , uid, , , home,
            shell,
        ] = line.split(':');

        return {
            home: home!,
            name: name!,
            shell: shell!,
            uid: Number(uid),
        };
    });
}

/**
 * As the user: a new file gets its ownership, and nothing in its home directory can redirect a write made as root. New files and directories are private to the user; `mode` also applies to an existing file, which keeps its own otherwise. cat reads standard input directly: execa connects it through a socket, which /dev/stdin cannot reopen.
 */
export async function writeFileAsUser(name: string, path: Path, data: string | Uint8Array, mode?: string) {
    await execa({
        input: data,
        stdio: [
            'pipe',
            'inherit',
            'inherit',
        ],
    })`runuser -u ${name} -- sh -c ${`umask 077 && mkdir -p -- "$(dirname -- "$1")" && cat >"$1"${mode ? ` && chmod ${mode} -- "$1"` : ''}`} sh ${path.value}`;
}
