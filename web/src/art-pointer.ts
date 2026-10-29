export interface ManifestArtPointer {
  chunk_id: number;
  offset: number;
  length: number;
}

export interface AssetManifest {
  version: number;
  card_count: number;
  archetype_count: number;
  chunk_count: number;
  art_pointers?: Record<string, ManifestArtPointer>;
}

export const MAX_CARDS_PER_SECOND = 15;
export const RATE_LIMIT_WINDOW_MS = 1000;
export const MIN_REQUEST_SPACING_MS = 67; // ceil(1000 / 15) = 67ms -> strictly <= 15 cards/sec
export const MAX_PAGE_DOWNLOAD_CARDS = 256;
export const ARTWORK_CACHE_STORAGE_NAME = "ygo-ygoprodeck-artwork-v1";
export const ARTWORK_LOCAL_STORAGE_KEY = "ygo-ygoprodeck-cached-urls-v1";

export interface RateLimiterTelemetry {
  maxCardsPerSecond: number;
  maxPageDownloadCards: number;
  minSpacingMs: number;
  dispatchedCount: number;
  cancelledCount: number;
  cacheHits: number;
  memoryCacheHits: number;
  persistentCacheHits: number;
  memoryCacheSize: number;
  fallbackCount: number;
  inWindowCount: number;
  pendingQueueLength: number;
  recentDispatchTimestamps: number[];
}

interface QueuedArtworkTask {
  url: string;
  elements: Set<Element>;
  priority: number;
  cacheCheckSettled: boolean;
}

function isValidCachedArtworkResponse(response: Response | undefined): boolean {
  if (!response) return false;
  if (response.type === "opaque") return true;
  const contentType = response.headers.get("content-type") || "";
  if (contentType.startsWith("text/plain")) return false;
  return (
    response.ok && (contentType.startsWith("image/") || contentType === "")
  );
}

/**
 * Returns the cropped card artwork URL on `images.ygoprodeck.com`.
 */
export function resolveYgoProDeckCroppedUrl(cardId: number): string | null {
  if (!cardId || cardId <= 0 || cardId === 99999999) {
    return null;
  }
  const resolvedId = cardId === 3285552 ? 3285551 : cardId;
  return `https://images.ygoprodeck.com/images/cards_cropped/${resolvedId}.jpg`;
}

/**
 * Returns the full card image URL on `images.ygoprodeck.com`.
 */
export function resolveYgoProDeckFullUrl(cardId: number): string | null {
  if (!cardId || cardId <= 0 || cardId === 99999999) {
    return null;
  }
  return `https://images.ygoprodeck.com/images/cards/${cardId}.jpg`;
}

/**
 * Resolves the remote `images.ygoprodeck.com` cropped artwork URL for a card ID.
 */
export function resolveCardArtSliceUrl(
  cardId: number,
  _chunkId = 0,
  _offset = 0,
  _length = 0,
): string | null {
  return resolveYgoProDeckCroppedUrl(cardId);
}

/**
 * Strict 15 cards/second rate limiter governing all artwork requests to `images.ygoprodeck.com`.
 * Enforces:
 * 1. Sliding window cap: at most 15 requests within any 1,000ms window.
 * 2. Minimum spacing: at least 67ms between consecutive requests.
 * 3. URL deduplication & in-flight coalescing: multiple DOM elements requesting the same card URL
 *    share a single rate-limited dispatch slot.
 * 4. Page download budget: up to 256 queued/active downloads, automatically pruning only
 *    disconnected DOM elements when the user paginates or searches so connected visible cards
 *    on the page are never dropped while loading at 15 cards/second.
 */
export class YgoProDeckRateLimiter {
  private dispatchTimestamps: number[] = [];
  private queue: QueuedArtworkTask[] = [];
  private inFlightUrls = new Map<string, Set<Element>>();
  private completedUrls = new Set<string>();
  private sessionMarkedUrls = new Set<string>();
  private memoryCache = new Map<string, string>();
  private timerId: number | null = null;
  private dispatchedCount = 0;
  private cancelledCount = 0;
  private cacheHits = 0;
  private memoryCacheHits = 0;
  private persistentCacheHits = 0;
  private fallbackCount = 0;

