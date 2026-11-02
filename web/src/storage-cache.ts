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
  EXPECTED_INDEX_SNAPSHOT_VERSION,
  extractYgoProDeckOverlayTriplets,
  formatStartDate60DaysAgo,
  type IndexLoadTelemetry,
  loadIndexBinWithCache,
  loadLocalPopularityWithCache,
  loadPopularityDataWithCache,
  loadPopularityOverlayFromNetwork,
  POPULARITY_TTL_MS,
  type PopularityLoadTelemetry,
} from "./index-idb-cache";
import {
  ensureArtServiceWorkerReady,
  getSwArtTelemetry,
  type SwArtTelemetry,
} from "./sw-client";

export const ART_CACHE_NAME = ARTWORK_CACHE_STORAGE_NAME;

export {
  ensureArtServiceWorkerReady,
  EXPECTED_INDEX_SNAPSHOT_VERSION,
  extractYgoProDeckOverlayTriplets,
  formatStartDate60DaysAgo,
  getSwArtTelemetry,
  loadIndexBinWithCache,
  loadLocalPopularityWithCache,
  loadPopularityDataWithCache,
  loadPopularityOverlayFromNetwork,
  MAX_CARDS_PER_SECOND,
  MAX_PAGE_DOWNLOAD_CARDS,
  MIN_REQUEST_SPACING_MS,
  POPULARITY_TTL_MS,
  resolveCardArtSliceUrl,
  resolveYgoProDeckCroppedUrl,
  resolveYgoProDeckFullUrl,
  YgoProDeckRateLimiter,
  type AssetManifest,
  type IndexLoadTelemetry,
  type ManifestArtPointer,
  type PopularityLoadTelemetry,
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
let hoverControllerInstalled = false;

const HOVER_TARGET_SELECTOR =
  ".mdm-card-tile[data-card-id], .psct-inspector-center .psct-entity-card[data-card-id], .visual-steps-list .psct-entity-card[data-card-id], #svg-card-container .psct-entity-card[data-card-id]";

let lastPointerType = "mouse";
let lastHoverTargetEl: Element | null = null;
let lastNotifiedTargetEl: Element | null = null;
let lastClientX = 0;
let lastClientY = 0;
let wasmHoverShowCallback:
  | ((cardId: number, clientX: number, clientY: number) => void)
  | null = null;
let wasmHoverDismissCallback: (() => void) | null = null;

function isCoarseTouchEnvironment(): boolean {
  if (lastPointerType === "touch") {
    return true;
  }
  if (
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function"
  ) {
    return window.matchMedia("(hover: none) and (pointer: coarse)").matches;
  }
  return false;
}

function hideHoverPreviewDomImmediate(): void {
  if (typeof document === "undefined") {
    return;
  }
  const preview = document.getElementById("card-hover-preview");
  if (preview) {
    preview.classList.remove("visible");
    preview.setAttribute("data-hover-visible", "false");
    preview.setAttribute("aria-hidden", "true");
  }
}

function resolveHoverAnchorElement(
  cardId: number,
  clientX: number,
  clientY: number,
): Element | null {
  if (typeof document === "undefined") {
    return null;
  }
  const idStr = String(cardId);

  if (
    lastHoverTargetEl?.isConnected &&
    lastHoverTargetEl.getAttribute("data-card-id") === idStr
  ) {
    const r = lastHoverTargetEl.getBoundingClientRect();
    if (r.width > 0 && r.height > 0) {
      return lastHoverTargetEl;
    }
  }

  if (
    (clientX > 0 || clientY > 0) &&
    typeof document.elementFromPoint === "function"
  ) {
    const hit = document.elementFromPoint(clientX, clientY);
    if (hit) {
      const candidate = hit.closest(HOVER_TARGET_SELECTOR);
      if (candidate && candidate.getAttribute("data-card-id") === idStr) {
        const r = candidate.getBoundingClientRect();
        if (r.width > 0 && r.height > 0) {
          lastHoverTargetEl = candidate;
          return candidate;
        }
      }
    }
  }

  const overlayModal = document.getElementById("search-overlay-modal");
  const isModalOpen = overlayModal?.classList.contains("open") ?? false;
  const candidates = document.querySelectorAll(HOVER_TARGET_SELECTOR);
  let best: Element | null = null;
  let bestScore = Number.POSITIVE_INFINITY;

  for (let i = 0; i < candidates.length; i += 1) {
    const el = candidates[i];
    if (el.getAttribute("data-card-id") !== idStr) {
      continue;
    }
    if (isModalOpen && overlayModal && !overlayModal.contains(el)) {
      continue;
    }
    const r = el.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0) {
      continue;
    }
    if (clientX > 0 || clientY > 0) {
      const cx = r.left + r.width * 0.5;
      const cy = r.top + r.height * 0.5;
      const dist = Math.hypot(cx - clientX, cy - clientY);
      if (dist < bestScore) {
        bestScore = dist;
        best = el;
      }
    } else {
      best = el;
      break;
    }
  }

  if (best) {
    lastHoverTargetEl = best;
  }
  return best;
}

