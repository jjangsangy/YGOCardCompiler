import {
  ARTWORK_CACHE_STORAGE_NAME,
  type AssetManifest,
  type ManifestArtPointer,
  MAX_CARDS_PER_SECOND,
  MAX_PAGE_DOWNLOAD_CARDS,
  MIN_REQUEST_SPACING_MS,
  type RateLimiterTelemetry,
  resolveCardArtSliceUrl,
  resolveYgoProDeckCroppedUrl,
  resolveYgoProDeckFullUrl,
  YgoProDeckRateLimiter,
} from "./art-pointer";
import {
  type IndexLoadTelemetry,
  loadIndexBinWithCache,
} from "./index-idb-cache";
import {
  ensureArtServiceWorkerReady,
  getSwArtTelemetry,
  type SwArtTelemetry,
} from "./sw-client";

export const ART_CACHE_NAME = ARTWORK_CACHE_STORAGE_NAME;

export {
  ensureArtServiceWorkerReady,
  getSwArtTelemetry,
  loadIndexBinWithCache,
  MAX_CARDS_PER_SECOND,
  MAX_PAGE_DOWNLOAD_CARDS,
  MIN_REQUEST_SPACING_MS,
  resolveCardArtSliceUrl,
  resolveYgoProDeckCroppedUrl,
  resolveYgoProDeckFullUrl,
  YgoProDeckRateLimiter,
  type AssetManifest,
  type IndexLoadTelemetry,
  type ManifestArtPointer,
  type RateLimiterTelemetry,
  type SwArtTelemetry,
};

export interface ArtRangeTelemetry {
  objectUrl: string | null;
  source: "ygoprodeck-rate-limited" | "cache-hit" | "placeholder";
  httpStatus: number;
  chunkId: number;
  startByte: number;
  endByte: number;
  byteLength: number;
  validWebp: boolean;
}

const globalRateLimiter = new YgoProDeckRateLimiter();
let observerInstalled = false;
let wheelHandlerInstalled = false;

function installLoreBoxWheelHandler(): void {
  if (wheelHandlerInstalled || typeof document === "undefined") {
    return;
  }
  wheelHandlerInstalled = true;

  document.addEventListener(
    "wheel",
    (evt: WheelEvent) => {
      const target = evt.target;
      if (!(target instanceof Element)) {
        return;
      }
      const loreBox = target.closest(".ygo-lore-box") as HTMLElement | null;
      if (!loreBox) {
        return;
      }
      const maxScroll = loreBox.scrollHeight - loreBox.clientHeight;
      if (maxScroll <= 0) {
        return;
      }
      let dy = evt.deltaY;
      if (evt.deltaMode === 1) {
        dy *= 24;
      } else if (evt.deltaMode === 2) {
        dy *= loreBox.clientHeight;
      }
      if (dy === 0) {
        return;
      }
      const atTop = loreBox.scrollTop <= 0 && dy < 0;
      const atBottom = loreBox.scrollTop >= maxScroll - 0.5 && dy > 0;
      if (!atTop && !atBottom) {
        if (evt.cancelable) {
          evt.preventDefault();
        }
        evt.stopPropagation();
        loreBox.scrollTop = Math.max(
          0,
          Math.min(maxScroll, loreBox.scrollTop + dy),
        );
      }
    },
    { passive: false, capture: true },
  );
}

