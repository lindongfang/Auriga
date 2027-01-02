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

type DeviceStorage = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'> & {
  /** Refresh an asynchronous credential store after another desktop window rotated the token. */
  sync?(): Promise<void>;
};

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

function deviceNamespace(scope: NodeScope) {
  const { nodeId, baseUrl } = scope.endpoint;
  const origin = new URL(baseUrl).origin;
  return globalThis.location?.origin === origin ? nodeId : origin + '/' + nodeId;
}

export function deviceStorageKey(scope: NodeScope) {
  return 'auriga:device:' + deviceNamespace(scope);
}

function cursorOf(value: unknown) {
  const nodeBootId = field(value, 'node_boot_id');
  const nodeSequence = (value as Record<string, unknown>).node_sequence;
  if (typeof nodeSequence !== 'number' || !Number.isSafeInteger(nodeSequence) || nodeSequence < 0) {
    throw new Error('Invalid event sequence');
  }
  return { nodeBootId, nodeSequence };
}

type Listener = (data: Record<string, unknown>, cursor: NodeScope['cursor']) => void;

export class NodeConnection {
  private readonly listeners = new Set<Listener>();
  private readonly replayWaiters = new Set<() => void>();
  private delivered: NodeScope['cursor'] = null;
  private viewing: string | null = null;

  viewSession(id: string | null) {
    if (this.viewing === id) return;
    this.viewing = id;
    if (this.socket?.readyState === 1 && this.stream === 'subscribed') {
      this.socket.send(JSON.stringify({ type: 'events.view', session_id: id }));
    }
  }
  private stream: 'pending' | 'ready' | 'subscribed' = 'pending';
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
    const { baseUrl } = scope.endpoint;
    this.key = deviceStorageKey(scope);
    this.useCookie = new URL(baseUrl).protocol === 'https:' && globalThis.location?.origin === baseUrl;
    if (typeof BroadcastChannel !== 'undefined') {
      this.channel = new BroadcastChannel('auriga:auth:' + deviceNamespace(scope));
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

  subscribe(listener: Listener): () => void {
    this.listeners.add(listener);
    this.startSubscription();
    return () => this.listeners.delete(listener);
  }

  private startSubscription() {
    if (this.stream !== 'ready' || !this.listeners.size || !this.socket) return;
    const last = this.scope.cursor;
    this.stream = 'subscribed';
    this.socket.send(JSON.stringify({ type: 'events.subscribe', cursor: last && {
      node_boot_id: last.nodeBootId, node_sequence: last.nodeSequence,
    } }));
    if (this.viewing) this.socket.send(JSON.stringify({ type: 'events.view', session_id: this.viewing }));
  }

  async api(path: string, body?: object): Promise<Record<string, unknown>> {
    const access = this.access;
    if (this.closed || !access) throw new RequestFailure(401);
    const result = await request(this.url(path), body, access);
    if (this.closed || this.access?.deviceId !== access.deviceId) throw new Error('Connection closed');
    return result;
  }

  private emit(data: Record<string, unknown>, cursor: NodeScope['cursor'] = null) {
    for (const listener of this.listeners) listener(data, cursor);
  }

  async waitForSnapshot(cursor: unknown) {
    const target = cursorOf(cursor);
    const socket = this.socket;
    while (socket && socket === this.socket) {
      const seen = this.delivered;
      if (seen && seen.nodeBootId !== target.nodeBootId) throw new Error('节点已重启。');
      if (seen && seen.nodeSequence >= target.nodeSequence) return target;
      await new Promise<void>((resolve) => this.replayWaiters.add(resolve));
    }
    throw new Error('节点已断开。');
  }

  private advance(cursor: NodeScope['cursor']) {
    this.delivered = cursor;
    for (const resume of this.replayWaiters) resume();
    this.replayWaiters.clear();
  }

  private events(message: Record<string, unknown>) {
    const end = cursorOf(message.cursor);
    const previous = this.scope.cursor;
    if (message.type === 'RESET_REQUIRED') {
      this.scope.cursor = end;
      this.emit({ type: 'reset', reason: message.reason });
      return;
    }
    if (!previous || end.nodeBootId !== previous.nodeBootId || !Array.isArray(message.events)) {
      throw new Error('Invalid event batch');
    }
    const gap = message.history_required === true;
    let sequence = previous.nodeSequence;
    for (const event of message.events) {
      const cursor = cursorOf(event.cursor);
      if (cursor.nodeBootId !== end.nodeBootId || cursor.nodeSequence > end.nodeSequence) {
        throw new Error('Invalid event cursor');
      }
      if (cursor.nodeSequence <= sequence) continue;
      if (!gap && cursor.nodeSequence !== sequence + 1) throw new Error('Event missing');
      field(event.data, 'type');
      this.emit(event.data, cursor);
      this.scope.cursor = cursor;
      sequence = cursor.nodeSequence;
    }
    if (!gap && sequence < end.nodeSequence) throw new Error('Incomplete event batch');
    if (end.nodeSequence > sequence) this.scope.cursor = end;
    if (gap) this.emit({ type: 'reset', reason: 'history_required' });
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
      await this.storage.sync?.();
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
    const { value } = await withTokenRefreshLock(deviceNamespace(this.scope), async () => {
      await this.askPeers(expectedDeviceId);
      await this.storage.sync?.();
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
        await this.storage.sync?.();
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

  private async invalidate(deviceId: string) {
    this.access = undefined;
    this.scope.cursor = null;
    try {
      await this.storage.sync?.();
      if (this.device()?.deviceId === deviceId) {
        this.storage.removeItem(this.key);
        await this.storage.sync?.();
      }
    } catch {
      // If the OS store cannot be read, leave any newer device binding alone.
    }
    if (!this.closed) this.update({ status: 'revoked' });
  }

  private async authorize(deviceId: string) {
    try {
      return await this.refresh(deviceId);
    } catch (error) {
      if (!this.closed && error instanceof RequestFailure && [401, 403].includes(error.status)) {
        await this.invalidate(deviceId);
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
          this.stream = 'ready';
          this.startSubscription();
          this.update({ status: 'online', deviceId, workspaces });
        } else if (message.type === 'events' || message.type === 'RESET_REQUIRED') {
          this.events(message);
          this.advance(this.scope.cursor);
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
    this.stream = 'pending';
    this.socket = undefined;
    this.advance(null);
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
    this.listeners.clear();
    this.access = undefined;
  }
}
