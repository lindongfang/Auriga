import type { NodeConnection } from '@auriga/client';
import { commandKey } from './direct.js';

export class Commands {
  private readonly pending = new Map<string, { input: string; request: Record<string, unknown> }>();

  constructor(private readonly connection: Pick<NodeConnection, 'api'>) {}

  async send(path: string, body: Record<string, unknown>) {
    const slot = path === 'turns' ? path + '/' + body.session_id : path;
    const input = JSON.stringify(path === 'turns' ? { ...body, lease_epoch: undefined } : body);
    const prior = this.pending.get(slot);
    const request = prior?.input === input ? prior.request : { ...body, idempotency_key: commandKey() };
    this.pending.set(slot, { input, request });
    const clear = () => {
      if (this.pending.get(slot)?.request === request) this.pending.delete(slot);
    };
    try {
      const result = await this.connection.api(path, request);
      clear();
      return result;
    } catch (error) {
      if (error instanceof Error && 'status' in error && (error.status === 502 || error.status === 409)) clear();
      throw error;
    }
  }
}
