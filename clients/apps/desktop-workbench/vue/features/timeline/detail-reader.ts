import type { ReadDetail } from "../../actions/management";
type HistoryDetailResult = Awaited<ReturnType<ReadDetail>>;
type HistoryStatus = Parameters<ReadDetail>[1]["status"];

const MAX_SEGMENT = 64 * 1024;
const CACHE_PAGES = 16;

type Move = "manual" | "forward" | "backward" | "expand";

interface Position {
  offset: number;
  carry: Uint8Array;
}

export interface DetailView {
  index: number;
  count: number;
  segments: readonly {index: number; body: string}[];
  expanding: boolean;
  expanded: boolean;
  busy: boolean;
  failed: boolean;
  status: HistoryStatus;
  nextOffset: number | null;
}

/** 每个字段修订独占一个读取器。保留段首定位及跨界字符的至多三个前导字节，正文缓存有上限。 */
export class DetailReader {
  private active = true;
  private readonly positions: Position[] = [{ offset: 0, carry: new Uint8Array() }];
  private readonly cache = new Map<number, string>();
  private attempt = 0;
  private retryIndex = 0;
  private retryMove: Move = "manual";
  private state: DetailView;

  constructor(
    status: HistoryStatus,
    private readonly request: (offset: number) => Promise<HistoryDetailResult>,
    private readonly update: (view: DetailView) => void,
  ) {
    this.state = { index: -1, count: 0, segments: [], expanding: false, expanded: false, busy: false, failed: false, status, nextOffset: 0 };
  }

  get view(): DetailView { return this.state; }

  dispose(): void {
    this.active = false;
    this.cache.clear();
    this.positions.length = 0;
    this.state = { ...this.state, segments: [] };
  }

  private commit(patch: Partial<DetailView>): void {
    this.state = { ...this.state, ...patch };
    this.update(this.state);
  }

  async retry(): Promise<void> {
    if (this.retryMove === "expand") await this.expand();
    else await this.load(this.retryIndex, this.retryMove);
  }

  cancel(): void {
    ++this.attempt;
    this.commit({ busy: false, expanding: false });
  }

  async expand(): Promise<void> {
    if (this.state.busy || this.state.expanding || !this.active) return;
    const attempt = this.attempt;
    this.commit({ expanding: true, failed: false });
    while (this.active && attempt === this.attempt && this.state.nextOffset !== null) {
      await this.load(this.state.count, "expand");
      if (this.state.failed) break;
      if (this.state.count % 4 === 0) await new Promise(resolve => setTimeout(resolve, 0));
    }
    if (!this.active || attempt !== this.attempt) return;
    if (!this.state.failed) await this.load(0);
    if (this.active && attempt === this.attempt && !this.state.failed && this.state.count > 1) {
      await this.load(1, "forward");
    }
    if (this.active && attempt === this.attempt) {
      this.commit({ expanding: false, expanded: !this.state.failed });
    }
  }

  private display(index: number, body: string, move: Move, patch: Partial<DetailView>) {
    const segment = { index, body };
    const segments = this.state.segments;
    if (move === "expand") {
      this.commit(patch);
      return;
    }
    const window = move === "forward" ? [...segments.slice(-1), segment]
      : move === "backward" ? [segment, ...segments.slice(0, 1)] : [segment];
    this.commit({ ...patch, index, segments: window, failed: false });
  }

  async load(index: number, move: Move = "manual"): Promise<void> {
    const attempt = this.attempt;
    const position = this.positions[index];
    if (!this.active || this.state.busy || !position) return;
    const cached = this.cache.get(index);
    if (cached !== undefined) {
      this.display(index, cached, move, {});
      return;
    }
    this.retryIndex = index;
    this.retryMove = move;
    this.commit({ busy: true, failed: false });
    try {
      const result = await this.request(position.offset);
      if (!this.active || attempt !== this.attempt) return;
      const next = result.nextOffset ?? null;
      const bytes = Uint8Array.from(atob(result.dataBase64), c => c.charCodeAt(0));
      const fresh = index === this.state.count;
      if (result.status === "read_failed" || bytes.length > MAX_SEGMENT ||
          (next !== null && (!bytes.length || next !== position.offset + bytes.length)) ||
          (!fresh && next !== (this.positions[index + 1]?.offset ?? null))) {
        throw new Error("详情位置无效");
      }
      const whole = new Uint8Array(position.carry.length + bytes.length);
      whole.set(position.carry);
      whole.set(bytes, position.carry.length);
      // 每次独立解码，失败、重试和回看不会污染下一段的 UTF-8 状态。
      const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
      const body = decoder.decode(whole, { stream: next !== null });
      if (fresh && next !== null) {
        const consumed = new TextEncoder().encode(body).length;
        this.positions.push({ offset: next, carry: whole.slice(consumed) });
      }
      if (this.cache.size >= CACHE_PAGES) {
        const oldest = this.cache.keys().next().value;
        if (oldest !== undefined) this.cache.delete(oldest);
      }
      this.cache.set(index, body);
      this.display(index, body, move, { busy: false, ...(fresh ? {
        count: index + 1, nextOffset: next,
        status: next === null ? result.status : this.state.status,
      } : {}) });
    } catch {
      if (this.active && attempt === this.attempt) this.commit({ busy: false, failed: true });
    }
  }
}