/**
 * Computes viewport-clamped floating preview coordinates `[left, top, width, height, placementCode, verticalCode]`
 * where `placementCode` is `0` (`"right"`) or `1` (`"left"`), and `verticalCode` is `0` (`"center"`), `1` (`"top"`), or `2` (`"bottom"`).
 */
export function computeHoverPlacement(
  cardId: number,
  clientX: number,
  clientY: number,
): Float64Array | null {
  if (
    typeof window === "undefined" ||
    cardId <= 0 ||
    cardId === 99999999 ||
    isCoarseTouchEnvironment()
  ) {
    return null;
  }

  const anchor = resolveHoverAnchorElement(
    cardId,
    clientX || lastClientX,
    clientY || lastClientY,
  );
  if (!anchor) {
    return null;
  }

  let rect = anchor.getBoundingClientRect();
  if (
    anchor.classList.contains("psct-entity-card") &&
    typeof anchor.getClientRects === "function"
  ) {
    const rects = anchor.getClientRects();
    if (rects.length > 1) {
      const cx = clientX || lastClientX;
      const cy = clientY || lastClientY;
      let bestRect = rects[0];
      let bestDist = Number.POSITIVE_INFINITY;
      for (let i = 0; i < rects.length; i += 1) {
        const r = rects[i];
        if (r.width <= 0 || r.height <= 0) continue;
        const dx = cx < r.left ? r.left - cx : cx > r.right ? cx - r.right : 0;
        const dy = cy < r.top ? r.top - cy : cy > r.bottom ? cy - r.bottom : 0;
        const dist = Math.hypot(dx, dy);
        if (dist < bestDist) {
          bestDist = dist;
          bestRect = r;
        }
      }
      rect = bestRect;
    }
  }
  const vw = window.innerWidth;
  const vh = window.innerHeight;
  if (rect.width <= 0 || rect.height <= 0 || vw <= 0 || vh <= 0) {
    return null;
  }

  // When hovering an inline card entity inside `#svg-card-container`,
  // use the outer stage container's horizontal bounds so the floating card preview appears cleanly
  // alongside the left stage without obscuring the Hero Card lore box.
  const stageContainer = anchor.closest("#svg-card-container");
  const horizRect = stageContainer
    ? stageContainer.getBoundingClientRect()
    : rect;

  const margin = 12;
  const gap = 14;
  const stagePad = 12;
  const cardAspect = 813 / 1185;

  const maxAvailH = Math.max(200, vh - margin * 2);
  const targetH = Math.min(484, maxAvailH);
  let svgH = Math.max(160, targetH - stagePad);
  let svgW = Math.round(svgH * cardAspect);
  let pw = svgW + stagePad;
  let ph = svgH + stagePad;

  if (pw > vw - margin * 2) {
    pw = Math.max(150, vw - margin * 2);
    svgW = Math.max(138, pw - stagePad);
    svgH = Math.round(svgW / cardAspect);
    ph = svgH + stagePad;
  }

  const spaceRight = vw - horizRect.right - gap - margin;
  const spaceLeft = horizRect.left - gap - margin;
  let placementCode = 0; // 0 = right, 1 = left
  let left = 0;

  if (spaceRight >= pw) {
    placementCode = 0;
    left = Math.round(horizRect.right + gap);
  } else if (spaceLeft >= pw) {
    placementCode = 1;
    left = Math.round(horizRect.left - gap - pw);
  } else {
    const refX =
      clientX || lastClientX || Math.round(rect.left + rect.width * 0.5);
    const cursorRight = vw - refX - 18 - margin;
    const cursorLeft = refX - 18 - margin;
    if (cursorRight >= cursorLeft) {
      placementCode = 0;
      left = Math.round(Math.min(vw - margin - pw, Math.max(margin, refX + 18)));
    } else {
      placementCode = 1;
      left = Math.round(
        Math.max(margin, Math.min(vw - margin - pw, refX - 18 - pw)),
      );
    }
  }

  const maxLeft = Math.max(margin, vw - margin - pw);
  left = Math.max(margin, Math.min(maxLeft, left));

  const idealTop = rect.top + (rect.height - ph) * 0.5;
  const minTop = margin;
  const maxTop = Math.max(margin, vh - margin - ph);
  let top = Math.round(idealTop);
  let verticalCode = 0; // 0 = center, 1 = top, 2 = bottom

  if (idealTop <= minTop + 4) {
    top = minTop;
    verticalCode = 1;
  } else if (idealTop >= maxTop - 4) {
    top = maxTop;
    verticalCode = 2;
  } else {
    top = Math.max(minTop, Math.min(maxTop, Math.round(idealTop)));
    verticalCode = 0;
  }

  return Float64Array.of(left, top, pw, ph, placementCode, verticalCode);
}

