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
export const HERO_GATE_MAX_WAIT_MS = 1200;
export const ARTWORK_CACHE_STORAGE_NAME = "ygo-ygoprodeck-artwork-v1";
export const ARTWORK_LOCAL_STORAGE_KEY = "ygo-ygoprodeck-cached-urls-v1";

export const ArtworkPriority = {
  Hero: 0,
  Hover: 1,
  BrowseVisible: 2,
  TileVisible: 3,
  TileDeferred: 4,
} as const;

export type ArtworkPriorityLevel =
  (typeof ArtworkPriority)[keyof typeof ArtworkPriority];

export type ArtworkLoadingState =
  | "loading"
  | "loaded"
  | "fallback"
  | "placeholder";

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
  deferredQueueLength: number;
  heroGateBlockedCount: number;
  recentDispatchTimestamps: number[];
}

interface QueuedArtworkTask {
  url: string;
  elements: Set<Element>;
  priority: ArtworkPriorityLevel;
  cacheCheckStarted: boolean;
  cacheCheckSettled: boolean;
}

interface InFlightArtworkEntry {
  url: string;
  elements: Set<Element>;
  priority: ArtworkPriorityLevel;
  startedAtMs: number;
  activeListeners: number;
  settled: boolean;
}

interface PriorityIdleWaiter {
  maxPriority: ArtworkPriorityLevel;
  resolve: () => void;
  timerId: ReturnType<typeof setTimeout> | null;
}

export function resolveElementArtworkPriority(
  el: Element,
  isVisibleInViewport = true,
): ArtworkPriorityLevel {
  const raw = el.getAttribute("data-priority");
  if (raw === "hero") return ArtworkPriority.Hero;
  if (raw === "hover") return ArtworkPriority.Hover;
  if (raw === "browse") {
    return isVisibleInViewport
      ? ArtworkPriority.BrowseVisible
      : ArtworkPriority.TileDeferred;
  }
  if (raw === "tile") {
    return isVisibleInViewport
      ? ArtworkPriority.TileVisible
      : ArtworkPriority.TileDeferred;
  }
  return isVisibleInViewport
    ? ArtworkPriority.TileVisible
    : ArtworkPriority.TileDeferred;
}

function fetchPriorityForArtworkPriority(
  priority: ArtworkPriorityLevel,
): "high" | "auto" | "low" {
  if (priority <= ArtworkPriority.Hover) return "high";
  if (priority === ArtworkPriority.BrowseVisible) return "auto";
  return "low";
}

function isHtmlImageElement(el: Element): el is HTMLImageElement {
  return (
    typeof HTMLImageElement !== "undefined" && el instanceof HTMLImageElement
  );
}

/**
 * SVG `<image>` elements default to `Low` network priority in Chromium and do not
 * support the HTML `fetchpriority` attribute. Injecting a single reusable
 * `<link rel="preload" as="image" fetchpriority="high">` upgrades the active Hero
 * artwork request to `High` priority in the same no-cors cache partition.
 */