function installArtworkDomObserver(): void {
  if (observerInstalled || typeof document === "undefined") {
    return;
  }
  observerInstalled = true;

  const resetLoreBoxScroll = (root: ParentNode | Element) => {
    if (root instanceof HTMLElement && root.classList.contains("ygo-lore-box")) {
      root.scrollTop = 0;
    }
    root.querySelectorAll(".ygo-lore-box").forEach((box) => {
      if (box instanceof HTMLElement) {
        box.scrollTop = 0;
      }
    });
  };

  const isHeroOrLoreElement = (el: Element): boolean =>
    el.classList.contains("ygo-svg-card") ||
    el.classList.contains("ygo-lore-box") ||
    el.classList.contains("ygo-card-artwork-image");

  const observer = new MutationObserver((mutations) => {
    const toSchedule = new Set<Element>();
    let shouldResetLoreScroll = false;

    for (const m of mutations) {
      if (
        m.type === "attributes" &&
        m.attributeName === "data-artwork-url" &&
        m.target instanceof Element
      ) {
        toSchedule.add(m.target);
      } else if (
        m.type === "attributes" &&
        m.attributeName === "data-card-id" &&
        m.target instanceof Element
      ) {
        if (m.target.hasAttribute("data-artwork-url")) {
          toSchedule.add(m.target);
        }
        if (isHeroOrLoreElement(m.target)) {
          shouldResetLoreScroll = true;
        }
      } else if (m.type === "childList") {
        for (let i = 0; i < m.addedNodes.length; i += 1) {
          const node = m.addedNodes[i];
          if (node instanceof Element) {
            if (node.hasAttribute("data-artwork-url")) {
              toSchedule.add(node);
            }
            const children = node.querySelectorAll("[data-artwork-url]");
            for (let j = 0; j < children.length; j += 1) {
              toSchedule.add(children[j]);
            }
            if (
              !shouldResetLoreScroll &&
              (isHeroOrLoreElement(node) ||
                node.querySelector(
                  ".ygo-svg-card, .ygo-lore-box, .ygo-card-artwork-image",
                ) !== null)
            ) {
              shouldResetLoreScroll = true;
            }
          }
        }
      }
    }

    if (toSchedule.size > 0) {
      globalRateLimiter.beginBatch();
      try {
        for (const el of toSchedule) {
          globalRateLimiter.scheduleElement(el);
        }
      } finally {
        globalRateLimiter.endBatch();
      }
    }

    if (shouldResetLoreScroll) {
      resetLoreBoxScroll(document);
    }
  });

  const startObserving = () => {
    const root = document.documentElement || document.body;
    if (!root) return;
    observer.observe(root, {
      childList: true,
      subtree: true,
      attributes: true,
      attributeFilter: ["data-artwork-url", "data-card-id"],
    });
    globalRateLimiter.scanRoot(document);
  };

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", startObserving, {
      once: true,
    });
  } else {
    startObserving();
  }
}

export function getRateLimiterTelemetry(): RateLimiterTelemetry {
  return globalRateLimiter.getTelemetry();
}

/**
 * Resolves a card's remote cropped artwork URL from `images.ygoprodeck.com`
 * governed by the 15 cards/second rate limiter.
 */
export async function loadCardArtwork(
  cardId: number,
  _chunkId = 0,
  _offset = 0,
  _length = 0,
): Promise<ArtRangeTelemetry> {
  const url = resolveYgoProDeckCroppedUrl(cardId);
  if (!url) {
    return {
      objectUrl: null,
      source: "placeholder",
      httpStatus: 0,
      chunkId: 0,
      startByte: 0,
      endByte: 0,
      byteLength: 0,
      validWebp: false,
    };
  }

  const isCached = globalRateLimiter.isCached(url);
  return {
    objectUrl: url,
    source: isCached ? "cache-hit" : "ygoprodeck-rate-limited",
    httpStatus: 200,
    chunkId: 0,
    startByte: 0,
    endByte: 0,
    byteLength: 0,
    validWebp: true,
  };
}

export const loadCardArtRange = loadCardArtwork;

export function sleepMs(ms: number): Promise<void> {
  return new Promise((resolve) => {
    window.setTimeout(resolve, ms);
  });
}

declare global {
  interface Window {
    __YGO_STORAGE__: {
      loadIndexBinWithCache: typeof loadIndexBinWithCache;
      loadCardArtRange: typeof loadCardArtRange;
      loadCardArtwork: typeof loadCardArtwork;
      resolveCardArtSliceUrl: typeof resolveCardArtSliceUrl;
      resolveYgoProDeckCroppedUrl: typeof resolveYgoProDeckCroppedUrl;
      resolveYgoProDeckFullUrl: typeof resolveYgoProDeckFullUrl;
      ensureArtServiceWorkerReady: typeof ensureArtServiceWorkerReady;
      getSwArtTelemetry: typeof getSwArtTelemetry;
      getRateLimiterTelemetry: typeof getRateLimiterTelemetry;
      rateLimiter: YgoProDeckRateLimiter;
      sleepMs: typeof sleepMs;
    };
  }
}

export function registerYgoStorageBridge(): void {
  installArtworkDomObserver();
  installLoreBoxWheelHandler();
  window.__YGO_STORAGE__ = {
    loadIndexBinWithCache,
    loadCardArtRange,
    loadCardArtwork,
    resolveCardArtSliceUrl,
    resolveYgoProDeckCroppedUrl,
    resolveYgoProDeckFullUrl,
    ensureArtServiceWorkerReady,
    getSwArtTelemetry,
    getRateLimiterTelemetry,
    rateLimiter: globalRateLimiter,
    sleepMs,
  };
}
