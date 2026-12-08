/**
 * Direct `agy usage --json` poller matching upstream v1.0.4 main.mjs:
 * - coalesces concurrent refreshes
 * - retains lastAvailableQuota across transient failures up to 20m (via freshQuota)
 * - runs 15m interval polling with `.unref()` only when `enabled === true`
 */

/**
 * @typedef {object} QuotaPollerOptions
 * @property {(() => Promise<import('./types.d.ts').PluginQuotaData>) | null} [fetchQuota]
 * @property {(quota: import('./types.d.ts').PluginQuotaData | null | undefined, updatedAt: number | null | undefined, now?: number) => import('./types.d.ts').PluginQuotaData} freshQuota
 * @property {number} [refreshIntervalMs]
 * @property {() => number} [clock]
 * @property {boolean} [enabled]
 * @property {() => void} [onUpdate]
 */

/**
 * @param {QuotaPollerOptions} options
 * @returns {{
 *   refresh: () => Promise<{ quota: import('./types.d.ts').PluginQuotaData | null; quotaUpdatedAt: number | null; stale: boolean }>,
 *   getCurrent: (now?: number) => { quota: import('./types.d.ts').PluginQuotaData | null; quotaUpdatedAt: number | null; stale: boolean },
 *   start: () => void,
 *   dispose: () => void,
 *   readonly isRefreshing: boolean
 * }}
 */
export function createQuotaPoller({
  fetchQuota = null,
  freshQuota,
  refreshIntervalMs = 15 * 60_000,
  clock = () => Date.now(),
  enabled = false,
  onUpdate
}) {
  /** @type {import('./types.d.ts').PluginQuotaData | null} */
  let lastAvailableQuota = null;
  /** @type {number | null} */
  let lastUpdatedAt = null;
  /** @type {Promise<{ quota: import('./types.d.ts').PluginQuotaData | null; quotaUpdatedAt: number | null; stale: boolean }> | null} */
  let refreshing = null;
  /** @type {ReturnType<typeof setInterval> | null} */
  let timer = null;
  let started = false;
  let disposed = false;

  /**
   * @param {number} [now]
   * @returns {{ quota: import('./types.d.ts').PluginQuotaData | null; quotaUpdatedAt: number | null; stale: boolean }}
   */
  function getCurrent(now = clock()) {
    const quota = freshQuota(lastAvailableQuota, lastUpdatedAt, now);
    if (!quota?.available || lastUpdatedAt === null) {
      return { quota: null, quotaUpdatedAt: null, stale: false };
    }
    return {
      quota,
      quotaUpdatedAt: lastUpdatedAt,
      stale: now - lastUpdatedAt >= refreshIntervalMs
    };
  }

  /**
   * @returns {Promise<{ quota: import('./types.d.ts').PluginQuotaData | null; quotaUpdatedAt: number | null; stale: boolean }>}
   */
  function refresh() {
    if (!fetchQuota || disposed) {
      return Promise.resolve(getCurrent(clock()));
    }
    if (refreshing) return refreshing;
    const promise = (async () => {
      try {
        const next = await fetchQuota();
        const doneAt = clock();
        if (next && next.available) {
          lastAvailableQuota = next;
          lastUpdatedAt = doneAt;
        }
      } catch {
        // Retain lastAvailableQuota within freshQuota max-age window.
      } finally {
        refreshing = null;
        if (!disposed && onUpdate) {
          try {
            onUpdate();
          } catch {}
        }
      }
      return getCurrent(clock());
    })();
    refreshing = promise;
    return promise;
  }

  function start() {
    if (!enabled || started || disposed || !fetchQuota) return;
    started = true;
    void refresh();
    timer = setInterval(() => {
      void refresh();
    }, refreshIntervalMs);
    timer.unref?.();
  }

  function dispose() {
    disposed = true;
    started = false;
    if (timer) {
      clearInterval(timer);
      timer = null;
    }
  }

  return {
    refresh,
    getCurrent,
    start,
    dispose,
    get isRefreshing() {
      return refreshing !== null;
    }
  };
}
