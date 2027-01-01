import { withTokenRefreshLock } from '../auth/refresh-lock.js';
import { PROTOCOL_VERSION } from '../protocol/version.js';
import { buildNodeApiUrl } from '../transport/http.js';
import { createNodeScope, type NodeScope } from './node-scope.js';

export interface AuthorizedWorkspace {
  readonly workspaceId: string;
  readonly name: string;
}

export type NodeConnectionState =
  | { status: 'unpaired' | 'pairing' | 'connecting' | 'offline' | 'revoked' }
  | { status: 'pair-failed'; reason: 'invalid' | 'storage' | 'network' }
  | { status: 'online'; deviceId: string; workspaces: AuthorizedWorkspace[] };

interface Access {
  deviceId: string;
  token: string;
  expiresAt: number;
}

interface RememberedDevice {
  deviceId: string;
  refreshToken?: string;
}

const RENEW_EARLY_MS = 60_000;

type DeviceStorage = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;

class RequestFailure extends Error {
  constructor(readonly status: number) {
    super(`HTTP ${status}`);
  }
}

function field(data: unknown, name: string): string {
  const value = (data as Record<string, unknown> | null)?.[name];
  if (typeof value !== 'string' || !value) throw new Error(`Invalid ${name}`);
  return value;
}

async function request(url: string, body?: object, access?: Access) {
  const headers = new Headers();
  if (access) headers.set('Authorization', `Bearer ${access.token}`);
  if (body) headers.set('Content-Type', 'application/json');
  const response = await fetch(url, {
    headers,
    ...(body && { method: 'POST', body: JSON.stringify(body) }),
    cache: 'no-store',
    credentials: 'same-origin',
    redirect: 'error',
    signal: AbortSignal.timeout(10_000),
  });
  if (!response.ok) throw new RequestFailure(response.status);
  const data: unknown = await response.json();
  if (!data || typeof data !== 'object') throw new Error('Invalid node response');
  return data as Record<string, unknown>;
}

export async function discoverNode(origin: string): Promise<NodeScope> {
  const url = new URL(origin);
  const data = await request(`${url.origin}/api/${PROTOCOL_VERSION}/node`);
  return createNodeScope({
    baseUrl: url.origin,
    nodeId: field(data, 'node_id'),
    displayName: url.host,
  });
}

export class NodeConnection {
  private readonly key: string;
  private readonly channel: BroadcastChannel | undefined;
  private readonly useCookie: boolean;
  private access: Access | undefined;
  private socket: WebSocket | undefined;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private retryMs = 1_000;
  private refreshing = false;
  private closed = false;

  constructor(
    private readonly scope: NodeScope,
    private readonly storage: DeviceStorage,
    private readonly update: (state: NodeConnectionState) => void
  ) {
    const { nodeId, baseUrl } = scope.endpoint;
    this.key = `auriga:device:${nodeId}`;
    this.useCookie = new URL(baseUrl).protocol === 'https:' && globalThis.location?.origin === baseUrl;
    if (typeof BroadcastChannel !== 'undefined') {
      this.channel = new BroadcastChannel(scope.authBroadcastChannel);
      this.channel.onmessage = ({ data }) => {
        if (!data || typeof data.deviceId !== 'string' || data.deviceId !== this.device()?.deviceId) return;
        if (data.type === 'request') {
          const access = this.current(data.deviceId);
          if (access) this.channel?.postMessage({ type: 'refreshed', ...access });
          else if (this.refreshing) this.channel?.postMessage({ type: 'refreshing', deviceId: data.deviceId });
        } else if (data.type === 'refreshed' && typeof data.token === 'string' &&
            Number.isSafeInteger(data.expiresAt) && data.expiresAt >= (this.access?.expiresAt ?? 0)) {
          this.access = { deviceId: data.deviceId, token: data.token, expiresAt: data.expiresAt };
        }
      };
    }
  }

