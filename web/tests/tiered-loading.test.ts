import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import {
  ARTWORK_LOCAL_STORAGE_KEY,
  ArtworkPriority,
  HERO_GATE_MAX_WAIT_MS,
  resolveElementArtworkPriority,
  YgoProDeckRateLimiter,
} from "../src/art-pointer.ts";
import {
  HOME_APP_PRELOAD_FALLBACK_MS,
  HOME_CHAPTER_PIPELINE_CONCURRENCY,
  isConstrainedHomeConnection,
  isHomeSaveDataEnabled,
  pickNextHomeChapterIndex,
} from "../src/home-bridge.ts";
import {
  applyHomeThemeToDocument,
  findHomeThemeBySlug,
} from "../src/home-themes.ts";
import {
  S10_PRELOAD_BATCH_SIZE,
  shouldSkipBackgroundAssetPreload,
} from "../src/storage-cache.ts";

class MockArtworkElement {
  public isConnected = true;
  public tagName: string;
  private attrs = new Map<string, string>();
  private listeners = new Map<string, Set<() => void>>();

  constructor(
    attrs: Record<string, string>,
    tagName: "image" | "IMG" = "image",
  ) {
    this.tagName = tagName;
    for (const [k, v] of Object.entries(attrs)) {
      this.attrs.set(k, v);
    }
  }

  getAttribute(name: string): string | null {
    return this.attrs.get(name) ?? null;
  }

  setAttribute(name: string, value: string): void {
    this.attrs.set(name, value);
  }

  removeAttribute(name: string): void {
    this.attrs.delete(name);
  }

  closest(_selector: string): Element | null {
    return null;
  }

  addEventListener(type: string, cb: () => void): void {
    let set = this.listeners.get(type);
    if (!set) {
      set = new Set();
      this.listeners.set(type, set);
    }
    set.add(cb);
  }

  removeEventListener(type: string, cb: () => void): void {
    this.listeners.get(type)?.delete(cb);
  }

  emit(type: "load" | "error"): void {
    const set = this.listeners.get(type);
    if (!set) return;
    for (const cb of [...set]) {
      cb();
    }
  }
}