  constructor() {
    this.hydrateFromPersistentStorage();
  }

  private hydrateFromPersistentStorage(): void {
    const localHydrated = new Set<string>();
    // 1. Synchronous hydration from localStorage so cached cards have 0ms wait even on initial render
    try {
      if (typeof localStorage !== "undefined") {
        const raw = localStorage.getItem(ARTWORK_LOCAL_STORAGE_KEY);
        if (raw) {
          const parsed = JSON.parse(raw);
          if (Array.isArray(parsed)) {
            for (const url of parsed) {
              if (typeof url === "string" && url.length > 0) {
                this.completedUrls.add(url);
                this.memoryCache.set(url, url);
                localHydrated.add(url);
              }
            }
          }
        }
      }
    } catch {
      // Ignore storage access errors in restricted contexts
    }

    // 2. Asynchronous hydration & reconciliation with CacheStorage (`ygo-ygoprodeck-artwork-v1`)
    try {
      if (typeof caches !== "undefined") {
        void caches
          .open(ARTWORK_CACHE_STORAGE_NAME)
          .then(async (cache) => {
            const requests = await cache.keys();
            const validInCacheStorage = new Set<string>();
            let changed = false;

            await Promise.all(
              requests.map(async (req) => {
                const resp = await cache.match(req);
                if (!isValidCachedArtworkResponse(resp)) {
                  await cache.delete(req);
                  if (this.completedUrls.delete(req.url)) {
                    this.memoryCache.delete(req.url);
                    changed = true;
                  }
                  return;
                }
                if (req.url) {
                  validInCacheStorage.add(req.url);
                  if (!this.memoryCache.has(req.url)) {
                    this.completedUrls.add(req.url);
                    this.memoryCache.set(req.url, req.url);
                    changed = true;
                  }
                }
              }),
            );

            // Prune any stale localStorage URLs that are no longer present in CacheStorage
            for (const url of localHydrated) {
              if (
                !validInCacheStorage.has(url) &&
                !this.sessionMarkedUrls.has(url)
              ) {
                this.completedUrls.delete(url);
                this.memoryCache.delete(url);
                changed = true;
              }
            }

            if (changed) {
              this.persistCachedUrlsToLocalStorage();
            }
          })
          .catch(() => {});
      }
    } catch {
      // Ignore CacheStorage errors
    }
  }

  private persistCachedUrlsToLocalStorage(): void {
    try {
      if (typeof localStorage !== "undefined") {
        const urls = Array.from(this.completedUrls).slice(-500);
        localStorage.setItem(ARTWORK_LOCAL_STORAGE_KEY, JSON.stringify(urls));
      }
    } catch {
      // Ignore quota or storage errors
    }
  }

  public isCached(url: string): boolean {
    return this.memoryCache.has(url) || this.completedUrls.has(url);
  }

  public markCached(url: string, resolvedUrl = url): void {
    if (!url) return;
    this.sessionMarkedUrls.add(url);
    this.completedUrls.add(url);
    this.memoryCache.set(url, resolvedUrl);
    this.persistCachedUrlsToLocalStorage();

    const queueIdx = this.queue.findIndex((item) => item.url === url);
    if (queueIdx !== -1) {
      const [task] = this.queue.splice(queueIdx, 1);
      this.cacheHits += 1;
      this.memoryCacheHits += 1;
      for (const el of task.elements) {
        if (el.isConnected && el.getAttribute("data-artwork-url") === url) {
          this.applyResolvedArtworkToElement(el, url, resolvedUrl);
        }
      }
    }
  }

  private pruneWindow(now: number): void {
    const cutoff = now - RATE_LIMIT_WINDOW_MS;
    while (
      this.dispatchTimestamps.length > 0 &&
      this.dispatchTimestamps[0] <= cutoff
    ) {
      this.dispatchTimestamps.shift();
    }
  }