  private current(deviceId: string): Access | undefined {
    if (this.access?.deviceId === deviceId &&
        this.access.expiresAt * 1000 > Date.now() + RENEW_EARLY_MS) return this.access;
    return undefined;
  }

  private async askPeers(deviceId: string) {
    const channel = this.channel;
    if (!channel || this.current(deviceId)) return;
    await new Promise<void>((resolve) => {
      const done = () => {
        clearTimeout(timer);
        channel.removeEventListener('message', receive);
        resolve();
      };
      let waiting = false;
      const receive = ({ data }: MessageEvent) => {
        if (data?.deviceId !== deviceId) return;
        if (this.current(deviceId) || data.type === 'failed') return done();
        if (data.type === 'refreshing' && !waiting) {
          waiting = true;
          clearTimeout(timer);
          timer = setTimeout(done, 2_000);
        }
      };
      let timer = setTimeout(done, 80);
      channel.addEventListener('message', receive);
      channel.postMessage({ type: 'request', deviceId });
    });
  }

  private device(): RememberedDevice | undefined {
    const raw = this.storage.getItem(this.key);
    if (!raw) return;
    try {
      const data: unknown = JSON.parse(raw);
      const deviceId = field(data, 'deviceId');
      return this.useCookie ? { deviceId } : { deviceId, refreshToken: field(data, 'refreshToken') };
    } catch {
      return;
    }
  }

  private url(path: string) {
    return buildNodeApiUrl(this.scope.endpoint, path);
  }

  private remember(data: Record<string, unknown>, previous?: RememberedDevice): Access {
    const deviceId = field(data, 'device_id');
    if (data.node_id !== this.scope.endpoint.nodeId || typeof data.expires_at !== 'number' ||
        !Number.isSafeInteger(data.expires_at) || (previous && previous.deviceId !== deviceId)) {
      throw new Error('Unexpected node credentials');
    }
    const token = field(data, 'access_token');
    const device = this.useCookie ? { deviceId } : { deviceId, refreshToken: field(data, 'refresh_token') };
    const latest = this.device();
    if (previous && latest?.deviceId !== deviceId) throw new RequestFailure(401);
    if (!previous || previous.refreshToken === latest?.refreshToken) {
      this.storage.setItem(this.key, JSON.stringify(device));
    }
    this.access = { deviceId, token, expiresAt: data.expires_at };
    return this.access;
  }

  async pair(code: string, deviceName: string) {
    if (this.closed) return;
    this.update({ status: 'pairing' });
    try {
      const data = await request(this.url('auth/pair'), { code, device_name: deviceName });
      if (this.closed) return;
      this.remember(data);
    } catch (error) {
      if (this.closed) return;
      const reason = error instanceof RequestFailure && error.status < 500 ? 'invalid'
        : error instanceof DOMException && error.name === 'QuotaExceededError' ? 'storage' : 'network';
      this.update({ status: 'pair-failed', reason });
      return;
    }
    await this.connect();
  }

  private async refresh(expectedDeviceId: string): Promise<Access> {
    const { value } = await withTokenRefreshLock(this.scope.endpoint.nodeId, async () => {
      await this.askPeers(expectedDeviceId);
      if (this.closed) throw new Error('Connection closed');
      const device = this.device();
      if (!device || device.deviceId !== expectedDeviceId) throw new RequestFailure(401);
      const { deviceId, refreshToken } = device;
      const current = this.current(deviceId);
      if (current) return current;
      this.refreshing = true;
      this.channel?.postMessage({ type: 'refreshing', deviceId });
      try {
        const data = await request(this.url('auth/refresh'), { refresh_token: refreshToken });
        const access = this.remember(data, device);
        if (!this.closed) this.channel?.postMessage({ type: 'refreshed', ...access });
        return access;
      } catch (error) {
        if (!this.closed) this.channel?.postMessage({ type: 'failed', deviceId });
        throw error;
      } finally {
        this.refreshing = false;
      }
    });
    return value;
  }

