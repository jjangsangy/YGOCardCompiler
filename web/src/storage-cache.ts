import {
  ArtworkPriority,
  type ArtworkPriorityLevel,
  HERO_GATE_MAX_WAIT_MS,
  MAX_CARDS_PER_SECOND,
  MAX_PAGE_DOWNLOAD_CARDS,
  MIN_REQUEST_SPACING_MS,
  type RateLimiterTelemetry,
  resolveElementArtworkPriority,
  resolveYgoProDeckCroppedUrl,
  resolveYgoProDeckFullUrl,
  YgoProDeckRateLimiter,
} from "./art-pointer";
import {
  EXPECTED_INDEX_SNAPSHOT_VERSION,
  type FetchPriority,
  type IndexLoadTelemetry,
  type LoadIndexOptions,
  maybeDecompressGzip,
  type PopularityLoadTelemetry,
  loadIndexBinWithCache as rawLoadIndexBinWithCache,
  loadLocalPopularityWithCache as rawLoadLocalPopularityWithCache,
  type StreamProgress,
} from "./index-idb-cache";
import {
  activateWaitingServiceWorker,
  ensureArtServiceWorkerReady,
  getServiceWorkerUpdateState,
  getSwArtTelemetry,
  getSwCachedData,
  getSwReleaseInfo,
  scheduleBootcampAssetWarmup,
  shouldPreloadPopularityFromCache,
  type SwArtTelemetry,
  type SwReleaseInfo,
  type SwUpdateState,
  subscribeServiceWorkerUpdateState,
} from "./sw-client";
import {
  computeQuotaSnapshot,
  notifyClientStoragePressure,
  readStorageEstimate,
  reportClientStoragePressureSnapshot,
  shouldAllowSpeculativeWarm,
  SPECULATIVE_WARM_HEADROOM_BYTES,
} from "./sw/storage-governance";

export {
  activateWaitingServiceWorker,
  ArtworkPriority,
  type ArtworkPriorityLevel,
  EXPECTED_INDEX_SNAPSHOT_VERSION,
  ensureArtServiceWorkerReady,
  type FetchPriority,
  getServiceWorkerUpdateState,
  getSwArtTelemetry,
  getSwReleaseInfo,
  subscribeServiceWorkerUpdateState,
  type SwArtTelemetry,
  type SwReleaseInfo,
  type SwUpdateState,
  HERO_GATE_MAX_WAIT_MS,
  type IndexLoadTelemetry,
  type LoadIndexOptions,
  MAX_CARDS_PER_SECOND,
  MAX_PAGE_DOWNLOAD_CARDS,
  MIN_REQUEST_SPACING_MS,
  maybeDecompressGzip,
  type PopularityLoadTelemetry,
  type RateLimiterTelemetry,
  resolveElementArtworkPriority,
  resolveYgoProDeckCroppedUrl,
  resolveYgoProDeckFullUrl,
  type StreamProgress,
  YgoProDeckRateLimiter,
};

const globalRateLimiter = new YgoProDeckRateLimiter();
let inflightOrCachedIndexPromise: Promise<IndexLoadTelemetry> | null = null;
let latestIndexProgress: StreamProgress | null = null;
const indexProgressListeners = new Set<(progress: StreamProgress) => void>();
let inflightOrCachedPopularityPromise: Promise<PopularityLoadTelemetry> | null =
  null;

export function loadIndexBinWithCache(
  options: boolean | LoadIndexOptions = false,
): Promise<IndexLoadTelemetry> {
  const opts: LoadIndexOptions =
    typeof options === "boolean" ? { forceRefresh: options } : options;
  const forceRefresh = Boolean(opts.forceRefresh);
  const onProgress = opts.onProgress;

  if (onProgress) {
    indexProgressListeners.add(onProgress);
    if (!forceRefresh && latestIndexProgress) {
      onProgress(latestIndexProgress);
    }
  }

  if (forceRefresh || !inflightOrCachedIndexPromise) {
    latestIndexProgress = null;
    const p = rawLoadIndexBinWithCache({
      forceRefresh,
      priority: opts.priority,
      onProgress: (progress) => {
        latestIndexProgress = progress;
        for (const listener of indexProgressListeners) {
          listener(progress);
        }
      },
    }).catch((err) => {
      if (inflightOrCachedIndexPromise === p) {
        inflightOrCachedIndexPromise = null;
        latestIndexProgress = null;
      }
      throw err;
    });
    inflightOrCachedIndexPromise = p;
    if (onProgress) {
      void p.finally(() => {
        indexProgressListeners.delete(onProgress);
      });
    }
    return p;
  }

  const existing = inflightOrCachedIndexPromise;
  if (onProgress) {
    void existing.finally(() => {
      indexProgressListeners.delete(onProgress);
    });
  }
  return existing;
}

export function loadLocalPopularityWithCache(
  priority?: FetchPriority,
): Promise<PopularityLoadTelemetry> {
  if (!inflightOrCachedPopularityPromise) {
    const p = rawLoadLocalPopularityWithCache(priority).then((res) => {
      if (!res.sidecarBytes || res.sidecarBytes.byteLength === 0) {
        if (inflightOrCachedPopularityPromise === p) {
          inflightOrCachedPopularityPromise = null;
        }
      }
      return res;
    });
    inflightOrCachedPopularityPromise = p;
  }
  return inflightOrCachedPopularityPromise;
}

export function loadPopularityDataWithCache(
  priority?: FetchPriority,
): Promise<PopularityLoadTelemetry> {
  return loadLocalPopularityWithCache(priority);
}

/**
 * Loads `popularity.bin` only when Cache Storage already has it (as reported by
 * the Service Worker), resolving `null` without any network fetch otherwise.
 * The WASM shell uses this at mount so cached/preloaded popularity applies
 * immediately while uncached popularity stays deferred until browse/sort needs it.
 */
export function loadCachedLocalPopularityWithCache(
  priority?: FetchPriority,
  deps?: {
    getCachedData?: typeof getSwCachedData;
    loadPopularity?: typeof loadLocalPopularityWithCache;
  },
): Promise<PopularityLoadTelemetry | null> {
  const getCachedData = deps?.getCachedData ?? getSwCachedData;
  const loadPopularity = deps?.loadPopularity ?? loadLocalPopularityWithCache;
  return getCachedData()
    .then((status) => {
      if (!shouldPreloadPopularityFromCache(status)) {
        return null;
      }
      return loadPopularity(priority ?? "low");
    })
    .catch(() => null);
}

let observerInstalled = false;
let wheelHandlerInstalled = false;
let hoverControllerInstalled = false;
let scrollPreservationInstalled = false;

export const HOVER_TARGET_SELECTOR =
  ".mdm-card-tile[data-card-id], .psct-inspector-center .psct-entity-card[data-card-id], .visual-steps-list .psct-entity-card[data-card-id], #svg-card-container .psct-entity-card[data-card-id], .bootcamp-term-card-link[data-card-id], .bootcamp-inline-card-mention[data-card-id], .bootcamp-chain-art-link[data-card-id]";

let lastPointerType = "mouse";
let lastHoverTargetEl: Element | null = null;
let lastNotifiedTargetEl: Element | null = null;
let lastClientX = 0;
let lastClientY = 0;
let wasmHoverShowCallback:
  | ((cardId: number, clientX: number, clientY: number) => void)
  | null = null;
let wasmHoverDismissCallback: (() => void) | null = null;
let wasmGridResizeCallback:
  | ((
      explorerWidth: number,
      explorerHeight: number,
      drawerWidth: number,
    ) => void)
  | null = null;
let gridResizeControllerInstalled = false;
let gridResizeObserver: ResizeObserver | null = null;
const observedGridContainers = new WeakSet<Element>();
let allCoreGridContainersObserved = false;
let resizeRafId: number | null = null;
let pendingForceGridResize = false;
let lastExplorerCols = -1;
let lastExplorerRows = -1;
let lastDrawerCols = -1;
const cachedExplorerWidthByViewport = new Map<string, number>();
const cachedExplorerHeightByViewport = new Map<string, number>();
const cachedDrawerWidthByViewport = new Map<string, number>();

const CARD_GRID_MIN_TILE_WIDTH_PX = 156.0;
const CARD_GRID_GAP_PX = 14.4;
const CARD_GRID_ROW_HEIGHT_PX = 186.0;
const COMPACT_GRID_MAX_WIDTH_PX = 860;
const COMPACT_GRID_MAX_HEIGHT_PX = 520;
const COMPACT_CARD_GRID_MIN_TILE_WIDTH_PX = 112.0;
const COMPACT_CARD_GRID_GAP_PX = 8.0;
const COMPACT_CARD_GRID_ROW_HEIGHT_PX = 130.0;
const LANDSCAPE_CARD_GRID_GAP_PX = 6.4;
const LANDSCAPE_CARD_GRID_ROW_HEIGHT_PX = 86.0;
const SMALL_MOBILE_GRID_MAX_WIDTH_PX = 480;
const SMALL_MOBILE_CARD_GRID_MIN_TILE_WIDTH_PX = 98.0;
const SMALL_MOBILE_CARD_GRID_GAP_PX = 6.4;
const SMALL_MOBILE_CARD_GRID_ROW_HEIGHT_PX = 118.0;

function getResponsiveGridMetrics(
  vw: number,
  vh: number,
): [number, number, number] {
  if (vh <= COMPACT_GRID_MAX_HEIGHT_PX) {
    return [
      vw <= SMALL_MOBILE_GRID_MAX_WIDTH_PX
        ? SMALL_MOBILE_CARD_GRID_MIN_TILE_WIDTH_PX
        : COMPACT_CARD_GRID_MIN_TILE_WIDTH_PX,
      LANDSCAPE_CARD_GRID_ROW_HEIGHT_PX,
      LANDSCAPE_CARD_GRID_GAP_PX,
    ];
  }
  if (vw <= SMALL_MOBILE_GRID_MAX_WIDTH_PX) {
    return [
      SMALL_MOBILE_CARD_GRID_MIN_TILE_WIDTH_PX,
      SMALL_MOBILE_CARD_GRID_ROW_HEIGHT_PX,
      SMALL_MOBILE_CARD_GRID_GAP_PX,
    ];
  }
  if (vw <= COMPACT_GRID_MAX_WIDTH_PX) {
    return [
      COMPACT_CARD_GRID_MIN_TILE_WIDTH_PX,
      COMPACT_CARD_GRID_ROW_HEIGHT_PX,
      COMPACT_CARD_GRID_GAP_PX,
    ];
  }
  return [
    CARD_GRID_MIN_TILE_WIDTH_PX,
    CARD_GRID_ROW_HEIGHT_PX,
    CARD_GRID_GAP_PX,
  ];
}

function computeGridCols(widthPx: number): number {
  if (!Number.isFinite(widthPx) || widthPx <= 0) {
    return 1;
  }
  return Math.max(
    1,
    Math.min(
      256,
      Math.floor(
        (widthPx + CARD_GRID_GAP_PX + 1e-6) /
          (CARD_GRID_MIN_TILE_WIDTH_PX + CARD_GRID_GAP_PX),
      ),
    ),
  );
}

function computeGridRows(heightPx: number): number {
  if (!Number.isFinite(heightPx) || heightPx <= 0) {
    return 1;
  }
  return Math.max(
    1,
    Math.min(
      256,
      Math.floor(
        (heightPx + CARD_GRID_GAP_PX + 1e-6) /
          (CARD_GRID_ROW_HEIGHT_PX + CARD_GRID_GAP_PX),
      ),
    ),
  );
}

export function resolveGridElementWidth(
  rawWidthPx: number,
  vw: number,
  vh = 800,
): number {
  const safeW =
    Number.isFinite(rawWidthPx) && rawWidthPx > 0
      ? rawWidthPx
      : CARD_GRID_MIN_TILE_WIDTH_PX;
  if (vw > COMPACT_GRID_MAX_WIDTH_PX && vh > COMPACT_GRID_MAX_HEIGHT_PX) {
    return Math.max(CARD_GRID_MIN_TILE_WIDTH_PX, safeW);
  }
  const [minW, , gap] = getResponsiveGridMetrics(vw, vh);
  const cols = Math.max(
    1,
    Math.min(256, Math.floor((safeW + gap + 1e-6) / (minW + gap))),
  );
  return cols * CARD_GRID_MIN_TILE_WIDTH_PX + (cols - 1) * CARD_GRID_GAP_PX;
}

function resolveGridElementHeight(
  rawHeightPx: number,
  vw: number,
  vh = 800,
): number {
  const safeH =
    Number.isFinite(rawHeightPx) && rawHeightPx > 0
      ? rawHeightPx
      : CARD_GRID_ROW_HEIGHT_PX;
  if (vw > COMPACT_GRID_MAX_WIDTH_PX && vh > COMPACT_GRID_MAX_HEIGHT_PX) {
    return Math.max(CARD_GRID_ROW_HEIGHT_PX, safeH);
  }
  const [, rowH, gap] = getResponsiveGridMetrics(vw, vh);
  const rows = Math.max(
    1,
    Math.min(256, Math.floor((safeH + gap + 1e-6) / (rowH + gap))),
  );
  return rows * CARD_GRID_ROW_HEIGHT_PX + (rows - 1) * CARD_GRID_GAP_PX;
}

export interface WorkspaceFallbackLayout {
  workspaceOuterW: number;
  workspacePad: number;
  workspaceContentW: number;
  leftColumnW: number;
  gridGap: number;
  rightStageW: number;
  drawerInnerPad: number;
  drawerW: number;
}

function clampPx(minPx: number, valPx: number, maxPx: number): number {
  return Math.min(maxPx, Math.max(minPx, valPx));
}

export function computeDrawerInnerPadding(vw: number, vh: number): number {
  return vw <= 360
    ? 28.96
    : vw <= 480
      ? 34.4
      : vh <= 520
        ? 40.8
        : vw <= 680
          ? 44.0
          : 68.0;
}

/**
 * Mirrors the exact CSS cascade on `.workspace-grid` (`max-width: min(2400px, 100%)`,
 * horizontal `padding`, `grid-template-columns`, and `gap`) to estimate `.right-stage-container`
 * and `.requirement-pills` widths before live DOM measurements settle.
 */
export function computeWorkspaceFallbackLayout(
  vw: number,
  vh: number,
  clientW = vw,
): WorkspaceFallbackLayout {
  const workspaceOuterW = Math.min(clientW, 2400);
  const workspacePad =
    vw <= 360
      ? 11.2
      : vw <= 480
        ? 14.4
        : vh <= 520
          ? 20.8
          : vw <= 680
            ? 24.0
            : vw <= 1120
              ? 48.0
              : clampPx(20.0, vw * 0.022, 40.0) * 2.0;
  const workspaceContentW = workspaceOuterW - workspacePad;
  let leftColumnW = 0.0;
  let gridGap = 0.0;
  let rightStageW = workspaceContentW;

  if (vw > 1120) {
    leftColumnW = clampPx(400.0, vw * 0.31, 580.0);
    gridGap = vh <= 520 ? 8.8 : clampPx(20.0, vw * 0.016, 32.0);
    rightStageW = workspaceContentW - leftColumnW - gridGap;
  } else if (vw >= 481 && vh <= 520) {
    leftColumnW =
      vw <= 640
        ? clampPx(172.0, vw * 0.3, 192.0)
        : clampPx(204.0, vw * 0.28, 264.0);
    gridGap = 8.8;
    rightStageW = workspaceContentW - leftColumnW - gridGap;
  }

  const drawerInnerPad = computeDrawerInnerPadding(vw, vh);
  const drawerW = resolveGridElementWidth(rightStageW - drawerInnerPad, vw, vh);
  return {
    workspaceOuterW,
    workspacePad,
    workspaceContentW,
    leftColumnW,
    gridGap,
    rightStageW,
    drawerInnerPad,
    drawerW,
  };
}

export function clearGridMetricsCache(): void {
  cachedExplorerWidthByViewport.clear();
  cachedExplorerHeightByViewport.clear();
  cachedDrawerWidthByViewport.clear();
  lastExplorerCols = -1;
  lastExplorerRows = -1;
  lastDrawerCols = -1;
}