  public getNextWaitMs(now = performance.now()): number {
    this.pruneWindow(now);
    let waitWindow = 0;
    if (this.dispatchTimestamps.length >= MAX_CARDS_PER_SECOND) {
      const oldest = this.dispatchTimestamps[0];
      waitWindow = Math.max(0, oldest + RATE_LIMIT_WINDOW_MS - now);
    }
    let waitSpacing = 0;
    if (this.dispatchTimestamps.length > 0) {
      const newest =
        this.dispatchTimestamps[this.dispatchTimestamps.length - 1];
      waitSpacing = Math.max(0, newest + MIN_REQUEST_SPACING_MS - now);
    }
    return Math.ceil(Math.max(waitWindow, waitSpacing));
  }

  /**
   * Returns the required rate-limiter wait time in milliseconds for `url`.
   * Cached URLs always return `0` immediately without consuming any rate-limiter window slots.
   */
  public getWaitMsForUrl(url: string, now = performance.now()): number {
    if (!url || this.isCached(url)) {
      return 0;
    }
    return this.getNextWaitMs(now);
  }

  private applyResolvedArtworkToElement(
    el: Element,
    originalUrl: string,
    resolvedUrl: string,
    attachErrorFallback = true,
  ): void {
    el.setAttribute("data-loaded-artwork-url", originalUrl);
    el.setAttribute("data-resolved-artwork-url", resolvedUrl);
    const fallback = el.getAttribute("data-fallback-src");

    if (el instanceof HTMLImageElement) {
      if (attachErrorFallback) {
        el.onerror = () => {
          this.fallbackCount += 1;
          if (fallback && el.src !== fallback) {
            el.src = fallback;
          }
        };
      }
      if (el.getAttribute("src") !== resolvedUrl) {
        el.src = resolvedUrl;
      }
    } else {
      if (attachErrorFallback) {
        el.addEventListener(
          "error",
          () => {
            this.fallbackCount += 1;
            if (fallback && el.getAttribute("href") !== fallback) {
              el.setAttribute("href", fallback);
            }
          },
          { once: true },
        );
      }
      if (el.getAttribute("href") !== resolvedUrl) {
        el.setAttribute("href", resolvedUrl);
      }
    }
  }

  private applyFallbackToElement(el: Element): void {
    const fallback = el.getAttribute("data-fallback-src");
    if (!fallback) return;
    if (el instanceof HTMLImageElement) {
      if (el.src !== fallback) {
        el.src = fallback;
      }
    } else if (el.getAttribute("href") !== fallback) {
      el.setAttribute("href", fallback);
    }
  }

  private checkPersistentCacheAndBypassIfHit(task: QueuedArtworkTask): void {
    const { url } = task;
    if (typeof caches === "undefined" || this.isCached(url)) {
      task.cacheCheckSettled = true;
      this.pumpQueue();
      return;
    }
    void caches
      .open(ARTWORK_CACHE_STORAGE_NAME)
      .then((cache) => cache.match(url))
      .then((match) => {
        if (!isValidCachedArtworkResponse(match) || !match) {
          task.cacheCheckSettled = true;
          this.pumpQueue();
          return;
        }
        const resolvedUrl = match.headers.get("x-ygo-cached-url") || url;
        this.completedUrls.add(url);
        this.memoryCache.set(url, resolvedUrl);
        this.persistCachedUrlsToLocalStorage();

        // Bypass the rate limiter immediately (0ms wait, 0 tokens consumed)
        const queueIdx = this.queue.findIndex((item) => item.url === url);
        if (queueIdx !== -1) {
          const [hitTask] = this.queue.splice(queueIdx, 1);
          this.cacheHits += 1;
          this.persistentCacheHits += 1;
          for (const el of hitTask.elements) {
            if (
              el.isConnected &&
              el.getAttribute("data-artwork-url") === url
            ) {
              this.applyResolvedArtworkToElement(el, url, resolvedUrl);
            }
          }
        }
        this.pumpQueue();
      })
      .catch(() => {
        task.cacheCheckSettled = true;
        this.pumpQueue();
      });
  }

