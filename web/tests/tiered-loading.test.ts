import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import {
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

  it("prevents a fast-settling Tile CacheStorage check from preempting an unsettled Hero CacheStorage check", async () => {
    const heroUrl =
      "https://images.ygoprodeck.com/images/cards_cropped/74677422.jpg";
    const tileUrl =
      "https://images.ygoprodeck.com/images/cards_cropped/55144522.jpg";

    let resolveHeroCacheMatch: ((v: Response | undefined) => void) | null =
      null;
    const origCaches = globalThis.caches;
    Object.defineProperty(globalThis, "caches", {
      configurable: true,
      writable: true,
      value: {
        open: async () => ({
          keys: async () => [],
          match: async (req: Request | string) => {
            const key = typeof req === "string" ? req : req.url;
            if (key === heroUrl) {
              return await new Promise<Response | undefined>((resolve) => {
                resolveHeroCacheMatch = resolve;
              });
            }
            // Tile resolves immediately (cache miss) BEFORE Hero!
            return undefined;
          },
          delete: async () => true,
        }),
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

      // Tile's CacheStorage miss resolves first, but Hero is still checking CacheStorage ->
      // Tile MUST wait and not steal slot 0!
      await sleep(8);
      assert.equal(
        tileEl.getAttribute("href"),
        "data:image/svg+xml,tile-fb",
        "Tile must not dispatch ahead of an unsettled Hero CacheStorage check",
      );
      assert.equal(limiter.getTelemetry().dispatchedCount, 0);

      // Now Hero's CacheStorage miss resolves -> Hero dispatches FIRST!
      assert.ok(resolveHeroCacheMatch !== null);
      (resolveHeroCacheMatch as (v: Response | undefined) => void)(undefined);
      await sleep(5);
      assert.equal(heroEl.getAttribute("href"), heroUrl);
      assert.equal(tileEl.getAttribute("href"), "data:image/svg+xml,tile-fb");
      heroEl.emit("load");
      await sleep(10);
      assert.equal(tileEl.getAttribute("href"), tileUrl);
      tileEl.emit("load");
    } finally {
      Object.defineProperty(globalThis, "caches", {
        configurable: true,
        writable: true,
        value: origCaches,
      });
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
