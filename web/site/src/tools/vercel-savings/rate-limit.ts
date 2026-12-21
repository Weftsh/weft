// Per-IP rate limit for the keyless tools API (GCRA-style: one due-time per key). In-memory only: each
// serverless isolate keeps its own table, which is enough to blunt abuse without a shared store.

const DEFAULT_REQUESTS = 30;
const DEFAULT_WINDOW_MS = 60_000;

export interface RateLimitConfig {
  requests: number;
  windowMs: number;
}

export interface RateLimitDecision {
  allowed: boolean;
  /** Seconds until the caller may try again when refused. */
  retryAfterSeconds: number;
  remaining: number;
  limit: number;
}

/** One due-time per key. Constructed once per process (or isolate) and shared by the handler. */
export class IpRateLimiter {
  readonly #due = new Map<string, number>();
  readonly #requests: number;
  readonly #windowMs: number;
  readonly #intervalMs: number;

  constructor(config: RateLimitConfig = { requests: DEFAULT_REQUESTS, windowMs: DEFAULT_WINDOW_MS }) {
    this.#requests = config.requests;
    this.#windowMs = config.windowMs;
    this.#intervalMs = config.windowMs / config.requests;
  }

  /** Take one unit for `key` at `now` (ms). Mutates the table. */
  take(key: string, now = Date.now()): RateLimitDecision {
    const previous = this.#due.get(key) ?? now - this.#windowMs;
    const next = Math.max(previous + this.#intervalMs, now - this.#windowMs + this.#intervalMs);
    if (next > now) {
      const retryAfterSeconds = Math.max(1, Math.ceil((next - now) / 1000));
      return {
        allowed: false,
        retryAfterSeconds,
        remaining: 0,
        limit: this.#requests,
      };
    }
    this.#due.set(key, next);
    // Approximate remaining in the current window from how far the due time sits behind now.
    const used = Math.min(this.#requests, Math.ceil((now - (next - this.#windowMs)) / this.#intervalMs));
    const remaining = Math.max(0, this.#requests - used);
    // Drop idle keys so a long-lived process does not grow without bound.
    if (this.#due.size > 10_000) this.#prune(now);
    return { allowed: true, retryAfterSeconds: 0, remaining, limit: this.#requests };
  }

  /** Forget every key (tests). */
  clear(): void {
    this.#due.clear();
  }

  #prune(now: number): void {
    for (const [key, due] of this.#due) {
      if (due < now - this.#windowMs) this.#due.delete(key);
    }
  }
}

/** Shared limiter for the vercel-savings tool endpoint. */
export const vercelSavingsLimiter = new IpRateLimiter();