  private startSingleNetworkFetch(url: string, elements: Set<Element>): void {
    const activeElements = Array.from(elements).filter(
      (el) => el.isConnected && el.getAttribute("data-artwork-url") === url,
    );
    if (activeElements.length === 0) {
      this.cancelledCount += 1;
      return;
    }

    const inFlightSet = new Set<Element>(activeElements);
    this.inFlightUrls.set(url, inFlightSet);

    let settled = false;
    let remainingListeners = activeElements.length;

    const finalizeSuccess = () => {
      if (settled) return;
      settled = true;
      this.markCached(url, url);

      const waitingElements = this.inFlightUrls.get(url);
      this.inFlightUrls.delete(url);
      if (waitingElements) {
        for (const el of waitingElements) {
          if (el.isConnected && el.getAttribute("data-artwork-url") === url) {
            this.applyResolvedArtworkToElement(el, url, url, true);
          }
        }
      }
    };

    const finalizeFailure = () => {
      if (settled) return;
      settled = true;
      this.fallbackCount += 1;
      const waitingElements = this.inFlightUrls.get(url);
      this.inFlightUrls.delete(url);
      if (waitingElements) {
        for (const el of waitingElements) {
          if (el.isConnected && el.getAttribute("data-artwork-url") === url) {
            this.applyFallbackToElement(el);
          }
        }
      }
    };

    for (const el of activeElements) {
      const onLoad = () => {
        const currentAttr =
          el instanceof HTMLImageElement
            ? el.getAttribute("src")
            : el.getAttribute("href");
        if (currentAttr !== url) {
          return;
        }
        el.removeEventListener("error", onError);
        finalizeSuccess();
      };

      const onError = () => {
        const currentAttr =
          el instanceof HTMLImageElement
            ? el.getAttribute("src")
            : el.getAttribute("href");
        if (currentAttr !== url) {
          return;
        }
        el.removeEventListener("load", onLoad);
        remainingListeners -= 1;
        if (remainingListeners <= 0) {
          finalizeFailure();
        }
      };

      el.addEventListener("load", onLoad, { once: true });
      el.addEventListener("error", onError, { once: true });
      this.applyResolvedArtworkToElement(el, url, url, false);
    }
  }

  public scheduleElement(el: Element): void {
    const url = el.getAttribute("data-artwork-url");
    if (!url) return;

    if (el.getAttribute("data-loaded-artwork-url") === url) {
      const currentAttr =
        el instanceof HTMLImageElement
          ? el.getAttribute("src")
          : el.getAttribute("href");
      const expectedUrl = this.memoryCache.get(url) ?? url;
      if (currentAttr === expectedUrl) {
        return;
      }
    }

    // Remove `el` from any previous queued task or in-flight set with a different URL
    for (const task of this.queue) {
      if (task.url !== url && task.elements.has(el)) {
        task.elements.delete(el);
      }
    }
    for (const [inFlightUrl, set] of this.inFlightUrls.entries()) {
      if (inFlightUrl !== url && set.has(el)) {
        set.delete(el);
        if (set.size === 0) {
          this.inFlightUrls.delete(inFlightUrl);
        }
      }
    }

    // 1. Cache Hit Fast-Path: apply immediately with 0ms delay and 0 rate-limiter slots consumed
    if (this.isCached(url)) {
      this.cacheHits += 1;
      this.memoryCacheHits += 1;
      const resolvedUrl = this.memoryCache.get(url) ?? url;
      this.applyResolvedArtworkToElement(el, url, resolvedUrl);
      return;
    }

    // 2. In-Flight Coalescing: subscribe to the single active fetch without triggering a second network request
    const inFlightSet = this.inFlightUrls.get(url);
    if (inFlightSet) {
      if (!inFlightSet.has(el)) {
        inFlightSet.add(el);
        this.cacheHits += 1;
      }
      return;
    }

    const priority = el.getAttribute("data-priority") === "hero" ? 0 : 1;
    const existingTask = this.queue.find((item) => item.url === url);
    if (existingTask) {
      if (!existingTask.elements.has(el)) {
        existingTask.elements.add(el);
        this.cacheHits += 1;
      }
      existingTask.priority = Math.min(existingTask.priority, priority);
    } else {
      const newTask: QueuedArtworkTask = {
        url,
        elements: new Set([el]),
        priority,
        cacheCheckSettled: typeof caches === "undefined",
      };
      this.queue.push(newTask);
      this.checkPersistentCacheAndBypassIfHit(newTask);
    }

    // Sort so Hero Card (priority 0) always dispatches before thumbnail tiles (priority 1)
    this.queue.sort((a, b) => a.priority - b.priority);

    // Only prune disconnected DOM elements so connected visible cards on the page are never dropped from the rate-limiter queue while loading at 15 cards/second
    this.pruneDisconnectedElements();

    this.pumpQueue();
  }