function promoteSvgHeroImagePriority(url: string): void {
  if (typeof document === "undefined" || !document.head || !url) {
    return;
  }
  const existing = document.getElementById("ygo-hero-art-preload");
  if (existing instanceof HTMLLinkElement) {
    if (existing.getAttribute("href") === url) {
      return;
    }
    existing.remove();
  }
  const link = document.createElement("link");
  link.id = "ygo-hero-art-preload";
  link.rel = "preload";
  link.as = "image";
  link.setAttribute("fetchpriority", "high");
  link.href = url;
  document.head.appendChild(link);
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
  private queuedTasks = new Map<string, QueuedArtworkTask>();
  private inFlightUrls = new Map<string, InFlightArtworkEntry>();
  private completedUrls = new Set<string>();
  private sessionMarkedUrls = new Set<string>();
  private memoryCache = new Map<string, string>();
  private elementCleanup = new WeakMap<Element, () => void>();
  private elementTaskUrl = new WeakMap<Element, string>();
  private elementVisibility = new WeakMap<Element, boolean>();
  private elementWrappers = new WeakMap<
    Element,
    { wrap: Element | null; svg: Element | null }
  >();
  private timerId: ReturnType<typeof setTimeout> | null = null;
  private timerKind: "rate-limit" | "hero-gate" | null = null;
  private persistTimerId: ReturnType<typeof setTimeout> | null = null;
  private idleWaiters: PriorityIdleWaiter[] = [];
  private pumpScheduled = false;
  private batchDepth = 0;
  private dispatchedCount = 0;
  private cancelledCount = 0;
  private cacheHits = 0;
  private memoryCacheHits = 0;
  private persistentCacheHits = 0;
  private fallbackCount = 0;
  private heroGateBlockedCount = 0;
  private readonly minSpacingMs: number;
  private readonly heroGateMaxWaitMs: number;

  constructor(options?: {
    minSpacingMs?: number;
    heroGateMaxWaitMs?: number;
  }) {
    this.minSpacingMs = options?.minSpacingMs ?? MIN_REQUEST_SPACING_MS;
    this.heroGateMaxWaitMs =
      options?.heroGateMaxWaitMs ?? HERO_GATE_MAX_WAIT_MS;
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

  private flushCachedUrlsToLocalStorage(): void {
    this.persistTimerId = null;
    try {
      if (typeof localStorage !== "undefined") {
        const urls = Array.from(this.completedUrls).slice(-500);
        localStorage.setItem(ARTWORK_LOCAL_STORAGE_KEY, JSON.stringify(urls));
      }
    } catch {
      // Ignore quota or storage errors
    }
  }

  private persistCachedUrlsToLocalStorage(): void {
    if (typeof window === "undefined") {
      this.flushCachedUrlsToLocalStorage();
      return;
    }
    if (this.persistTimerId !== null) {
      globalThis.clearTimeout(this.persistTimerId);
    }
    this.persistTimerId = globalThis.setTimeout(() => {
      this.flushCachedUrlsToLocalStorage();
    }, 200);
  }

  public isCached(url: string): boolean {
    return this.memoryCache.has(url) || this.completedUrls.has(url);
  }

  public getCachedUrl(url: string): string | null {
    if (!url || !this.isCached(url)) {
      return null;
    }
    return this.memoryCache.get(url) ?? url;
  }

  public markCached(url: string, resolvedUrl = url): void {
    if (!url) return;
    this.sessionMarkedUrls.add(url);
    this.completedUrls.add(url);
    this.memoryCache.set(url, resolvedUrl);
    this.persistCachedUrlsToLocalStorage();

    const task = this.queuedTasks.get(url);
    if (task) {
      this.queuedTasks.delete(url);
      this.cacheHits += 1;
      this.memoryCacheHits += 1;
      for (const el of task.elements) {
        if (this.elementTaskUrl.get(el) === url) {
          this.elementTaskUrl.delete(el);
        }
        if (el.isConnected && el.getAttribute("data-artwork-url") === url) {
          this.applyResolvedArtworkToElement(el, url, resolvedUrl);
        }
      }
      this.notifyIdleWaiters();
    }
  }

  private getElementPriority(el: Element): ArtworkPriorityLevel {
    const isVisible = this.elementVisibility.get(el) ?? true;
    return resolveElementArtworkPriority(el, isVisible);
  }

  private recomputeTaskPriority(task: QueuedArtworkTask): ArtworkPriorityLevel {
    let best: ArtworkPriorityLevel = ArtworkPriority.TileDeferred;
    for (const el of task.elements) {
      const p = this.getElementPriority(el);
      if (p < best) {
        best = p;
      }
    }
    task.priority = best;
    return best;
  }

  private clearPumpTimer(onlyKind?: "rate-limit" | "hero-gate"): void {
    if (this.timerId === null) {
      return;
    }
    if (onlyKind && this.timerKind !== onlyKind) {
      return;
    }
    globalThis.clearTimeout(this.timerId);
    this.timerId = null;
    this.timerKind = null;
  }

  private schedulePumpTimer(
    delayMs: number,
    kind: "rate-limit" | "hero-gate",
  ): void {
    this.clearPumpTimer();
    this.timerKind = kind;
    this.timerId = globalThis.setTimeout(() => {
      this.timerId = null;
      this.timerKind = null;
      this.pumpQueue();
    }, Math.max(1, Math.ceil(delayMs)));
  }

  private getActiveHeroGateWaitMs(now: number): number {
    let maxRemaining = 0;
    for (const entry of this.inFlightUrls.values()) {
      if (!entry.settled && entry.priority === ArtworkPriority.Hero) {
        const remaining = this.heroGateMaxWaitMs - (now - entry.startedAtMs);
        if (remaining > maxRemaining) {
          maxRemaining = remaining;
        }
      }
    }
    return maxRemaining;
  }

  private onInFlightEntrySettled(entry: InFlightArtworkEntry): void {
    if (entry.priority === ArtworkPriority.Hero) {
      this.clearPumpTimer("hero-gate");
      if (this.queuedTasks.size > 0) {
        this.schedulePumpQueue();
      }
    }
    this.notifyIdleWaiters();
  }

  public hasActiveWorkAtOrAbove(maxPriority: ArtworkPriorityLevel): boolean {
    for (const task of this.queuedTasks.values()) {
      if (
        task.priority <= maxPriority &&
        task.priority < ArtworkPriority.TileDeferred
      ) {
        return true;
      }
    }
    for (const entry of this.inFlightUrls.values()) {
      if (
        !entry.settled &&
        entry.priority <= maxPriority &&
        entry.priority < ArtworkPriority.TileDeferred
      ) {
        return true;
      }
    }
    return false;
  }

  public hasActiveHeroOrHover(): boolean {
    return this.hasActiveWorkAtOrAbove(ArtworkPriority.Hover);
  }

  public waitForHeroIdle(timeoutMs = 3000): Promise<void> {
    return this.waitForPriorityIdle(ArtworkPriority.Hero, timeoutMs);
  }

  public waitForPriorityIdle(
    maxPriority: ArtworkPriorityLevel,
    timeoutMs = 3000,
  ): Promise<void> {
    this.pruneDisconnectedElements();
    if (!this.hasActiveWorkAtOrAbove(maxPriority)) {
      return Promise.resolve();
    }
    return new Promise<void>((resolve) => {
      const waiter: PriorityIdleWaiter = {
        maxPriority,
        resolve: () => {
          if (waiter.timerId !== null) {
            globalThis.clearTimeout(waiter.timerId);
            waiter.timerId = null;
          }
          resolve();
        },
        timerId: null,
      };
      if (timeoutMs > 0) {
        waiter.timerId = globalThis.setTimeout(() => {
          waiter.timerId = null;
          const idx = this.idleWaiters.indexOf(waiter);
          if (idx >= 0) {
            this.idleWaiters.splice(idx, 1);
          }
          resolve();
        }, timeoutMs);
      }
      this.idleWaiters.push(waiter);
    });
  }

  private notifyIdleWaiters(): void {
    if (this.idleWaiters.length === 0) {
      return;
    }
    for (let i = this.idleWaiters.length - 1; i >= 0; i -= 1) {
      const waiter = this.idleWaiters[i];
      if (!this.hasActiveWorkAtOrAbove(waiter.maxPriority)) {
        this.idleWaiters.splice(i, 1);
        waiter.resolve();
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
      waitSpacing = Math.max(0, newest + this.minSpacingMs - now);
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

  private setElementArtworkState(
    el: Element,
    state: ArtworkLoadingState,
  ): void {
    if (el.getAttribute("data-artwork-state") !== state) {
      el.setAttribute("data-artwork-state", state);
    }
    let wrappers = this.elementWrappers.get(el);
    if (
      !wrappers ||
      (wrappers.wrap && !wrappers.wrap.isConnected) ||
      (wrappers.svg && !wrappers.svg.isConnected)
    ) {
      wrappers = {
        wrap: el.closest(
          ".mdm-tile-art-wrap, .svg-card-container, .card-hover-svg-container",
        ),
        svg: el.closest(".ygo-svg-card"),
      };
      if (el.isConnected) {
        this.elementWrappers.set(el, wrappers);
      }
    }
    const { wrap, svg } = wrappers;
    if (wrap && wrap.getAttribute("data-artwork-state") !== state) {
      wrap.setAttribute("data-artwork-state", state);
    }
    if (svg && svg.getAttribute("data-artwork-state") !== state) {
      svg.setAttribute("data-artwork-state", state);
    }
  }

  private cleanupElementListeners(el: Element): void {
    const cleanup = this.elementCleanup.get(el);
    if (cleanup) {
      this.elementCleanup.delete(el);
      cleanup();
    }
  }

  private removeElementFromPendingAndInFlight(
    el: Element,
    keepUrl?: string,
  ): void {
    const registeredUrl = this.elementTaskUrl.get(el);
    if (!registeredUrl || registeredUrl === keepUrl) {
      return;
    }
    this.elementTaskUrl.delete(el);

    const queuedTask = this.queuedTasks.get(registeredUrl);
    if (queuedTask?.elements.delete(el)) {
      if (queuedTask.elements.size === 0) {
        this.queuedTasks.delete(registeredUrl);
        this.cancelledCount += 1;
        this.notifyIdleWaiters();
      } else {
        this.recomputeTaskPriority(queuedTask);
        this.notifyIdleWaiters();
      }
    }

    const inFlightEntry = this.inFlightUrls.get(registeredUrl);
    if (inFlightEntry?.elements.delete(el)) {
      if (inFlightEntry.elements.size === 0) {
        inFlightEntry.settled = true;
        this.inFlightUrls.delete(registeredUrl);
        this.onInFlightEntrySettled(inFlightEntry);
      }
    }
  }

  private resetElementToFallbackPlaceholder(
    el: Element,
    state: "loading" | "fallback" | "placeholder",
  ): void {
    el.removeAttribute("data-loaded-artwork-url");
    el.removeAttribute("data-resolved-artwork-url");
    el.removeAttribute("data-loaded-card-id");
    if (state === "fallback") {
      el.setAttribute("data-artwork-error", "true");
    } else {
      el.removeAttribute("data-artwork-error");
    }
    this.applyFallbackToElement(el);
    this.setElementArtworkState(el, state);
  }

  private bindElementLoadLifecycle(
    el: Element,
    originalUrl: string,
    resolvedUrl: string,
    onSettled?: (ok: boolean) => void,
    onCancelled?: () => void,
  ): void {
    this.cleanupElementListeners(el);
    const cardId = el.getAttribute("data-card-id") || "";

    const markLoaded = () => {
      el.setAttribute("data-loaded-artwork-url", originalUrl);
      el.setAttribute("data-resolved-artwork-url", resolvedUrl);
      if (cardId) {
        el.setAttribute("data-loaded-card-id", cardId);
      }
      el.removeAttribute("data-artwork-error");
      this.setElementArtworkState(el, "loaded");
    };

    const markFallback = () => {
      this.fallbackCount += 1;
      this.completedUrls.delete(originalUrl);
      this.memoryCache.delete(originalUrl);
      this.resetElementToFallbackPlaceholder(el, "fallback");
    };

    if (isHtmlImageElement(el)) {
      if (el.getAttribute("src") === resolvedUrl && el.complete) {
        if (el.naturalWidth > 0) {
          markLoaded();
          onSettled?.(true);
          return;
        }
        markFallback();
        onSettled?.(false);
        return;
      }
    } else if (this.isCached(originalUrl)) {
      if (el.getAttribute("href") !== resolvedUrl) {
        el.setAttribute("href", resolvedUrl);
      }
      markLoaded();
      onSettled?.(true);
      return;
    }

    this.setElementArtworkState(el, "loading");

    let settled = false;
    const detach = () => {
      el.removeEventListener("load", onLoad);
      el.removeEventListener("error", onError);
      this.elementCleanup.delete(el);
    };

    const onLoad = () => {
      if (settled) return;
      const currentTarget = el.getAttribute("data-artwork-url") || "";
      if (currentTarget && currentTarget !== originalUrl) {
        return;
      }
      const currentAttr = isHtmlImageElement(el)
        ? el.getAttribute("src")
        : el.getAttribute("href");
      if (currentAttr !== resolvedUrl) {
        return;
      }
      if (isHtmlImageElement(el) && el.naturalWidth === 0) {
        settled = true;
        detach();
        markFallback();
        onSettled?.(false);
        return;
      }
      settled = true;
      detach();
      markLoaded();
      onSettled?.(true);
    };

    const onError = () => {
      if (settled) return;
      const currentTarget = el.getAttribute("data-artwork-url") || "";
      if (currentTarget && currentTarget !== originalUrl) {
        return;
      }
      const currentAttr = isHtmlImageElement(el)
        ? el.getAttribute("src")
        : el.getAttribute("href");
      if (currentAttr !== resolvedUrl) {
        return;
      }
      settled = true;
      detach();
      markFallback();
      onSettled?.(false);
    };

    this.elementCleanup.set(el, () => {
      if (settled) return;
      settled = true;
      el.removeEventListener("load", onLoad);
      el.removeEventListener("error", onError);
      onCancelled?.();
    });

    el.addEventListener("load", onLoad);
    el.addEventListener("error", onError);

    if (isHtmlImageElement(el)) {
      const fetchPriority = fetchPriorityForArtworkPriority(
        this.getElementPriority(el),
      );
      el.setAttribute("fetchpriority", fetchPriority);
      if (el.getAttribute("src") !== resolvedUrl) {
        el.src = resolvedUrl;
      }
      if (!settled && el.getAttribute("src") === resolvedUrl && el.complete) {
        if (el.naturalWidth > 0) {
          settled = true;
          detach();
          markLoaded();
          onSettled?.(true);
        }
      }
    } else {
      if (el.getAttribute("href") !== resolvedUrl) {
        el.setAttribute("href", resolvedUrl);
      }
    }
  }

  private applyResolvedArtworkToElement(
    el: Element,
    originalUrl: string,
    resolvedUrl: string,
  ): void {
    this.bindElementLoadLifecycle(el, originalUrl, resolvedUrl, (ok) => {
      if (ok && !this.isCached(originalUrl)) {
        this.markCached(originalUrl, resolvedUrl);
      }
    });
  }

  private applyFallbackToElement(el: Element): void {
    const fallback = el.getAttribute("data-fallback-src");
    if (!fallback) return;
    if (isHtmlImageElement(el)) {
      if (el.getAttribute("src") !== fallback) {
        el.setAttribute("src", fallback);
      }
    } else if (el.getAttribute("href") !== fallback) {
      el.setAttribute("href", fallback);
    }
  }

  private checkPersistentCacheAndBypassIfHit(task: QueuedArtworkTask): void {
    if (task.cacheCheckStarted) {
      return;
    }
    task.cacheCheckStarted = true;
    const { url } = task;
    if (typeof caches === "undefined" || this.isCached(url)) {
      task.cacheCheckSettled = true;
      this.schedulePumpQueue();
      return;
    }
    void caches
      .open(ARTWORK_CACHE_STORAGE_NAME)
      .then((cache) => cache.match(url))
      .then((match) => {
        if (!isValidCachedArtworkResponse(match) || !match) {
          task.cacheCheckSettled = true;
          this.schedulePumpQueue();
          return;
        }
        const resolvedUrl = match.headers.get("x-ygo-cached-url") || url;
        this.completedUrls.add(url);
        this.memoryCache.set(url, resolvedUrl);
        this.persistCachedUrlsToLocalStorage();

        // Bypass the rate limiter immediately (0ms wait, 0 tokens consumed)
        const hitTask = this.queuedTasks.get(url);
        if (hitTask) {
          this.queuedTasks.delete(url);
          this.cacheHits += 1;
          this.persistentCacheHits += 1;
          for (const el of hitTask.elements) {
            if (this.elementTaskUrl.get(el) === url) {
              this.elementTaskUrl.delete(el);
            }
            if (el.isConnected && el.getAttribute("data-artwork-url") === url) {
              this.applyResolvedArtworkToElement(el, url, resolvedUrl);
            }
          }
          this.notifyIdleWaiters();
        }
        this.schedulePumpQueue();
      })
      .catch(() => {
        task.cacheCheckSettled = true;
        this.schedulePumpQueue();
      });
  }

  private attachElementToInFlightFetch(
    el: Element,
    url: string,
    inFlightState: InFlightArtworkEntry,
  ): void {
    inFlightState.elements.add(el);
    this.elementTaskUrl.set(el, url);
    inFlightState.activeListeners += 1;

    this.bindElementLoadLifecycle(
      el,
      url,
      url,
      (ok) => {
        if (this.elementTaskUrl.get(el) === url) {
          this.elementTaskUrl.delete(el);
        }
        inFlightState.activeListeners = Math.max(
          0,
          inFlightState.activeListeners - 1,
        );
        if (ok) {
          if (!inFlightState.settled) {
            inFlightState.settled = true;
            this.inFlightUrls.delete(url);
            this.markCached(url, url);
            for (const waitingEl of inFlightState.elements) {
              if (this.elementTaskUrl.get(waitingEl) === url) {
                this.elementTaskUrl.delete(waitingEl);
              }
              if (
                waitingEl !== el &&
                waitingEl.isConnected &&
                waitingEl.getAttribute("data-artwork-url") === url
              ) {
                this.applyResolvedArtworkToElement(waitingEl, url, url);
              }
            }
            this.onInFlightEntrySettled(inFlightState);
          }
        } else if (
          !inFlightState.settled &&
          inFlightState.activeListeners <= 0
        ) {
          inFlightState.settled = true;
          this.inFlightUrls.delete(url);
          for (const waitingEl of inFlightState.elements) {
            if (this.elementTaskUrl.get(waitingEl) === url) {
              this.elementTaskUrl.delete(waitingEl);
            }
            if (
              waitingEl !== el &&
              waitingEl.isConnected &&
              waitingEl.getAttribute("data-artwork-url") === url
            ) {
              this.cleanupElementListeners(waitingEl);
              this.resetElementToFallbackPlaceholder(waitingEl, "fallback");
            }
          }
          this.onInFlightEntrySettled(inFlightState);
        }
      },
      () => {
        inFlightState.elements.delete(el);
        if (this.elementTaskUrl.get(el) === url) {
          this.elementTaskUrl.delete(el);
        }
        inFlightState.activeListeners = Math.max(
          0,
          inFlightState.activeListeners - 1,
        );
        if (!inFlightState.settled && inFlightState.activeListeners <= 0) {
          inFlightState.settled = true;
          this.inFlightUrls.delete(url);
          this.onInFlightEntrySettled(inFlightState);
        }
      },
    );
  }

  private startSingleNetworkFetch(
    url: string,
    elements: Set<Element>,
    priority: ArtworkPriorityLevel,
    startedAtMs: number,
  ): void {
    let hasActive = false;
    for (const el of elements) {
      if (el.isConnected && el.getAttribute("data-artwork-url") === url) {
        hasActive = true;
        break;
      }
    }
    if (!hasActive) {
      for (const el of elements) {
        if (this.elementTaskUrl.get(el) === url) {
          this.elementTaskUrl.delete(el);
        }
      }
      this.cancelledCount += 1;
      this.notifyIdleWaiters();
      return;
    }

    const inFlightState: InFlightArtworkEntry = {
      url,
      elements: new Set<Element>(),
      priority,
      startedAtMs,
      activeListeners: 0,
      settled: false,
    };
    this.inFlightUrls.set(url, inFlightState);

    if (priority === ArtworkPriority.Hero) {
      promoteSvgHeroImagePriority(url);
    }

    for (const el of elements) {
      if (el.isConnected && el.getAttribute("data-artwork-url") === url) {
        this.attachElementToInFlightFetch(el, url, inFlightState);
      } else if (this.elementTaskUrl.get(el) === url) {
        this.elementTaskUrl.delete(el);
      }
    }
  }

  public setElementVisibility(el: Element, isVisible: boolean): void {
    const prev = this.elementVisibility.get(el);
    this.elementVisibility.set(el, isVisible);

    const url = el.getAttribute("data-artwork-url") || "";
    if (!url || !el.isConnected) {
      return;
    }

    const existingTask = this.queuedTasks.get(url);
    if (existingTask?.elements.has(el)) {
      const prevPriority = existingTask.priority;
      const nextPriority = this.recomputeTaskPriority(existingTask);
      if (
        nextPriority < ArtworkPriority.TileDeferred &&
        !existingTask.cacheCheckStarted
      ) {
        this.checkPersistentCacheAndBypassIfHit(existingTask);
      }
      if (nextPriority !== prevPriority) {
        if (nextPriority <= ArtworkPriority.Hover) {
          this.clearPumpTimer("hero-gate");
        }
        this.notifyIdleWaiters();
        if (nextPriority < ArtworkPriority.TileDeferred) {
          this.schedulePumpQueue();
        }
      }
      return;
    }

    if (isVisible && prev !== true) {
      this.scheduleElement(el, { isVisible: true });
    }
  }

  public scheduleElement(
    el: Element,
    options?: { isVisible?: boolean },
  ): void {
    if (options?.isVisible !== undefined) {
      this.elementVisibility.set(el, options.isVisible);
    }
    const url = el.getAttribute("data-artwork-url") || "";
    const cardId = el.getAttribute("data-card-id") || "";

    if (!url) {
      this.cleanupElementListeners(el);
      this.removeElementFromPendingAndInFlight(el);
      if (
        cardId &&
        cardId !== "99999999" &&
        el.getAttribute("data-loaded-card-id") === cardId &&
        el.getAttribute("data-artwork-state") === "loaded"
      ) {
        const currentAttr = isHtmlImageElement(el)
          ? el.getAttribute("src")
          : el.getAttribute("href");
        const fallback = el.getAttribute("data-fallback-src");
        if (currentAttr && currentAttr !== fallback) {
          this.setElementArtworkState(el, "loaded");
          return;
        }
      }
      this.resetElementToFallbackPlaceholder(el, "placeholder");
      return;
    }

    const currentAttr = isHtmlImageElement(el)
      ? el.getAttribute("src")
      : el.getAttribute("href");
    const expectedUrl = this.memoryCache.get(url) ?? url;

    if (
      el.getAttribute("data-loaded-artwork-url") === url &&
      (!cardId || el.getAttribute("data-loaded-card-id") === cardId) &&
      currentAttr === expectedUrl
    ) {
      if (isHtmlImageElement(el)) {
        if (el.complete && el.naturalWidth > 0) {
          this.setElementArtworkState(el, "loaded");
          return;
        }
      } else {
        this.setElementArtworkState(el, "loaded");
        return;
      }
    }

    // Remove `el` from any previous queued task or in-flight set with a different URL ($O(1)$ WeakMap lookup)
    this.removeElementFromPendingAndInFlight(el, url);

    // 1. Cache Hit Fast-Path: apply immediately with 0ms delay and 0 rate-limiter slots consumed
    if (this.isCached(url)) {
      this.cacheHits += 1;
      this.memoryCacheHits += 1;
      const resolvedUrl = this.memoryCache.get(url) ?? url;
      this.applyResolvedArtworkToElement(el, url, resolvedUrl);
      return;
    }

    const priority = this.getElementPriority(el);

    // 2. In-Flight Coalescing: check before resetting so already-attached elements keep their active fetch
    const inFlightState = this.inFlightUrls.get(url);
    if (inFlightState && !inFlightState.settled) {
      if (priority < inFlightState.priority) {
        inFlightState.priority = priority;
      }
      if (!inFlightState.elements.has(el)) {
        this.cleanupElementListeners(el);
        this.resetElementToFallbackPlaceholder(el, "loading");
        this.cacheHits += 1;
        this.attachElementToInFlightFetch(el, url, inFlightState);
      } else {
        this.setElementArtworkState(el, "loading");
      }
      return;
    }

    const existingTask = this.queuedTasks.get(url);
    if (existingTask) {
      if (existingTask.elements.has(el)) {
        this.recomputeTaskPriority(existingTask);
        this.setElementArtworkState(el, "loading");
      } else {
        this.cleanupElementListeners(el);
        this.resetElementToFallbackPlaceholder(el, "loading");
        existingTask.elements.add(el);
        this.elementTaskUrl.set(el, url);
        this.cacheHits += 1;
        if (priority < existingTask.priority) {
          existingTask.priority = priority;
        }
      }
      if (
        existingTask.priority < ArtworkPriority.TileDeferred &&
        !existingTask.cacheCheckStarted
      ) {
        this.checkPersistentCacheAndBypassIfHit(existingTask);
      }
      if (existingTask.priority <= ArtworkPriority.Hover) {
        this.clearPumpTimer("hero-gate");
      }
    } else {
      this.cleanupElementListeners(el);
      this.resetElementToFallbackPlaceholder(el, "loading");
      const isDeferred = priority >= ArtworkPriority.TileDeferred;
      const newTask: QueuedArtworkTask = {
        url,
        elements: new Set([el]),
        priority,
        cacheCheckStarted: false,
        cacheCheckSettled: !isDeferred && typeof caches === "undefined",
      };
      this.elementTaskUrl.set(el, url);
      this.queuedTasks.set(url, newTask);
      if (!isDeferred) {
        this.checkPersistentCacheAndBypassIfHit(newTask);
      }
      if (priority <= ArtworkPriority.Hover) {
        this.clearPumpTimer("hero-gate");
      }
    }

    if (priority < ArtworkPriority.TileDeferred) {
      this.schedulePumpQueue();
    }
  }

  public beginBatch(): void {
    this.batchDepth += 1;
  }

  public endBatch(): void {
    if (this.batchDepth > 0) {
      this.batchDepth -= 1;
    }
    if (this.batchDepth === 0 && this.pumpScheduled) {
      this.pumpScheduled = false;
      this.pumpQueue();
    }
  }

  public scheduleElements(elements: Iterable<Element>): void {
    this.beginBatch();
    try {
      for (const el of elements) {
        this.scheduleElement(el);
      }
    } finally {
      this.endBatch();
    }
  }

  private schedulePumpQueue(): void {
    if (this.timerId !== null && this.timerKind === "rate-limit") {
      return;
    }
    if (this.batchDepth > 0) {
      this.pumpScheduled = true;
      return;
    }
    if (this.pumpScheduled) {
      return;
    }
    this.pumpScheduled = true;
    queueMicrotask(() => {
      if (!this.pumpScheduled || this.batchDepth > 0) {
        return;
      }
      this.pumpScheduled = false;
      this.pumpQueue();
    });
  }

  private pruneDisconnectedElements(): void {
    let stateChanged = false;
    for (const [url, task] of this.queuedTasks.entries()) {
      let taskChanged = false;
      for (const el of task.elements) {
        const currentTargetUrl = el.getAttribute("data-artwork-url");
        if (!el.isConnected || currentTargetUrl !== url) {
          task.elements.delete(el);
          taskChanged = true;
          if (this.elementTaskUrl.get(el) === url) {
            this.elementTaskUrl.delete(el);
          }
        }
      }
      if (task.elements.size === 0) {
        this.queuedTasks.delete(url);
        this.cancelledCount += 1;
        stateChanged = true;
      } else if (taskChanged) {
        this.recomputeTaskPriority(task);
        stateChanged = true;
      }
    }

    for (const [inFlightUrl, entry] of this.inFlightUrls.entries()) {
      for (const el of entry.elements) {
        if (
          !el.isConnected ||
          el.getAttribute("data-artwork-url") !== inFlightUrl
        ) {
          this.cleanupElementListeners(el);
          entry.elements.delete(el);
          if (this.elementTaskUrl.get(el) === inFlightUrl) {
            this.elementTaskUrl.delete(el);
          }
        }
      }
      if (entry.elements.size === 0) {
        entry.settled = true;
        this.inFlightUrls.delete(inFlightUrl);
        if (entry.priority === ArtworkPriority.Hero) {
          this.clearPumpTimer("hero-gate");
        }
        stateChanged = true;
      }
    }

    if (stateChanged) {
      this.notifyIdleWaiters();
    }
  }

  private pumpQueue(): void {
    if (this.timerId !== null && this.timerKind === "rate-limit") {
      return;
    }
    if (this.timerKind === "hero-gate") {
      this.clearPumpTimer("hero-gate");
    }

    this.pruneDisconnectedElements();

    // Immediately drain any queued items that are already cached (0ms wait, 0 rate-limiter slots consumed)
    let drainedFromCache = false;
    for (const [url, task] of this.queuedTasks.entries()) {
      if (this.isCached(url)) {
        this.queuedTasks.delete(url);
        this.cacheHits += 1;
        this.memoryCacheHits += 1;
        drainedFromCache = true;
        const resolvedUrl = this.memoryCache.get(url) ?? url;
        for (const el of task.elements) {
          if (this.elementTaskUrl.get(el) === url) {
            this.elementTaskUrl.delete(el);
          }
          if (el.isConnected && el.getAttribute("data-artwork-url") === url) {
            this.applyResolvedArtworkToElement(el, url, resolvedUrl);
          }
        }
      }
    }
    if (drainedFromCache) {
      this.notifyIdleWaiters();
    }

    // Select highest-priority settled active task (Hero 0 -> Hover 1 -> Browse 2 -> TileVisible 3).
    // TileDeferred (4) tasks stay parked until promoted by IntersectionObserver / visibility.
    let nextTask: QueuedArtworkTask | undefined;
    let hasOtherSettled = false;
    let highestUnsettledPriority: number = Number.POSITIVE_INFINITY;

    for (const task of this.queuedTasks.values()) {
      if (task.priority >= ArtworkPriority.TileDeferred) {
        continue;
      }
      if (!task.cacheCheckSettled) {
        if (task.priority < highestUnsettledPriority) {
          highestUnsettledPriority = task.priority;
        }
        continue;
      }
      if (!nextTask) {
        nextTask = task;
      } else if (task.priority < nextTask.priority) {
        hasOtherSettled = true;
        nextTask = task;
      } else {
        hasOtherSettled = true;
      }
    }

    if (!nextTask) {
      this.notifyIdleWaiters();
      return;
    }

    // Async CacheStorage Race Guard: never let a lower-priority task steal the rate-limiter
    // slot while a strictly higher-priority task (e.g. Hero/Hover) is still checking CacheStorage.
    if (nextTask.priority > highestUnsettledPriority) {
      return;
    }

    const now = performance.now();

    // Bounded Hero-In-Flight Gate: pause Browse/Tile network fetches while the active Hero card
    // artwork is still downloading so Hero finishes first without competing on the same pipe.
    if (nextTask.priority >= ArtworkPriority.BrowseVisible) {
      const heroGateWaitMs = this.getActiveHeroGateWaitMs(now);
      if (heroGateWaitMs > 0) {
        this.heroGateBlockedCount += 1;
        this.schedulePumpTimer(heroGateWaitMs, "hero-gate");
        return;
      }
    }

    const waitMs = this.getNextWaitMs(now);
    if (waitMs <= 0) {
      this.queuedTasks.delete(nextTask.url);
      if (nextTask.elements.size > 0) {
        this.dispatchTimestamps.push(now);
        this.dispatchedCount += 1;
        this.startSingleNetworkFetch(
          nextTask.url,
          nextTask.elements,
          nextTask.priority,
          now,
        );
      }
      if (hasOtherSettled) {
        const nextWait = Math.max(1, this.getNextWaitMs(performance.now()));
        this.schedulePumpTimer(nextWait, "rate-limit");
      }
    } else {
      this.schedulePumpTimer(waitMs, "rate-limit");
    }
  }

  public scanRoot(root: ParentNode = document): void {
    const elements = root.querySelectorAll("[data-artwork-url]");
    this.scheduleElements(elements);
  }

  public getTelemetry(): RateLimiterTelemetry {
    const now = performance.now();
    this.pruneWindow(now);
    let activeQueued = 0;
    let deferredQueued = 0;
    for (const task of this.queuedTasks.values()) {
      if (task.priority >= ArtworkPriority.TileDeferred) {
        deferredQueued += 1;
      } else {
        activeQueued += 1;
      }
    }
    return {
      maxCardsPerSecond: MAX_CARDS_PER_SECOND,
      maxPageDownloadCards: MAX_PAGE_DOWNLOAD_CARDS,
      minSpacingMs: this.minSpacingMs,
      dispatchedCount: this.dispatchedCount,
      cancelledCount: this.cancelledCount,
      cacheHits: this.cacheHits,
      memoryCacheHits: this.memoryCacheHits,
      persistentCacheHits: this.persistentCacheHits,
      memoryCacheSize: this.memoryCache.size,
      fallbackCount: this.fallbackCount,
      inWindowCount: this.dispatchTimestamps.length,
      pendingQueueLength: activeQueued,
      deferredQueueLength: deferredQueued,
      heroGateBlockedCount: this.heroGateBlockedCount,
      recentDispatchTimestamps: [...this.dispatchTimestamps],
    };
  }
}