export function measureGridLayoutMetrics(): Float64Array {
  if (typeof window === "undefined" || typeof document === "undefined") {
    return Float64Array.of(1246.0, 575.0, 874.0);
  }
  const vw = window.innerWidth || 1280;
  const vh = window.innerHeight || 800;
  const clientW = document.documentElement?.clientWidth || vw;
  const viewportKey = `${vw}x${vh}`;
  const isShortOverlay = vh <= 520;
  const isNarrowMobileOverlay = vw <= 400;
  const isMobileOverlay = vw <= 680;
  const isCompactOverlay =
    isShortOverlay || isMobileOverlay || vh <= 720 || vw <= 860;
  const maxDialogHeight =
    vh -
    (isShortOverlay || isNarrowMobileOverlay
      ? 11.2
      : isMobileOverlay
        ? 16.0
        : isCompactOverlay
          ? 24.0
          : 94.4);

  let explorerW = 1246.0;
  let explorerH = 575.0;
  const expandedDialog = document.getElementById("expanded-section-dialog");
  const expandedCardList = document.getElementById("expanded-section-card-list");
  const corpusDialog = document.getElementById("view-corpus");
  const corpusCardList = document.getElementById("card-list");
  const isExpandedActive =
    expandedDialog instanceof HTMLElement &&
    expandedCardList instanceof HTMLElement &&
    expandedCardList.clientWidth > 0 &&
    expandedDialog.offsetHeight > 0;
  const isCorpusActive =
    corpusDialog instanceof HTMLElement &&
    corpusCardList instanceof HTMLElement &&
    corpusCardList.clientWidth > 0 &&
    corpusDialog.offsetHeight > 0;
  const activeDialog = isExpandedActive
    ? expandedDialog
    : isCorpusActive
      ? corpusDialog
      : null;
  const activeCardList = isExpandedActive
    ? expandedCardList
    : isCorpusActive
      ? corpusCardList
      : null;
  if (activeDialog && activeCardList) {
    const dlgRect = activeDialog.getBoundingClientRect();
    const listRect = activeCardList.getBoundingClientRect();
    explorerW = resolveGridElementWidth(
      activeCardList.clientWidth || listRect.width,
      vw,
      vh,
    );
    const minBottomChrome = isShortOverlay
      ? 7.2
      : isNarrowMobileOverlay
        ? 9.0
        : isMobileOverlay
          ? 10.6
          : isCompactOverlay
            ? 11.4
            : 14.6;
    const nonGridChromeHeight = Math.max(
      dlgRect.height - listRect.height,
      listRect.top - dlgRect.top + minBottomChrome,
    );
    explorerH = resolveGridElementHeight(
      maxDialogHeight - nonGridChromeHeight,
      vw,
      vh,
    );
    if (!isExpandedActive) {
      cachedExplorerWidthByViewport.set(viewportKey, explorerW);
      const heightCacheKey =
        document.getElementById("explorer-facet-panel") !== null
          ? `${viewportKey}:expanded`
          : viewportKey;
      cachedExplorerHeightByViewport.set(heightCacheKey, explorerH);
      cachedExplorerHeightByViewport.set(`${viewportKey}:last`, explorerH);
    }
  } else {
    const cachedExpW = cachedExplorerWidthByViewport.get(viewportKey);
    if (cachedExpW !== undefined) {
      explorerW = cachedExpW;
    } else if (isShortOverlay) {
      explorerW = resolveGridElementWidth(clientW - 42.0, vw, vh);
    } else if (isNarrowMobileOverlay) {
      explorerW = resolveGridElementWidth(clientW - 30.8, vw, vh);
    } else if (isMobileOverlay) {
      explorerW = resolveGridElementWidth(clientW - 38.8, vw, vh);
    } else {
      const dialogOuterW = Math.min(
        1280,
        vw * 0.96,
        Math.max(200, clientW - 48),
      );
      explorerW = resolveGridElementWidth(dialogOuterW - 34.0, vw, vh);
    }
    const cachedExpH =
      cachedExplorerHeightByViewport.get(`${viewportKey}:last`) ??
      cachedExplorerHeightByViewport.get(viewportKey);
    if (cachedExpH !== undefined) {
      explorerH = cachedExpH;
    } else {
      const chromeH = isShortOverlay
        ? vw <= 640
          ? 114.0
          : 93.0
        : vw <= 480
          ? 130.4
          : isMobileOverlay
            ? 135.2
            : isCompactOverlay
              ? 126.0
              : 225.0;
      explorerH = resolveGridElementHeight(vh - chromeH, vw, vh);
    }
  }

  let drawerW = 874.0;
  let measuredPills = false;
  const pillsNodes = document.getElementsByClassName("requirement-pills");
  for (let i = 0; i < pillsNodes.length; i += 1) {
    const node = pillsNodes[i];
    if (node instanceof HTMLElement && node.clientWidth > 0) {
      drawerW = resolveGridElementWidth(node.clientWidth, vw, vh);
      cachedDrawerWidthByViewport.set(viewportKey, drawerW);
      measuredPills = true;
      break;
    }
  }
  if (!measuredPills) {
    const cachedDrwW = cachedDrawerWidthByViewport.get(viewportKey);
    if (cachedDrwW !== undefined) {
      drawerW = cachedDrwW;
      measuredPills = true;
    }
  }
  const drawerInnerPad = computeDrawerInnerPadding(vw, vh);
  if (!measuredPills) {
    const rightStage = document.querySelector(".right-stage-container");
    if (rightStage instanceof HTMLElement && rightStage.clientWidth > 0) {
      drawerW = resolveGridElementWidth(
        rightStage.clientWidth - drawerInnerPad,
        vw,
        vh,
      );
      measuredPills = true;
    }
  }
  if (!measuredPills) {
    drawerW = computeWorkspaceFallbackLayout(vw, vh, clientW).drawerW;
  }

  return Float64Array.of(explorerW, explorerH, drawerW);
}

function observeGridContainers(): void {
  if (!gridResizeObserver || typeof document === "undefined") {
    return;
  }
  const coreCandidates: (Element | null)[] = [
    document.documentElement,
    document.getElementById("card-list"),
    document.getElementById("view-corpus"),
    document.querySelector(".overlay-pagination-toolbar"),
    document.querySelector(".right-stage-container"),
  ];
  let allCorePresent = true;
  for (const el of coreCandidates) {
    if (!el) {
      allCorePresent = false;
      continue;
    }
    if (!observedGridContainers.has(el)) {
      observedGridContainers.add(el);
      gridResizeObserver.observe(el);
    }
  }
  const dynamicCandidates: (Element | null)[] = [
    document.getElementById("explorer-facet-panel"),
    document.getElementById("expanded-section-dialog"),
    document.getElementById("expanded-section-card-list"),
    document.getElementById("expanded-section-facet-panel"),
    document.querySelector(
      "#expanded-section-dialog .overlay-pagination-toolbar",
    ),
    document.querySelector("#expanded-section-dialog .ruling-tip-banner"),
  ];
  for (const el of dynamicCandidates) {
    if (el && !observedGridContainers.has(el)) {
      observedGridContainers.add(el);
      gridResizeObserver.observe(el);
    }
  }
  allCoreGridContainersObserved = allCorePresent;
}

function notifyGridResizeIfChanged(force = false): void {
  if (!wasmGridResizeCallback) {
    return;
  }
  const metrics = measureGridLayoutMetrics();
  const expW = metrics[0];
  const expH = metrics[1];
  const drwW = metrics[2];
  const expCols = computeGridCols(expW);
  const expRows = computeGridRows(expH);
  const drwCols = computeGridCols(drwW);
  if (
    force ||
    expCols !== lastExplorerCols ||
    expRows !== lastExplorerRows ||
    drwCols !== lastDrawerCols
  ) {
    lastExplorerCols = expCols;
    lastExplorerRows = expRows;
    lastDrawerCols = drwCols;
    try {
      wasmGridResizeCallback(expW, expH, drwW);
    } catch {
      // Ignore transient Dioxus unmount errors
    }
  }
}

function scheduleGridResizeMeasurement(force = false): void {
  if (force) {
    pendingForceGridResize = true;
  }
  if (typeof window === "undefined" || resizeRafId !== null) {
    return;
  }
  if (typeof window.requestAnimationFrame === "function") {
    resizeRafId = window.requestAnimationFrame(() => {
      resizeRafId = null;
      const shouldForce = pendingForceGridResize;
      pendingForceGridResize = false;
      notifyGridResizeIfChanged(shouldForce);
    });
  } else {
    const shouldForce = pendingForceGridResize;
    pendingForceGridResize = false;
    notifyGridResizeIfChanged(shouldForce);
  }
}

function installGridResizeController(): void {
  if (gridResizeControllerInstalled || typeof window === "undefined") {
    return;
  }
  gridResizeControllerInstalled = true;

  if (typeof ResizeObserver !== "undefined") {
    gridResizeObserver = new ResizeObserver(() => {
      scheduleGridResizeMeasurement();
    });
    observeGridContainers();
  }

  window.addEventListener(
    "resize",
    () => {
      scheduleGridResizeMeasurement();
    },
    { passive: true },
  );
}

export function registerGridResizeCallback(
  onResize: (
    explorerWidth: number,
    explorerHeight: number,
    drawerWidth: number,
  ) => void,
): void {
  wasmGridResizeCallback = onResize;
  installGridResizeController();
  observeGridContainers();
  scheduleGridResizeMeasurement(true);
}

const BROWSE_SESSION_STORAGE_KEY = "ygo_explorer_browse_state_v1";
const BOOTCAMP_PROGRESS_STORAGE_KEY = "ygo_bootcamp_progress_v1";
let explorerFocusRafId: number | null = null;

function cancelPendingExplorerFocus(): void {
  if (
    explorerFocusRafId !== null &&
    typeof window !== "undefined" &&
    typeof window.cancelAnimationFrame === "function"
  ) {
    window.cancelAnimationFrame(explorerFocusRafId);
    explorerFocusRafId = null;
  }
}

function applyFocusToExplorerInput(
  onlyIfModalNotFocused: boolean,
  selectAll = false,
): boolean {
  if (typeof document === "undefined") {
    return false;
  }
  const topbarInput = document.getElementById("card-search-input");
  if (
    topbarInput instanceof HTMLElement &&
    document.activeElement === topbarInput
  ) {
    topbarInput.blur();
  }
  const modal = document.getElementById("search-overlay-modal");
  if (!modal) {
    return false;
  }
  if (!modal.classList.contains("open")) {
    modal.classList.add("open");
  }
  const explorerInput = document.getElementById(
    "explorer-search-input",
  ) as HTMLInputElement | null;
  if (!explorerInput) {
    return false;
  }
  const active = document.activeElement;
  if (active === explorerInput) {
    if (selectAll) {
      try {
        explorerInput.select();
      } catch {
        // Ignore selection errors if unsupported
      }
    }
    return true;
  }
  if (
    onlyIfModalNotFocused &&
    active instanceof Element &&
    modal.contains(active) &&
    active !== modal &&
    active.id !== "view-corpus"
  ) {
    return true;
  }
  try {
    explorerInput.focus({ preventScroll: true });
  } catch {
    explorerInput.focus();
  }
  try {
    if (selectAll) {
      explorerInput.select();
    } else {
      const len = explorerInput.value.length;
      explorerInput.setSelectionRange(len, len);
    }
  } catch {
    // Ignore selection range errors if unsupported
  }
  return document.activeElement === explorerInput;
}

export function focusExplorerSearchInputWithSelect(selectAll: boolean): void {
  if (typeof window === "undefined" || typeof document === "undefined") {
    return;
  }
  cancelPendingExplorerFocus();
  applyFocusToExplorerInput(false, selectAll);

  queueMicrotask(() => {
    const modal = document.getElementById("search-overlay-modal");
    if (modal?.classList.contains("open")) {
      applyFocusToExplorerInput(true, selectAll);
    }
  });

  if (typeof window.requestAnimationFrame === "function") {
    explorerFocusRafId = window.requestAnimationFrame(() => {
      explorerFocusRafId = null;
      const modal = document.getElementById("search-overlay-modal");
      if (modal?.classList.contains("open")) {
        applyFocusToExplorerInput(true, selectAll);
      }
    });
  }
}

export function focusExplorerSearchInput(): void {
  focusExplorerSearchInputWithSelect(false);
}

export function blurExplorerSearchInput(): void {
  if (typeof document === "undefined") {
    return;
  }
  cancelPendingExplorerFocus();
  cancelPendingModalGridFocus();
  const topbarInput = document.getElementById("card-search-input");
  if (
    topbarInput instanceof HTMLElement &&
    document.activeElement === topbarInput
  ) {
    topbarInput.blur();
  }
  const modal = document.getElementById("search-overlay-modal");
  if (modal) {
    modal.classList.remove("open");
    const active = document.activeElement;
    if (active instanceof HTMLElement && modal.contains(active)) {
      active.blur();
    }
  }
}

let expandedSectionFocusRafId: number | null = null;
let inlineSectionFocusRafId: number | null = null;
let inlineSectionFocusSeq = 0;

function cancelPendingInlineSectionFocus(
  win: Pick<Window, "cancelAnimationFrame"> | undefined = typeof window !==
  "undefined"
    ? window
    : undefined,
): void {
  inlineSectionFocusSeq += 1;
  if (
    inlineSectionFocusRafId !== null &&
    win &&
    typeof win.cancelAnimationFrame === "function"
  ) {
    win.cancelAnimationFrame(inlineSectionFocusRafId);
    inlineSectionFocusRafId = null;
  }
}

function cancelPendingExpandedSectionFocus(): void {
  cancelPendingInlineSectionFocus();
  if (
    expandedSectionFocusRafId !== null &&
    typeof window !== "undefined" &&
    typeof window.cancelAnimationFrame === "function"
  ) {
    window.cancelAnimationFrame(expandedSectionFocusRafId);
    expandedSectionFocusRafId = null;
  }
}

function applyFocusToExpandedSectionModal(forceDialog = false): boolean {
  if (typeof document === "undefined") {
    return false;
  }
  const dialog = document.getElementById("expanded-section-dialog");
  if (!(dialog instanceof HTMLElement)) {
    return false;
  }
  const active = document.activeElement;
  if (!forceDialog && active instanceof Element && dialog.contains(active)) {
    return true;
  }
  try {
    dialog.focus({ preventScroll: true });
  } catch {
    dialog.focus();
  }
  return document.activeElement === dialog;
}

export function focusExpandedSectionModal(): void {
  if (typeof window === "undefined" || typeof document === "undefined") {
    return;
  }
  cancelPendingExpandedSectionFocus();
  applyFocusToExpandedSectionModal();
  observeGridContainers();
  scheduleGridResizeMeasurement(true);

  queueMicrotask(() => {
    applyFocusToExpandedSectionModal();
    observeGridContainers();
    scheduleGridResizeMeasurement(true);
  });

  if (typeof window.requestAnimationFrame === "function") {
    expandedSectionFocusRafId = window.requestAnimationFrame(() => {
      expandedSectionFocusRafId = null;
      applyFocusToExpandedSectionModal();
      observeGridContainers();
      scheduleGridResizeMeasurement(true);
    });
  }
}

export function restoreExpandedSectionDialogFocus(): void {
  if (typeof window === "undefined" || typeof document === "undefined") {
    return;
  }
  cancelPendingExpandedSectionFocus();
  applyFocusToExpandedSectionModal(true);

  queueMicrotask(() => {
    applyFocusToExpandedSectionModal(false);
  });

  if (typeof window.requestAnimationFrame === "function") {
    expandedSectionFocusRafId = window.requestAnimationFrame(() => {
      expandedSectionFocusRafId = null;
      applyFocusToExpandedSectionModal(false);
    });
  }
}

export function restoreExpandedSectionTriggerFocus(
  attrName: string,
  sectionIdx: number,
): void {
  if (typeof document === "undefined") {
    return;
  }
  cancelPendingExpandedSectionFocus();
  if (
    attrName === "data-expand-section" ||
    attrName === "data-expand-archetype"
  ) {
    const trigger = document.querySelector(
      `button[${attrName}="${sectionIdx}"]`,
    );
    if (trigger instanceof HTMLElement) {
      try {
        trigger.focus({ preventScroll: true });
      } catch {
        trigger.focus();
      }
    }
  }
  scheduleGridResizeMeasurement();
}

const ALLOWED_INLINE_SECTION_FOCUS_ATTRS = new Set([
  "data-inline-collapse-section",
  "data-inline-collapse-archetype",
  "data-inline-expand-section",
  "data-inline-expand-archetype",
  "data-expand-section",
  "data-expand-archetype",
]);

