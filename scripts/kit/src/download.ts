import {
    cryptoSha256,
    cryptoSha512,
} from '@kikiutils/shared/crypto-hash';
import axios from 'axios';
import type { AxiosRequestConfig } from 'axios';

interface GithubRelease {
    assets: Array<{
        browser_download_url: string;
        digest: null | string;
        name: string;
    }>;
    tag_name: string;
}

const checksumAlgorithms = {
    'SHA-256': cryptoSha256,
    'SHA-512': cryptoSha512,
};

export async function downloadGithubReleaseAsset(release: GithubRelease, name: string) {
    const asset = release.assets.find((asset) => asset.name === name);
    const checksum = /^sha256:([\da-f]{64})$/.exec(asset?.digest ?? '')?.[1];
    if (!asset || !checksum) throw new Error(`Release ${release.tag_name} has no asset ${name} with a SHA-256 digest.`);
    return await downloadVerified(asset.browser_download_url, checksum, name);
}

/** `checksum` is in lower-case hexadecimal. */
export async function downloadVerified(url: string, checksum: string, label: string, algorithm: keyof typeof checksumAlgorithms = 'SHA-256') {
    const data = new Uint8Array(await httpGet<ArrayBuffer>(url, `download ${label}`, { responseType: 'arraybuffer' }));
    const actual = checksumAlgorithms[algorithm](data);
    if (actual !== checksum) throw new Error(`${algorithm} mismatch for ${label}: expected ${checksum}, got ${actual}. Rerun; if it persists, verify the file with its publisher before updating the checksum.`);
    return data;
}

/** The release of a tag, a prerelease included, which GitHub never counts as the latest. */
export async function fetchGithubRelease(repository: string, tag: string) {
    return await requestGithubRelease(repository, `tags/${encodeURIComponent(tag)}`, `fetch the ${repository} release ${tag}`);
}

export async function fetchLatestGithubRelease(repository: string, tagPattern: RegExp) {
    const release = await requestGithubRelease(repository, 'latest', `fetch the latest ${repository} release`);
    if (!tagPattern.test(release.tag_name)) throw new Error(`Unexpected ${repository} release tag ${release.tag_name}; check the release and update the pattern.`);
    return release;
}

/** The body of a 2xx response; any other status fails naming `action`, which completes "Failed to …". */
export async function httpGet<T>(url: string, action: string, config?: AxiosRequestConfig) {
    const { data, status } = await axios.get<T>(
        url,
        {
            ...config,
            validateStatus: null,
        },
    );

    if (status < 200 || status >= 300) throw new Error(`Failed to ${action}: HTTP ${status}.`);
    return data;
}

async function requestGithubRelease(repository: string, path: string, action: string) {
    return await httpGet<GithubRelease>(
        `https://api.github.com/repos/${repository}/releases/${path}`,
        action,
        { headers: { accept: 'application/vnd.github+json' } },
    );
}