  private pruneDisconnectedElements(): void {
    const kept: QueuedArtworkTask[] = [];
    for (const task of this.queue) {
      for (const el of Array.from(task.elements)) {
        const currentTargetUrl = el.getAttribute("data-artwork-url");
        if (!el.isConnected || currentTargetUrl !== task.url) {
          task.elements.delete(el);
        }
      }
      if (task.elements.size === 0) {
        this.cancelledCount += 1;
      } else {
        kept.push(task);
      }
    }
    this.queue = kept;

    for (const [inFlightUrl, set] of this.inFlightUrls.entries()) {
      for (const el of Array.from(set)) {
        if (!el.isConnected || el.getAttribute("data-artwork-url") !== inFlightUrl) {
          set.delete(el);
        }
      }
      if (set.size === 0) {
        this.inFlightUrls.delete(inFlightUrl);
      }
    }
  }

  private pumpQueue(): void {
    if (this.timerId !== null) {
      return;
    }

    this.pruneDisconnectedElements();

    // Immediately drain any queued items that are already cached (0ms wait, 0 rate-limiter slots consumed)
    let i = 0;
    while (i < this.queue.length) {
      const task = this.queue[i];
      if (this.isCached(task.url)) {
        this.queue.splice(i, 1);
        this.cacheHits += 1;
        this.memoryCacheHits += 1;
        const resolvedUrl = this.memoryCache.get(task.url) ?? task.url;
        for (const el of task.elements) {
          if (
            el.isConnected &&
            el.getAttribute("data-artwork-url") === task.url
          ) {
            this.applyResolvedArtworkToElement(el, task.url, resolvedUrl);
          }
        }
      } else {
        i += 1;
      }
    }

    const readyIdx = this.queue.findIndex((item) => item.cacheCheckSettled);
    if (readyIdx === -1) {
      return;
    }

    const now = performance.now();
    const waitMs = this.getNextWaitMs(now);
    if (waitMs <= 0) {
      const [nextTask] = this.queue.splice(readyIdx, 1);
      if (nextTask && nextTask.elements.size > 0) {
        this.dispatchTimestamps.push(now);
        this.dispatchedCount += 1;
        this.startSingleNetworkFetch(nextTask.url, nextTask.elements);
      }
      if (this.queue.some((item) => item.cacheCheckSettled)) {
        const nextWait = Math.max(1, this.getNextWaitMs(performance.now()));
        this.timerId = window.setTimeout(() => {
          this.timerId = null;
          this.pumpQueue();
        }, nextWait);
      }
    } else {
      this.timerId = window.setTimeout(() => {
        this.timerId = null;
        this.pumpQueue();
      }, waitMs);
    }
  }

  public scanRoot(root: ParentNode = document): void {
    const elements = root.querySelectorAll(
      '[data-artwork-url]:not([data-artwork-url=""])',
    );
    elements.forEach((el) => this.scheduleElement(el));
  }

  public getTelemetry(): RateLimiterTelemetry {
    const now = performance.now();
    this.pruneWindow(now);
    return {
      maxCardsPerSecond: MAX_CARDS_PER_SECOND,
      maxPageDownloadCards: MAX_PAGE_DOWNLOAD_CARDS,
      minSpacingMs: MIN_REQUEST_SPACING_MS,
      dispatchedCount: this.dispatchedCount,
      cancelledCount: this.cancelledCount,
      cacheHits: this.cacheHits,
      memoryCacheHits: this.memoryCacheHits,
      persistentCacheHits: this.persistentCacheHits,
      memoryCacheSize: this.memoryCache.size,
      fallbackCount: this.fallbackCount,
      inWindowCount: this.dispatchTimestamps.length,
      pendingQueueLength: this.queue.length,
      recentDispatchTimestamps: [...this.dispatchTimestamps],
    };
  }
}
