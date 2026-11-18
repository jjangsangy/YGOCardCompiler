import {
  ARTWORK_CACHE_STORAGE_NAME,
  type AssetManifest,
  MAX_CARDS_PER_SECOND,
  MAX_PAGE_DOWNLOAD_CARDS,
  type ManifestArtPointer,
  MIN_REQUEST_SPACING_MS,
  type RateLimiterTelemetry,
  resolveCardArtSliceUrl,
  resolveYgoProDeckCroppedUrl,
  resolveYgoProDeckFullUrl,
  YgoProDeckRateLimiter,
} from "./art-pointer";
import {
  EXPECTED_INDEX_SNAPSHOT_VERSION,
  type IndexLoadTelemetry,
  maybeDecompressGzip,
  POPULARITY_TTL_MS,
  type PopularityLoadTelemetry,
  loadIndexBinWithCache as rawLoadIndexBinWithCache,
  loadLocalPopularityWithCache as rawLoadLocalPopularityWithCache,
} from "./index-idb-cache";
import {
  ensureArtServiceWorkerReady,
  getSwArtTelemetry,
  type SwArtTelemetry,
} from "./sw-client";

export const ART_CACHE_NAME = ARTWORK_CACHE_STORAGE_NAME;

export {
  type AssetManifest,
  EXPECTED_INDEX_SNAPSHOT_VERSION,
  ensureArtServiceWorkerReady,
  getSwArtTelemetry,
  type IndexLoadTelemetry,
  MAX_CARDS_PER_SECOND,
  MAX_PAGE_DOWNLOAD_CARDS,
  type ManifestArtPointer,
  MIN_REQUEST_SPACING_MS,
  maybeDecompressGzip,
  POPULARITY_TTL_MS,
  type PopularityLoadTelemetry,
  type RateLimiterTelemetry,
  resolveCardArtSliceUrl,
  resolveYgoProDeckCroppedUrl,
  resolveYgoProDeckFullUrl,
  type SwArtTelemetry,
  YgoProDeckRateLimiter,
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
let inflightOrCachedIndexPromise: Promise<IndexLoadTelemetry> | null = null;
let inflightOrCachedPopularityPromise: Promise<PopularityLoadTelemetry> | null =
  null;

export function loadIndexBinWithCache(
  forceRefresh = false,
): Promise<IndexLoadTelemetry> {
  if (forceRefresh || !inflightOrCachedIndexPromise) {
    const p = rawLoadIndexBinWithCache(forceRefresh).then((res) => {
      if (!res.bytes || res.byteLength === 0) {
        if (inflightOrCachedIndexPromise === p) {
          inflightOrCachedIndexPromise = null;
        }
      }
      return res;
    });
    if (!forceRefresh) {
      inflightOrCachedIndexPromise = p;
    }
    return p;
  }
  return inflightOrCachedIndexPromise;
}

export function loadLocalPopularityWithCache(): Promise<PopularityLoadTelemetry> {
  if (!inflightOrCachedPopularityPromise) {
    const p = rawLoadLocalPopularityWithCache().then((res) => {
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

export function loadPopularityDataWithCache(): Promise<PopularityLoadTelemetry> {
  return loadLocalPopularityWithCache();
}

let observerInstalled = false;
let wheelHandlerInstalled = false;
let hoverControllerInstalled = false;
let scrollPreservationInstalled = false;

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
  const dialog = document.getElementById("view-corpus");
  const cardList = document.getElementById("card-list");
  if (
    dialog instanceof HTMLElement &&
    cardList instanceof HTMLElement &&
    cardList.clientWidth > 0 &&
    dialog.offsetHeight > 0
  ) {
    const dlgRect = dialog.getBoundingClientRect();
    const listRect = cardList.getBoundingClientRect();
    explorerW = resolveGridElementWidth(
      cardList.clientWidth || listRect.width,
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
    cachedExplorerWidthByViewport.set(viewportKey, explorerW);
    const heightCacheKey =
      document.getElementById("explorer-facet-panel") !== null
        ? `${viewportKey}:expanded`
        : viewportKey;
    cachedExplorerHeightByViewport.set(heightCacheKey, explorerH);
    cachedExplorerHeightByViewport.set(`${viewportKey}:last`, explorerH);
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
  const facetPanel = document.getElementById("explorer-facet-panel");
  if (facetPanel && !observedGridContainers.has(facetPanel)) {
    observedGridContainers.add(facetPanel);
    gridResizeObserver.observe(facetPanel);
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

function applyFocusToExplorerInput(onlyIfModalNotFocused: boolean): boolean {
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
    const len = explorerInput.value.length;
    explorerInput.setSelectionRange(len, len);
  } catch {
    // Ignore selection range errors if unsupported
  }
  return document.activeElement === explorerInput;
}

export function focusExplorerSearchInput(): void {
  if (typeof window === "undefined" || typeof document === "undefined") {
    return;
  }
  cancelPendingExplorerFocus();
  applyFocusToExplorerInput(false);

  queueMicrotask(() => {
    const modal = document.getElementById("search-overlay-modal");
    if (
      modal?.classList.contains("open") ||
      window.location.pathname === "/browse"
    ) {
      applyFocusToExplorerInput(true);
    }
  });

  if (typeof window.requestAnimationFrame === "function") {
    explorerFocusRafId = window.requestAnimationFrame(() => {
      explorerFocusRafId = null;
      const modal = document.getElementById("search-overlay-modal");
      if (
        modal?.classList.contains("open") ||
        window.location.pathname === "/browse"
      ) {
        applyFocusToExplorerInput(true);
      }
    });
  }
}

export function blurExplorerSearchInput(): void {
  if (typeof document === "undefined") {
    return;
  }
  cancelPendingExplorerFocus();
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

function hideHoverPreviewDomImmediate(): void {
  if (typeof document === "undefined") {
    return;
  }
  const preview = document.getElementById("card-hover-preview");
  if (
    preview &&
    (preview.getAttribute("data-hover-visible") === "true" ||
      preview.classList.contains("visible"))
  ) {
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
const HOVER_STAGE_PAD_PX = 12;
const HOVER_CARD_ASPECT = 813 / 1185;

function computeHoverPreviewDimensions(
  vw: number,
  vh: number,
): [number, number] {
  const maxAvailH = Math.max(200, vh - HOVER_MARGIN_PX * 2);
  const targetH = Math.min(484, maxAvailH);
  let svgH = Math.max(160, targetH - HOVER_STAGE_PAD_PX);
  let svgW = Math.round(svgH * HOVER_CARD_ASPECT);
  let pw = svgW + HOVER_STAGE_PAD_PX;
  let ph = svgH + HOVER_STAGE_PAD_PX;

  if (pw > vw - HOVER_MARGIN_PX * 2) {
    pw = Math.max(150, vw - HOVER_MARGIN_PX * 2);
    svgW = Math.max(138, pw - HOVER_STAGE_PAD_PX);
    svgH = Math.round(svgW / HOVER_CARD_ASPECT);
    ph = svgH + HOVER_STAGE_PAD_PX;
  }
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
    const stageSpaceRight =
      vw - svgStageRect.right - HOVER_GAP_PX - HOVER_MARGIN_PX;
    const stageSpaceLeft = svgStageRect.left - HOVER_GAP_PX - HOVER_MARGIN_PX;
    if (stageSpaceRight >= pw || stageSpaceLeft >= pw) {
      return svgStageRect;
    }
  }
  return svgContainerRect;
}

/**
 * Pure viewport-clamped floating preview geometry solver returning
 * `[left, top, width, height, placementCode, verticalCode]`.
 */
export function computeHoverPlacementBox(
  rect: RectBounds,
  horizRect: RectBounds,
  vw: number,
  vh: number,
  clientX = 0,
): Float64Array | null {
  if (rect.width <= 0 || rect.height <= 0 || vw <= 0 || vh <= 0) {
    return null;
  }

  const [pw, ph] = computeHoverPreviewDimensions(vw, vh);

  const spaceRight = vw - horizRect.right - HOVER_GAP_PX - HOVER_MARGIN_PX;
  const spaceLeft = horizRect.left - HOVER_GAP_PX - HOVER_MARGIN_PX;
  let placementCode = 0; // 0 = right, 1 = left
  let left = 0;

  if (spaceRight >= pw) {
    placementCode = 0;
    left = Math.round(horizRect.right + HOVER_GAP_PX);
  } else if (spaceLeft >= pw) {
    placementCode = 1;
    left = Math.round(horizRect.left - HOVER_GAP_PX - pw);
  } else {
    const refX = clientX || Math.round(rect.left + rect.width * 0.5);
    const cursorRight = vw - refX - 18 - HOVER_MARGIN_PX;
    const cursorLeft = refX - 18 - HOVER_MARGIN_PX;
    if (cursorRight >= cursorLeft) {
      placementCode = 0;
      left = Math.round(
        Math.min(
          vw - HOVER_MARGIN_PX - pw,
          Math.max(HOVER_MARGIN_PX, refX + 18),
        ),
      );
    } else {
      placementCode = 1;
      left = Math.round(
        Math.max(
          HOVER_MARGIN_PX,
          Math.min(vw - HOVER_MARGIN_PX - pw, refX - 18 - pw),
        ),
      );
    }
  }

  const maxLeft = Math.max(HOVER_MARGIN_PX, vw - HOVER_MARGIN_PX - pw);
  left = Math.max(HOVER_MARGIN_PX, Math.min(maxLeft, left));

  const idealTop = rect.top + (rect.height - ph) * 0.5;
  const minTop = HOVER_MARGIN_PX;
  const maxTop = Math.max(HOVER_MARGIN_PX, vh - HOVER_MARGIN_PX - ph);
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

  return computeHoverPlacementBox(
    rect,
    horizRect,
    vw,
    vh,
    clientX || lastClientX,
  );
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
    if (
      !(targetNode instanceof Node) ||
      !lastHoverTargetEl.contains(targetNode)
    ) {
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
  document.addEventListener("keydown", (evt: KeyboardEvent) => {
    if (evt.defaultPrevented) {
      return;
    }
    if (evt.key === "Escape") {
      const modal = document.getElementById("search-overlay-modal");
      if (modal?.classList.contains("open")) {
        const dialog = document.getElementById("view-corpus");
        const active = document.activeElement;
        if (!dialog || !active || !dialog.contains(active)) {
          const closeBtn = document.getElementById("close-search-overlay-btn");
          if (closeBtn instanceof HTMLElement) {
            evt.preventDefault();
            closeBtn.click();
          }
        }
      }
      return;
    }
    if (evt.key === "/" && !evt.ctrlKey && !evt.metaKey && !evt.altKey) {
      const active = document.activeElement;
      const isEditable =
        active instanceof HTMLInputElement ||
        active instanceof HTMLTextAreaElement ||
        active instanceof HTMLSelectElement ||
        (active instanceof HTMLElement && active.isContentEditable);
      if (!isEditable) {
        evt.preventDefault();
        const modal = document.getElementById("search-overlay-modal");
        if (modal?.classList.contains("open")) {
          focusExplorerSearchInput();
        } else {
          const trigger = document.getElementById("card-search-input");
          if (trigger instanceof HTMLElement) {
            trigger.click();
          }
        }
      }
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
  isBrowse: boolean;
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
  if (pathname === "/browse") {
    return { isBrowse: true, isStudio: false, cardId: null };
  }
  if (pathname === "/") {
    return { isBrowse: false, isStudio: false, cardId: "92714517" };
  }
  if (pathname.startsWith("/studio")) {
    return { isBrowse: false, isStudio: true, cardId: null };
  }
  if (pathname.startsWith("/card/")) {
    const parts = pathname.split("/");
    return {
      isBrowse: false,
      isStudio: parts[3] === "studio",
      cardId: parts[2] || null,
    };
  }
  return { isBrowse: false, isStudio: false, cardId: null };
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
          nextDesc.isBrowse ||
          nextDesc.isStudio ||
          ((prevDesc.isBrowse || prevDesc.isStudio) &&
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

  const isHeroOrLoreElement = (el: Element): boolean =>
    !el.closest("#card-hover-preview") &&
    !el.classList.contains("ygo-hover-svg-card") &&
    (el.classList.contains("ygo-svg-card") ||
      el.classList.contains("ygo-lore-box") ||
      el.classList.contains("ygo-card-artwork-image"));

  const observer = new MutationObserver((mutations) => {
    const toSchedule = new Set<Element>();
    let shouldResetLoreScroll = false;
    let shouldFitHoverLore = false;
    let shouldObserveGrid = !allCoreGridContainersObserved;
    let shouldMeasureGrid = false;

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
      } else if (m.type === "characterData") {
        const parent = m.target.parentElement;
        if (parent?.closest(".ygo-lore-box")) {
          shouldResetLoreScroll = true;
        }
      } else if (m.type === "childList") {
        if (
          m.target instanceof Element &&
          m.target.closest("#svg-card-container .ygo-lore-box")
        ) {
          shouldResetLoreScroll = true;
        }
        for (let i = 0; i < m.removedNodes.length; i += 1) {
          const removed = m.removedNodes[i];
          if (removed instanceof Element) {
            if (removed.id === "explorer-facet-panel") {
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
            if (
              node.id === "explorer-facet-panel" ||
              node.id === "view-corpus"
            ) {
              shouldObserveGrid = true;
              shouldMeasureGrid = true;
            }
            if (node.hasAttribute("data-artwork-url")) {
              toSchedule.add(node);
            }
            const children = node.querySelectorAll("[data-artwork-url]");
            for (let j = 0; j < children.length; j += 1) {
              toSchedule.add(children[j]);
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
        resetAndFitLoreBoxes(heroContainer);
      }
    }
    if (shouldFitHoverLore) {
      const hoverPreview = document.getElementById("card-hover-preview");
      if (hoverPreview) {
        resetAndFitLoreBoxes(hoverPreview);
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
    globalRateLimiter.scanRoot(document);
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
      measureGridLayoutMetrics: typeof measureGridLayoutMetrics;
      computeWorkspaceFallbackLayout: typeof computeWorkspaceFallbackLayout;
      registerGridResizeCallback: typeof registerGridResizeCallback;
      isCoarseTouchEnvironment: typeof isCoarseTouchEnvironment;
      saveBrowseSessionState: typeof saveBrowseSessionState;
      loadBrowseSessionState: typeof loadBrowseSessionState;
      focusExplorerSearchInput: typeof focusExplorerSearchInput;
      blurExplorerSearchInput: typeof blurExplorerSearchInput;
      rateLimiter: YgoProDeckRateLimiter;
      sleepMs: typeof sleepMs;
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
    measureGridLayoutMetrics,
    computeWorkspaceFallbackLayout,
    registerGridResizeCallback,
    isCoarseTouchEnvironment,
    saveBrowseSessionState,
    loadBrowseSessionState,
    focusExplorerSearchInput,
    blurExplorerSearchInput,
    rateLimiter: globalRateLimiter,
    sleepMs,
  };
}
