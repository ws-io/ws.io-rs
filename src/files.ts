import { lchown } from 'node:fs/promises';

import { Path } from '@kikiutils/shared/classes/path';

import { run } from './exec';

/**
 * Records the files as they are now, content or link target, mode and owner, or that they are missing, and returns a function that puts every one of them back: a missing one is removed again. For changes that can still be rejected afterwards, such as a configuration a test refuses.
 */
export async function backupFiles(paths: Iterable<Path>) {
    const saved = await Array.fromAsync(
        paths,
        async (path) => {
            const stat = await path.lstat({ throwIfNoEntry: false });
            return {
                data: stat?.isFile() ? await path.readFile() : undefined,
                link: stat?.isSymbolicLink() ? await path.readlink() : undefined,
                path,
                stat,
            };
        },
    );

    return async () => {
        for (const {
            data,
            link,
            path,
            stat,
        } of saved) {
            if (link !== undefined && stat) {
                await path.replaceSymlink(link);
                await lchown(path.value, stat.uid, stat.gid);
            } else if (data && stat) {
                await path.replaceFile(
                    data,
                    {
                        gid: stat.gid,
                        mode: stat.mode & 0o7777,
                        uid: stat.uid,
                    },
                );
            } else {
                await path.rm({ force: true });
            }
        }
    };
}

/** Extracts a tar archive, compressed or not, into the directory. Owners are not taken from the archive: as root, tar would otherwise give the files the IDs of whoever packed them. */
export async function extractTar(archive: Uint8Array, filename: string, dir: Path) {
    // From a file: tar recognizes the compression only on a file, not on standard input. Kept in the directory, whose file system has room for what it unpacks, unlike a /tmp in memory; removed before the caller sees the tree.
    await using archiveDir = await Path.mkdtempDisposable(dir.join('.archive-'));
    const archivePath = archiveDir.join(filename);
    await archivePath.writeFile(archive);
    await run`tar --extract --file ${archivePath.value} --directory ${dir.value} --no-same-owner`;
}

/**
 * Replaces the directory with the tree an archive holds, not unpacked over it: files a release dropped would stay. `prepare` gets the extraction directory, checks or adjusts it, and returns the tree to install; by default the whole extraction.
 */
export async function replaceDirectoryFromArchive(dir: Path, archive: Uint8Array, filename: string, prepare?: (extractedDir: Path) => Promise<Path>) {
    // Next to the directory, so the swap is a rename on one file system.
    await using stagingDir = await Path.mkdtempDisposable(`${dir.value}.tmp-`);
    await extractTar(archive, filename, stagingDir);
    const tree = await prepare?.(stagingDir) ?? stagingDir;
    // Checked before the installed tree goes.
    if (!await tree.isDirectory()) throw new Error(`${filename} has no ${stagingDir.relative(tree).value} directory; ${dir.value} is left as it was.`);
    await dir.remove();
    await tree.rename(dir);
}

/**
 * Applies `transform` to a text file and writes the result back, keeping the file's mode and, as root, its owner; an unchanged text is not written. Returns whether it changed.
 */
export async function updateTextFile(path: Path, transform: (text: string) => string) {
    const text = await path.readFile('utf8');
    const next = transform(text);
    // Compared as text first: replaceFile rewrites a symbolic link even when its target holds the same bytes, and a file that is not valid UTF-8 would lose its undecodable bytes.
    return next !== text && await path.replaceFile(next);
}