  private invalidate(deviceId: string) {
    if (this.device()?.deviceId === deviceId) this.storage.removeItem(this.key);
    this.access = undefined;
    this.update({ status: 'revoked' });
  }

  private async authorize(deviceId: string) {
    try {
      return await this.refresh(deviceId);
    } catch (error) {
      if (!this.closed && error instanceof RequestFailure && [401, 403].includes(error.status)) {
        this.invalidate(deviceId);
        return;
      }
      throw error;
    }
  }

  async connect() {
    if (this.closed) return;
    const device = this.device();
    if (!device) {
      this.update({ status: 'unpaired' });
      return;
    }
    this.update({ status: 'connecting' });
    try {
      const access = await this.authorize(device.deviceId);
      if (!access || this.closed) return;
      const [list, grant] = await Promise.all([
        request(this.url('workspaces'), undefined, access),
        request(this.url('auth/ws-ticket'), { node_id: this.scope.endpoint.nodeId }, access),
      ]);
      if (this.closed) return;
      if (!Array.isArray(list.workspaces)) throw new Error('Invalid workspaces');
      const workspaces = list.workspaces.map((item: unknown) => ({
        workspaceId: field(item, 'workspace_id'),
        name: field(item, 'name'),
      }));
      const url = new URL(this.url('events/ws'));
      url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
      url.searchParams.set('ticket', field(grant, 'ticket'));
      this.observe(new WebSocket(url), access, workspaces);
    } catch (error) {
      if (error instanceof RequestFailure && error.status === 401) this.access = undefined;
      this.retry();
    }
  }

  private observe(socket: WebSocket, access: Access, workspaces: AuthorizedWorkspace[]) {
    this.socket = socket;
    this.timer = setTimeout(() => socket.close(), 10_000);
    const { deviceId } = access;
    socket.onmessage = ({ data }) => {
      if (this.socket !== socket) return;
      try {
        const message = JSON.parse(data);
        if (message.type === 'ready' && message.device_id === deviceId) {
          this.retryMs = 1_000;
          this.scheduleRenewal(socket, access);
          this.update({ status: 'online', deviceId, workspaces });
        } else if (message.type === 'auth.renewed' && Number.isSafeInteger(message.expires_at)) {
          this.scheduleRenewal(socket, { ...access, expiresAt: message.expires_at });
        } else {
          socket.close();
        }
      } catch {
        socket.close();
      }
    };
    socket.onclose = ({ code }) => {
      if (this.socket !== socket) return;
      this.dropSocket();
      if (code === 4003) return this.invalidate(deviceId);
      if (code === 4001) this.access = undefined;
      this.retry();
    };
  }

  private scheduleRenewal(socket: WebSocket, access: Access) {
    clearTimeout(this.timer);
    this.timer = setTimeout(async () => {
      try {
        const refreshed = await this.authorize(access.deviceId);
        if (this.socket !== socket) return;
        if (!refreshed) return this.dropSocket();
        socket.send(JSON.stringify({ type: 'auth.renew', access_token: refreshed.token }));
        this.timer = setTimeout(() => socket.close(), 10_000);
      } catch {
        socket.close();
      }
    }, Math.max(1_000, access.expiresAt * 1000 - Date.now() - RENEW_EARLY_MS));
  }

  private dropSocket() {
    clearTimeout(this.timer);
    const socket = this.socket;
    this.socket = undefined;
    socket?.close();
  }

  private retry() {
    if (this.closed) return;
    this.update({ status: 'offline' });
    this.timer = setTimeout(() => this.connect(), this.retryMs);
    this.retryMs = Math.min(30_000, 2 * this.retryMs);
  }

  close() {
    this.closed = true;
    this.dropSocket();
    this.channel?.close();
    this.access = undefined;
  }
}