function asElement(mock: MockArtworkElement): Element {
  return mock as unknown as Element;
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

describe("resolveElementArtworkPriority", () => {
  it("maps hero, hover, browse, tile, and off-screen visibility into strict 5-tier ordering", () => {
    const hero = asElement(new MockArtworkElement({ "data-priority": "hero" }));
    const hover = asElement(
      new MockArtworkElement({ "data-priority": "hover" }),
    );
    const browse = asElement(
      new MockArtworkElement({ "data-priority": "browse" }),
    );
    const tile = asElement(new MockArtworkElement({ "data-priority": "tile" }));

    assert.equal(resolveElementArtworkPriority(hero, false), ArtworkPriority.Hero);
    assert.equal(resolveElementArtworkPriority(hover, false), ArtworkPriority.Hover);
    assert.equal(
      resolveElementArtworkPriority(browse, true),
      ArtworkPriority.BrowseVisible,
    );
    assert.equal(
      resolveElementArtworkPriority(tile, true),
      ArtworkPriority.TileVisible,
    );
    assert.equal(
      resolveElementArtworkPriority(tile, false),
      ArtworkPriority.TileDeferred,
    );
    assert.ok(
      ArtworkPriority.Hero < ArtworkPriority.Hover &&
        ArtworkPriority.Hover < ArtworkPriority.BrowseVisible &&
        ArtworkPriority.BrowseVisible < ArtworkPriority.TileVisible &&
        ArtworkPriority.TileVisible < ArtworkPriority.TileDeferred,
    );
  });
});

describe("YgoProDeckRateLimiter tiered scheduling", () => {
  it("gates related-card tiles while Hero artwork is in flight and wakes immediately on Hero load", async () => {
    const limiter = new YgoProDeckRateLimiter({
      minSpacingMs: 2,
      heroGateMaxWaitMs: 80,
    });
    const heroUrl =
      "https://images.ygoprodeck.com/images/cards_cropped/89631139.jpg";
    const tileUrl =
      "https://images.ygoprodeck.com/images/cards_cropped/46986414.jpg";

    const heroEl = new MockArtworkElement({
      "data-artwork-url": heroUrl,
      "data-card-id": "89631139",
      "data-fallback-src": "data:image/svg+xml,hero-fallback",
      "data-priority": "hero",
    });
    const tileEl = new MockArtworkElement({
      "data-artwork-url": tileUrl,
      "data-card-id": "46986414",
      "data-fallback-src": "data:image/svg+xml,tile-fallback",
      "data-priority": "tile",
    });

    limiter.beginBatch();
    // Deliberately schedule Tile BEFORE Hero to verify priority ordering.
    limiter.scheduleElement(asElement(tileEl), { isVisible: true });
    limiter.scheduleElement(asElement(heroEl), { isVisible: true });
    limiter.endBatch();

    // Hero dispatches first; Tile stays on fallback while Hero is in flight.
    assert.equal(heroEl.getAttribute("href"), heroUrl);
    assert.equal(
      tileEl.getAttribute("href"),
      "data:image/svg+xml,tile-fallback",
    );
    assert.equal(limiter.hasActiveHeroOrHover(), true);

    // Wait past minSpacingMs while Hero is STILL in flight:
    // the Hero-in-flight gate must keep Tile parked.
    await sleep(10);
    assert.equal(
      tileEl.getAttribute("href"),
      "data:image/svg+xml,tile-fallback",
      "Tile must not dispatch while Hero artwork is still downloading",
    );
    assert.ok(limiter.getTelemetry().heroGateBlockedCount >= 1);

    // Hero finishes loading -> hero idle waiter resolves AND Tile dispatches immediately.
    const heroIdlePromise = limiter.waitForHeroIdle(200);
    heroEl.emit("load");
    await heroIdlePromise;
    assert.equal(limiter.hasActiveHeroOrHover(), false);

    // Microtask pump dispatches Tile immediately (spacing already elapsed).
    await sleep(5);
    assert.equal(
      tileEl.getAttribute("href"),
      tileUrl,
      "Tile must dispatch immediately after Hero settles",
    );
    tileEl.emit("load");
  });

  it("unblocks tiles automatically after the bounded hero-gate timeout if Hero stalls", async () => {
    const limiter = new YgoProDeckRateLimiter({
      minSpacingMs: 2,
      heroGateMaxWaitMs: 20,
    });
    const heroUrl =
      "https://images.ygoprodeck.com/images/cards_cropped/23995346.jpg";
    const tileUrl =
      "https://images.ygoprodeck.com/images/cards_cropped/38033121.jpg";

    const heroEl = new MockArtworkElement({
      "data-artwork-url": heroUrl,
      "data-card-id": "23995346",
      "data-fallback-src": "data:image/svg+xml,hero-fb",
      "data-priority": "hero",
    });
    const tileEl = new MockArtworkElement({
      "data-artwork-url": tileUrl,
      "data-card-id": "38033121",
      "data-fallback-src": "data:image/svg+xml,tile-fb",
      "data-priority": "tile",
    });

    limiter.beginBatch();
    limiter.scheduleElement(asElement(heroEl), { isVisible: true });
    limiter.scheduleElement(asElement(tileEl), { isVisible: true });
    limiter.endBatch();

    assert.equal(heroEl.getAttribute("href"), heroUrl);
    await sleep(8);
    assert.equal(tileEl.getAttribute("href"), "data:image/svg+xml,tile-fb");

    // Once heroGateMaxWaitMs elapses, Tile unblocks even though Hero has not settled yet.
    await sleep(22);
    assert.equal(tileEl.getAttribute("href"), tileUrl);
    heroEl.emit("load");
    tileEl.emit("load");
  });

  it("allows interactive Hover artwork to dispatch without waiting for a slow Hero", async () => {
    const limiter = new YgoProDeckRateLimiter({
      minSpacingMs: 2,
      heroGateMaxWaitMs: 80,
    });
    const heroUrl =
      "https://images.ygoprodeck.com/images/cards_cropped/37818794.jpg";
    const hoverUrl =
      "https://images.ygoprodeck.com/images/cards_cropped/10045474.jpg";

    const heroEl = new MockArtworkElement({
      "data-artwork-url": heroUrl,
      "data-card-id": "37818794",
      "data-fallback-src": "data:image/svg+xml,hero-fb",
      "data-priority": "hero",
    });
    const hoverEl = new MockArtworkElement({
      "data-artwork-url": hoverUrl,
      "data-card-id": "10045474",
      "data-fallback-src": "data:image/svg+xml,hover-fb",
      "data-priority": "hover",
    });

    limiter.scheduleElement(asElement(heroEl), { isVisible: true });
    await sleep(2);
    assert.equal(heroEl.getAttribute("href"), heroUrl);

    limiter.scheduleElement(asElement(hoverEl), { isVisible: true });
    await sleep(10);
    assert.equal(
      hoverEl.getAttribute("href"),
      hoverUrl,
      "Hover preview must not be blocked behind an in-flight Hero download",
    );
    heroEl.emit("load");
    hoverEl.emit("load");
  });

  it("parks off-screen TileDeferred elements with zero network dispatches until promoted to visible, while still honoring memory cache hits", async () => {
    const limiter = new YgoProDeckRateLimiter({
      minSpacingMs: 2,
      heroGateMaxWaitMs: 80,
    });
    const offscreenUrl =
      "https://images.ygoprodeck.com/images/cards_cropped/14558127.jpg";
    const cachedUrl =
      "https://images.ygoprodeck.com/images/cards_cropped/23434538.jpg";

    limiter.markCached(cachedUrl, cachedUrl);

    const offscreenEl = new MockArtworkElement({
      "data-artwork-url": offscreenUrl,
      "data-card-id": "14558127",
      "data-fallback-src": "data:image/svg+xml,offscreen-fb",
      "data-priority": "tile",
    });
    const cachedOffscreenEl = new MockArtworkElement({
      "data-artwork-url": cachedUrl,
      "data-card-id": "23434538",
      "data-fallback-src": "data:image/svg+xml,cached-fb",
      "data-priority": "tile",
    });

    limiter.scheduleElement(asElement(offscreenEl), { isVisible: false });
    limiter.scheduleElement(asElement(cachedOffscreenEl), { isVisible: false });

    await sleep(10);
    // Cached off-screen tile paints immediately with 0 network dispatches.
    assert.equal(cachedOffscreenEl.getAttribute("href"), cachedUrl);
    // Uncached off-screen tile stays parked at TileDeferred with 0 dispatches.
    assert.equal(
      offscreenEl.getAttribute("href"),
      "data:image/svg+xml,offscreen-fb",
    );
    assert.equal(limiter.getTelemetry().dispatchedCount, 0);
    assert.equal(limiter.getTelemetry().deferredQueueLength, 1);
    assert.equal(limiter.getTelemetry().pendingQueueLength, 0);

    // Scrolling into view promotes TileDeferred -> TileVisible and dispatches immediately.
    limiter.setElementVisibility(asElement(offscreenEl), true);
    await sleep(5);
    assert.equal(offscreenEl.getAttribute("href"), offscreenUrl);
    assert.equal(limiter.getTelemetry().dispatchedCount, 1);
    assert.equal(limiter.getTelemetry().deferredQueueLength, 0);
    offscreenEl.emit("load");
  });

  it("falls back immediately without network dispatches for uncached artwork while offline", async () => {
    const originalNavigator = Object.getOwnPropertyDescriptor(
      globalThis,
      "navigator",
    );
    Object.defineProperty(globalThis, "navigator", {
      configurable: true,
      value: { onLine: false },
    });
    try {
      const limiter = new YgoProDeckRateLimiter({ minSpacingMs: 2 });
      const artworkUrl =
        "https://images.ygoprodeck.com/images/cards_cropped/33420078.jpg";
      const fallback = "data:image/svg+xml,offline-fallback";
      const el = new MockArtworkElement({
        "data-artwork-url": artworkUrl,
        "data-card-id": "33420078",
        "data-fallback-src": fallback,
        "data-priority": "hero",
      });

      limiter.scheduleElement(asElement(el), { isVisible: true });
      await sleep(8);

      assert.equal(
        el.getAttribute("href"),
        fallback,
        "offline uncached artwork must use the data-fallback-src placeholder",
      );
      assert.equal(el.getAttribute("data-artwork-state"), "fallback");
      assert.equal(el.getAttribute("data-artwork-error"), "true");
      const telemetry = limiter.getTelemetry();
      assert.equal(telemetry.dispatchedCount, 0);
      assert.equal(telemetry.pendingQueueLength, 0);
      assert.equal(telemetry.fallbackCount, 1);
      assert.equal(limiter.isCached(artworkUrl), false);
    } finally {
      if (originalNavigator) {
        Object.defineProperty(globalThis, "navigator", originalNavigator);
      } else {
        delete (globalThis as { navigator?: unknown }).navigator;
      }
    }
  });

  it("uses the synchronous localStorage URL hint for 0ms fast-path without opening Cache Storage", async () => {
    const hintedUrl =
      "https://images.ygoprodeck.com/images/cards_cropped/22222222.jpg";
    const freshUrl =
      "https://images.ygoprodeck.com/images/cards_cropped/33333333.jpg";

    const originalCaches = Object.getOwnPropertyDescriptor(
      globalThis,
      "caches",
    );
    const originalNavigator = Object.getOwnPropertyDescriptor(
      globalThis,
      "navigator",
    );
    const originalLocalStorage = Object.getOwnPropertyDescriptor(
      globalThis,
      "localStorage",
    );

    const stored = new Map<string, string>([
      [ARTWORK_LOCAL_STORAGE_KEY, JSON.stringify([hintedUrl])],
    ]);
    let openCalls = 0;
    let deleteCalls = 0;
    let putCalls = 0;

    Object.defineProperty(globalThis, "caches", {
      configurable: true,
      writable: true,
      value: {
        open: async () => {
          openCalls += 1;
          return {
            keys: async () => [],
            match: async () => undefined,
            delete: async () => {
              deleteCalls += 1;
              return true;
            },
            put: async () => {
              putCalls += 1;
            },
          };
        },
      },
    });
    Object.defineProperty(globalThis, "navigator", {
      configurable: true,
      value: { serviceWorker: { controller: {} } },
    });
    Object.defineProperty(globalThis, "localStorage", {
      configurable: true,
      writable: true,
      value: {
        getItem: (key: string) => stored.get(key) ?? null,
        setItem: (key: string, value: string) => {
          stored.set(key, value);
        },
      },
    });

    try {
      const limiter = new YgoProDeckRateLimiter({ minSpacingMs: 2 });
      const el = new MockArtworkElement({
        "data-artwork-url": hintedUrl,
        "data-card-id": "22222222",
        "data-fallback-src": "data:image/svg+xml,cached-fb",
        "data-priority": "tile",
      });

      limiter.scheduleElement(asElement(el), { isVisible: true });
      await sleep(8);

      assert.equal(
        el.getAttribute("href"),
        hintedUrl,
        "localStorage URL hint must assign src/href immediately for the browser HTTP cache",
      );
      const telemetry = limiter.getTelemetry();
      assert.equal(telemetry.dispatchedCount, 0);
      assert.equal(telemetry.cacheHits, 1);
      assert.equal(telemetry.memoryCacheHits, 1);
      assert.equal(limiter.isCached(freshUrl), false);
      assert.equal(
        openCalls,
        0,
        "art-pointer must never open ygo-ygoprodeck-artwork-v1 Cache Storage",
      );
      assert.equal(deleteCalls, 0);
      assert.equal(putCalls, 0);
    } finally {
      if (originalCaches) {
        Object.defineProperty(globalThis, "caches", originalCaches);
      } else {
        delete (globalThis as { caches?: unknown }).caches;
      }
      if (originalNavigator) {
        Object.defineProperty(globalThis, "navigator", originalNavigator);
      } else {
        delete (globalThis as { navigator?: unknown }).navigator;
      }
      if (originalLocalStorage) {
        Object.defineProperty(globalThis, "localStorage", originalLocalStorage);
      } else {
        delete (globalThis as { localStorage?: unknown }).localStorage;
      }
    }
  });

  it("dispatches Hero ahead of Tile without any Cache Storage inspection", async () => {
    const heroUrl =
      "https://images.ygoprodeck.com/images/cards_cropped/74677422.jpg";
    const tileUrl =
      "https://images.ygoprodeck.com/images/cards_cropped/55144522.jpg";

    const originalCaches = Object.getOwnPropertyDescriptor(
      globalThis,
      "caches",
    );
    let openCalls = 0;
    Object.defineProperty(globalThis, "caches", {
      configurable: true,
      writable: true,
      value: {
        open: async () => {
          openCalls += 1;
          return {
            keys: async () => [],
            match: async () => undefined,
            delete: async () => true,
          };
        },
      },
    });

    try {
      const limiter = new YgoProDeckRateLimiter({
        minSpacingMs: 2,
        heroGateMaxWaitMs: 80,
      });
      const heroEl = new MockArtworkElement({
        "data-artwork-url": heroUrl,
        "data-card-id": "74677422",
        "data-fallback-src": "data:image/svg+xml,hero-fb",
        "data-priority": "hero",
      });
      const tileEl = new MockArtworkElement({
        "data-artwork-url": tileUrl,
        "data-card-id": "55144522",
        "data-fallback-src": "data:image/svg+xml,tile-fb",
        "data-priority": "tile",
      });

      limiter.beginBatch();
      limiter.scheduleElement(asElement(heroEl), { isVisible: true });
      limiter.scheduleElement(asElement(tileEl), { isVisible: true });
      limiter.endBatch();

      await sleep(8);
      assert.equal(heroEl.getAttribute("href"), heroUrl);
      assert.equal(
        tileEl.getAttribute("href"),
        "data:image/svg+xml,tile-fb",
        "Tile must wait behind the Hero dispatch",
      );
      assert.equal(limiter.getTelemetry().dispatchedCount, 1);
      heroEl.emit("load");
      await sleep(10);
      assert.equal(tileEl.getAttribute("href"), tileUrl);
      tileEl.emit("load");
      assert.equal(openCalls, 0);
    } finally {
      if (originalCaches) {
        Object.defineProperty(globalThis, "caches", originalCaches);
      } else {
        delete (globalThis as { caches?: unknown }).caches;
      }
    }
  });

  it("exposes bounded hero-gate timeout and Tier 4 preload batching/saveData policies", () => {
    assert.equal(HERO_GATE_MAX_WAIT_MS, 1200);
    assert.equal(S10_PRELOAD_BATCH_SIZE, 3);
    assert.equal(shouldSkipBackgroundAssetPreload(undefined), false);
    assert.equal(shouldSkipBackgroundAssetPreload({ saveData: false, effectiveType: "4g" }), false);
    assert.equal(shouldSkipBackgroundAssetPreload({ saveData: true, effectiveType: "4g" }), true);
    assert.equal(shouldSkipBackgroundAssetPreload({ saveData: false, effectiveType: "2g" }), true);
    assert.equal(shouldSkipBackgroundAssetPreload({ saveData: false, effectiveType: "slow-2g" }), true);
  });
});

describe("Home page pre-emptive sequential loading & loading animations", () => {
  it("preloads top-to-bottom without waiting for scroll, promotes visible jumps, flows forward from anchor, wraps back, and respects Save-Data", () => {
    const loaded = new Set<number>();
    const visible = new Set<number>();

    // Normal sequential reading order without scrolling: 0 -> 1 -> 2
    assert.equal(pickNextHomeChapterIndex(7, loaded, visible, false, 0), 0);
    loaded.add(0);
    assert.equal(pickNextHomeChapterIndex(7, loaded, visible, false, 1), 1);

    // User jumps straight down to Chapters 4 & 5 -> topmost visible chapter (4) wins immediately!
    visible.add(5);
    visible.add(4);
    assert.equal(pickNextHomeChapterIndex(7, loaded, visible, false, 4), 4);
    loaded.add(4);
    assert.equal(pickNextHomeChapterIndex(7, loaded, visible, false, 4), 5);
    loaded.add(5);

    // Once visible chapters finish, pre-emptively preloads forward from anchor (6),
    // then wraps back around to earlier skipped chapters (1 -> 2 -> 3) so all finish!
    assert.equal(pickNextHomeChapterIndex(7, loaded, visible, false, 4), 6);
    loaded.add(6);
    assert.equal(pickNextHomeChapterIndex(7, loaded, visible, false, 4), 1);
    loaded.add(1);
    assert.equal(pickNextHomeChapterIndex(7, loaded, visible, false, 4), 2);
    loaded.add(2);
    assert.equal(pickNextHomeChapterIndex(7, loaded, visible, false, 4), 3);
    loaded.add(3);
    assert.equal(pickNextHomeChapterIndex(7, loaded, visible, false, 4), null);

    // Under explicit Save-Data: stops speculative off-screen preloading, but still loads visible chapters
    const saveDataLoaded = new Set<number>([0]);
    visible.clear();
    assert.equal(
      pickNextHomeChapterIndex(7, saveDataLoaded, visible, true, 0),
      null,
    );
    visible.add(6);
    assert.equal(
      pickNextHomeChapterIndex(7, saveDataLoaded, visible, true, 6),
      6,
    );

    assert.equal(isHomeSaveDataEnabled({ saveData: true }), true);
    assert.equal(isHomeSaveDataEnabled({ effectiveType: "2g" }), false);
    assert.equal(isConstrainedHomeConnection({ saveData: true }), true);
    assert.equal(isConstrainedHomeConnection({ effectiveType: "2g" }), true);
    assert.equal(isConstrainedHomeConnection({ effectiveType: "4g" }), false);
    assert.ok(
      HOME_APP_PRELOAD_FALLBACK_MS >= 10_000 &&
        HOME_APP_PRELOAD_FALLBACK_MS <= 30_000,
    );
    assert.equal(HOME_CHAPTER_PIPELINE_CONCURRENCY, 2);
  });

  it("waits for all Home screenshots before auto-downloading WASM, pipelines 2 chapters to hide RTT pending gaps, and wakes immediately on app-launcher selection", () => {
    const mainTsPath = path.resolve(
      path.dirname(fileURLToPath(import.meta.url)),
      "../src/main.ts",
    );
    const mainTs = fs.readFileSync(mainTsPath, "utf8");
    assert.ok(mainTs.includes("homeImagesReadyPromise"));
    assert.ok(mainTs.includes("onPointerDownAppTrigger"));
    assert.ok(mainTs.includes("HOME_CHAPTER_PIPELINE_CONCURRENCY"));
    assert.ok(mainTs.includes("awaitHomeImageNetworkReady"));
    assert.ok(mainTs.includes("HOME_APP_PRELOAD_FALLBACK_MS"));
  });

  it("updates data-deferred-* attributes without un-parking deferred Home chapter pictures when applying themes", () => {
    const theme = findHomeThemeBySlug("sky-striker-raye");
    assert.ok(theme);

    const sourceAttrs = new Map<string, string>();
    const imgAttrs = new Map<string, string>();
    const mockDoc = {
      documentElement: { dataset: {} as Record<string, string | undefined> },
      querySelectorAll: () => [
        {
          getAttribute: (name: string) =>
            name === "data-home-stem"
              ? "card-matches"
              : name === "data-deferred-picture"
                ? "true"
                : null,
          querySelector: (selector: string) =>
            selector === 'source[type="image/avif"]'
              ? {
                  setAttribute: (k: string, v: string) => {
                    sourceAttrs.set(k, v);
                  },
                }
              : {
                  setAttribute: (k: string, v: string) => {
                    imgAttrs.set(k, v);
                  },
                },
        },
      ],
    };

    assert.equal(applyHomeThemeToDocument(mockDoc, theme), 1);
    assert.equal(sourceAttrs.has("srcset"), false);
    assert.ok(
      sourceAttrs
        .get("data-deferred-srcset")
        ?.includes("/images/home/sky-striker-raye/card-matches.avif"),
    );
    assert.equal(imgAttrs.has("src"), false);
    assert.equal(imgAttrs.has("srcset"), false);
    assert.equal(
      imgAttrs.get("data-deferred-src"),
      "/images/home/sky-striker-raye/card-matches.webp",
    );
    assert.ok(imgAttrs.get("alt")?.length);
  });

  it("defines shimmer, spinner, and smooth fade-in loading states on .home-shot-fade in landing.css", () => {
    const landingCssPath = path.resolve(
      path.dirname(fileURLToPath(import.meta.url)),
      "../styles/landing.css",
    );
    const css = fs.readFileSync(landingCssPath, "utf8");
    assert.ok(css.includes('&[data-img-state="loading"]'));
    assert.ok(css.includes('&[data-img-state="loaded"]'));
    assert.ok(css.includes("@keyframes homeShotShimmer"));
    assert.ok(css.includes("@keyframes homeShotSpin"));
  });
});

describe("artwork placeholder visibility and reduced-motion invariants", () => {
  it("schedules offscreen deferred placeholders as non-animating until visibility promotion", async () => {
    const limiter = new YgoProDeckRateLimiter({ minSpacingMs: 2 });
    const offscreenUrl =
      "https://images.ygoprodeck.com/images/cards_cropped/14558127.jpg";
    const offscreenEl = new MockArtworkElement({
      "data-artwork-url": offscreenUrl,
      "data-card-id": "14558127",
      "data-fallback-src": "data:image/svg+xml,offscreen-fb",
      "data-priority": "tile",
    });

    limiter.scheduleElement(asElement(offscreenEl), { isVisible: false });
    assert.equal(offscreenEl.getAttribute("data-artwork-visible"), "false");
    assert.equal(offscreenEl.getAttribute("data-artwork-state"), "placeholder");
    assert.equal(limiter.getTelemetry().dispatchedCount, 0);

    limiter.setElementVisibility(asElement(offscreenEl), true);
    assert.equal(offscreenEl.getAttribute("data-artwork-visible"), "true");
    assert.equal(offscreenEl.getAttribute("data-artwork-state"), "loading");
    await sleep(5);
    assert.equal(offscreenEl.getAttribute("href"), offscreenUrl);
    offscreenEl.emit("load");
  });

  it("gates tile shimmer/ring animations on visibility and keeps loading animations live under reduced motion", () => {
    const stylesCssPath = path.resolve(
      path.dirname(fileURLToPath(import.meta.url)),
      "../styles.css",
    );
    const css = fs
      .readFileSync(stylesCssPath, "utf8")
      .replace(/\/\*[\s\S]*?\*\//g, "");

    interface CssRule {
      media: string | null;
      selector: string;
      body: string;
    }
    const rules: CssRule[] = [];
    const scan = (start: number, end: number, media: string | null): void => {
      let index = start;
      while (index < end) {
        while (index < end && /\s/.test(css[index])) index += 1;
        if (index >= end) return;
        if (css.startsWith("/*", index)) {
          const close = css.indexOf("*/", index + 2);
          index = close < 0 ? end : close + 2;
          continue;
        }
        if (css.startsWith("@media", index)) {
          const open = css.indexOf("{", index);
          if (open < 0) return;
          const condition = css.slice(index + 6, open).trim();
          let depth = 1;
          let cursor = open + 1;
          while (cursor < end && depth > 0) {
            if (css[cursor] === "{") depth += 1;
            else if (css[cursor] === "}") depth -= 1;
            cursor += 1;
          }
          scan(open + 1, cursor - 1, condition);
          index = cursor;
          continue;
        }
        if (css[index] === "@") {
          const open = css.indexOf("{", index);
          const semi = css.indexOf(";", index);
          if (open < 0 || (semi >= 0 && semi < open)) {
            index = semi < 0 ? end : semi + 1;
            continue;
          }
          let depth = 1;
          let cursor = open + 1;
          while (cursor < end && depth > 0) {
            if (css[cursor] === "{") depth += 1;
            else if (css[cursor] === "}") depth -= 1;
            cursor += 1;
          }
          index = cursor;
          continue;
        }
        const open = css.indexOf("{", index);
        if (open < 0 || open >= end) return;
        const selector = css.slice(index, open).trim();
        let depth = 1;
        let cursor = open + 1;
        while (cursor < end && depth > 0) {
          if (css[cursor] === "{") depth += 1;
          else if (css[cursor] === "}") depth -= 1;
          cursor += 1;
        }
        const body = css.slice(open + 1, cursor - 1);
        rules.push({ media, selector, body });
        index = cursor;
      }
    };
    scan(0, css.length, null);

    const animationRules = rules.filter(
      (rule) =>
        rule.selector.includes(".mdm-tile-art-wrap") &&
        /animation(?:-name)?\s*:/.test(rule.body) &&
        /ygo-art-(?:shimmer-sweep|ring-spin)/.test(rule.body),
    );
    assert.ok(animationRules.length >= 2);
    for (const rule of animationRules) {
      assert.equal(rule.media, null);
      const selectors = rule.selector.split(",").map((part) => part.trim());
      assert.ok(selectors.length > 0);
      for (const selector of selectors) {
        assert.ok(
          selector.includes('.mdm-tile-art-wrap[data-artwork-visible="true"]'),
          `animation selector must require visible artwork: ${selector}`,
        );
      }
    }

    const reducedMotionRules = rules.filter((rule) =>
      (rule.media ?? "").includes("prefers-reduced-motion"),
    );
    const loadingLiveSelectors = [
      ".mdm-tile-art-wrap::before",
      ".mdm-tile-art-wrap::after",
      ".card-list-loading-spinner",
      ".ygo-art-skeleton-shimmer",
      ".ygo-art-skeleton-pulse-ring",
      ".ygo-art-skeleton-pulse-core",
    ];
    for (const rule of reducedMotionRules) {
      for (const selector of loadingLiveSelectors) {
        if (!rule.selector.includes(selector)) continue;
        assert.ok(
          !/animation(?:-name)?\s*:\s*none/i.test(rule.body),
          `reduced motion must keep functional loading animation live for ${selector}`,
        );
      }
    }

    const skeletonLoadingRules = rules.filter(
      (rule) =>
        /animation(?:-name)?\s*:/.test(rule.body) &&
        /ygo-(?:svg-art-shimmer|art-ring-spin(?:-reverse)?)/.test(rule.body) &&
        /data-artwork-state="loading"|:not\(/.test(rule.selector),
    );
    assert.ok(skeletonLoadingRules.length >= 3);
    for (const rule of skeletonLoadingRules) {
      assert.equal(
        rule.media,
        null,
        `functional loading animation must be unconditional: ${rule.selector}`,
      );
      assert.ok(
        rule.selector.includes('.mdm-tile-art-wrap[data-artwork-visible="true"]') ||
          rule.selector.includes(".ygo-card-artwork-image"),
        `loading animation must be gated on an artwork loading state: ${rule.selector}`,
      );
    }

    const restingTileRules = rules.filter(
      (rule) =>
        rule.selector.includes(".mdm-tile-art-wrap[data-artwork-visible=\"false\"]") &&
        /animation\s*:\s*none/.test(rule.body),
    );
    assert.ok(
      restingTileRules.length >= 1,
      "resting tile artwork must keep animations stopped at rest",
    );
  });

  it("loads artwork through the browser HTTP cache with no SW warm requests or Cache Storage writes after controllerchange", async () => {
    const heroUrl =
      "https://images.ygoprodeck.com/images/cards_cropped/24640001.jpg";
    const originalNavigator = Object.getOwnPropertyDescriptor(
      globalThis,
      "navigator",
    );
    const originalCaches = Object.getOwnPropertyDescriptor(
      globalThis,
      "caches",
    );
    const originalFetch = Object.getOwnPropertyDescriptor(globalThis, "fetch");

    const listeners = new Map<string, Array<() => void>>();
    const container = {
      controller: null as unknown,
      addEventListener: (type: string, listener: () => void) => {
        const list = listeners.get(type) ?? [];
        list.push(listener);
        listeners.set(type, list);
      },
      removeEventListener: () => {},
    };
    let openCalls = 0;
    let fetchCalls = 0;

    Object.defineProperty(globalThis, "navigator", {
      configurable: true,
      value: { serviceWorker: container },
    });
    Object.defineProperty(globalThis, "caches", {
      configurable: true,
      writable: true,
      value: {
        open: async () => {
          openCalls += 1;
          return {
            keys: async () => [],
            match: async () => undefined,
            put: async () => {},
          };
        },
      },
    });
    Object.defineProperty(globalThis, "fetch", {
      configurable: true,
      writable: true,
      value: async () => {
        fetchCalls += 1;
        return new Response(new Uint8Array([0xff, 0xd8, 0xff]));
      },
    });

    try {
      const limiter = new YgoProDeckRateLimiter({ minSpacingMs: 2 });
      const heroEl = new MockArtworkElement({
        "data-artwork-url": heroUrl,
        "data-card-id": "24640001",
        "data-fallback-src": "data:image/svg+xml,hero-fb",
        "data-priority": "hero",
      });

      limiter.scheduleElement(asElement(heroEl), { isVisible: true });
      await sleep(8);
      assert.equal(heroEl.getAttribute("href"), heroUrl);

      // The SW takes control while the pre-control image is still in flight.
      container.controller = {};
      for (const listener of listeners.get("controllerchange") ?? []) {
        listener();
      }
      assert.equal(heroEl.getAttribute("data-artwork-state"), "loading");

      heroEl.emit("load");
      assert.equal(heroEl.getAttribute("data-artwork-state"), "loaded");
      assert.equal(limiter.isCached(heroUrl), true);

      await sleep(200);
      assert.equal(
        openCalls,
        0,
        "settled artwork must not be persisted into Cache Storage",
      );
      assert.equal(
        fetchCalls,
        0,
        "art-pointer must rely on the element HTTP load, not SW warm fetches",
      );
      assert.equal(
        listeners.get("controllerchange")?.length ?? 0,
        0,
        "art-pointer must not register SW warm listeners",
      );
    } finally {
      if (originalNavigator) {
        Object.defineProperty(globalThis, "navigator", originalNavigator);
      } else {
        delete (globalThis as { navigator?: unknown }).navigator;
      }
      if (originalCaches) {
        Object.defineProperty(globalThis, "caches", originalCaches);
      } else {
        delete (globalThis as { caches?: unknown }).caches;
      }
      if (originalFetch) {
        Object.defineProperty(globalThis, "fetch", originalFetch);
      } else {
        delete (globalThis as { fetch?: unknown }).fetch;
      }
    }
  });
});
