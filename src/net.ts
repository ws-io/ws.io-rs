import { once } from 'node:events';
// eslint-disable-next-line scripts-kit/restricted-syntax -- This is the wrapper the rule points to.
import { createConnection } from 'node:net';

/** Whether something accepts TCP connections on the port within `timeoutMs`. `family` limits a host name to IPv4 or IPv6, for a service that uses only one. */
export async function canConnect(host: string, port: number, timeoutMs: number, family?: 4 | 6) {
    const socket = createConnection({
        family,
        host,
        port,
    });

    try {
        await once(socket, 'connect', { signal: AbortSignal.timeout(timeoutMs) });
        return true;
    } catch {
        return false;
    } finally {
        socket.destroy();
    }
}