export function getCachedArtworkUrl(url: string): string | null {
  return globalRateLimiter.getCachedUrl(url);
}

export function registerHoverCallbacks(
  onShow: (cardId: number, clientX: number, clientY: number) => void,
  onDismiss: () => void,
): void {
  wasmHoverShowCallback = onShow;
  wasmHoverDismissCallback = onDismiss;
}

export function clearHoverTargetTracking(): void {
  lastHoverTargetEl = null;
  lastNotifiedTargetEl = null;
}

function installCardHoverController(): void {
  if (hoverControllerInstalled || typeof document === "undefined") {
    return;
  }
  hoverControllerInstalled = true;

  const dismissAll = () => {
    const hadHover =
      lastHoverTargetEl !== null ||
      lastNotifiedTargetEl !== null ||
      document
        .getElementById("card-hover-preview")
        ?.classList.contains("visible");
    lastHoverTargetEl = null;
    lastNotifiedTargetEl = null;
    hideHoverPreviewDomImmediate();
    if (hadHover) {
      wasmHoverDismissCallback?.();
    }
  };

  const handlePointerEnterOrOver = (evt: Event) => {
    if (typeof PointerEvent !== "undefined" && evt instanceof PointerEvent) {
      if (evt.pointerType) {
        lastPointerType = evt.pointerType;
      }
    }
    if (lastPointerType === "touch") {
      return;
    }
    if (evt instanceof MouseEvent) {
      if (evt.clientX > 0 || evt.clientY > 0) {
        lastClientX = evt.clientX;
        lastClientY = evt.clientY;
      }
    }
    const targetNode = evt.target;
    if (!(targetNode instanceof Element)) {
      return;
    }
    if (targetNode.closest("#card-hover-preview")) {
      return;
    }
    const match = targetNode.closest(HOVER_TARGET_SELECTOR);
    if (match) {
      const cardId = Number.parseInt(
        match.getAttribute("data-card-id") || "0",
        10,
      );
      if (cardId > 0 && cardId !== 99999999) {
        lastHoverTargetEl = match;
        if (lastNotifiedTargetEl !== match) {
          lastNotifiedTargetEl = match;
          wasmHoverShowCallback?.(cardId, lastClientX, lastClientY);
        }
        return;
      }
    }
    if (lastHoverTargetEl !== null || lastNotifiedTargetEl !== null) {
      dismissAll();
    }
  };

  const handlePointerOutOrLeave = (evt: Event) => {
    if (!lastHoverTargetEl) {
      return;
    }
    const targetNode = evt.target;
    if (!(targetNode instanceof Node) || !lastHoverTargetEl.contains(targetNode)) {
      return;
    }
    const related = (evt as MouseEvent).relatedTarget;
    if (related instanceof Node && lastHoverTargetEl.contains(related)) {
      return;
    }
    const nextMatch =
      related instanceof Element
        ? related.closest(HOVER_TARGET_SELECTOR)
        : null;
    if (!nextMatch) {
      dismissAll();
    }
  };

  document.addEventListener("pointerover", handlePointerEnterOrOver, {
    capture: true,
    passive: true,
  });
  document.addEventListener("mouseover", handlePointerEnterOrOver, {
    capture: true,
    passive: true,
  });
  document.addEventListener("pointerout", handlePointerOutOrLeave, {
    capture: true,
    passive: true,
  });
  document.addEventListener("mouseout", handlePointerOutOrLeave, {
    capture: true,
    passive: true,
  });
  document.addEventListener("pointerleave", handlePointerOutOrLeave, {
    capture: true,
    passive: true,
  });
  document.addEventListener("mouseleave", handlePointerOutOrLeave, {
    capture: true,
    passive: true,
  });
  document.addEventListener(
    "pointerdown",
    (evt: PointerEvent) => {
      if (evt.pointerType) {
        lastPointerType = evt.pointerType;
      }
      lastHoverTargetEl = null;
      lastNotifiedTargetEl = null;
      hideHoverPreviewDomImmediate();
    },
    { capture: true, passive: true },
  );
  document.addEventListener(
    "click",
    () => {
      dismissAll();
    },
    { capture: true, passive: true },
  );
  document.addEventListener(
    "scroll",
    () => {
      dismissAll();
    },
    { capture: true, passive: true },
  );
  document.addEventListener(
    "wheel",
    () => {
      dismissAll();
    },
    { capture: true, passive: true },
  );
  document.addEventListener(
    "keydown",
    (evt: KeyboardEvent) => {
      if (evt.key === "Escape") {
        dismissAll();
      }
    },
    { capture: true },
  );

  if (typeof window !== "undefined") {
    window.addEventListener("blur", dismissAll, { passive: true });
    window.addEventListener("resize", dismissAll, { passive: true });
  }
  if (document.documentElement) {
    document.documentElement.addEventListener("mouseleave", dismissAll, {
      passive: true,
    });
  }
}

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
    !el.closest("#card-hover-preview") &&
    !el.classList.contains("ygo-hover-svg-card") &&
    (el.classList.contains("ygo-svg-card") ||
      el.classList.contains("ygo-lore-box") ||
      el.classList.contains("ygo-card-artwork-image"));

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
              node.id !== "card-hover-preview" &&
              !node.closest("#card-hover-preview") &&
              (isHeroOrLoreElement(node) ||
                node.querySelector(
                  "#svg-card-container .ygo-svg-card, #svg-card-container .ygo-lore-box, #svg-card-container .ygo-card-artwork-image",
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
      const heroContainer = document.getElementById("svg-card-container");
      if (heroContainer) {
        resetLoreBoxScroll(heroContainer);
      }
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
      loadLocalPopularityWithCache: typeof loadLocalPopularityWithCache;
      loadPopularityDataWithCache: typeof loadPopularityDataWithCache;
      loadPopularityOverlayFromNetwork: typeof loadPopularityOverlayFromNetwork;
      extractYgoProDeckOverlayTriplets: typeof extractYgoProDeckOverlayTriplets;
      loadCardArtRange: typeof loadCardArtRange;
      loadCardArtwork: typeof loadCardArtwork;
      resolveCardArtSliceUrl: typeof resolveCardArtSliceUrl;
      resolveYgoProDeckCroppedUrl: typeof resolveYgoProDeckCroppedUrl;
      resolveYgoProDeckFullUrl: typeof resolveYgoProDeckFullUrl;
      ensureArtServiceWorkerReady: typeof ensureArtServiceWorkerReady;
      getSwArtTelemetry: typeof getSwArtTelemetry;
      getRateLimiterTelemetry: typeof getRateLimiterTelemetry;
      getCachedArtworkUrl: typeof getCachedArtworkUrl;
      computeHoverPlacement: typeof computeHoverPlacement;
      registerHoverCallbacks: typeof registerHoverCallbacks;
      clearHoverTargetTracking: typeof clearHoverTargetTracking;
      rateLimiter: YgoProDeckRateLimiter;
      sleepMs: typeof sleepMs;
    };
  }
}

export function registerYgoStorageBridge(): void {
  installArtworkDomObserver();
  installLoreBoxWheelHandler();
  installCardHoverController();
  window.__YGO_STORAGE__ = {
    loadIndexBinWithCache,
    loadLocalPopularityWithCache,
    loadPopularityDataWithCache,
    loadPopularityOverlayFromNetwork,
    extractYgoProDeckOverlayTriplets,
    loadCardArtRange,
    loadCardArtwork,
    resolveCardArtSliceUrl,
    resolveYgoProDeckCroppedUrl,
    resolveYgoProDeckFullUrl,
    ensureArtServiceWorkerReady,
    getSwArtTelemetry,
    getRateLimiterTelemetry,
    getCachedArtworkUrl,
    computeHoverPlacement,
    registerHoverCallbacks,
    clearHoverTargetTracking,
    rateLimiter: globalRateLimiter,
    sleepMs,
  };
}