function focusAllowedSectionControl(
  attrName: string,
  sectionIdx: number,
  doc: Document,
): boolean {
  if (!attrName || !ALLOWED_INLINE_SECTION_FOCUS_ATTRS.has(attrName)) {
    return false;
  }
  const target = doc.querySelector(
    `button[${attrName}="${sectionIdx}"]`,
  ) as HTMLElement | null;
  if (!target || typeof target.focus !== "function") {
    return false;
  }
  const isDisabled =
    Boolean((target as HTMLButtonElement).disabled) ||
    (typeof target.hasAttribute === "function" &&
      target.hasAttribute("disabled"));
  if (isDisabled) {
    return false;
  }
  if (doc.activeElement === target) {
    return true;
  }
  try {
    target.focus({ preventScroll: true });
  } catch {
    target.focus();
  }
  return doc.activeElement === target;
}

function canApplyDeferredInlineFocus(
  doc: Document,
  originEl: Element | null,
  primaryAttr: string,
  sectionIdx: number,
): boolean {
  const active = doc.activeElement;
  if (
    !active ||
    active === doc.body ||
    active === doc.documentElement ||
    active === originEl ||
    active.isConnected === false
  ) {
    return true;
  }
  if (
    ALLOWED_INLINE_SECTION_FOCUS_ATTRS.has(primaryAttr) &&
    typeof active.getAttribute === "function" &&
    active.getAttribute(primaryAttr) === String(sectionIdx)
  ) {
    return true;
  }
  return false;
}

export function focusInlineSectionControl(
  primaryAttr: string,
  sectionIdx: number,
  fallbackAttr = "",
  doc: Document | undefined = typeof document !== "undefined"
    ? document
    : undefined,
  win:
    | Pick<Window, "requestAnimationFrame" | "cancelAnimationFrame">
    | undefined = typeof window !== "undefined" ? window : undefined,
): void {
  if (!doc) {
    return;
  }
  cancelPendingInlineSectionFocus(win);
  const seq = inlineSectionFocusSeq;
  const originEl = doc.activeElement;

  const tryPrimary = (): boolean =>
    focusAllowedSectionControl(primaryAttr, sectionIdx, doc);

  const tryPrimaryOrFallback = (): void => {
    if (seq !== inlineSectionFocusSeq) {
      return;
    }
    if (!canApplyDeferredInlineFocus(doc, originEl, primaryAttr, sectionIdx)) {
      return;
    }
    if (!tryPrimary() && fallbackAttr && fallbackAttr !== primaryAttr) {
      focusAllowedSectionControl(fallbackAttr, sectionIdx, doc);
    }
  };

  tryPrimary();

  queueMicrotask(() => {
    if (seq !== inlineSectionFocusSeq) {
      return;
    }
    if (!canApplyDeferredInlineFocus(doc, originEl, primaryAttr, sectionIdx)) {
      return;
    }
    if (!tryPrimary()) {
      queueMicrotask(() => {
        if (seq !== inlineSectionFocusSeq) {
          return;
        }
        if (
          canApplyDeferredInlineFocus(doc, originEl, primaryAttr, sectionIdx)
        ) {
          tryPrimary();
        }
      });
    }
  });

  if (win && typeof win.requestAnimationFrame === "function") {
    inlineSectionFocusRafId = win.requestAnimationFrame(() => {
      inlineSectionFocusRafId = null;
      tryPrimaryOrFallback();
    });
  } else {
    queueMicrotask(() => {
      tryPrimaryOrFallback();
    });
  }
}

let modalGridFocusRafId: number | null = null;
let shortcutsFocusRafId: number | null = null;
let pendingOpenShortcutsModal = false;
let pendingOpenBrowseQuery: string | null = null;

export function setPendingOpenShortcutsModal(open: boolean): void {
  pendingOpenShortcutsModal = open;
}

export function consumePendingOpenShortcutsModal(): boolean {
  const wasPending = pendingOpenShortcutsModal;
  pendingOpenShortcutsModal = false;
  return wasPending;
}

export function setPendingOpenBrowseModal(query: string): void {
  pendingOpenBrowseQuery = query;
}

export function consumePendingOpenBrowseModal(): string | null {
  const query = pendingOpenBrowseQuery;
  pendingOpenBrowseQuery = null;
  return query;
}

function cancelPendingModalGridFocus(): void {
  if (
    modalGridFocusRafId !== null &&
    typeof window !== "undefined" &&
    typeof window.cancelAnimationFrame === "function"
  ) {
    window.cancelAnimationFrame(modalGridFocusRafId);
    modalGridFocusRafId = null;
  }
}

export function focusInputWithSelect(id: string, selectAll: boolean): void {
  if (typeof document === "undefined") {
    return;
  }
  cancelPendingModalGridFocus();
  const input = document.getElementById(id) as HTMLInputElement | null;
  if (!input || typeof input.focus !== "function") {
    return;
  }
  try {
    input.focus({ preventScroll: true });
  } catch {
    input.focus();
  }
  try {
    if (selectAll && typeof input.select === "function") {
      input.select();
    } else if (typeof input.setSelectionRange === "function") {
      const len = input.value.length;
      input.setSelectionRange(len, len);
    }
  } catch {
    // Ignore selection range errors if unsupported
  }
}

export function focusAndSeedModalSearchInput(
  id: string,
  nextValue: string,
): void {
  if (typeof document === "undefined") {
    return;
  }
  cancelPendingModalGridFocus();
  const input = document.getElementById(id) as HTMLInputElement | null;
  if (!input || typeof input.focus !== "function") {
    return;
  }
  try {
    input.focus({ preventScroll: true });
  } catch {
    input.focus();
  }
  input.value = nextValue;
  try {
    if (typeof input.setSelectionRange === "function") {
      const len = nextValue.length;
      input.setSelectionRange(len, len);
    }
  } catch {
    // Ignore selection range errors if unsupported
  }
}

export function readModalGridFocusState(
  gridId: string,
  doc: Document = document,
): Uint32Array | null {
  if (!doc) {
    return null;
  }
  const grid = doc.getElementById(gridId);
  if (!grid) {
    return null;
  }
  const tiles = grid.querySelectorAll("a.mdm-card-tile");
  const total = tiles.length;
  const colsAttr = Number.parseInt(
    grid.getAttribute("data-grid-cols") || "1",
    10,
  );
  const cols = Number.isFinite(colsAttr) && colsAttr > 0 ? colsAttr : 1;
  const active = doc.activeElement;
  let activeIdx = 0xffffffff;
  if (active) {
    for (let i = 0; i < total; i += 1) {
      const tile = tiles[i];
      if (tile === active || tile?.contains(active)) {
        activeIdx = i;
        break;
      }
    }
  }
  return new Uint32Array([activeIdx, total, cols]);
}

function dismissActiveHoverForKeyboardNavigation(): void {
  const hadHover =
    lastHoverTargetEl !== null ||
    lastNotifiedTargetEl !== null ||
    (typeof document !== "undefined" &&
      Boolean(
        document
          .getElementById("card-hover-preview")
          ?.classList.contains("visible"),
      ));
  clearHoverTargetTracking();
  hideHoverPreviewDomImmediate();
  if (hadHover) {
    wasmHoverDismissCallback?.();
  }
}

function applyFocusToModalGridTile(
  gridId: string,
  tileIndex: number,
  doc: Document = document,
): boolean {
  const grid = doc.getElementById(gridId);
  if (!grid) {
    return false;
  }
  const tiles = grid.querySelectorAll("a.mdm-card-tile");
  if (tiles.length === 0) {
    return false;
  }
  const clamped = Math.max(0, Math.min(tileIndex, tiles.length - 1));
  const target = tiles[clamped] as HTMLElement | undefined;
  if (!target || typeof target.focus !== "function") {
    return false;
  }
  try {
    target.focus({ preventScroll: true });
  } catch {
    target.focus();
  }
  if (typeof target.scrollIntoView === "function") {
    try {
      target.scrollIntoView({ block: "nearest", inline: "nearest" });
    } catch {
      target.scrollIntoView();
    }
  }
  return true;
}

export function focusModalGridTile(
  gridId: string,
  tileIndex: number,
  retryAfterRender: boolean,
): boolean {
  if (typeof document === "undefined") {
    return false;
  }
  cancelPendingModalGridFocus();
  dismissActiveHoverForKeyboardNavigation();

  if (!retryAfterRender) {
    return applyFocusToModalGridTile(gridId, tileIndex, document);
  }

  queueMicrotask(() => {
    applyFocusToModalGridTile(gridId, tileIndex, document);
  });
  if (
    typeof window !== "undefined" &&
    typeof window.requestAnimationFrame === "function"
  ) {
    modalGridFocusRafId = window.requestAnimationFrame(() => {
      modalGridFocusRafId = null;
      applyFocusToModalGridTile(gridId, tileIndex, document);
    });
  }
  return true;
}

export function focusShortcutsModal(): void {
  if (typeof window === "undefined" || typeof document === "undefined") {
    return;
  }
  if (
    shortcutsFocusRafId !== null &&
    typeof window.cancelAnimationFrame === "function"
  ) {
    window.cancelAnimationFrame(shortcutsFocusRafId);
    shortcutsFocusRafId = null;
  }
  const focusDialog = () => {
    const dlg = document.getElementById("shortcuts-modal-dialog");
    if (dlg instanceof HTMLElement) {
      try {
        dlg.focus({ preventScroll: true });
      } catch {
        dlg.focus();
      }
    }
  };
  queueMicrotask(focusDialog);
  if (typeof window.requestAnimationFrame === "function") {
    shortcutsFocusRafId = window.requestAnimationFrame(() => {
      shortcutsFocusRafId = null;
      focusDialog();
    });
  }
}

export function restoreShortcutsTriggerFocus(): void {
  if (typeof document === "undefined") {
    return;
  }
  const btn = document.getElementById("open-shortcuts-btn");
  if (btn instanceof HTMLElement) {
    try {
      btn.focus({ preventScroll: true });
    } catch {
      btn.focus();
    }
  }
}

export function blurActiveElement(doc: Document = document): boolean {
  const active = doc?.activeElement;
  if (active && typeof (active as HTMLElement).blur === "function") {
    (active as HTMLElement).blur();
    return true;
  }
  return false;
}

export function clickElementById(
  id: string,
  doc: Document = document,
): boolean {
  const el = doc?.getElementById(id) as
    | (HTMLElement & { disabled?: boolean })
    | null;
  if (!el) {
    return false;
  }
  const tag = typeof el.tagName === "string" ? el.tagName.toUpperCase() : "";
  if (tag !== "BUTTON" && tag !== "A") {
    return false;
  }
  const isDisabled =
    Boolean(el.disabled) ||
    (typeof el.hasAttribute === "function" && el.hasAttribute("disabled"));
  if (isDisabled || typeof el.click !== "function") {
    return false;
  }
  el.click();
  return true;
}

export function clickBoardScrubberEndpoint(
  isLast: boolean,
  doc: Document = document,
): boolean {
  const stepCards = doc?.querySelectorAll(
    "#visual-steps-list .visual-step-card[data-step-idx], #visual-steps-list .visual-step-card[data-passive-branch-idx]",
  );
  if (!stepCards || stepCards.length === 0) {
    return false;
  }
  const target = stepCards[isLast ? stepCards.length - 1 : 0] as
    | HTMLElement
    | undefined;
  if (!target || typeof target.click !== "function") {
    return false;
  }
  target.click();
  return true;
}

function clickTabListItem(
  tabs: NodeListOf<Element> | ArrayLike<Element> | null | undefined,
  index: number,
): boolean {
  if (!tabs || tabs.length < 2 || index < 0 || index >= tabs.length) {
    return false;
  }
  const target = tabs[index] as
    | (HTMLElement & { disabled?: boolean })
    | undefined;
  if (!target || typeof target.click !== "function") {
    return false;
  }
  const isDisabled =
    Boolean(target.disabled) ||
    (typeof target.hasAttribute === "function" &&
      target.hasAttribute("disabled"));
  if (isDisabled || isElementHiddenForShortcuts(target)) {
    return false;
  }
  target.click();
  return true;
}

export function clickModalBranchTab(
  index: number,
  doc: Document = document,
): boolean {
  if (index < 0 || !doc) {
    return false;
  }
  const branchEntries = doc.querySelectorAll(
    '#visual-steps-list [data-branch-entry="true"]',
  );
  if (branchEntries && branchEntries.length >= 2) {
    return clickTabListItem(branchEntries, index);
  }
  const effectTabs = doc.querySelectorAll(
    "#effect-accordion button.effect-accordion-header",
  );
  if (effectTabs && effectTabs.length >= 2) {
    return clickTabListItem(effectTabs, index);
  }
  return false;
}

export function clickActiveExpandSectionBtn(
  doc: Document = document,
): boolean {
  if (!doc) {
    return false;
  }
  const selector =
    "button[data-expand-section], button[data-expand-archetype]";
  const active = doc.activeElement;
  if (active && isDomElementLike(active)) {
    const activeSection = active.closest(
      ".requirement-set-box, .req-group, .archetype-section, .similar-cards-section",
    );
    if (activeSection) {
      const scopedBtn = activeSection.querySelector(selector) as HTMLElement | null;
      if (scopedBtn && typeof scopedBtn.click === "function") {
        scopedBtn.click();
        return true;
      }
    }
  }
  const visiblePane = doc.querySelector(
    ".workspace-pane:not(.workspace-pane-hidden)",
  );
  if (!visiblePane) {
    return false;
  }
  const firstBtn = visiblePane.querySelector(selector) as HTMLElement | null;
  if (!firstBtn || typeof firstBtn.click !== "function") {
    return false;
  }
  firstBtn.click();
  return true;
}

export function isCoarseTouchEnvironment(): boolean {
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

export function saveBrowseSessionState(
  q: string,
  page: number,
  perPage: number,
  anchorIdx: number,
): void {
  try {
    if (typeof sessionStorage !== "undefined") {
      sessionStorage.setItem(
        BROWSE_SESSION_STORAGE_KEY,
        JSON.stringify({ q, page, perPage, anchorIdx }),
      );
    }
  } catch {
    // Ignore storage quota / privacy mode errors
  }
}

export function loadBrowseSessionState(expectedQ: string): Uint32Array | null {
  try {
    if (typeof sessionStorage === "undefined") {
      return null;
    }
    const raw = sessionStorage.getItem(BROWSE_SESSION_STORAGE_KEY);
    if (!raw) {
      return null;
    }
    const parsed = JSON.parse(raw) as {
      q?: unknown;
      page?: unknown;
      perPage?: unknown;
      anchorIdx?: unknown;
    };
    if (
      typeof parsed.q !== "string" ||
      parsed.q !== expectedQ ||
      typeof parsed.page !== "number" ||
      typeof parsed.perPage !== "number" ||
      typeof parsed.anchorIdx !== "number"
    ) {
      return null;
    }
    return Uint32Array.of(
      Math.max(0, parsed.page | 0),
      Math.max(1, parsed.perPage | 0),
      Math.max(0, parsed.anchorIdx | 0),
    );
  } catch {
    return null;
  }
}

export function saveBootcampProgress(raw: string): void {
  try {
    if (typeof localStorage !== "undefined") {
      localStorage.setItem(BOOTCAMP_PROGRESS_STORAGE_KEY, raw);
    }
  } catch {
    // Ignore storage quota / privacy mode errors
  }
}

export function loadBootcampProgress(): string | null {
  try {
    if (typeof localStorage === "undefined") {
      return null;
    }
    return localStorage.getItem(BOOTCAMP_PROGRESS_STORAGE_KEY);
  } catch {
    return null;
  }
}

function resetHoverPreviewFitDom(preview: Element | null): void {
  activeHoverFitSession = null;
  if (!preview) {
    return;
  }
  if (typeof preview.removeAttribute === "function") {
    preview.removeAttribute("data-hover-fit");
    preview.removeAttribute("data-hover-scaled");
  }
  const stage =
    typeof preview.querySelector === "function"
      ? preview.querySelector(".card-hover-preview-stage")
      : null;
  if (stage && "style" in stage && stage.style) {
    (stage as HTMLElement).style.removeProperty("--hover-fit-scale");
  }
}

function showHoverPreviewDomImmediate(preview: Element | null): void {
  if (!preview) {
    return;
  }
  if (!preview.classList.contains("visible")) {
    preview.classList.add("visible");
  }
  if (preview.getAttribute("data-hover-visible") !== "true") {
    preview.setAttribute("data-hover-visible", "true");
  }
  if (preview.getAttribute("aria-hidden") !== "false") {
    preview.setAttribute("aria-hidden", "false");
  }
}

function hideHoverPreviewDomImmediate(): void {
  activeHoverFitSession = null;
  if (typeof document === "undefined") {
    return;
  }
  const preview = document.getElementById("card-hover-preview");
  if (preview) {
    resetHoverPreviewFitDom(preview);
    if (
      preview.getAttribute("data-hover-visible") === "true" ||
      preview.classList.contains("visible")
    ) {
      hoverImperativelyHidden = true;
      preview.classList.remove("visible");
      preview.setAttribute("data-hover-visible", "false");
      preview.setAttribute("aria-hidden", "true");
    }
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

  if (
    lastHoverTargetEl?.isConnected &&
    lastHoverTargetEl.getAttribute("data-card-id") === idStr
  ) {
    const r = lastHoverTargetEl.getBoundingClientRect();
    if (r.width > 0 && r.height > 0) {
      return lastHoverTargetEl;
    }
  }

  const expandedModal = document.getElementById(
    "expanded-section-overlay-modal",
  );
  const corpusModal = document.getElementById("search-overlay-modal");
  const activeOverlayModal = expandedModal?.classList.contains("open")
    ? expandedModal
    : corpusModal?.classList.contains("open")
      ? corpusModal
      : null;
  const candidates = document.querySelectorAll(HOVER_TARGET_SELECTOR);
  let best: Element | null = null;
  let bestScore = Number.POSITIVE_INFINITY;

  for (let i = 0; i < candidates.length; i += 1) {
    const el = candidates[i];
    if (el.getAttribute("data-card-id") !== idStr) {
      continue;
    }
    if (activeOverlayModal && !activeOverlayModal.contains(el)) {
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

export interface RectBounds {
  left: number;
  top: number;
  right: number;
  bottom: number;
  width: number;
  height: number;
}

const HOVER_MARGIN_PX = 12;
const HOVER_GAP_PX = 14;
export const HOVER_TARGET_WIDTH_PX = 920;
export const HOVER_DENSE_MAX_WIDTH_PX = 980;
export const HOVER_MIN_TARGET_WIDTH_PX = 700;
const HOVER_VIEWPORT_WIDTH_RATIO = 0.595;
export const HOVER_COMPACT_LAYOUT_WIDTH_PX = 720;
export const HOVER_MIN_SPLIT_WIDTH_PX = 560;
export const HOVER_NARROW_RECIPES_WIDTH_PX = 520;
export const HOVER_COMPACT_SPLIT_WIDTH_PX = 480;
const HOVER_MIN_CURSOR_FALLBACK_WIDTH_PX = 360;
const HOVER_DEFAULT_HEIGHT_PX = 380;

export type HoverFitTier = "normal" | "tight" | "ultra";

interface ActiveHoverFitSession {
  cardId: number;
  targetEl: Element | null;
  vw: number;
  vh: number;
  solvedWidth: number;
  fitTier: HoverFitTier;
  fitScale: number;
}

let hoverPreviewResizeObserver: ResizeObserver | null = null;
let observedHoverPreviewEl: HTMLElement | null = null;
let activeHoverFitSession: ActiveHoverFitSession | null = null;
let lastWidthResyncKey = "";
let hoverSyncRafSeq = 0;
let hoverImperativelyHidden = false;

export function computeHoverPreviewDimensions(
  vw: number,
  vh: number,
  contentHeight?: number,
  allowDenseExpand = false,
): [number, number] {
  const maxAvailW = Math.max(1, vw - HOVER_MARGIN_PX * 2);
  const targetW = allowDenseExpand
    ? HOVER_DENSE_MAX_WIDTH_PX
    : Math.max(
        HOVER_MIN_TARGET_WIDTH_PX,
        Math.min(
          HOVER_TARGET_WIDTH_PX,
          Math.round(vw * HOVER_VIEWPORT_WIDTH_RATIO),
        ),
      );
  const pw = Math.round(Math.min(targetW, maxAvailW));
  const maxAvailH = Math.max(1, vh - HOVER_MARGIN_PX * 2);
  const requestedH =
    contentHeight !== undefined && contentHeight > 0
      ? Math.round(contentHeight)
      : HOVER_DEFAULT_HEIGHT_PX;
  const ph = Math.max(1, Math.min(maxAvailH, requestedH));
  return [pw, ph];
}

/**
 * Resolves the horizontal avoidance bounds when hovering an inline card entity inside
 * `#svg-card-container`: prefers the outer `.svg-card-stage` bounds whenever the floating
 * preview fits cleanly beside the stage, falling back to `#svg-card-container` otherwise.
 */
export function resolveHoverHorizontalBounds(
  anchorRect: RectBounds,
  svgContainerRect: RectBounds | null,
  svgStageRect: RectBounds | null,
  vw: number,
  vh: number,
): RectBounds {
  if (!svgContainerRect) {
    return anchorRect;
  }
  if (svgStageRect && svgStageRect.width > 0) {
    const [pw] = computeHoverPreviewDimensions(vw, vh);
    const minSplitW = Math.min(pw, HOVER_MIN_SPLIT_WIDTH_PX);
    const stageSpaceRight =
      vw - svgStageRect.right - HOVER_GAP_PX - HOVER_MARGIN_PX;
    const stageSpaceLeft = svgStageRect.left - HOVER_GAP_PX - HOVER_MARGIN_PX;
    if (stageSpaceRight >= minSplitW || stageSpaceLeft >= minSplitW) {
      return svgStageRect;
    }
  }
  return svgContainerRect;
}

/**
 * Pure viewport-clamped floating preview geometry solver returning
 * `[left, top, width, height, placementCode, verticalCode]`
 * (`placementCode`: `0` = right, `1` = left, `2` = below, `3` = above).
 */
export function computeHoverPlacementBox(
  rect: RectBounds,
  horizRect: RectBounds,
  vw: number,
  vh: number,
  clientX = 0,
  contentHeight?: number,
  clientY = 0,
  allowDenseExpand = false,
): Float64Array | null {
  if (rect.width <= 0 || rect.height <= 0 || vw <= 0 || vh <= 0) {
    return null;
  }

  const maxAvailW = Math.max(1, vw - HOVER_MARGIN_PX * 2);
  const maxAvailH = Math.max(1, vh - HOVER_MARGIN_PX * 2);
  const [basePw, ph] = computeHoverPreviewDimensions(
    vw,
    vh,
    contentHeight,
    allowDenseExpand,
  );
  let pw = basePw;
  const prefersWideForOverflow =
    allowDenseExpand ||
    (contentHeight !== undefined && contentHeight > maxAvailH);

  const minTop = HOVER_MARGIN_PX;
  const maxTop = Math.max(HOVER_MARGIN_PX, vh - HOVER_MARGIN_PX - ph);

  const spaceRight = vw - horizRect.right - HOVER_GAP_PX - HOVER_MARGIN_PX;
  const spaceLeft = horizRect.left - HOVER_GAP_PX - HOVER_MARGIN_PX;
  const maxSideSpace = Math.max(spaceRight, spaceLeft);

  const placeBesideHorizRect = (sidePw: number): Float64Array => {
    const clampedPw = Math.min(maxAvailW, sidePw);
    const maxLeft = Math.max(HOVER_MARGIN_PX, vw - HOVER_MARGIN_PX - clampedPw);
    let placementCode = 0;
    let rawLeft = 0;
    if (
      spaceRight >= clampedPw &&
      (spaceRight >= spaceLeft || spaceLeft < clampedPw)
    ) {
      placementCode = 0;
      rawLeft = Math.round(horizRect.right + HOVER_GAP_PX);
    } else {
      placementCode = 1;
      rawLeft = Math.round(horizRect.left - HOVER_GAP_PX - clampedPw);
    }
    const left = Math.max(HOVER_MARGIN_PX, Math.min(maxLeft, rawLeft));

    const idealTop = rect.top + (rect.height - ph) * 0.5;
    let top = Math.round(idealTop);
    let verticalCode = 0;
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

    return Float64Array.of(
      left,
      top,
      clampedPw,
      ph,
      placementCode,
      verticalCode,
    );
  };

  if (spaceRight >= pw || spaceLeft >= pw) {
    return placeBesideHorizRect(pw);
  }

  if (
    (!prefersWideForOverflow && maxSideSpace >= HOVER_MIN_SPLIT_WIDTH_PX) ||
    (prefersWideForOverflow && maxSideSpace >= HOVER_COMPACT_LAYOUT_WIDTH_PX)
  ) {
    return placeBesideHorizRect(Math.floor(maxSideSpace));
  }

  const maxLeft = Math.max(HOVER_MARGIN_PX, vw - HOVER_MARGIN_PX - pw);
  const centeredLeft = Math.max(
    HOVER_MARGIN_PX,
    Math.min(maxLeft, Math.round(rect.left + (rect.width - pw) * 0.5)),
  );

  const spaceBelow = vh - rect.bottom - HOVER_GAP_PX - HOVER_MARGIN_PX;
  const spaceAbove = rect.top - HOVER_GAP_PX - HOVER_MARGIN_PX;
  if (spaceBelow >= ph || spaceAbove >= ph) {
    if (spaceBelow >= ph && (spaceBelow >= spaceAbove || spaceAbove < ph)) {
      const top = Math.max(
        minTop,
        Math.min(maxTop, Math.round(rect.bottom + HOVER_GAP_PX)),
      );
      return Float64Array.of(centeredLeft, top, pw, ph, 2, 2);
    }
    const top = Math.max(
      minTop,
      Math.min(maxTop, Math.round(rect.top - HOVER_GAP_PX - ph)),
    );
    return Float64Array.of(centeredLeft, top, pw, ph, 3, 1);
  }

  if (maxSideSpace >= HOVER_COMPACT_SPLIT_WIDTH_PX) {
    return placeBesideHorizRect(Math.floor(maxSideSpace));
  }

  const refY = clientY > 0 ? clientY : Math.round(rect.top + rect.height * 0.5);
  const cursorBelow = vh - refY - 18 - HOVER_MARGIN_PX;
  const cursorAbove = refY - 18 - HOVER_MARGIN_PX;

  if (cursorBelow >= ph || cursorAbove >= ph) {
    if (cursorBelow >= ph && (cursorBelow >= cursorAbove || cursorAbove < ph)) {
      const rawTop = Math.min(
        maxTop,
        Math.max(rect.bottom + HOVER_GAP_PX, refY + 18),
      );
      const top = Math.max(minTop, Math.min(maxTop, Math.round(rawTop)));
      return Float64Array.of(centeredLeft, top, pw, ph, 2, 2);
    }
    const rawTop = Math.max(
      minTop,
      Math.min(rect.top - HOVER_GAP_PX - ph, refY - 18 - ph),
    );
    const top = Math.max(minTop, Math.min(maxTop, Math.round(rawTop)));
    return Float64Array.of(centeredLeft, top, pw, ph, 3, 1);
  }

  const refX = clientX > 0 ? clientX : Math.round(rect.left + rect.width * 0.5);
  const cursorRight = vw - refX - 18 - HOVER_MARGIN_PX;
  const cursorLeft = refX - 18 - HOVER_MARGIN_PX;
  const maxCursorSide = Math.floor(Math.max(cursorRight, cursorLeft));

  if (
    basePw >= HOVER_MIN_TARGET_WIDTH_PX &&
    maxCursorSide >= HOVER_MIN_CURSOR_FALLBACK_WIDTH_PX &&
    maxCursorSide < pw
  ) {
    pw = Math.min(maxAvailW, maxCursorSide);
  }
  const cursorMaxLeft = Math.max(HOVER_MARGIN_PX, vw - HOVER_MARGIN_PX - pw);
  let placementCode = 0;
  let left = 0;
  if (cursorRight >= cursorLeft) {
    placementCode = 0;
    left = Math.round(
      Math.min(cursorMaxLeft, Math.max(HOVER_MARGIN_PX, refX + 18)),
    );
  } else {
    placementCode = 1;
    left = Math.round(
      Math.max(HOVER_MARGIN_PX, Math.min(cursorMaxLeft, refX - 18 - pw)),
    );
  }
  left = Math.max(HOVER_MARGIN_PX, Math.min(cursorMaxLeft, left));

  const idealTop = rect.top + (rect.height - ph) * 0.5;
  let top = Math.round(idealTop);
  let verticalCode = 0;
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

/**
 * Computes viewport-clamped floating preview coordinates `[left, top, width, height, placementCode, verticalCode, vh]`
 * where `placementCode` is `0` (`"right"`), `1` (`"left"`), `2` (`"below"`), or `3` (`"above"`),
 * and `verticalCode` is `0` (`"center"`), `1` (`"top"`), or `2` (`"bottom"`).
 */
export function computeHoverPlacement(
  cardId: number,
  clientX: number,
  clientY: number,
  isDenseHint = false,
): Float64Array | null {
  return computeHoverPlacementWithHeight(
    cardId,
    clientX,
    clientY,
    undefined,
    isDenseHint,
  );
}

function computeHoverPlacementWithHeight(
  cardId: number,
  clientX: number,
  clientY: number,
  measuredHeight?: number,
  isDenseHint = false,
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

  let effectiveHeight = measuredHeight;
  let isDenseCard = Boolean(isDenseHint);
  if (typeof document !== "undefined") {
    const existing = document.getElementById("card-hover-preview");
    if (
      existing !== null &&
      typeof existing.getAttribute === "function" &&
      (existing.getAttribute("data-hover-visible") === "true" ||
        lastHoverTargetEl !== null) &&
      existing.getAttribute("data-hover-card-id") === String(cardId)
    ) {
      isDenseCard =
        isDenseCard || existing.getAttribute("data-hover-dense") === "true";
      if (effectiveHeight === undefined || effectiveHeight <= 0) {
        const r = existing.getBoundingClientRect();
        if (r.height > 0) {
          effectiveHeight = r.height;
        }
      }
    }
  }

  // When hovering an inline card entity inside `#svg-card-container`,
  // use the outer stage's horizontal bounds so the floating card preview appears cleanly
  // alongside the left stage without obscuring the Hero Card lore box.
  const stageContainer = anchor.closest("#svg-card-container");
  const svgContainerRect = stageContainer
    ? stageContainer.getBoundingClientRect()
    : null;
  const stageWrap = stageContainer
    ? stageContainer.closest(".svg-card-stage")
    : null;
  const svgStageRect = stageWrap ? stageWrap.getBoundingClientRect() : null;
  const horizRect = resolveHoverHorizontalBounds(
    rect,
    svgContainerRect,
    svgStageRect,
    vw,
    vh,
  );
  const allowDenseExpand =
    isDenseCard &&
    (anchor.closest("#expanded-section-overlay-modal") !== null ||
      anchor.closest(".right-stage-container") === null);

  const box = computeHoverPlacementBox(
    rect,
    horizRect,
    vw,
    vh,
    clientX || lastClientX,
    effectiveHeight,
    clientY || lastClientY,
    allowDenseExpand,
  );
  if (!box) {
    return null;
  }
  return Float64Array.of(box[0], box[1], box[2], box[3], box[4], box[5], vh);
}

/**
 * Deterministic monotonic overflow-fit pass ensuring `.card-hover-preview-stage` never clips
 * text vertically (`stage.scrollHeight <= stage.clientHeight + 1` at `maxAvailH = vh - 24`).
 * Normal and short cards remain untouched at `"normal"` (`fitScale = 1`); dense cards that still
 * exceed `maxAvailH` step progressively through `"tight"`, `"ultra"`, and a bounded proportional
 * `--hover-fit-scale` custom property on `.card-hover-preview-stage`.
 */
export function fitHoverPreviewStageToViewport(
  preview: Pick<
    HTMLElement,
    "setAttribute" | "removeAttribute" | "querySelector"
  >,
  maxAvailH: number,
): { fitTier: HoverFitTier; fitScale: number } {
  const stage = preview.querySelector(
    ".card-hover-preview-stage",
  ) as HTMLElement | null;
  if (!stage) {
    return { fitTier: "normal", fitScale: 1 };
  }

  const isOverflowing = (): boolean => {
    const ch =
      stage.clientHeight > 0
        ? Math.min(stage.clientHeight, maxAvailH)
        : maxAvailH;
    return stage.scrollHeight > ch + 1;
  };

  preview.removeAttribute("data-hover-fit");
  preview.removeAttribute("data-hover-scaled");
  stage.style?.removeProperty?.("--hover-fit-scale");

  if (!isOverflowing()) {
    return { fitTier: "normal", fitScale: 1 };
  }

  preview.setAttribute("data-hover-fit", "tight");
  if (!isOverflowing()) {
    return { fitTier: "tight", fitScale: 1 };
  }

  preview.setAttribute("data-hover-fit", "ultra");
  if (!isOverflowing()) {
    return { fitTier: "ultra", fitScale: 1 };
  }

  preview.setAttribute("data-hover-scaled", "true");
  const targetH = Math.max(
    120,
    (stage.clientHeight > 0
      ? Math.min(stage.clientHeight, maxAvailH)
      : maxAvailH) - 2,
  );
  let scale = Math.max(
    0.5,
    Math.min(0.96, (targetH / Math.max(1, stage.scrollHeight)) ** 0.68 * 0.98),
  );
  stage.style?.setProperty?.("--hover-fit-scale", scale.toFixed(3));

  for (let iter = 0; iter < 4; iter += 1) {
    if (!isOverflowing() || scale <= 0.5) {
      break;
    }
    const ratio = targetH / Math.max(1, stage.scrollHeight);
    scale = Math.max(0.5, Math.min(scale - 0.02, scale * ratio ** 0.72 * 0.98));
    stage.style?.setProperty?.("--hover-fit-scale", scale.toFixed(3));
  }

  return { fitTier: "ultra", fitScale: Number(scale.toFixed(3)) };
}

function syncHoverPreviewPositionDom(preview: HTMLElement): void {
  if (typeof window === "undefined") {
    return;
  }
  const cardId = Number.parseInt(
    preview.getAttribute("data-hover-card-id") || "0",
    10,
  );
  const activeTargetCardId =
    lastHoverTargetEl !== null
      ? Number.parseInt(
          lastHoverTargetEl.getAttribute("data-card-id") || "0",
          10,
        )
      : 0;
  if (
    lastHoverTargetEl !== null &&
    cardId > 0 &&
    activeTargetCardId === cardId
  ) {
    hoverImperativelyHidden = false;
    showHoverPreviewDomImmediate(preview);
  }
  if (
    preview.getAttribute("data-hover-visible") !== "true" ||
    !preview.classList.contains("visible")
  ) {
    return;
  }
  const renderedRect = preview.getBoundingClientRect();
  if (renderedRect.width <= 0 || renderedRect.height <= 0) {
    return;
  }
  const vw = window.innerWidth;
  const vh = window.innerHeight;
  if (vw <= 0 || vh <= 0) {
    return;
  }
  const maxAvailH = Math.max(1, vh - HOVER_MARGIN_PX * 2);

  const stageEl = preview.querySelector(
    ".card-hover-preview-stage",
  ) as HTMLElement | null;
  const currentlyOverflowing =
    stageEl !== null &&
    stageEl.scrollHeight >
      (stageEl.clientHeight > 0
        ? Math.min(stageEl.clientHeight, maxAvailH)
        : maxAvailH) +
        1;

  // Fast idempotence guard: if we already solved and fitted this exact (cardId, targetEl, vw, vh)
  // and the rendered width matches with zero vertical overflow, avoid mutating DOM inside ResizeObserver.
  if (
    cardId > 0 &&
    activeHoverFitSession !== null &&
    activeHoverFitSession.cardId === cardId &&
    activeHoverFitSession.targetEl === lastHoverTargetEl &&
    activeHoverFitSession.vw === vw &&
    activeHoverFitSession.vh === vh &&
    preview.style.width ===
      `${activeHoverFitSession.solvedWidth.toFixed(1)}px` &&
    !currentlyOverflowing
  ) {
    const finalMaxTop = Math.max(
      HOVER_MARGIN_PX,
      vh - HOVER_MARGIN_PX - renderedRect.height,
    );
    if (
      renderedRect.top >= HOVER_MARGIN_PX - 0.5 &&
      renderedRect.top <= finalMaxTop + 0.5
    ) {
      return;
    }
  }

  if (
    activeHoverFitSession === null ||
    activeHoverFitSession.cardId !== cardId ||
    activeHoverFitSession.targetEl !== lastHoverTargetEl ||
    activeHoverFitSession.vw !== vw ||
    activeHoverFitSession.vh !== vh
  ) {
    preview.removeAttribute("data-hover-fit");
    preview.removeAttribute("data-hover-scaled");
    stageEl?.style?.removeProperty?.("--hover-fit-scale");
  }

  const freshRect = preview.getBoundingClientRect();
  const naturalHeight = Math.max(
    freshRect.height,
    stageEl ? stageEl.scrollHeight : 0,
  );

  const solved =
    cardId > 0
      ? computeHoverPlacementWithHeight(
          cardId,
          lastClientX,
          lastClientY,
          naturalHeight,
        )
      : null;

  if (solved) {
    const solvedWidth = solved[2];
    const nextWidth = `${solvedWidth.toFixed(1)}px`;
    const pCode = Math.round(solved[4]);
    const nextPlacement =
      pCode === 1
        ? "left"
        : pCode === 2
          ? "below"
          : pCode === 3
            ? "above"
            : "right";
    const nextVert =
      solved[5] >= 1.5 ? "bottom" : solved[5] >= 0.5 ? "top" : "center";
    const nextCompactW =
      solvedWidth < HOVER_COMPACT_LAYOUT_WIDTH_PX ? "true" : "false";
    const nextNarrowRecipes =
      solvedWidth < HOVER_NARROW_RECIPES_WIDTH_PX ? "true" : "false";

    if (preview.style.width !== nextWidth) {
      preview.style.width = nextWidth;
    }
    if (preview.getAttribute("data-placement") !== nextPlacement) {
      preview.setAttribute("data-placement", nextPlacement);
    }
    if (preview.getAttribute("data-vertical-align") !== nextVert) {
      preview.setAttribute("data-vertical-align", nextVert);
    }
    if (preview.getAttribute("data-compact-width") !== nextCompactW) {
      preview.setAttribute("data-compact-width", nextCompactW);
    }
    if (preview.getAttribute("data-narrow-recipes") !== nextNarrowRecipes) {
      preview.setAttribute("data-narrow-recipes", nextNarrowRecipes);
    }

    const fitResult = fitHoverPreviewStageToViewport(preview, maxAvailH);
    const postFitRect = preview.getBoundingClientRect();
    const postFitH =
      postFitRect.height > 0
        ? Math.min(maxAvailH, postFitRect.height)
        : solved[3];
    const postMaxTop = Math.max(
      HOVER_MARGIN_PX,
      vh - HOVER_MARGIN_PX - postFitH,
    );
    let finalTop = Math.max(
      HOVER_MARGIN_PX,
      Math.min(postMaxTop, Math.round(solved[1])),
    );
    if ((pCode === 0 || pCode === 1) && postFitH < solved[3] - 2) {
      const anchor = resolveHoverAnchorElement(
        cardId,
        lastClientX,
        lastClientY,
      );
      if (anchor) {
        const ar = anchor.getBoundingClientRect();
        if (ar.height > 0) {
          const idealTop = ar.top + (ar.height - postFitH) * 0.5;
          finalTop = Math.max(
            HOVER_MARGIN_PX,
            Math.min(postMaxTop, Math.round(idealTop)),
          );
        }
      }
    }

    const nextLeft = `${solved[0].toFixed(1)}px`;
    const nextTop = `${finalTop.toFixed(1)}px`;
    if (preview.style.left !== nextLeft) {
      preview.style.left = nextLeft;
    }
    if (preview.style.top !== nextTop) {
      preview.style.top = nextTop;
    }

    activeHoverFitSession = {
      cardId,
      targetEl: lastHoverTargetEl,
      vw,
      vh,
      solvedWidth,
      fitTier: fitResult.fitTier,
      fitScale: fitResult.fitScale,
    };

    const renderedSolvedWidth = Number.parseFloat(
      preview.getAttribute("data-solved-width") || "0",
    );
    const resyncKey = `${cardId}:${vw}x${vh}:${Math.round(solvedWidth)}`;
    if (
      wasmHoverShowCallback &&
      renderedSolvedWidth > 0 &&
      Math.abs(solvedWidth - renderedSolvedWidth) >= 2 &&
      lastWidthResyncKey !== resyncKey
    ) {
      lastWidthResyncKey = resyncKey;
      wasmHoverShowCallback(cardId, lastClientX, lastClientY);
    }
    return;
  }

  fitHoverPreviewStageToViewport(preview, maxAvailH);
  const postRect = preview.getBoundingClientRect();
  const maxLeft = Math.max(
    HOVER_MARGIN_PX,
    vw - HOVER_MARGIN_PX - postRect.width,
  );
  const maxTop = Math.max(
    HOVER_MARGIN_PX,
    vh - HOVER_MARGIN_PX - postRect.height,
  );
  const clampedLeft = Math.round(
    Math.max(HOVER_MARGIN_PX, Math.min(maxLeft, postRect.left)),
  );
  const clampedTop = Math.round(
    Math.max(HOVER_MARGIN_PX, Math.min(maxTop, postRect.top)),
  );
  preview.style.left = `${clampedLeft.toFixed(1)}px`;
  preview.style.top = `${clampedTop.toFixed(1)}px`;
}

export function ensureHoverPreviewResizeObserver(preview: HTMLElement): void {
  if (typeof ResizeObserver === "undefined") {
    return;
  }
  if (
    !hoverPreviewResizeObserver ||
    !(hoverPreviewResizeObserver instanceof ResizeObserver)
  ) {
    hoverPreviewResizeObserver = new ResizeObserver((entries) => {
      for (const entry of entries) {
        if (entry.target instanceof HTMLElement) {
          syncHoverPreviewPositionDom(entry.target);
        }
      }
    });
    observedHoverPreviewEl = null;
  }
  if (observedHoverPreviewEl === preview) {
    return;
  }
  if (observedHoverPreviewEl && observedHoverPreviewEl !== preview) {
    hoverPreviewResizeObserver.unobserve(observedHoverPreviewEl);
  }
  observedHoverPreviewEl = preview;
  hoverPreviewResizeObserver.observe(preview);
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
  activeHoverFitSession = null;
  lastWidthResyncKey = "";
  hoverImperativelyHidden = false;
}

function isDomElementLike(val: unknown): val is Element {
  if (typeof Element !== "undefined") {
    return val instanceof Element;
  }
  return (
    typeof val === "object" &&
    val !== null &&
    typeof (val as Element).closest === "function" &&
    typeof (val as Element).getAttribute === "function"
  );
}

function isDomNodeLike(val: unknown): val is Node {
  if (typeof Node !== "undefined") {
    return val instanceof Node;
  }
  return (
    typeof val === "object" &&
    val !== null &&
    typeof (val as Node).contains === "function"
  );
}

function isElementHiddenForShortcuts(active: Element | null): boolean {
  if (!active) {
    return false;
  }
  if (
    "isConnected" in active &&
    (active as { isConnected?: unknown }).isConnected === false
  ) {
    return true;
  }
  if (isDomElementLike(active) && typeof active.closest === "function") {
    return Boolean(
      active.closest(
        ".workspace-pane-hidden, .hidden, [hidden], #search-overlay-modal:not(.open)",
      ),
    );
  }
  return false;
}

export function isEditableActiveElement(active: Element | null): boolean {
  if (!active || isElementHiddenForShortcuts(active)) {
    return false;
  }
  const tag =
    typeof active.tagName === "string" ? active.tagName.toUpperCase() : "";
  if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") {
    return true;
  }
  return Boolean((active as HTMLElement).isContentEditable);
}

export function isInteractiveControlActiveElement(
  active: Element | null,
): boolean {
  if (!active || isElementHiddenForShortcuts(active)) {
    return false;
  }
  const tag =
    typeof active.tagName === "string" ? active.tagName.toUpperCase() : "";
  if (tag === "BUTTON" || tag === "SUMMARY" || tag === "A") {
    return true;
  }
  if (typeof active.getAttribute === "function") {
    const role = active.getAttribute("role");
    if (role === "button" || role === "tab") {
      return true;
    }
  }
  if (isDomElementLike(active) && typeof active.closest === "function") {
    return Boolean(
      active.closest('button, summary, a[href], [role="button"], [role="tab"]'),
    );
  }
  return false;
}

const MOD_BIT_CTRL = 1 << 0;
const MOD_BIT_META = 1 << 1;
const MOD_BIT_ALT = 1 << 2;
const MOD_BIT_SHIFT = 1 << 3;

const DOM_FLAG_ACTIVE_EDITABLE = 1 << 0;
const DOM_FLAG_IN_MODAL_SEARCH = 1 << 1;
const DOM_FLAG_IS_CARD_TILE = 1 << 2;
const DOM_FLAG_EXPANDED_SECTION_OPEN = 1 << 3;
const DOM_FLAG_HOVER_PREVIEW_VISIBLE = 1 << 4;
const DOM_FLAG_ACTIVE_INTERACTIVE_CONTROL = 1 << 5;

let wasmGlobalShortcutCallback:
  | ((
      key: string,
      code: string,
      modsBitmask: number,
      domFlagsBitmask: number,
    ) => boolean)
  | null = null;

export function registerGlobalShortcutCallback(
  cb: (
    key: string,
    code: string,
    modsBitmask: number,
    domFlagsBitmask: number,
  ) => boolean,
): void {
  wasmGlobalShortcutCallback = cb;
}

export function packShortcutModifierBits(evt: {
  ctrlKey?: boolean;
  metaKey?: boolean;
  altKey?: boolean;
  shiftKey?: boolean;
}): number {
  let bits = 0;
  if (evt.ctrlKey) bits |= MOD_BIT_CTRL;
  if (evt.metaKey) bits |= MOD_BIT_META;
  if (evt.altKey) bits |= MOD_BIT_ALT;
  if (evt.shiftKey) bits |= MOD_BIT_SHIFT;
  return bits;
}

export function readShortcutDomFlags(doc: Document = document): number {
  let flags = 0;
  const active = doc.activeElement;
  const activeVisible = active && !isElementHiddenForShortcuts(active);
  if (activeVisible && isEditableActiveElement(active)) {
    flags |= DOM_FLAG_ACTIVE_EDITABLE;
  }
  if (
    activeVisible &&
    (active.id === "explorer-search-input" ||
      active.id === "expanded-section-search-input")
  ) {
    flags |= DOM_FLAG_IN_MODAL_SEARCH;
  }
  if (
    activeVisible &&
    isDomElementLike(active) &&
    typeof active.closest === "function" &&
    active.closest("a.mdm-card-tile") &&
    active.closest("#card-list, #expanded-section-card-list")
  ) {
    flags |= DOM_FLAG_IS_CARD_TILE;
  }
  const expandedModal = doc.getElementById("expanded-section-overlay-modal");
  if (expandedModal?.classList.contains("open")) {
    flags |= DOM_FLAG_EXPANDED_SECTION_OPEN;
  }
  const hoverPreview = doc.getElementById("card-hover-preview");
  if (hoverPreview?.classList.contains("visible")) {
    flags |= DOM_FLAG_HOVER_PREVIEW_VISIBLE;
  }
  if (activeVisible && isInteractiveControlActiveElement(active)) {
    flags |= DOM_FLAG_ACTIVE_INTERACTIVE_CONTROL;
  }
  return flags;
}

export function handleExpandedSectionPageFallback(
  evt: KeyboardEvent,
  doc: Document = document,
): boolean {
  if (
    evt.defaultPrevented ||
    (evt.key !== "PageUp" &&
      evt.key !== "PageDown" &&
      evt.key !== "Home" &&
      evt.key !== "End") ||
    evt.ctrlKey ||
    evt.metaKey ||
    evt.altKey ||
    evt.shiftKey
  ) {
    return false;
  }
  const expandedModal = doc.getElementById("expanded-section-overlay-modal");
  if (!expandedModal?.classList.contains("open")) {
    return false;
  }
  const active = doc.activeElement;
  if (isEditableActiveElement(active)) {
    return false;
  }
  const expandedDialog = doc.getElementById("expanded-section-dialog");
  if (expandedDialog && active && expandedDialog.contains(active)) {
    return false;
  }
  const focusDialog = () => {
    if (
      expandedDialog &&
      typeof (expandedDialog as HTMLElement).focus === "function"
    ) {
      try {
        (expandedDialog as HTMLElement).focus({ preventScroll: true });
      } catch {
        (expandedDialog as HTMLElement).focus();
      }
    }
  };
  if (evt.key === "Home" || evt.key === "End") {
    focusDialog();
    return false;
  }
  const btnId =
    evt.key === "PageUp"
      ? "expanded-section-page-prev"
      : "expanded-section-page-next";
  const pageBtn = doc.getElementById(btnId) as HTMLButtonElement | null;
  const isDisabled =
    !pageBtn ||
    Boolean(pageBtn.disabled) ||
    (typeof pageBtn.hasAttribute === "function" &&
      pageBtn.hasAttribute("disabled"));
  if (!isDisabled && typeof pageBtn.click === "function") {
    evt.preventDefault();
    pageBtn.click();
    focusDialog();
    return true;
  }
  focusDialog();
  return false;
}

export function installCardHoverController(targetDoc?: Document): void {
  const doc =
    targetDoc ?? (typeof document !== "undefined" ? document : undefined);
  if (!doc) {
    return;
  }
  if (!targetDoc) {
    if (hoverControllerInstalled) {
      return;
    }
    hoverControllerInstalled = true;
  }

  const dismissAll = () => {
    const hadHover =
      lastHoverTargetEl !== null ||
      lastNotifiedTargetEl !== null ||
      doc.getElementById("card-hover-preview")?.classList.contains("visible");
    lastHoverTargetEl = null;
    lastNotifiedTargetEl = null;
    lastWidthResyncKey = "";
    hoverSyncRafSeq += 1;
    const preview = doc.getElementById("card-hover-preview");
    resetHoverPreviewFitDom(preview);
    if (
      preview &&
      (preview.getAttribute("data-hover-visible") === "true" ||
        preview.classList.contains("visible"))
    ) {
      hoverImperativelyHidden = true;
      preview.classList.remove("visible");
      preview.setAttribute("data-hover-visible", "false");
      preview.setAttribute("aria-hidden", "true");
    }
    if (!targetDoc) {
      hideHoverPreviewDomImmediate();
    }
    if (hadHover) {
      wasmHoverDismissCallback?.();
    }
  };

  const handlePointerEnterOrOver = (evt: Event) => {
    const ptrType = (evt as { pointerType?: unknown }).pointerType;
    if (typeof ptrType === "string" && ptrType.length > 0) {
      lastPointerType = ptrType;
    }
    if (lastPointerType === "touch") {
      return;
    }
    const cx = (evt as { clientX?: unknown }).clientX;
    const cy = (evt as { clientY?: unknown }).clientY;
    if (
      typeof cx === "number" &&
      typeof cy === "number" &&
      (cx > 0 || cy > 0)
    ) {
      lastClientX = cx;
      lastClientY = cy;
    }
    const targetNode = evt.target;
    if (!isDomElementLike(targetNode)) {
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
          resetHoverPreviewFitDom(doc.getElementById("card-hover-preview"));
          wasmHoverShowCallback?.(cardId, lastClientX, lastClientY);
          const activePreview = doc.getElementById("card-hover-preview");
          if (
            activePreview &&
            wasmHoverShowCallback &&
            (hoverImperativelyHidden ||
              activePreview.getAttribute("data-hover-card-id") !== null)
          ) {
            hoverImperativelyHidden = false;
            showHoverPreviewDomImmediate(activePreview);
          }
          if (!targetDoc && typeof requestAnimationFrame === "function") {
            const seq = ++hoverSyncRafSeq;
            requestAnimationFrame(() => {
              if (seq !== hoverSyncRafSeq) {
                return;
              }
              const el = doc.getElementById("card-hover-preview");
              if (el instanceof HTMLElement) {
                syncHoverPreviewPositionDom(el);
              }
            });
          }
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
    if (!isDomNodeLike(targetNode) || !lastHoverTargetEl.contains(targetNode)) {
      return;
    }
    const related = (evt as MouseEvent).relatedTarget;
    if (isDomNodeLike(related) && lastHoverTargetEl.contains(related)) {
      return;
    }
    const nextMatch = isDomElementLike(related)
      ? related.closest(HOVER_TARGET_SELECTOR)
      : null;
    if (!nextMatch) {
      dismissAll();
    }
  };

  doc.addEventListener("pointerover", handlePointerEnterOrOver, {
    capture: true,
    passive: true,
  });
  doc.addEventListener("mouseover", handlePointerEnterOrOver, {
    capture: true,
    passive: true,
  });
  doc.addEventListener("pointerout", handlePointerOutOrLeave, {
    capture: true,
    passive: true,
  });
  doc.addEventListener("mouseout", handlePointerOutOrLeave, {
    capture: true,
    passive: true,
  });
  doc.addEventListener("pointerleave", handlePointerOutOrLeave, {
    capture: true,
    passive: true,
  });
  doc.addEventListener("mouseleave", handlePointerOutOrLeave, {
    capture: true,
    passive: true,
  });
  doc.addEventListener(
    "pointerdown",
    (evt: PointerEvent) => {
      if (evt.pointerType) {
        lastPointerType = evt.pointerType;
      }
      dismissAll();
    },
    { capture: true, passive: true },
  );
  doc.addEventListener(
    "click",
    () => {
      dismissAll();
    },
    { capture: true, passive: true },
  );
  doc.addEventListener(
    "scroll",
    () => {
      dismissAll();
    },
    { capture: true, passive: true },
  );
  doc.addEventListener(
    "wheel",
    () => {
      dismissAll();
    },
    { capture: true, passive: true },
  );
  if (targetDoc) {
    return;
  }
  document.addEventListener("keydown", (evt: KeyboardEvent) => {
    if (evt.defaultPrevented) {
      return;
    }
    if (wasmGlobalShortcutCallback) {
      const handled = wasmGlobalShortcutCallback(
        evt.key,
        evt.code || "",
        packShortcutModifierBits(evt),
        readShortcutDomFlags(document),
      );
      if (handled) {
        evt.preventDefault();
        return;
      }
    }
    if (handleExpandedSectionPageFallback(evt, document)) {
      return;
    }
  });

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

function extractRouteDescriptor(urlOrPath: string): {
  isStudio: boolean;
  cardId: string | null;
} {
  let pathname = urlOrPath;
  try {
    if (typeof window !== "undefined") {
      pathname = new URL(urlOrPath, window.location.origin).pathname;
    }
  } catch {
    // Keep raw path
  }
  if (pathname === "/") {
    return { isStudio: false, cardId: "92714517" };
  }
  if (pathname.startsWith("/studio")) {
    return { isStudio: true, cardId: null };
  }
  if (pathname.startsWith("/card/")) {
    const parts = pathname.split("/");
    return {
      isStudio: parts[3] === "studio",
      cardId: parts[2] || null,
    };
  }
  return { isStudio: false, cardId: null };
}

function installScrollPreservationController(): void {
  if (
    scrollPreservationInstalled ||
    typeof window === "undefined" ||
    typeof document === "undefined"
  ) {
    return;
  }
  scrollPreservationInstalled = true;

  const rawScroll = window.scroll.bind(window);
  const rawScrollTo = window.scrollTo.bind(window);
  let preservedScrollX = 0;
  let preservedScrollY = 0;
  let preserveScrollUntil = 0;
  let scrollRestoreMicrotaskPending = false;
  let scrollRestoreRafId: number | null = null;
  let lastKnownCardId =
    extractRouteDescriptor(window.location.pathname).cardId ?? "92714517";

  const restorePreservedScroll = (): void => {
    if (performance.now() > preserveScrollUntil) {
      return;
    }
    if (
      Math.abs(window.scrollY - preservedScrollY) <= 1 &&
      Math.abs(window.scrollX - preservedScrollX) <= 1
    ) {
      return;
    }
    const maxScrollY = Math.max(
      0,
      document.documentElement.scrollHeight - window.innerHeight,
    );
    const clampedY = Math.max(0, Math.min(preservedScrollY, maxScrollY));
    if (
      Math.abs(window.scrollY - clampedY) > 1 ||
      Math.abs(window.scrollX - preservedScrollX) > 1
    ) {
      rawScrollTo(preservedScrollX, clampedY);
    }
  };

  const lockCurrentScrollPosition = (durationMs = 300): void => {
    const now = performance.now();
    if (now >= preserveScrollUntil - 200 || window.scrollY > 0) {
      preservedScrollX = window.scrollX;
      preservedScrollY = window.scrollY;
    }
    preserveScrollUntil = Math.max(preserveScrollUntil, now + durationMs);
    if (!scrollRestoreMicrotaskPending) {
      scrollRestoreMicrotaskPending = true;
      queueMicrotask(() => {
        scrollRestoreMicrotaskPending = false;
        restorePreservedScroll();
      });
    }
    if (
      scrollRestoreRafId === null &&
      typeof window.requestAnimationFrame === "function"
    ) {
      scrollRestoreRafId = window.requestAnimationFrame(() => {
        scrollRestoreRafId = null;
        restorePreservedScroll();
      });
    }
  };

  const handleTabOrInlineTrigger = (evt: Event): void => {
    const target = evt.target;
    if (
      document.querySelector(".mdm-archetype-combobox-field.is-open") !==
        null &&
      (!(target instanceof Element) ||
        !target.closest(".mdm-archetype-combobox"))
    ) {
      const openComboboxes = document.querySelectorAll(
        ".mdm-archetype-combobox:has(.mdm-archetype-combobox-field.is-open)",
      );
      openComboboxes.forEach((box) => {
        const input = box.querySelector(
          ".mdm-archetype-input",
        ) as HTMLElement | null;
        if (input) {
          input.blur();
          input.dispatchEvent(new FocusEvent("blur", { bubbles: false }));
        }
        if (box instanceof HTMLElement) {
          box.blur();
        }
      });
    }
    if (!(target instanceof Element)) {
      return;
    }
    if (
      target.closest(
        ".seg-tabs-group, .seg-tab-btn, .psct-entity-card, .psct-inline-chip, .studio-toggle-btn, .browse-overlay-btn, #close-search-overlay-btn, #card-search-input, .topbar-search-trigger",
      )
    ) {
      lockCurrentScrollPosition(350);
    }
  };

  document.addEventListener("pointerdown", handleTabOrInlineTrigger, {
    capture: true,
    passive: true,
  });
  document.addEventListener("click", handleTabOrInlineTrigger, {
    capture: true,
    passive: true,
  });

  if (typeof window.history !== "undefined") {
    const origPushState = window.history.pushState.bind(window.history);
    const origReplaceState = window.history.replaceState.bind(window.history);

    window.history.pushState = (
      data: unknown,
      unused: string,
      url?: string | URL | null,
    ): void => {
      const prevDesc = extractRouteDescriptor(window.location.pathname);
      const nextDesc = extractRouteDescriptor(
        url != null ? String(url) : window.location.pathname,
      );
      const effectivePrevCardId = prevDesc.cardId ?? lastKnownCardId;
      const effectiveNextCardId = nextDesc.cardId ?? effectivePrevCardId;
      const isDifferentCard =
        nextDesc.cardId !== null &&
        effectivePrevCardId !== null &&
        nextDesc.cardId !== effectivePrevCardId;

      const isSameCardOrOverlay =
        !isDifferentCard &&
        (performance.now() < preserveScrollUntil ||
          nextDesc.isStudio ||
          (prevDesc.isStudio &&
            effectiveNextCardId === lastKnownCardId) ||
          (effectivePrevCardId !== null &&
            effectivePrevCardId === effectiveNextCardId));

      if (isSameCardOrOverlay) {
        lockCurrentScrollPosition(300);
      } else {
        preserveScrollUntil = 0;
        preservedScrollX = 0;
        preservedScrollY = 0;
      }
      if (nextDesc.cardId) {
        lastKnownCardId = nextDesc.cardId;
      }
      origPushState(data, unused, url);
      if (isSameCardOrOverlay) {
        restorePreservedScroll();
      } else {
        rawScrollTo(0, 0);
      }
    };

    window.history.replaceState = (
      data: unknown,
      unused: string,
      url?: string | URL | null,
    ): void => {
      const shouldPreserve = window.scrollY > 0;
      if (shouldPreserve) {
        lockCurrentScrollPosition(250);
      }
      origReplaceState(data, unused, url);
      if (shouldPreserve) {
        restorePreservedScroll();
      }
    };
  }

  window.scroll = ((arg0?: ScrollToOptions | number, arg1?: number): void => {
    const isScrollToZeroObj =
      typeof arg0 === "object" &&
      arg0 !== null &&
      (arg0.top === undefined || arg0.top === 0) &&
      (arg0.left === undefined || arg0.left === 0);
    const isScrollToZeroCoords =
      arg0 === 0 && (arg1 === undefined || arg1 === 0);

    if (isScrollToZeroObj || isScrollToZeroCoords) {
      if (performance.now() < preserveScrollUntil) {
        restorePreservedScroll();
        return;
      }
      rawScrollTo(0, 0);
      return;
    }
    if (typeof arg0 === "object") {
      rawScroll(arg0);
    } else if (typeof arg0 === "number") {
      rawScroll(arg0, arg1 ?? 0);
    }
  }) as typeof window.scroll;

  window.scrollTo = ((arg0?: ScrollToOptions | number, arg1?: number): void => {
    const isScrollToZeroObj =
      typeof arg0 === "object" &&
      arg0 !== null &&
      (arg0.top === undefined || arg0.top === 0) &&
      (arg0.left === undefined || arg0.left === 0);
    const isScrollToZeroCoords =
      arg0 === 0 && (arg1 === undefined || arg1 === 0);

    if (
      (isScrollToZeroObj || isScrollToZeroCoords) &&
      performance.now() < preserveScrollUntil
    ) {
      restorePreservedScroll();
      return;
    }
    if (typeof arg0 === "object" && arg0 !== null) {
      if (typeof arg0.top === "number" && arg0.top > 0) {
        preservedScrollX = arg0.left ?? window.scrollX;
        preservedScrollY = arg0.top;
      }
      rawScrollTo(arg0);
    } else if (typeof arg0 === "number") {
      const y = arg1 ?? 0;
      if (y > 0) {
        preservedScrollX = arg0;
        preservedScrollY = y;
      }
      rawScrollTo(arg0, y);
    }
  }) as typeof window.scrollTo;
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

export const LORE_OBSERVER_ATTRIBUTE_FILTER = [
  "data-artwork-url",
  "data-card-id",
  "data-base-font-px",
  "data-max-font-px",
  "class",
  "height",
] as const;

export const MAX_PENDULUM_LORE_FONT_DELTA_PX = 1.5;

export function coupleDualLoreBoxFontSizes(
  pendPx: number,
  monsterPx: number,
  maxDeltaPx = MAX_PENDULUM_LORE_FONT_DELTA_PX,
): [number, number] {
  const lo = Math.min(pendPx, monsterPx);
  const cap = lo + maxDeltaPx;
  return [Math.min(pendPx, cap), Math.min(monsterPx, cap)];
}

export function computeLoreFitSignature(
  cardId: string,
  className: string,
  textLen: number,
  basePx: number,
  clientH: number,
  maxPx = 22.5,
): string {
  return `${cardId}:${className}:${textLen}:${basePx.toFixed(2)}:${maxPx.toFixed(2)}:${clientH}`;
}

export function isLoreBoxAttributeMutationTarget(
  attributeName: string | null,
  tagName: string,
  hasLoreBoxClass: boolean,
  isInsideLoreBox: boolean,
): boolean {
  if (
    attributeName !== "data-base-font-px" &&
    attributeName !== "data-max-font-px" &&
    attributeName !== "class" &&
    attributeName !== "height"
  ) {
    return false;
  }
  return (
    hasLoreBoxClass ||
    tagName.toLowerCase() === "foreignobject" ||
    isInsideLoreBox
  );
}

function installArtworkDomObserver(): void {
  if (observerInstalled || typeof document === "undefined") {
    return;
  }
  observerInstalled = true;

  const loreLineHeightForPx = (px: number): string => {
    if (px >= 22.0) return "1.18";
    if (px >= 19.5) return "1.15";
    if (px >= 17.0) return "1.13";
    if (px >= 14.5) return "1.10";
    return "1.08";
  };

  const resolveLoreMaxPx = (box: HTMLElement): number => {
    const maxAttr = Number.parseFloat(
      box.getAttribute("data-max-font-px") || "",
    );
    if (Number.isFinite(maxAttr) && maxAttr > 0) {
      return maxAttr;
    }
    if (box.classList.contains("ygo-pendulum-lore-box")) {
      return 21.0;
    }
    if (box.classList.contains("ygo-normal-flavor-lore")) {
      return 24.0;
    }
    return 22.5;
  };

  const applyLoreBoxFontPx = (box: HTMLElement, px: number) => {
    const formatted = px.toFixed(2);
    box.style.fontSize = `${formatted}px`;
    box.style.lineHeight = loreLineHeightForPx(px);
    box.dataset.appliedPx = formatted;
  };

  const fitSingleLoreBoxDom = (box: HTMLElement): number | null => {
    box.scrollTop = 0;
    const clientH = box.clientHeight;
    if (clientH <= 0) {
      return null;
    }
    const maxPx = resolveLoreMaxPx(box);
    const basePxAttr = Number.parseFloat(
      box.getAttribute("data-base-font-px") || "",
    );
    const basePx =
      Number.isFinite(basePxAttr) && basePxAttr > 0
        ? Math.min(maxPx, basePxAttr)
        : maxPx;
    const cardId = box.getAttribute("data-card-id") || "";
    const textContent = box.textContent || "";
    const textLen = textContent.length;
    const sig = computeLoreFitSignature(
      cardId,
      box.className,
      textLen,
      basePx,
      clientH,
      maxPx,
    );
    const cachedUnclamped = Number.parseFloat(box.dataset.unclampedPx || "");
    if (
      box.dataset.fittedSig === sig &&
      Number.isFinite(cachedUnclamped) &&
      cachedUnclamped > 0 &&
      box.scrollHeight <= clientH
    ) {
      return cachedUnclamped;
    }

    let px = Math.min(maxPx, Math.max(9.0, Math.round(basePx * 4) / 4));
    applyLoreBoxFontPx(box, px);
    if (box.scrollHeight > clientH) {
      let guard = 0;
      while (box.scrollHeight > clientH && px > 9.0 && guard < 64) {
        px = Math.max(9.0, px - 0.25);
        applyLoreBoxFontPx(box, px);
        guard += 1;
      }
    } else if (textContent.trim().length > 0 && px < maxPx) {
      let guard = 0;
      while (px + 0.25 <= maxPx + 1e-6 && guard < 64) {
        const candidatePx = Math.min(maxPx, px + 0.25);
        applyLoreBoxFontPx(box, candidatePx);
        if (box.scrollHeight <= clientH) {
          px = candidatePx;
          guard += 1;
        } else {
          applyLoreBoxFontPx(box, px);
          break;
        }
      }
    }
    box.dataset.fittedSig = sig;
    box.dataset.unclampedPx = px.toFixed(2);
    return px;
  };

  const fitSvgCardLoreBoxes = (svg: Element) => {
    const boxes: HTMLElement[] = [];
    svg.querySelectorAll(".ygo-lore-box").forEach((el) => {
      if (el instanceof HTMLElement) {
        boxes.push(el);
      }
    });
    if (boxes.length === 0) {
      return;
    }
    const measured = boxes.map((box) => ({
      box,
      px: fitSingleLoreBoxDom(box),
      hasText: (box.textContent || "").trim().length > 0,
    }));
    const nonEmpty = measured.filter(
      (m): m is { box: HTMLElement; px: number; hasText: true } =>
        m.hasText && m.px !== null,
    );
    if (nonEmpty.length === 2) {
      const [firstPx, secondPx] = coupleDualLoreBoxFontSizes(
        nonEmpty[0].px,
        nonEmpty[1].px,
      );
      if (nonEmpty[0].box.dataset.appliedPx !== firstPx.toFixed(2)) {
        applyLoreBoxFontPx(nonEmpty[0].box, firstPx);
      }
      if (nonEmpty[1].box.dataset.appliedPx !== secondPx.toFixed(2)) {
        applyLoreBoxFontPx(nonEmpty[1].box, secondPx);
      }
    } else if (nonEmpty.length > 2) {
      const lo = Math.min(...nonEmpty.map((m) => m.px));
      const cap = lo + MAX_PENDULUM_LORE_FONT_DELTA_PX;
      for (const entry of nonEmpty) {
        const targetPx = Math.min(entry.px, cap);
        if (entry.box.dataset.appliedPx !== targetPx.toFixed(2)) {
          applyLoreBoxFontPx(entry.box, targetPx);
        }
      }
    } else {
      for (const entry of measured) {
        if (
          entry.px !== null &&
          entry.box.dataset.appliedPx !== entry.px.toFixed(2)
        ) {
          applyLoreBoxFontPx(entry.box, entry.px);
        }
      }
    }
  };

  const resetAndFitLoreBoxes = (root: ParentNode | Element) => {
    const svgCards = new Set<Element>();
    if (root instanceof Element) {
      const ancestorSvg = root.closest("svg.ygo-svg-card");
      if (ancestorSvg) {
        svgCards.add(ancestorSvg);
      }
      if (root.matches("svg.ygo-svg-card")) {
        svgCards.add(root);
      }
    }
    root.querySelectorAll("svg.ygo-svg-card").forEach((svg) => {
      svgCards.add(svg);
    });
    for (const svg of svgCards) {
      fitSvgCardLoreBoxes(svg);
    }
    if (
      root instanceof HTMLElement &&
      root.classList.contains("ygo-lore-box") &&
      !root.closest("svg.ygo-svg-card")
    ) {
      fitSingleLoreBoxDom(root);
    }
    root.querySelectorAll(".ygo-lore-box").forEach((box) => {
      if (box instanceof HTMLElement && !box.closest("svg.ygo-svg-card")) {
        fitSingleLoreBoxDom(box);
      }
    });
  };

  const promoteActiveHeroFramePriority = (): void => {
    if (!document.head) return;
    const frameEl = document.querySelector(
      "#svg-card-container .ygo-frame-template-image",
    );
    const frameHref = frameEl?.getAttribute("href") || "";
    if (!frameHref || preloadedSeries10Urls.has(frameHref)) {
      return;
    }
    const existing = document.getElementById("ygo-hero-frame-preload");
    if (existing instanceof HTMLLinkElement) {
      if (existing.getAttribute("href") === frameHref) {
        return;
      }
      existing.remove();
    }
    const link = document.createElement("link");
    link.id = "ygo-hero-frame-preload";
    link.rel = "preload";
    link.as = "image";
    link.setAttribute("fetchpriority", "high");
    link.href = frameHref;
    document.head.appendChild(link);
  };

  const isHeroOrLoreElement = (el: Element): boolean =>
    !el.closest("#card-hover-preview") &&
    !el.classList.contains("ygo-hover-svg-card") &&
    (el.classList.contains("ygo-svg-card") ||
      el.classList.contains("ygo-lore-box") ||
      el.classList.contains("ygo-card-artwork-image"));

  const shouldGateElementByViewport = (el: Element): boolean => {
    const priority = el.getAttribute("data-priority");
    return priority !== "hero" && priority !== "hover" && priority !== "browse";
  };

  const isBackgroundTileOccludedByModal = (el: Element): boolean => {
    if (el.closest("#card-hover-preview")) {
      return false;
    }
    const searchModal = document.getElementById("search-overlay-modal");
    if (searchModal?.classList.contains("open") && !searchModal.contains(el)) {
      return true;
    }
    const expandedModal = document.getElementById(
      "expanded-section-overlay-modal",
    );
    if (expandedModal && !expandedModal.contains(el)) {
      return true;
    }
    return false;
  };

  const observedTileElements = new WeakSet<Element>();
  const intersectingTileElements = new WeakSet<Element>();
  const trackedTileElements = new Set<Element>();

  const tileIntersectionObserver =
    typeof IntersectionObserver !== "undefined"
      ? new IntersectionObserver(
          (entries) => {
            globalRateLimiter.beginBatch();
            try {
              for (const entry of entries) {
                const target = entry.target;
                if (!target.isConnected) {
                  tileIntersectionObserver?.unobserve(target);
                  observedTileElements.delete(target);
                  intersectingTileElements.delete(target);
                  trackedTileElements.delete(target);
                  continue;
                }
                if (entry.isIntersecting) {
                  intersectingTileElements.add(target);
                  globalRateLimiter.setElementVisibility(
                    target,
                    !isBackgroundTileOccludedByModal(target),
                  );
                } else {
                  intersectingTileElements.delete(target);
                  globalRateLimiter.setElementVisibility(target, false);
                }
              }
            } finally {
              globalRateLimiter.endBatch();
            }
          },
          { rootMargin: "320px 0px" },
        )
      : null;

  const scheduleArtworkElementWithGating = (
    el: Element,
    forceReobserve = false,
  ): void => {
    if (!shouldGateElementByViewport(el)) {
      globalRateLimiter.scheduleElement(el, { isVisible: true });
      return;
    }

    const occluded = isBackgroundTileOccludedByModal(el);
    if (!tileIntersectionObserver) {
      globalRateLimiter.scheduleElement(el, { isVisible: !occluded });
      return;
    }

    if (forceReobserve && observedTileElements.has(el)) {
      tileIntersectionObserver.unobserve(el);
      observedTileElements.delete(el);
      intersectingTileElements.delete(el);
    }
    if (!observedTileElements.has(el)) {
      observedTileElements.add(el);
      trackedTileElements.add(el);
      tileIntersectionObserver.observe(el);
    }

    const url = el.getAttribute("data-artwork-url") || "";
    if (!url) {
      globalRateLimiter.scheduleElement(el, { isVisible: false });
      return;
    }
    if (globalRateLimiter.isCached(url)) {
      // Memory cache hit is instant and uses zero network bandwidth.
      globalRateLimiter.scheduleElement(el, { isVisible: true });
      return;
    }
    const isVisibleNow = !occluded && intersectingTileElements.has(el);
    globalRateLimiter.scheduleElement(el, { isVisible: isVisibleNow });
  };

  const resyncTrackedTilesForModalState = (): void => {
    if (trackedTileElements.size === 0) {
      return;
    }
    globalRateLimiter.beginBatch();
    try {
      for (const el of trackedTileElements) {
        if (!el.isConnected) {
          trackedTileElements.delete(el);
          tileIntersectionObserver?.unobserve(el);
          observedTileElements.delete(el);
          intersectingTileElements.delete(el);
          continue;
        }
        const visible =
          (!tileIntersectionObserver || intersectingTileElements.has(el)) &&
          !isBackgroundTileOccludedByModal(el);
        globalRateLimiter.setElementVisibility(el, visible);
      }
    } finally {
      globalRateLimiter.endBatch();
    }
  };

  const observer = new MutationObserver((mutations) => {
    const toSchedule = new Set<Element>();
    const newlyAddedToSchedule = new Set<Element>();
    let shouldResetLoreScroll = false;
    let shouldFitHoverLore = false;
    let shouldObserveGrid = !allCoreGridContainersObserved;
    let shouldMeasureGrid = false;
    let shouldResyncModalTiles = false;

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
        } else if (m.target.closest("#card-hover-preview")) {
          shouldFitHoverLore = true;
        }
      } else if (
        m.type === "attributes" &&
        m.target instanceof Element &&
        isLoreBoxAttributeMutationTarget(
          m.attributeName,
          m.target.tagName,
          m.target.classList.contains("ygo-lore-box"),
          m.target.closest(".ygo-lore-box") !== null,
        )
      ) {
        if (m.target.closest("#card-hover-preview")) {
          shouldFitHoverLore = true;
        } else {
          shouldResetLoreScroll = true;
        }
      } else if (
        m.type === "attributes" &&
        m.attributeName === "class" &&
        m.target instanceof Element &&
        m.target.id === "card-hover-preview"
      ) {
        shouldFitHoverLore = true;
      } else if (
        m.type === "attributes" &&
        m.attributeName === "class" &&
        m.target instanceof Element &&
        m.target.id === "search-overlay-modal"
      ) {
        shouldResyncModalTiles = true;
      } else if (m.type === "characterData") {
        const parent = m.target.parentElement;
        if (parent?.closest("#card-hover-preview")) {
          shouldFitHoverLore = true;
        } else if (parent?.closest(".ygo-lore-box")) {
          shouldResetLoreScroll = true;
        }
      } else if (m.type === "childList") {
        if (
          m.target instanceof Element &&
          (m.target.id === "card-hover-preview" ||
            m.target.closest("#card-hover-preview") !== null)
        ) {
          shouldFitHoverLore = true;
        } else if (
          m.target instanceof Element &&
          m.target.closest("#svg-card-container .ygo-lore-box")
        ) {
          shouldResetLoreScroll = true;
        }
        for (let i = 0; i < m.removedNodes.length; i += 1) {
          const removed = m.removedNodes[i];
          if (removed instanceof Element) {
            if (removed.id === "expanded-section-overlay-modal") {
              shouldResyncModalTiles = true;
            }
            if (
              removed.id === "explorer-facet-panel" ||
              removed.id === "expanded-section-facet-panel" ||
              removed.id === "expanded-section-overlay-modal" ||
              removed.id === "expanded-section-dialog"
            ) {
              shouldMeasureGrid = true;
            }
            if (
              removed.classList.contains("ygo-lore-box") ||
              removed.querySelector(".ygo-lore-box") !== null
            ) {
              shouldResetLoreScroll = true;
            }
          }
        }
        for (let i = 0; i < m.addedNodes.length; i += 1) {
          const node = m.addedNodes[i];
          if (node instanceof Element) {
            if (node.id === "expanded-section-overlay-modal") {
              shouldResyncModalTiles = true;
            }
            if (
              node.id === "explorer-facet-panel" ||
              node.id === "view-corpus" ||
              node.id === "expanded-section-overlay-modal" ||
              node.id === "expanded-section-dialog" ||
              node.id === "expanded-section-facet-panel"
            ) {
              shouldObserveGrid = true;
              shouldMeasureGrid = true;
            }
            if (node.hasAttribute("data-artwork-url")) {
              toSchedule.add(node);
              newlyAddedToSchedule.add(node);
            }
            const children = node.querySelectorAll("[data-artwork-url]");
            for (let j = 0; j < children.length; j += 1) {
              toSchedule.add(children[j]);
              newlyAddedToSchedule.add(children[j]);
            }
            if (
              node.id === "card-hover-preview" ||
              node.closest("#card-hover-preview")
            ) {
              shouldFitHoverLore = true;
            } else if (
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

    if (shouldObserveGrid) {
      observeGridContainers();
    }
    if (shouldMeasureGrid) {
      scheduleGridResizeMeasurement();
    }
    if (shouldResyncModalTiles) {
      resyncTrackedTilesForModalState();
    }

    if (toSchedule.size > 0) {
      globalRateLimiter.beginBatch();
      try {
        for (const el of toSchedule) {
          scheduleArtworkElementWithGating(el, newlyAddedToSchedule.has(el));
        }
      } finally {
        globalRateLimiter.endBatch();
      }
    }

    if (shouldResetLoreScroll) {
      promoteActiveHeroFramePriority();
      const heroContainer = document.getElementById("svg-card-container");
      if (heroContainer) {
        resetAndFitLoreBoxes(heroContainer);
      }
    }
    if (shouldFitHoverLore) {
      const hoverPreview = document.getElementById("card-hover-preview");
      if (hoverPreview instanceof HTMLElement) {
        resetAndFitLoreBoxes(hoverPreview);
        ensureHoverPreviewResizeObserver(hoverPreview);
        syncHoverPreviewPositionDom(hoverPreview);
      }
    }
  });

  const invalidateAndRefitAllLoreBoxes = () => {
    document.querySelectorAll(".ygo-lore-box").forEach((el) => {
      if (el instanceof HTMLElement) {
        delete el.dataset.fittedSig;
        delete el.dataset.unclampedPx;
        delete el.dataset.appliedPx;
      }
    });
    resetAndFitLoreBoxes(document);
  };

  const startObserving = () => {
    const root = document.documentElement || document.body;
    if (!root) return;
    observer.observe(root, {
      childList: true,
      characterData: true,
      subtree: true,
      attributes: true,
      attributeFilter: [...LORE_OBSERVER_ATTRIBUTE_FILTER],
    });
    const initialArtworkElements =
      document.querySelectorAll("[data-artwork-url]");
    globalRateLimiter.beginBatch();
    try {
      for (let i = 0; i < initialArtworkElements.length; i += 1) {
        scheduleArtworkElementWithGating(initialArtworkElements[i], false);
      }
    } finally {
      globalRateLimiter.endBatch();
    }
    promoteActiveHeroFramePriority();
    resetAndFitLoreBoxes(document);
    if (document.fonts?.ready) {
      void document.fonts.ready.then(invalidateAndRefitAllLoreBoxes);
    }
    document.fonts?.addEventListener?.(
      "loadingdone",
      invalidateAndRefitAllLoreBoxes,
    );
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


export function sleepMs(ms: number): Promise<void> {
  return new Promise((resolve) => {
    window.setTimeout(resolve, ms);
  });
}

export function scheduleIdleTask(fn: () => void, timeoutMs = 2000): void {
  const win = window as Window & {
    requestIdleCallback?: (
      cb: (deadline: { didTimeout: boolean; timeRemaining: () => number }) => void,
      opts?: { timeout?: number },
    ) => number;
  };
  if (typeof win.requestIdleCallback === "function") {
    win.requestIdleCallback(() => fn(), { timeout: timeoutMs });
  } else {
    window.setTimeout(fn, Math.min(timeoutMs, 1200));
  }
}

export const S10_PRELOAD_ASSETS: readonly string[] = [
  // Primary card frame templates (ordered by corpus frequency)
  "/s10/frame-effect.webp",
  "/s10/frame-spell.webp",
  "/s10/frame-trap.webp",
  "/s10/frame-normal.webp",
  "/s10/frame-fusion.webp",
  "/s10/frame-synchro.webp",
  "/s10/frame-xyz.webp",
  "/s10/frame-link.webp",
  "/s10/frame-ritual.webp",
  "/s10/frame-pendulum-effect.webp",
  "/s10/frame-pendulum-normal.webp",
  "/s10/frame-pendulum-fusion.webp",
  "/s10/frame-pendulum-synchro.webp",
  "/s10/frame-pendulum-xyz.webp",
  "/s10/frame-pendulum-ritual.webp",
  "/s10/frame-token.webp",
  // Attribute / Spell / Trap orbs
  "/s10/orb-dark.svg",
  "/s10/orb-light.svg",
  "/s10/orb-earth.svg",
  "/s10/orb-water.svg",
  "/s10/orb-fire.svg",
  "/s10/orb-wind.svg",
  "/s10/orb-spell.svg",
  "/s10/orb-trap.svg",
  "/s10/orb-divine.svg",
  // Stars, brackets, and property icons
  "/s10/star-level.webp",
  "/s10/star-rank.webp",
  "/s10/bracket-spell-normal.svg",
  "/s10/bracket-spell-icon.svg",
  "/s10/bracket-trap-normal.svg",
  "/s10/bracket-trap-icon.svg",
  "/s10/icon-quickplay.webp",
  "/s10/icon-continuous.webp",
  "/s10/icon-counter.webp",
  "/s10/icon-field.webp",
  "/s10/icon-equip.webp",
  "/s10/icon-ritual.webp",
];

export const S10_PRELOAD_BATCH_SIZE = 3;

export interface NetworkConnectionHint {
  saveData?: boolean;
  effectiveType?: string;
}

export interface Series10PreloadTelemetry {
  totalAssets: number;
  loadedCount: number;
  inProgress: boolean;
  completed: boolean;
  skippedForSaveData: boolean;
  skippedForStoragePressure: boolean;
  batchSize: number;
}

export function shouldSkipBackgroundAssetPreload(
  connection?: NetworkConnectionHint | null,
): boolean {
  if (!connection) {
    return false;
  }
  if (connection.saveData === true) {
    return true;
  }
  return (
    connection.effectiveType === "slow-2g" || connection.effectiveType === "2g"
  );
}

let series10PreloadInProgress = false;
let series10PreloadCompleted = false;
let series10PreloadSkipped = false;
let series10PreloadSkippedForStoragePressure = false;
let series10PreloadCursor = 0;
const preloadedSeries10Urls = new Set<string>();
const retainedSeries10Images: HTMLImageElement[] = [];

export function getSeries10PreloadTelemetry(): Series10PreloadTelemetry {
  return {
    totalAssets: S10_PRELOAD_ASSETS.length,
    loadedCount: preloadedSeries10Urls.size,
    inProgress: series10PreloadInProgress,
    completed: series10PreloadCompleted,
    skippedForSaveData: series10PreloadSkipped,
    skippedForStoragePressure: series10PreloadSkippedForStoragePressure,
    batchSize: S10_PRELOAD_BATCH_SIZE,
  };
}

function waitForIdleSlice(timeoutMs = 1200): Promise<void> {
  return new Promise((resolve) => {
    scheduleIdleTask(resolve, timeoutMs);
  });
}

function awaitBoundedPromise(
  promise: Promise<unknown> | undefined,
  timeoutMs: number,
): Promise<void> {
  if (!promise) {
    return Promise.resolve();
  }
  return new Promise((resolve) => {
    let settled = false;
    const finish = () => {
      if (settled) return;
      settled = true;
      globalThis.clearTimeout(timer);
      resolve();
    };
    const timer = globalThis.setTimeout(finish, timeoutMs);
    void promise.then(finish, finish);
  });
}

function preloadSingleSeries10Image(
  url: string,
  timeoutMs = 2000,
): Promise<void> {
  return new Promise((resolve) => {
    let settled = false;
    const finish = () => {
      if (settled) return;
      settled = true;
      globalThis.clearTimeout(timer);
      preloadedSeries10Urls.add(url);
      resolve();
    };
    const timer = globalThis.setTimeout(finish, timeoutMs);
    const img = new Image() as HTMLImageElement & { fetchPriority?: string };
    img.decoding = "async";
    img.fetchPriority = "low";
    img.setAttribute("fetchpriority", "low");
    img.addEventListener("load", finish, { once: true });
    img.addEventListener("error", finish, { once: true });
    img.src = url;
    retainedSeries10Images.push(img);
    if (img.complete) {
      finish();
    }
  });
}

/**
 * Tier 4 background warming for static `/s10/` card frame, orb, star, and icon assets.
 * Runs only on non-home app routes, respects `Save-Data` / `2g`, waits for fonts,
 * the active Hero card, visible tiles, and Service Worker readiness, then trickles
 * 3 low-priority images per idle slice while yielding immediately to new Hero/Hover loads.
 */
export function preloadSeries10Assets(): void {
  if (
    series10PreloadCompleted ||
    series10PreloadInProgress ||
    typeof window === "undefined" ||
    typeof Image === "undefined"
  ) {
    return;
  }

  const nav = navigator as Navigator & {
    connection?: NetworkConnectionHint;
  };
  if (nav.onLine === false || shouldSkipBackgroundAssetPreload(nav.connection)) {
    series10PreloadSkipped = true;
    return;
  }

  series10PreloadInProgress = true;

  void (async () => {
    try {
      const estimate = await readStorageEstimate();
      const snapshot = computeQuotaSnapshot(estimate, {
        requiredBytes: SPECULATIVE_WARM_HEADROOM_BYTES,
      });
      if (
        !shouldAllowSpeculativeWarm({
          online: nav.onLine !== false,
          connection: nav.connection,
          estimate,
          estimatedBytes: SPECULATIVE_WARM_HEADROOM_BYTES,
        })
      ) {
        series10PreloadSkipped = true;
        if (estimate && snapshot.pressure) {
          series10PreloadSkippedForStoragePressure = true;
          notifyClientStoragePressure();
        }
        return;
      }
      reportClientStoragePressureSnapshot(snapshot);
      // Wait one idle turn after route transition so Dioxus finishes mounting
      // the active card and registering its Hero artwork in `globalRateLimiter`.
      await waitForIdleSlice(350);

      if (document.documentElement.dataset.route === "home") {
        return;
      }

      // Tier 0 / Tier 1 / Tier 3 gates: fonts, Hero artwork, visible tiles, and SW cache control
      await awaitBoundedPromise(document.fonts?.ready, 2500);
      await globalRateLimiter.waitForHeroIdle(3500);
      await globalRateLimiter.waitForPriorityIdle(
        ArtworkPriority.TileVisible,
        2500,
      );
      await awaitBoundedPromise(ensureArtServiceWorkerReady(), 1500);

      while (series10PreloadCursor < S10_PRELOAD_ASSETS.length) {
        if (document.documentElement.dataset.route === "home") {
          return;
        }
        if (globalRateLimiter.hasActiveHeroOrHover()) {
          await globalRateLimiter.waitForPriorityIdle(
            ArtworkPriority.Hover,
            3000,
          );
        }
        if (
          globalRateLimiter.hasActiveWorkAtOrAbove(ArtworkPriority.TileVisible)
        ) {
          await globalRateLimiter.waitForPriorityIdle(
            ArtworkPriority.TileVisible,
            1500,
          );
        }

        await waitForIdleSlice(1200);
        if (document.documentElement.dataset.route === "home") {
          return;
        }

        const batch: string[] = [];
        while (
          batch.length < S10_PRELOAD_BATCH_SIZE &&
          series10PreloadCursor < S10_PRELOAD_ASSETS.length
        ) {
          const url = S10_PRELOAD_ASSETS[series10PreloadCursor];
          series10PreloadCursor += 1;
          if (!preloadedSeries10Urls.has(url)) {
            batch.push(url);
          }
        }

        if (batch.length > 0) {
          await Promise.all(
            batch.map((url) => preloadSingleSeries10Image(url)),
          );
        }
      }

      series10PreloadCompleted = true;
    } finally {
      series10PreloadInProgress = false;
    }
  })();
}

let lastSyncedHomeRoute: boolean | null = null;
let spaNavigateCallback: ((path: string) => void) | null = null;

export function registerSpaNavigateCallback(cb: (path: string) => void): void {
  spaNavigateCallback = cb;
}

export function navigateSpaRoute(path: string): boolean {
  if (!spaNavigateCallback) {
    return false;
  }
  spaNavigateCallback(path);
  return true;
}

export function syncHomeLandingVisibility(isHome: boolean): void {
  const rootEl = document.documentElement;
  rootEl.dataset.route = isHome ? "home" : "app";
  rootEl.dataset.boot = isHome ? "home" : "app";

  const bootTopbar = document.getElementById("boot-topbar");
  if (bootTopbar && rootEl.dataset.appMounted === "true") {
    bootTopbar.hidden = true;
    bootTopbar.remove();
  }

  const landing = document.getElementById("home-landing");
  if (landing) {
    landing.hidden = !isHome;
  }

  if (!isHome) {
    preloadSeries10Assets();
    void scheduleBootcampAssetWarmup();
  }

  if (isHome && lastSyncedHomeRoute === false) {
    window.scrollTo(0, 0);
  }
  lastSyncedHomeRoute = isHome;
}

declare global {
  interface Window {
    __YGO_STORAGE__: {
      loadIndexBinWithCache: typeof loadIndexBinWithCache;
      loadLocalPopularityWithCache: typeof loadLocalPopularityWithCache;
      loadPopularityDataWithCache: typeof loadPopularityDataWithCache;
      loadCachedPopularityWithCache: typeof loadCachedLocalPopularityWithCache;
      resolveYgoProDeckCroppedUrl: typeof resolveYgoProDeckCroppedUrl;
      resolveYgoProDeckFullUrl: typeof resolveYgoProDeckFullUrl;
      ensureArtServiceWorkerReady: typeof ensureArtServiceWorkerReady;
      getSwArtTelemetry: typeof getSwArtTelemetry;
      getSwReleaseInfo: typeof getSwReleaseInfo;
      getServiceWorkerUpdateState: typeof getServiceWorkerUpdateState;
      subscribeServiceWorkerUpdateState: typeof subscribeServiceWorkerUpdateState;
      activateWaitingServiceWorker: typeof activateWaitingServiceWorker;
      getRateLimiterTelemetry: typeof getRateLimiterTelemetry;
      getSeries10PreloadTelemetry: typeof getSeries10PreloadTelemetry;
      getCachedArtworkUrl: typeof getCachedArtworkUrl;
      computeHoverPlacement: typeof computeHoverPlacement;
      registerHoverCallbacks: typeof registerHoverCallbacks;
      clearHoverTargetTracking: typeof clearHoverTargetTracking;
      measureGridLayoutMetrics: typeof measureGridLayoutMetrics;
      computeWorkspaceFallbackLayout: typeof computeWorkspaceFallbackLayout;
      registerGridResizeCallback: typeof registerGridResizeCallback;
      isCoarseTouchEnvironment: typeof isCoarseTouchEnvironment;
      saveBrowseSessionState: typeof saveBrowseSessionState;
      loadBrowseSessionState: typeof loadBrowseSessionState;
      saveBootcampProgress: typeof saveBootcampProgress;
      loadBootcampProgress: typeof loadBootcampProgress;
      focusExplorerSearchInput: typeof focusExplorerSearchInput;
      focusExplorerSearchInputWithSelect: typeof focusExplorerSearchInputWithSelect;
      blurExplorerSearchInput: typeof blurExplorerSearchInput;
      focusExpandedSectionModal: typeof focusExpandedSectionModal;
      restoreExpandedSectionDialogFocus: typeof restoreExpandedSectionDialogFocus;
      restoreExpandedSectionTriggerFocus: typeof restoreExpandedSectionTriggerFocus;
      focusInlineSectionControl: typeof focusInlineSectionControl;
      registerGlobalShortcutCallback: typeof registerGlobalShortcutCallback;
      focusInputWithSelect: typeof focusInputWithSelect;
      focusAndSeedModalSearchInput: typeof focusAndSeedModalSearchInput;
      readModalGridFocusState: typeof readModalGridFocusState;
      focusModalGridTile: typeof focusModalGridTile;
      focusShortcutsModal: typeof focusShortcutsModal;
      restoreShortcutsTriggerFocus: typeof restoreShortcutsTriggerFocus;
      setPendingOpenShortcutsModal: typeof setPendingOpenShortcutsModal;
      consumePendingOpenShortcutsModal: typeof consumePendingOpenShortcutsModal;
      setPendingOpenBrowseModal: typeof setPendingOpenBrowseModal;
      consumePendingOpenBrowseModal: typeof consumePendingOpenBrowseModal;
      blurActiveElement: typeof blurActiveElement;
      clickElementById: typeof clickElementById;
      clickBoardScrubberEndpoint: typeof clickBoardScrubberEndpoint;
      clickModalBranchTab: typeof clickModalBranchTab;
      clickActiveExpandSectionBtn: typeof clickActiveExpandSectionBtn;
      rateLimiter: YgoProDeckRateLimiter;
      sleepMs: typeof sleepMs;
      scheduleIdleTask: typeof scheduleIdleTask;
      syncHomeLandingVisibility: typeof syncHomeLandingVisibility;
      registerSpaNavigateCallback: typeof registerSpaNavigateCallback;
      navigateSpaRoute: typeof navigateSpaRoute;
    };
  }
}

export function registerYgoStorageBridge(): void {
  installScrollPreservationController();
  installArtworkDomObserver();
  installLoreBoxWheelHandler();
  installCardHoverController();
  installGridResizeController();
  window.__YGO_STORAGE__ = {
    loadIndexBinWithCache,
    loadLocalPopularityWithCache,
    loadPopularityDataWithCache,
    loadCachedPopularityWithCache: loadCachedLocalPopularityWithCache,
    resolveYgoProDeckCroppedUrl,
    resolveYgoProDeckFullUrl,
    ensureArtServiceWorkerReady,
    getSwArtTelemetry,
    getSwReleaseInfo,
    getServiceWorkerUpdateState,
    subscribeServiceWorkerUpdateState,
    activateWaitingServiceWorker,
    getRateLimiterTelemetry,
    getSeries10PreloadTelemetry,
    getCachedArtworkUrl,
    computeHoverPlacement,
    registerHoverCallbacks,
    clearHoverTargetTracking,
    measureGridLayoutMetrics,
    computeWorkspaceFallbackLayout,
    registerGridResizeCallback,
    isCoarseTouchEnvironment,
    saveBrowseSessionState,
    loadBrowseSessionState,
    saveBootcampProgress,
    loadBootcampProgress,
    focusExplorerSearchInput,
    focusExplorerSearchInputWithSelect,
    blurExplorerSearchInput,
    focusExpandedSectionModal,
    restoreExpandedSectionDialogFocus,
    restoreExpandedSectionTriggerFocus,
    focusInlineSectionControl,
    registerGlobalShortcutCallback,
    focusInputWithSelect,
    focusAndSeedModalSearchInput,
    readModalGridFocusState,
    focusModalGridTile,
    focusShortcutsModal,
    restoreShortcutsTriggerFocus,
    setPendingOpenShortcutsModal,
    consumePendingOpenShortcutsModal,
    setPendingOpenBrowseModal,
    consumePendingOpenBrowseModal,
    blurActiveElement,
    clickElementById,
    clickBoardScrubberEndpoint,
    clickModalBranchTab,
    clickActiveExpandSectionBtn,
    rateLimiter: globalRateLimiter,
    sleepMs,
    scheduleIdleTask,
    syncHomeLandingVisibility,
    registerSpaNavigateCallback,
    navigateSpaRoute,
  };
}
