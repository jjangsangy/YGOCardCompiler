import {
  applyHomeThemeToDocument,
  collectLoadedHomeImageUrls,
  findCachedHomeTheme,
  findHomeThemeBySlug,
  formatCachedHomeThemeSlugs,
  HOME_THEME_CACHED_STORAGE_KEY,
  HOME_THEME_CACHE_RELEASE_STORAGE_KEY,
  HOME_THEME_STORAGE_KEY,
  HOME_THEMES,
  type HomeCachedAssetEntry,
  isHomeThemeCached,
  parseCachedHomeThemeSlugs,
  parseHomeCachedAssetKey,
  pickRandomHomeTheme,
} from "./home-themes";
import {
  buildBrowseSearchUrl,
  extractInternalSpaHref,
  fallbackPictureAvifToWebp,
  HOME_APP_PRELOAD_FALLBACK_MS,
  HOME_CHAPTER_PIPELINE_CONCURRENCY,
  type HomeNetworkHint,
  isConstrainedHomeConnection,
  isHomePath,
  isHomeSaveDataEnabled,
  pickNextHomeChapterIndex,
  resolveBootMode,
  resolveInitialBrowseQuery,
  resolveLoaderKeyAction,
  resolveStaticHomeShortcut,
  shouldDismissLoaderOnBackdropClick,
  shouldInterceptLinkClick,
} from "./home-bridge";
import {
  EXPECTED_INDEX_SNAPSHOT_VERSION,
  type FetchPriority,
  type IndexLoadTelemetry,
  loadIndexBinWithCache,
  loadLocalPopularityWithCache,
  type PopularityLoadTelemetry,
  type StreamProgress,
} from "./index-idb-cache";
import {
  BOOT_ERROR_USER_MESSAGE,
  sanitizeBootErrorMessage,
} from "./boot-error";
import {
  clearAdoptedUpdateRelease,
  hasAdoptedUpdateRelease,
  setAdoptedUpdateRelease,
} from "./sw/update-adoption";
export { UPDATE_ADOPTION_STORAGE_KEY } from "./sw/update-adoption";
import {
  activateWaitingServiceWorker,
  BOOT_RECOVERY_STORAGE_KEY,
  checkForServiceWorkerUpdate,
  createRuntimeAssetWarmScheduler,
  ensureArtServiceWorkerReady,
  getServiceWorkerUpdateState,
  getSwCachedData,
  getSwReleaseInfo,
  readPageReleaseId,
  registerServiceWorkerEarly,

  scheduleBootcampAssetWarmup,
  shouldPreloadPopularityFromCache,
  shouldWarmHomeAssets,
  subscribeServiceWorkerUpdateState,
  warmHashedRuntimeAsset,
  warmHomeAssetCacheUrls,
} from "./sw-client";
import {
  PWA_RELEASE_SCHEMA_VERSION,
  PWA_STATIC_ASSET_CACHE_NAME,
} from "./sw/protocol";
import {
  initPwaExperience,
  placePwaExperienceInTopbar,
  type PwaExperienceController,
} from "./pwa-ux";
import wasmUrl from "./pkg/ygo_psct_wasm_bg.wasm.zst?url";
import {
  compileWasmWithFallback,
  computeCombinedBootProgress,
  FALLBACK_INDEX_RAW_BYTES,
  FALLBACK_WASM_RAW_BYTES,
  fetchInitWithPriority,
  type StreamProgressSlice,
} from "./streaming-progress";

type WasmBindingsModule = typeof import("./pkg/ygo_psct_wasm.js");
type StorageCacheModule = typeof import("./storage-cache");

export { isHomePath };

export interface MountOptions {
  forceRefresh?: boolean;
}

export interface BackgroundPreloadOptions {
  /**
   * When true, stages speculative background fetches sequentially
   * (`WASM` -> `cards-index.bin.zst` -> cached `popularity.bin`) so Home page
   * screenshots aren't starved by multiple concurrent binary downloads on slow
   * links. Uncached popularity rankings are deferred until browse/sort needs them.
   * Navigating into the app immediately promotes all remaining assets in parallel
   * at `"high"` priority while reusing any in-flight promises.
   */
  staged?: boolean;
}

export interface BootController {
  isHomePath: typeof isHomePath;
  isMounted: () => boolean;
  isPreloadReady: () => boolean;
  startBackgroundPreload: (
    priority?: FetchPriority,
    forceRefresh?: boolean,
    options?: BackgroundPreloadOptions,
  ) => void;
  mountAppWithPreloadedIndex: (options?: MountOptions) => Promise<void>;
  navigateFromStaticHome: (href: string) => void;
  dismissLoaderToHome: () => void;
}

declare global {
  interface Window {
    __YGO_BOOT__?: BootController;
    __YGO_PWA__?: PwaExperienceController;
    __YGO_APPLY_HOME_THEME_SLOT__?: (stem: string) => void;
    __YGO_APPLY_HOME_THEME_ALL__?: () => void;
  }
}

let wasmModulePromise: Promise<WebAssembly.Module> | null = null;
let wasmBindingsPromise: Promise<WasmBindingsModule> | null = null;
let storageCachePromise: Promise<StorageCacheModule> | null = null;
let resolvedStorageCache: StorageCacheModule | null = null;
let appStylesheetPromise: Promise<unknown> | null = null;
let indexTelemetryPromise: Promise<IndexLoadTelemetry> | null = null;
let popularityTelemetryPromise: Promise<PopularityLoadTelemetry> | null = null;
let resolvedPopularityBytes: Uint8Array | null = null;
let inflightMountPromise: Promise<void> | null = null;
let appMounted = false;
let pendingOpenShortcutsOnMount = false;
let pendingOpenBrowseQuery: string | null = null;
let openingBrowseOnMount = false;
let cancelDeferredPreload: (() => void) | null = null;
let loaderDismissedToHome = false;
let homeImagesReadyPromise: Promise<void> = Promise.resolve();
let wakeHomeSequentialImagePump: (() => void) | null = null;
let stagedPreloadGeneration = 0;
let homeThemeWarmInitialized = false;
const pendingHomeThemeWarmUrls = new Set<string>();
const warmedHomeThemeAssetUrls = new Set<string>();
let homeThemeWarmTimerId: number | null = null;
let homeThemeWarmInFlight: Promise<void> | null = null;
let pwaTopbarObserverInstalled = false;

function ensurePwaExperienceInTopbar(): void {
  if (typeof document === "undefined") {
    return;
  }
  const slot =
    document.querySelector('[data-pwa-topbar-slot="app"]') ??
    document.querySelector('[data-pwa-topbar-slot="boot"]');
  if (!slot) {
    return;
  }
  const experience = document.getElementById("pwa-experience");
  if (experience && experience.parentElement === slot) {
    return;
  }
  placePwaExperienceInTopbar();
}

function installPwaTopbarPlacementObserver(): void {
  if (
    pwaTopbarObserverInstalled ||
    typeof document === "undefined" ||
    typeof MutationObserver !== "function"
  ) {
    return;
  }
  pwaTopbarObserverInstalled = true;
  const observer = new MutationObserver(() => {
    ensurePwaExperienceInTopbar();
  });
  if (document.body) {
    observer.observe(document.body, { childList: true, subtree: true });
  } else {
    document.addEventListener(
      "DOMContentLoaded",
      () => observer.observe(document.body, { childList: true, subtree: true }),
      { once: true },
    );
  }
}

function subscribeServiceWorkerControllerChange(listener: () => void): void {
  if (typeof navigator === "undefined") {
    return;
  }
  const serviceWorker = navigator.serviceWorker;
  if (!serviceWorker || typeof serviceWorker.addEventListener !== "function") {
    return;
  }
  serviceWorker.addEventListener("controllerchange", listener);
}

const scheduleWasmRuntimeCacheWarm = createRuntimeAssetWarmScheduler({
  warm: () => warmHashedRuntimeAsset(wasmUrl),
  ensureReady: () => ensureArtServiceWorkerReady(),
  subscribeControllerChange: subscribeServiceWorkerControllerChange,
});

/**
 * After one online `/bootcamp` visit, lesson content (compiled into WASM) and
 * the card index must be cached so every module/lesson deep link boots offline
 * with zero network requests. Static SVGs/fonts/`/s10/` are warmed through the
 * Service Worker; runtime data + WASM warming is scheduled here as well.
 */
function scheduleBootcampRuntimeDependencyWarm(): void {
  if (typeof window === "undefined") {
    return;
  }
  const pathname = window.location.pathname;
  if (pathname !== "/bootcamp" && !pathname.startsWith("/bootcamp/")) {
    return;
  }
  scheduleWasmRuntimeCacheWarm();
  // Runtime data warming is requested by scheduleBootcampAssetWarmup only
  // after the Bootcamp warming gate (online/Save-Data/2G/quota) passes.
  void scheduleBootcampAssetWarmup();
}

function hasBootRecoveryMarker(): boolean {
  try {
    return window.sessionStorage.getItem(BOOT_RECOVERY_STORAGE_KEY) === "1";
  } catch {
    return false;
  }
}

function setBootRecoveryMarker(): void {
  try {
    window.sessionStorage.setItem(BOOT_RECOVERY_STORAGE_KEY, "1");
  } catch {
    // Ignore private-mode storage failures.
  }
}

function clearBootRecoveryMarker(): void {
  try {
    window.sessionStorage.removeItem(BOOT_RECOVERY_STORAGE_KEY);
  } catch {
    // Ignore private-mode storage failures.
  }
}


/**
 * Coordinated next-navigation update: if a new Service Worker is waiting while
 * this page is still running an older release shell, activate it once and let
 * the controllerchange reload move the tab onto the new shell.
 */
async function adoptWaitingServiceWorkerOnBoot(): Promise<boolean> {
  if (typeof navigator !== "undefined" && navigator.onLine === false) {
    return false;
  }
  try {
    let state = await getServiceWorkerUpdateState();
    if (!state.waiting) {
      await checkForServiceWorkerUpdate();
      state = await getServiceWorkerUpdateState();
    }
    if (!state.waiting) {
      return false;
    }
    const waitingRelease = state.waitingReleaseId;
    if (!waitingRelease) {
      return false;
    }
    const pageRelease = readPageReleaseId();
    if (pageRelease && pageRelease === waitingRelease) {
      return false;
    }
    if (hasAdoptedUpdateRelease(waitingRelease)) {
      return false;
    }
    setAdoptedUpdateRelease(waitingRelease);
    const activated = await activateWaitingServiceWorker();
    if (!activated) {
      clearAdoptedUpdateRelease();
    }
    return activated;
  } catch {
    return false;
  }
}

let waitingAdoptionInFlight = false;

function scheduleWaitingServiceWorkerAdoption(): void {
  if (waitingAdoptionInFlight) {
    return;
  }
  waitingAdoptionInFlight = true;
  void adoptWaitingServiceWorkerOnBoot().finally(() => {
    waitingAdoptionInFlight = false;
  });
}

function installWaitingServiceWorkerAdoptionListeners(): void {
  subscribeServiceWorkerUpdateState((state) => {
    if (state.waiting) {
      scheduleWaitingServiceWorkerAdoption();
    }
  });
}

const BOOT_RELOAD_PARAM = "__ygo_reload";

function stripBootReloadParam(): void {
  try {
    const url = new URL(window.location.href);
    if (!url.searchParams.has(BOOT_RELOAD_PARAM)) {
      return;
    }
    url.searchParams.delete(BOOT_RELOAD_PARAM);
    window.history.replaceState(
      null,
      "",
      `${url.pathname}${url.search}${url.hash}`,
    );
  } catch {
    // Ignore malformed or restricted history URLs.
  }
}

function buildCacheBustReloadUrl(): string {
  const url = new URL(window.location.href);
  url.searchParams.set(BOOT_RELOAD_PARAM, String(Date.now()));
  return url.href;
}

interface StaleRecoveryOptions {
  force?: boolean;
}

async function recoverFromStaleServiceWorker(
  options: StaleRecoveryOptions = {},
): Promise<boolean> {
  if (typeof navigator !== "undefined" && navigator.onLine === false) {
    return false;
  }
  if (!options.force && hasBootRecoveryMarker()) {
    return false;
  }
  try {
    let state = await getServiceWorkerUpdateState();
    if (!state.updateAvailable) {
      await checkForServiceWorkerUpdate();
      state = await getServiceWorkerUpdateState();
    }
    if (state.updateAvailable) {
      setBootRecoveryMarker();
      const activated = await activateWaitingServiceWorker();
      if (activated) {
        return true;
      }
    }
    // No waiting worker (or activation failed): retry a fresh cache-busting
    // boot while retaining shell/WASM/static/data/artwork caches and the
    // registration. Transient module-load failures must never purge valid
    // cached bytes or unregister the Service Worker.
    setBootRecoveryMarker();
    window.location.replace(buildCacheBustReloadUrl());
    return true;
  } catch {
    return false;
  }
}

function loadWasmBindingsModule(): Promise<WasmBindingsModule> {
  if (!wasmBindingsPromise) {
    wasmBindingsPromise = import("./pkg/ygo_psct_wasm.js").catch((err) => {
      wasmBindingsPromise = null;
      throw err;
    });
  }
  return wasmBindingsPromise;
}

function loadStorageCacheModule(): Promise<StorageCacheModule> {
  if (!storageCachePromise) {
    storageCachePromise = import("./storage-cache")
      .then((mod) => {
        resolvedStorageCache = mod;
        mod.registerYgoStorageBridge();
        return mod;
      })
      .catch((err) => {
        storageCachePromise = null;
        throw err;
      });
  }
  return storageCachePromise;
}

function loadAppStylesheet(): Promise<unknown> {
  if (!appStylesheetPromise) {
    appStylesheetPromise = import("../styles.css").catch((err) => {
      appStylesheetPromise = null;
      throw err;
    });
  }
  return appStylesheetPromise;
}

const wasmProgress: StreamProgressSlice = {
  loadedBytes: 0,
  totalBytes: FALLBACK_WASM_RAW_BYTES,
  done: false,
};

const indexProgress: StreamProgressSlice = {
  loadedBytes: 0,
  totalBytes: FALLBACK_INDEX_RAW_BYTES,
  done: false,
};

type LoaderVisualState = "hidden" | "loading" | "error";

function isPreloadReady(): boolean {
  return (
    wasmModulePromise !== null &&
    indexTelemetryPromise !== null &&
    wasmProgress.done &&
    indexProgress.done
  );
}

function getLoaderElements() {
  return {
    root: document.getElementById("app-loader"),
    status: document.getElementById("app-loader-status"),
    detail: document.getElementById("app-loader-detail"),
    progressStage: document.getElementById("app-loader-progress-stage"),
    progressBar: document.getElementById("app-loader-progressbar"),
    progressFill: document.getElementById("app-loader-progress-fill"),
    errorBox: document.getElementById("app-loader-error"),
    errorMsg: document.getElementById("app-loader-error-msg"),
    retryBtn: document.getElementById("app-loader-retry-btn"),
    homeLink: document.getElementById("app-loader-home-link"),
  };
}

function ensureHomeThemeApplied(): void {
  const existingSlug = document.documentElement.dataset.homeTheme;
  const existingTheme = findHomeThemeBySlug(existingSlug);
  if (existingTheme) {
    // Sync rich per-card alt texts (and ensure attributes match if DOM was hydrated late).
    applyHomeThemeToDocument(document, existingTheme);
    return;
  }
  let previousSlug: string | null = null;
  try {
    previousSlug = window.sessionStorage.getItem(HOME_THEME_STORAGE_KEY);
  } catch {
    previousSlug = null;
  }
  const chosen = pickRandomHomeTheme(HOME_THEMES, previousSlug);
  try {
    window.sessionStorage.setItem(HOME_THEME_STORAGE_KEY, chosen.slug);
  } catch {
    // Ignore private-mode storage failures.
  }
  applyHomeThemeToDocument(document, chosen);
}

function markHomeThemeCached(slug: string | null): void {
  const theme = findHomeThemeBySlug(slug);
  if (!theme) {
    return;
  }
  const releaseId = readPageReleaseId(document);
  if (!releaseId) {
    return;
  }
  try {
    const cachedRelease = window.localStorage.getItem(
      HOME_THEME_CACHE_RELEASE_STORAGE_KEY,
    );
    const raw = window.localStorage.getItem(HOME_THEME_CACHED_STORAGE_KEY);
    const slugs =
      cachedRelease === releaseId ? parseCachedHomeThemeSlugs(raw) : [];
    if (!slugs.includes(theme.slug)) {
      slugs.push(theme.slug);
    }
    window.localStorage.setItem(
      HOME_THEME_CACHED_STORAGE_KEY,
      formatCachedHomeThemeSlugs(slugs),
    );
    window.localStorage.setItem(
      HOME_THEME_CACHE_RELEASE_STORAGE_KEY,
      releaseId,
    );
  } catch {
    // Ignore private-mode storage failures.
  }
}

function collectHomeThemeWarmTargets(): string[] {
  const homeLanding = document.getElementById("home-landing");
  if (!homeLanding) {
    return [];
  }
  return collectLoadedHomeImageUrls(
    homeLanding.querySelectorAll<HTMLImageElement>("picture img"),
    window.location.origin,
  );
}

type HomeWarmConnectionHint = {
  saveData?: boolean;
  effectiveType?: string;
};

function homeThemeWarmAllowedNow(): boolean {
  return shouldWarmHomeAssets({
    online: typeof navigator !== "undefined" ? navigator.onLine !== false : true,
    connection:
      typeof navigator !== "undefined"
        ? ((navigator as Navigator & { connection?: HomeWarmConnectionHint })
            .connection ?? null)
        : null,
    estimate: null,
  });
}

function queueHomeThemeAssetWarm(): void {
  if (!document.getElementById("home-landing")) {
    return;
  }
  if (!homeThemeWarmAllowedNow()) {
    return;
  }
  for (const url of collectHomeThemeWarmTargets()) {
    if (!warmedHomeThemeAssetUrls.has(url)) {
      pendingHomeThemeWarmUrls.add(url);
    }
  }
  if (pendingHomeThemeWarmUrls.size === 0 || homeThemeWarmTimerId !== null) {
    return;
  }
  homeThemeWarmTimerId = window.setTimeout(() => {
    homeThemeWarmTimerId = null;
    void flushHomeThemeAssetWarm();
  }, 250);
}

async function flushHomeThemeAssetWarm(): Promise<void> {
  if (homeThemeWarmInFlight) {
    return homeThemeWarmInFlight;
  }
  if (!homeThemeWarmAllowedNow()) {
    return;
  }
  const urls = Array.from(pendingHomeThemeWarmUrls).filter(
    (url) => !warmedHomeThemeAssetUrls.has(url),
  );
  for (const url of urls) {
    pendingHomeThemeWarmUrls.delete(url);
  }
  if (urls.length === 0) {
    return;
  }
  const attempt = warmHomeAssetCacheUrls(urls)
    .then((result) => {
      const confirmedUrls = new Set<string>();
      if (result) {
        for (const url of result.cachedUrls ?? []) {
          if (typeof url === "string" && url) {
            confirmedUrls.add(url);
          }
        }
        for (const url of result.fetchedUrls ?? []) {
          if (typeof url === "string" && url) {
            confirmedUrls.add(url);
          }
        }
      }
      for (const url of confirmedUrls) {
        warmedHomeThemeAssetUrls.add(url);
        pendingHomeThemeWarmUrls.delete(url);
      }
      const allRequestedConfirmed = urls.every((url) =>
        confirmedUrls.has(url),
      );
      if (allRequestedConfirmed) {
        for (const url of urls) {
          warmedHomeThemeAssetUrls.add(url);
          pendingHomeThemeWarmUrls.delete(url);
        }
        const theme = findHomeThemeBySlug(
          document.documentElement.dataset.homeTheme,
        );
        if (theme && isHomeThemeCached(theme, warmedHomeThemeAssetUrls)) {
          markHomeThemeCached(theme.slug);
        }
      } else {
        for (const url of urls) {
          if (!confirmedUrls.has(url)) {
            pendingHomeThemeWarmUrls.add(url);
          }
        }
      }
    })
    .catch(() => {
      for (const url of urls) {
        pendingHomeThemeWarmUrls.add(url);
      }
    })
    .finally(() => {
      if (homeThemeWarmInFlight === attempt) {
        homeThemeWarmInFlight = null;
      }
    });
  homeThemeWarmInFlight = attempt;
  return attempt;
}

function initHomeThemeAssetWarmup(): void {
  if (homeThemeWarmInitialized) {
    return;
  }
  const homeLanding = document.getElementById("home-landing");
  if (!homeLanding) {
    return;
  }
  homeThemeWarmInitialized = true;
  subscribeServiceWorkerControllerChange(() => {
    queueHomeThemeAssetWarm();
  });
  for (const img of homeLanding.querySelectorAll<HTMLImageElement>(
    "picture img",
  )) {
    img.addEventListener("load", () => {
      if (
        img.complete &&
        img.naturalWidth > 0 &&
        navigator.serviceWorker?.controller
      ) {
        queueHomeThemeAssetWarm();
      }
    });
  }
  if (navigator.serviceWorker?.controller) {
    queueHomeThemeAssetWarm();
  }
  void homeImagesReadyPromise.then(() => {
    if (navigator.serviceWorker?.controller) {
      queueHomeThemeAssetWarm();
    }
  });
}

/**
 * When the page loads offline, ensure the selected Home theme's assets are
 * actually present in Cache Storage; otherwise switch to another fully cached
 * theme rather than leaving the Home gallery broken.
 */
async function ensureHomeThemeOfflineCacheFallback(): Promise<void> {
  if (navigator.onLine !== false) {
    return;
  }
  if (typeof caches === "undefined") {
    return;
  }
  const current = findHomeThemeBySlug(document.documentElement.dataset.homeTheme);
  if (!current) {
    return;
  }
  const entries: HomeCachedAssetEntry[] = [];
  try {
    const cache = await caches.open(PWA_STATIC_ASSET_CACHE_NAME);
    const keys = await cache.keys();
    for (const key of keys) {
      const parsed = parseHomeCachedAssetKey(key.url);
      if (parsed) {
        entries.push(parsed);
      }
    }
  } catch {
    return;
  }
  const releaseInfo = await getSwReleaseInfo().catch(() => null);
  const context = {
    revisions: releaseInfo?.homeImageRevisions ?? null,
    schemaVersion:
      releaseInfo?.releaseSchemaVersion ?? PWA_RELEASE_SCHEMA_VERSION,
  };
  if (isHomeThemeCached(current, entries, context)) {
    return;
  }
  let preferred: string | null = null;
  try {
    preferred = window.sessionStorage.getItem(HOME_THEME_STORAGE_KEY);
  } catch {
    preferred = null;
  }
  const fallback = findCachedHomeTheme(
    HOME_THEMES,
    entries,
    preferred,
    context,
  );
  if (!fallback || fallback.slug === current.slug) {
    return;
  }
  applyHomeThemeToDocument(document, fallback);
  try {
    window.sessionStorage.setItem(HOME_THEME_STORAGE_KEY, fallback.slug);
    window.localStorage.setItem(HOME_THEME_STORAGE_KEY, fallback.slug);
  } catch {
    // Ignore private-mode storage failures.
  }
  wakeHomeSequentialImagePump?.();
}

function setStaticHomeElementsVisible(visible: boolean): void {
  const bootTopbar = document.getElementById("boot-topbar");
  const homeLanding = document.getElementById("home-landing");
  if (bootTopbar) {
    bootTopbar.hidden = !visible || appMounted;
  }
  if (homeLanding) {
    homeLanding.hidden = !visible;
  }
  if (visible) {
    ensureHomeThemeApplied();
    const heroImg = document.getElementById("home-hero-img");
    if (heroImg) {
      heroImg.removeAttribute("loading");
      heroImg.setAttribute("fetchpriority", "high");
    }
    wakeHomeSequentialImagePump?.();
  }
  document.documentElement.dataset.boot = visible ? "home" : "app";
}

function setLoaderVisualState(
  state: LoaderVisualState,
  errorMessage?: string,
): void {
  const els = getLoaderElements();
  if (!els.root) {
    return;
  }
  els.root.dataset.state = state;
  els.root.hidden = state === "hidden";
  if (state === "loading" && document.documentElement.dataset.boot === "home") {
    els.root.dataset.backdrop = "home";
  } else {
    delete els.root.dataset.backdrop;
  }

  if (state === "error") {
    if (els.progressStage) {
      els.progressStage.hidden = true;
    }
    if (els.errorBox) {
      els.errorBox.hidden = false;
    }
    if (els.errorMsg) {
      els.errorMsg.textContent = sanitizeBootErrorMessage(errorMessage);
    }
  } else {
    if (els.progressStage) {
      els.progressStage.hidden = false;
    }
    if (els.errorBox) {
      els.errorBox.hidden = true;
    }
  }
}

function setLoaderStatus(statusText: string, detailText?: string): void {
  const els = getLoaderElements();
  if (els.status) {
    els.status.textContent = statusText;
  }
  if (els.detail && detailText !== undefined) {
    els.detail.textContent = detailText;
  }
}

function setLoaderProgressPercent(pct: number): void {
  const clamped = Math.max(0, Math.min(100, Math.round(pct)));
  const els = getLoaderElements();
  if (els.progressBar) {
    els.progressBar.setAttribute("aria-valuenow", String(clamped));
  }
  if (els.progressFill) {
    els.progressFill.style.setProperty("--progress", String(clamped / 100));
  }
}

function renderCombinedLoaderProgress(detailLabel?: string): void {
  const els = getLoaderElements();
  if (els.root?.dataset.state !== "loading") {
    return;
  }
  const pct = computeCombinedBootProgress(wasmProgress, indexProgress);
  setLoaderProgressPercent(pct);
  if (detailLabel) {
    setLoaderStatus("Opening YGO Card Compiler…", detailLabel);
  } else {
    setLoaderStatus(
      "Opening YGO Card Compiler…",
      pct > 0
        ? `Loading card database… ${pct}%`
        : "Preparing the card database…",
    );
  }
}

async function compileWasmWithProgress(
  priority: FetchPriority,
  onProgress: (progress: StreamProgress) => void,
): Promise<WebAssembly.Module> {
  return await compileWasmWithFallback(
    () => fetch(wasmUrl, fetchInitWithPriority({}, priority)),
    onProgress,
  );
}

function ensureWasmPreload(
  priority: FetchPriority,
  forceRefresh: boolean,
): Promise<WebAssembly.Module> {
  if (forceRefresh || !wasmModulePromise) {
    wasmProgress.loadedBytes = 0;
    wasmProgress.totalBytes = FALLBACK_WASM_RAW_BYTES;
    wasmProgress.done = false;

    const p = compileWasmWithProgress(priority, (progress) => {
      wasmProgress.loadedBytes = progress.loadedBytes;
      wasmProgress.totalBytes = progress.totalBytes;
      wasmProgress.done = progress.ratio >= 1;
      renderCombinedLoaderProgress();
    })
      .then((mod) => {
        wasmProgress.done = true;
        renderCombinedLoaderProgress();
        scheduleWasmRuntimeCacheWarm();
        return mod;
      })
      .catch((err) => {
        if (wasmModulePromise === p) {
          wasmModulePromise = null;
          wasmProgress.loadedBytes = 0;
          wasmProgress.done = false;
        }
        throw err;
      });
    wasmModulePromise = p;
    void p.catch(() => {});
  }
  return wasmModulePromise;
}

function ensureIndexPreload(
  priority: FetchPriority,
  forceRefresh: boolean,
): Promise<IndexLoadTelemetry> {
  if (forceRefresh || !indexTelemetryPromise) {
    indexProgress.loadedBytes = 0;
    indexProgress.totalBytes = FALLBACK_INDEX_RAW_BYTES;
    indexProgress.done = false;

    const p = loadIndexBinWithCache({
      forceRefresh,
      priority,
      onProgress: (progress) => {
        indexProgress.loadedBytes = progress.loadedBytes;
        indexProgress.totalBytes = progress.totalBytes;
        indexProgress.done = progress.ratio >= 1;
        renderCombinedLoaderProgress(
          progress.source === "idb-hit" || progress.source === "cache-hit"
            ? "Loaded card database from cache…"
            : undefined,
        );
      },
    })
      .then((res) => {
        indexProgress.loadedBytes = res.byteLength;
        indexProgress.totalBytes = Math.max(res.byteLength, 1);
        indexProgress.done = true;
        renderCombinedLoaderProgress();
        return res;
      })
      .catch((err) => {
        if (indexTelemetryPromise === p) {
          indexTelemetryPromise = null;
          indexProgress.loadedBytes = 0;
          indexProgress.done = false;
        }
        throw err;
      });
    indexTelemetryPromise = p;
    void p.catch(() => {});
  }
  return indexTelemetryPromise;
}

function ensurePopularityPreload(): Promise<PopularityLoadTelemetry> {
  if (!popularityTelemetryPromise) {
    // Popularity rankings are optional browse-sort metadata; keep at low priority
    // so they never contend with critical WASM or cards-index.bin.zst boot fetches.
    const p = loadLocalPopularityWithCache("low")
      .then((res) => {
        if (res.sidecarBytes && res.sidecarBytes.byteLength > 0) {
          resolvedPopularityBytes = res.sidecarBytes;
        }
        return res;
      })
      .catch(() => {
        if (popularityTelemetryPromise === p) {
          popularityTelemetryPromise = null;
        }
        return {
          sidecarBytes: null,
          sidecarSource: "unavailable" as const,
          cachedAtMs: Date.now(),
        };
      });
    popularityTelemetryPromise = p;
  }
  return popularityTelemetryPromise;
}

function maybePreloadCachedPopularity(): void {
  void getSwCachedData()
    .then((status) => {
      if (shouldPreloadPopularityFromCache(status)) {
        void ensurePopularityPreload();
      }
    })
    .catch(() => {
      // Defer popularity.bin until browse/sort needs it when cache status is unknown.
    });
}

/**
 * Starts downloading and pre-compiling the WASM module and `cards-index.bin.zst`
 * through the release-aware Service Worker cache, and loads `popularity.bin` only
 * when Cache Storage already has it. Uncached popularity is deferred until
 * browse/sort needs it, reducing boot network traffic.
 *
 * When `options.staged` is true (Home background warmup), downloads stage cleanly
 * one binary at a time (`WASM` -> `cards-index.bin.zst` -> cached `popularity.bin`)
 * so Home screenshots stay crisp while WASM still warms pre-emptively. Calling
 * again with `staged: false` (e.g., on navigation) immediately starts any remaining
 * assets in parallel while reusing in-flight promises.
 */
export function startBackgroundPreload(
  priority: FetchPriority = "high",
  forceRefresh = false,
  options: BackgroundPreloadOptions = {},
): void {
  const staged = Boolean(options.staged) && !forceRefresh;
  stagedPreloadGeneration += 1;
  const generation = stagedPreloadGeneration;

  const wasmP = ensureWasmPreload(priority, forceRefresh);

  if (staged) {
    void wasmP
      .then(() => {
        if (stagedPreloadGeneration !== generation) {
          return;
        }
        void loadWasmBindingsModule().catch(() => {});
        const indexP = ensureIndexPreload(priority, false);
        void indexP
          .then(() => {
            if (stagedPreloadGeneration !== generation) {
              return;
            }
            maybePreloadCachedPopularity();
          })
          .catch(() => {});
      })
      .catch(() => {});
    return;
  }

  void ensureIndexPreload(priority, forceRefresh);
  maybePreloadCachedPopularity();
}

function nextAnimationFrame(): Promise<void> {
  return new Promise((resolve) => {
    let settled = false;
    const finish = () => {
      if (settled) {
        return;
      }
      settled = true;
      window.clearTimeout(timer);
      resolve();
    };
    const timer = window.setTimeout(finish, 120);
    window.requestAnimationFrame(finish);
  });
}


/**
 * On static HTML-first Home (`/`), waits until `window` `"load"`, initial paint,
 * and ALL Home screenshots (`Hero + Chapters 01..07`, bounded by
 * `HOME_APP_PRELOAD_FALLBACK_MS`) have finished loading before starting low-priority
 * background WASM/`cards-index.bin.zst` preloading, so Home visuals always get
 * 100% of bandwidth. Selecting any app-launcher element (`#boot-search-input`,
 * `#boot-shortcuts-btn`, or an internal non-home link) immediately starts app
 * preloading at `"high"` priority; `Save-Data` / `2g` connections skip automatic
 * multi-MB speculative preload until the user enters the app.
 */
function schedulePostLoadBackgroundPreload(delayMs = 150): void {
  if (cancelDeferredPreload) {
    cancelDeferredPreload();
    cancelDeferredPreload = null;
  }

  const nav = navigator as Navigator & { connection?: HomeNetworkHint };
  const constrainedConnection = isConstrainedHomeConnection(nav.connection);

  let fired = false;
  let delayTimer: number | null = null;
  let fallbackTimer: number | null = null;
  let raf1: number | null = null;
  let raf2: number | null = null;

  const cleanup = () => {
    window.removeEventListener("load", onWindowLoad);
    document.removeEventListener("pointerdown", onPointerDownAppTrigger);
    if (delayTimer !== null) {
      window.clearTimeout(delayTimer);
      delayTimer = null;
    }
    if (fallbackTimer !== null) {
      window.clearTimeout(fallbackTimer);
      fallbackTimer = null;
    }
    if (raf1 !== null) {
      window.cancelAnimationFrame(raf1);
      raf1 = null;
    }
    if (raf2 !== null) {
      window.cancelAnimationFrame(raf2);
      raf2 = null;
    }
    if (cancelDeferredPreload === cleanup) {
      cancelDeferredPreload = null;
    }
  };

  const triggerBackgroundPreload = (priority: FetchPriority = "low") => {
    if (fired) {
      return;
    }
    fired = true;
    cleanup();
    startBackgroundPreload(priority, false);
  };

  const onPointerDownAppTrigger = (event: Event) => {
    if (fired) {
      return;
    }
    const target = event.target as HTMLElement | null;
    if (!target) {
      return;
    }
    if (
      target.closest("#boot-search-input") ||
      target.closest("#boot-shortcuts-btn")
    ) {
      triggerBackgroundPreload("high");
      return;
    }
    const anchor = target.closest("a[href]") as HTMLAnchorElement | null;
    if (anchor) {
      const href = extractInternalSpaHref(anchor);
      if (href && !isHomePath(href.split("?", 1)[0] ?? "/")) {
        triggerBackgroundPreload("high");
      }
    }
  };

  const scheduleAfterPaint = () => {
    if (fired || constrainedConnection) {
      return;
    }
    raf1 = window.requestAnimationFrame(() => {
      raf1 = null;
      raf2 = window.requestAnimationFrame(() => {
        raf2 = null;
        void Promise.race([
          homeImagesReadyPromise,
          new Promise<void>((resolve) => {
            fallbackTimer = window.setTimeout(() => {
              fallbackTimer = null;
              resolve();
            }, HOME_APP_PRELOAD_FALLBACK_MS);
          }),
        ]).then(() => {
          if (fallbackTimer !== null) {
            window.clearTimeout(fallbackTimer);
            fallbackTimer = null;
          }
          if (fired) {
            return;
          }
          delayTimer = window.setTimeout(
            () => triggerBackgroundPreload("low"),
            delayMs,
          );
        });
      });
    });
  };

  const onWindowLoad = () => {
    window.removeEventListener("load", onWindowLoad);
    scheduleAfterPaint();
  };

  cancelDeferredPreload = cleanup;

  document.addEventListener("pointerdown", onPointerDownAppTrigger, {
    passive: true,
  });

  if (document.readyState === "complete") {
    scheduleAfterPaint();
  } else {
    window.addEventListener("load", onWindowLoad, { once: true });
  }
}

/**
 * Awaits the background WASM + `cards-index.bin` preload behind `#app-loader`,
 * decodes and hands the full card database directly into `mount_dioxus_app()`,
 * hides `#boot-topbar` and `#app-loader`, and schedules Art Service Worker registration.
 */
export function mountAppWithPreloadedIndex(
  options: MountOptions = {},
): Promise<void> {
  if (appMounted) {
    setLoaderVisualState("hidden");
    return Promise.resolve();
  }
  loaderDismissedToHome = false;

  if (inflightMountPromise && !options.forceRefresh) {
    if (!isPreloadReady()) {
      setLoaderVisualState("loading");
      setLoaderStatus(
        "Opening YGO Card Compiler…",
        "Preparing the card database…",
      );
      renderCombinedLoaderProgress();
    }
    return inflightMountPromise;
  }

  const runMount = async (): Promise<void> => {
    const forceRefresh = Boolean(options.forceRefresh);
    const alreadyReady = !forceRefresh && isPreloadReady();
    const startedAt = performance.now();

    if (!alreadyReady) {
      setLoaderVisualState("loading");
      setLoaderStatus("Opening YGO Card Compiler…", "Preparing the card database…");
      renderCombinedLoaderProgress();
    }

    if (cancelDeferredPreload) {
      cancelDeferredPreload();
      cancelDeferredPreload = null;
    }

    startBackgroundPreload("high", forceRefresh);

    const wasmP = wasmModulePromise;
    const indexP = indexTelemetryPromise;
    if (!wasmP || !indexP) {
      throw new Error("Preload pipeline failed to initialize");
    }

    const [wasmModule, initialIndexRes, wasmBindings, storageCache] =
      await Promise.all([
        wasmP,
        indexP,
        loadWasmBindingsModule(),
        loadStorageCacheModule(),
        loadAppStylesheet(),
      ]);
    let indexRes = initialIndexRes;

    if (!alreadyReady && !loaderDismissedToHome) {
      setLoaderProgressPercent(100);
      setLoaderStatus("Indexing 14,139 cards…", "Almost ready…");

      // Yield one frame only if the loader has been visible (or fetched over network)
      // so repeat cache hits mount instantaneously without flashing the spinner.
      if (
        indexRes.source === "network-stored" ||
        performance.now() - startedAt >= 110
      ) {
        await nextAnimationFrame();
      }
    }

    const {
      default: initWasm,
      card_index_snapshot_version,
      mount_dioxus_app,
    } = wasmBindings;
    await initWasm({ module_or_path: wasmModule });
    const wasmSnapshotVersion = card_index_snapshot_version();
    if (wasmSnapshotVersion !== EXPECTED_INDEX_SNAPSHOT_VERSION) {
      console.error(
        `[YGOCardCompiler] cards-index.bin snapshot version mismatch: WASM expects v${wasmSnapshotVersion}, JS expects v${EXPECTED_INDEX_SNAPSHOT_VERSION}. Rebuild WASM via \`bun run build:wasm\`.`,
      );
      if (indexRes.source !== "network-stored" && !forceRefresh) {
        try {
          indexRes = await loadIndexBinWithCache({
            forceRefresh: true,
            priority: "high",
          });
        } catch {
          // Keep the validated cached index if refresh is unavailable offline.
        }
      }
    }

    if (pendingOpenShortcutsOnMount && !loaderDismissedToHome) {
      pendingOpenShortcutsOnMount = false;
      storageCache.setPendingOpenShortcutsModal(true);
    }
    if (pendingOpenBrowseQuery !== null && !loaderDismissedToHome) {
      storageCache.setPendingOpenBrowseModal(pendingOpenBrowseQuery);
      pendingOpenBrowseQuery = null;
      openingBrowseOnMount = true;
    }

    try {
      mount_dioxus_app(indexRes.bytes, resolvedPopularityBytes ?? undefined);
    } catch (decodeErr) {
      if (!forceRefresh) {
        console.warn(
          "[YGOCardCompiler] Cached cards-index.bin failed to decode; refreshing from network.",
          decodeErr,
        );
        indexTelemetryPromise = null;
        if (!loaderDismissedToHome) {
          setLoaderVisualState("loading");
          setLoaderStatus(
            "Refreshing card database…",
            "Downloading updated card list…",
          );
        }
        indexRes = await loadIndexBinWithCache({
          forceRefresh: true,
          priority: "high",
        });
        mount_dioxus_app(indexRes.bytes, resolvedPopularityBytes ?? undefined);
      } else {
        throw decodeErr;
      }
    }

    const wasDismissedToHome = loaderDismissedToHome;
    loaderDismissedToHome = false;

    appMounted = true;
    clearBootRecoveryMarker();
    clearAdoptedUpdateRelease();
    try {
      window.sessionStorage.removeItem("ygo:pwa-module-recovery");
    } catch {
      // Ignore private-mode storage failures.
    }
    document.documentElement.dataset.appMounted = "true";
    placePwaExperienceInTopbar();
    const bootTopbar = document.getElementById("boot-topbar");
    if (bootTopbar) {
      bootTopbar.hidden = true;
      bootTopbar.remove();
    }
    ensurePwaExperienceInTopbar();
    const mountedOnHome = isHomePath(window.location.pathname);
    const showHomeLanding = mountedOnHome && !openingBrowseOnMount;
    document.documentElement.dataset.route = showHomeLanding ? "home" : "app";
    document.documentElement.dataset.boot = showHomeLanding ? "home" : "app";
    const homeLanding = document.getElementById("home-landing");
    if (homeLanding) {
      homeLanding.hidden = !showHomeLanding;
    }
    setLoaderVisualState("hidden");
    openingBrowseOnMount = false;
    if (pendingOpenShortcutsOnMount && !wasDismissedToHome) {
      pendingOpenShortcutsOnMount = false;
      const openBtn = document.getElementById("open-shortcuts-btn");
      if (openBtn instanceof HTMLElement) {
        openBtn.click();
      }
    }
  };

  const promise = runMount()
    .catch((err: unknown) => {
      console.error("[YGOCardCompiler] Boot failed:", err);
      if (loaderDismissedToHome && isHomePath(window.location.pathname)) {
        loaderDismissedToHome = false;
        return;
      }
      setLoaderVisualState("error", BOOT_ERROR_USER_MESSAGE);
      void recoverFromStaleServiceWorker();
    })
    .finally(() => {
      if (inflightMountPromise === promise) {
        inflightMountPromise = null;
      }
    });

  inflightMountPromise = promise;
  return promise;
}

export function dismissLoaderToHome(
  options: { fromPopstate?: boolean } = {},
): void {
  if (appMounted) {
    setLoaderVisualState("hidden");
    return;
  }

  if (!isHomePath(window.location.pathname) && !options.fromPopstate) {
    window.history.replaceState(null, "", "/");
  }

  pendingOpenShortcutsOnMount = false;
  pendingOpenBrowseQuery = null;
  openingBrowseOnMount = false;
  loaderDismissedToHome = true;

  // Blur before returning to Home so focus cannot bounce onto
  // `#boot-search-input` and immediately reopen the Card Browser.
  if (document.activeElement instanceof HTMLElement) {
    document.activeElement.blur();
  }

  setLoaderVisualState("hidden");
  setStaticHomeElementsVisible(true);
}

function openCardBrowserFromStaticHome(rawQuery = ""): void {
  if (appMounted) {
    const openBtn = document.getElementById("open-browser-btn");
    if (openBtn instanceof HTMLElement) {
      openBtn.click();
    }
    return;
  }

  const trimmed = rawQuery.trim();
  const targetUrl = buildBrowseSearchUrl(trimmed);
  pendingOpenBrowseQuery = trimmed;
  pendingOpenShortcutsOnMount = false;
  loaderDismissedToHome = false;
  const currentUrl = `${window.location.pathname}${window.location.search}`;
  if (currentUrl !== targetUrl) {
    window.history.replaceState(null, "", targetUrl);
  }
  void mountAppWithPreloadedIndex();
}

export function navigateFromStaticHome(href: string): void {
  if (appMounted) {
    if (!resolvedStorageCache?.navigateSpaRoute(href)) {
      window.location.assign(href);
    }
    return;
  }

  const parsed = new URL(href, window.location.origin);
  const initialBrowseQuery = resolveInitialBrowseQuery(
    parsed.pathname,
    parsed.search,
  );
  if (initialBrowseQuery !== null) {
    openCardBrowserFromStaticHome(initialBrowseQuery);
    return;
  }

  if (isHomePath(parsed.pathname)) {
    if (window.location.pathname !== "/" || window.location.search) {
      window.history.pushState(null, "", "/");
    }
    pendingOpenShortcutsOnMount = false;
    pendingOpenBrowseQuery = null;
    loaderDismissedToHome = Boolean(inflightMountPromise);
    setStaticHomeElementsVisible(true);
    setLoaderVisualState("hidden");
    window.scrollTo(0, 0);
    return;
  }

  const cameFromStaticHome = document.documentElement.dataset.boot === "home";
  const nextHref = `${parsed.pathname}${parsed.search}`;
  pendingOpenBrowseQuery = null;
  window.history.pushState(null, "", nextHref);
  if (!cameFromStaticHome) {
    setStaticHomeElementsVisible(false);
  }
  void scheduleBootcampAssetWarmup();
  scheduleBootcampRuntimeDependencyWarm();
  void mountAppWithPreloadedIndex();
}

function wireBootTopbarAndHomeLinks(): void {
  const searchForm = document.getElementById("boot-search-form");
  const searchInput = document.getElementById(
    "boot-search-input",
  ) as HTMLInputElement | null;

  const openCardBrowserFromBootSearch = (): void => {
    if (searchInput) {
      searchInput.blur();
    }
    openCardBrowserFromStaticHome(searchInput?.value ?? "");
  };

  if (searchInput) {
    searchInput.addEventListener("mousedown", (event) => {
      if (event.button !== 0) {
        return;
      }
      event.preventDefault();
      openCardBrowserFromBootSearch();
    });
    searchInput.addEventListener("click", (event) => {
      event.preventDefault();
      openCardBrowserFromBootSearch();
    });
    searchInput.addEventListener("focus", () => {
      openCardBrowserFromBootSearch();
    });
    searchInput.addEventListener("keydown", (event) => {
      if (event.key === "Enter" || event.key === " ") {
        event.preventDefault();
        openCardBrowserFromBootSearch();
      }
    });
  }

  if (searchForm) {
    searchForm.addEventListener("submit", (event) => {
      event.preventDefault();
      openCardBrowserFromBootSearch();
    });
  }

  const openShortcutsFromStaticHome = (): void => {
    if (appMounted) {
      const openBtn = document.getElementById("open-shortcuts-btn");
      if (openBtn instanceof HTMLElement) {
        openBtn.click();
      }
      return;
    }
    pendingOpenShortcutsOnMount = true;
    void mountAppWithPreloadedIndex();
  };

  const bootShortcutsBtn = document.getElementById("boot-shortcuts-btn");
  if (bootShortcutsBtn) {
    bootShortcutsBtn.addEventListener("click", (event) => {
      event.preventDefault();
      openShortcutsFromStaticHome();
    });
  }

  document.addEventListener("keydown", (event: KeyboardEvent) => {
    if (appMounted || event.defaultPrevented) {
      return;
    }
    const loaderState = getLoaderElements().root?.dataset.state;
    const loaderKeyAction = resolveLoaderKeyAction(event, loaderState);
    if (loaderKeyAction === "dismiss-loader") {
      event.preventDefault();
      dismissLoaderToHome();
      return;
    }
    if (loaderKeyAction === "block-shortcuts") {
      return;
    }
    const action = resolveStaticHomeShortcut(event, document.activeElement);
    if (action === "open-browse") {
      event.preventDefault();
      openCardBrowserFromBootSearch();
    } else if (action === "open-shortcuts") {
      event.preventDefault();
      openShortcutsFromStaticHome();
    }
  });

  const handleDelegatedInternalLink = (event: MouseEvent): void => {
    if (!shouldInterceptLinkClick(event)) {
      return;
    }
    const target = event.target as HTMLElement | null;
    const anchor = target?.closest("a[href]") as HTMLAnchorElement | null;
    if (!anchor) {
      return;
    }
    const href = extractInternalSpaHref(anchor);
    if (!href) {
      return;
    }
    event.preventDefault();
    if (anchor.hasAttribute("data-open-browse")) {
      openCardBrowserFromStaticHome("");
      return;
    }
    navigateFromStaticHome(href);
  };

  const bootTopbar = document.getElementById("boot-topbar");
  if (bootTopbar) {
    bootTopbar.addEventListener("click", handleDelegatedInternalLink);
  }

  const homeLanding = document.getElementById("home-landing");
  if (homeLanding) {
    homeLanding.addEventListener("click", handleDelegatedInternalLink);
  }

  window.addEventListener("popstate", () => {
    if (appMounted) {
      return;
    }
    const initialBrowseQuery = resolveInitialBrowseQuery(
      window.location.pathname,
      window.location.search,
    );
    const isLegacyBrowse = window.location.pathname === "/browse";
    if (isLegacyBrowse) {
      window.history.replaceState(
        null,
        "",
        buildBrowseSearchUrl(initialBrowseQuery ?? ""),
      );
    }
    const mode = isLegacyBrowse
      ? "app"
      : resolveBootMode(window.location.pathname, window.location.search);
    if (mode === "home") {
      pendingOpenBrowseQuery = null;
      dismissLoaderToHome({ fromPopstate: true });
    } else {
      pendingOpenBrowseQuery = initialBrowseQuery;
      setStaticHomeElementsVisible(false);
      void scheduleBootcampAssetWarmup();
      scheduleBootcampRuntimeDependencyWarm();
      void mountAppWithPreloadedIndex();
    }
  });
}

function initHomeScrollReveals(): void {
  const homeLanding = document.getElementById("home-landing");
  if (!homeLanding) {
    return;
  }
  const revealNodes = Array.from(
    homeLanding.querySelectorAll<HTMLElement>("[data-reveal]"),
  );
  if (revealNodes.length === 0) {
    return;
  }

  if (typeof IntersectionObserver !== "function") {
    for (const el of revealNodes) {
      el.dataset.revealed = "true";
    }
    return;
  }

  const thresholdY = window.innerHeight * 0.9;
  const initiallyVisible: HTMLElement[] = [];
  const deferredReveal: HTMLElement[] = [];

  // Batch all geometry reads before mutating dataset attributes to avoid forced reflows.
  for (const el of revealNodes) {
    if (el.dataset.revealed === "true") {
      continue;
    }
    const rect = el.getBoundingClientRect();
    if (rect.height > 0 && rect.top < thresholdY) {
      initiallyVisible.push(el);
    } else {
      deferredReveal.push(el);
    }
  }

  document.documentElement.dataset.homeReveal = "ready";

  const observer = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        if (!entry.isIntersecting) {
          continue;
        }
        const el = entry.target as HTMLElement;
        el.dataset.revealed = "true";
        observer.unobserve(el);
      }
    },
    {
      threshold: 0.1,
      rootMargin: "0px 0px -36px 0px",
    },
  );

  for (const el of initiallyVisible) {
    el.dataset.revealed = "true";
  }
  for (const el of deferredReveal) {
    observer.observe(el);
  }
}

function initHomeScrollParallax(): void {
  const homeLanding = document.getElementById("home-landing");
  if (!homeLanding) {
    return;
  }
  const parallaxNodes = Array.from(
    homeLanding.querySelectorAll<HTMLElement>("[data-parallax]"),
  );
  if (parallaxNodes.length === 0) {
    return;
  }

  const reducedMotionQuery =
    typeof window.matchMedia === "function"
      ? window.matchMedia("(prefers-reduced-motion: reduce)")
      : null;

  let rafId = 0;
  let listenersAttached = false;

  const isHomeActive = (): boolean => {
    const root = document.documentElement;
    return (
      !homeLanding.hidden &&
      !homeLanding.classList.contains("hidden") &&
      root.dataset.boot !== "app" &&
      root.dataset.route !== "app"
    );
  };

  const applyParallaxFrame = (): void => {
    rafId = 0;
    if (!isHomeActive()) {
      return;
    }
    const vh = window.innerHeight || 1;
    const isCompactViewport = window.innerWidth <= 900;
    const isReduced = Boolean(reducedMotionQuery?.matches);

    // Batch all geometry reads before style writes to prevent layout thrashing.
    const pendingWrites: Array<[HTMLElement, number]> = [];
    for (const el of parallaxNodes) {
      const kind = el.dataset.parallax;
      const rect = el.getBoundingClientRect();
      if (rect.bottom < -vh * 0.5 || rect.top > vh * 1.5) {
        continue;
      }
      const rawOffset = Math.max(
        -1,
        Math.min(1, (rect.top + rect.height * 0.5 - vh * 0.5) / vh),
      );

      if (kind === "copy") {
        const speed = isCompactViewport ? 0 : isReduced ? 18 : 34;
        const shift = Math.round(rawOffset * speed);
        pendingWrites.push([el, shift]);
        continue;
      }

      const isHero = kind === "hero";
      const shiftAmp = isHero
        ? isCompactViewport
          ? 18
          : isReduced
            ? 24
            : 44
        : isCompactViewport
          ? 20
          : isReduced
            ? 28
            : 52;

      const shift = Math.round(rawOffset * -shiftAmp);
      pendingWrites.push([el, shift]);
    }

    for (const [el, shift] of pendingWrites) {
      el.style.setProperty("--scroll-y", `${shift}px`);
    }
  };

  const scheduleFrame = (): void => {
    if (!isHomeActive() || rafId !== 0) {
      return;
    }
    rafId = window.requestAnimationFrame(applyParallaxFrame);
  };

  const syncListeners = (): void => {
    if (isHomeActive()) {
      if (!listenersAttached) {
        window.addEventListener("scroll", scheduleFrame, { passive: true });
        document.addEventListener("scroll", scheduleFrame, { passive: true });
        window.addEventListener("resize", scheduleFrame, { passive: true });
        listenersAttached = true;
      }
      scheduleFrame();
    } else {
      if (listenersAttached) {
        window.removeEventListener("scroll", scheduleFrame);
        document.removeEventListener("scroll", scheduleFrame);
        window.removeEventListener("resize", scheduleFrame);
        listenersAttached = false;
      }
      if (rafId !== 0) {
        window.cancelAnimationFrame(rafId);
        rafId = 0;
      }
    }
  };

  syncListeners();

  if (typeof MutationObserver === "function") {
    const observer = new MutationObserver(syncListeners);
    observer.observe(homeLanding, {
      attributes: true,
      attributeFilter: ["hidden", "class"],
    });
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-boot", "data-route"],
    });
  }
}

function isUnactivatedHomeImageSrc(src: string | null): boolean {
  return !src || src.startsWith("data:image/svg+xml");
}

type HomeShotImageState = "loading" | "loaded" | "fallback";

function setHomeShotImageState(
  img: HTMLImageElement,
  state: HomeShotImageState,
): void {
  const fade = img.closest(".home-shot-fade");
  if (fade) {
    fade.setAttribute("data-img-state", state);
  }
}

function decodeAndRevealHomeImage(img: HTMLImageElement): void {
  const decodeP =
    typeof img.decode === "function"
      ? img.decode().catch(() => {})
      : Promise.resolve();
  void Promise.race([
    decodeP,
    new Promise<void>((resolve) => {
      window.setTimeout(resolve, 400);
    }),
  ]).then(() => {
    setHomeShotImageState(img, "loaded");
  });
}

/**
 * Resolves as soon as the image's network download finishes (`load` or `error`/timeout),
 * while running `img.decode()` + smooth fade-in asynchronously so the next pipelined
 * image never waits on CPU image decoding before starting its network transfer.
 */
function awaitHomeImageNetworkReady(
  img: HTMLImageElement,
  timeoutMs = 8000,
): Promise<void> {
  const isAlreadyLoaded =
    img.complete &&
    img.naturalWidth > 0 &&
    !isUnactivatedHomeImageSrc(img.getAttribute("src"));

  if (isAlreadyLoaded) {
    decodeAndRevealHomeImage(img);
    return Promise.resolve();
  }

  setHomeShotImageState(img, "loading");

  return new Promise<void>((resolve) => {
    let settled = false;
    const finish = (mode: "decode" | "loaded" | "fallback") => {
      if (settled) {
        return;
      }
      settled = true;
      window.clearTimeout(timer);
      img.removeEventListener("load", onLoad);
      img.removeEventListener("error", onError);
      if (mode === "decode") {
        decodeAndRevealHomeImage(img);
      } else {
        setHomeShotImageState(img, mode);
      }
      resolve();
    };

    const onLoad = () => {
      if (isUnactivatedHomeImageSrc(img.getAttribute("src"))) {
        return;
      }
      finish("decode");
    };

    const onError = () => {
      if (isUnactivatedHomeImageSrc(img.getAttribute("src"))) {
        return;
      }
      const recovered = fallbackPictureAvifToWebp(img, {
        allowEmptyCurrentSrc: true,
      });
      if (!recovered) {
        finish("fallback");
      }
    };

    const timer = window.setTimeout(() => finish("loaded"), timeoutMs);
    img.addEventListener("load", onLoad);
    img.addEventListener("error", onError);

    if (
      img.complete &&
      img.naturalWidth === 0 &&
      !isUnactivatedHomeImageSrc(img.getAttribute("src"))
    ) {
      onError();
    }
  });
}

function activateDeferredHomePicture(
  picture: HTMLPictureElement,
  img: HTMLImageElement,
  priority: "high" | "low",
): void {
  // Set loading & fetchpriority BEFORE restoring src/srcset so Chromium
  // dispatches the initial request with the requested priority.
  img.loading = "eager";
  img.setAttribute("fetchpriority", priority);
  const source = picture.querySelector<HTMLSourceElement>(
    'source[type="image/avif"]',
  );
  if (source) {
    const deferredAvif = source.getAttribute("data-deferred-srcset");
    if (deferredAvif) {
      source.setAttribute("srcset", deferredAvif);
      source.removeAttribute("data-deferred-srcset");
    }
  }
  const deferredWebpSrcset = img.getAttribute("data-deferred-srcset");
  if (deferredWebpSrcset) {
    img.setAttribute("srcset", deferredWebpSrcset);
    img.removeAttribute("data-deferred-srcset");
  }
  const deferredWebpSrc = img.getAttribute("data-deferred-src");
  if (deferredWebpSrc) {
    img.setAttribute("src", deferredWebpSrc);
    img.removeAttribute("data-deferred-src");
  }
  picture.removeAttribute("data-deferred-picture");
}

/**
 * Coordinates Home page screenshot loading pre-emptively in reading order:
 * 1. Hero screenshot (`#home-hero-img`) finishes first with 100% bandwidth.
 * 2. Chapters 01..07 preload via a 2-deep priority pipeline (`High` front slot +
 *    `Low` lookahead slot) without waiting for scroll and without ever cancelling
 *    an in-flight download, hiding per-image network RTT so there is no idle
 *    "Pending" gap between chapters.
 * 3. Jumping down the page promotes visible chapters into the next freed slot at
 *    `fetchpriority="high"` and continues forward from the user's current anchor,
 *    wrapping back so every chapter finishes into cache.
 * 4. Resolves `homeImagesReadyPromise` once all Home screenshots finish downloading
 *    so background WASM/`cards-index.bin.zst` preloading never slows down Home.
 */
function initHomePictureFallbacks(): void {
  const homeLanding = document.getElementById("home-landing");
  if (!homeLanding) {
    homeImagesReadyPromise = Promise.resolve();
    return;
  }

  const nav = navigator as Navigator & { connection?: HomeNetworkHint };
  const skipOffscreenPrefetch = isHomeSaveDataEnabled(nav.connection);

  const isHomeActive = (): boolean => {
    if (inflightMountPromise !== null && !loaderDismissedToHome) {
      return false;
    }
    const root = document.documentElement;
    if (root.dataset.route === "app" || root.dataset.boot === "app") {
      return false;
    }
    return !homeLanding.hidden;
  };

  // Attach fallback recovery for any picture img (including already-active images)
  const pictureImages =
    homeLanding.querySelectorAll<HTMLImageElement>("picture img");
  for (const img of pictureImages) {
    img.addEventListener("error", () => {
      if (isUnactivatedHomeImageSrc(img.getAttribute("src"))) {
        return;
      }
      const recovered = fallbackPictureAvifToWebp(img, {
        allowEmptyCurrentSrc: true,
      });
      if (!recovered) {
        setHomeShotImageState(img, "fallback");
      }
    });
    if (img.complete && img.naturalWidth === 0) {
      if (!isUnactivatedHomeImageSrc(img.getAttribute("src"))) {
        const canRecoverEagerly = img.loading !== "lazy";
        const recovered = fallbackPictureAvifToWebp(img, {
          allowEmptyCurrentSrc: canRecoverEagerly,
        });
        if (
          !recovered &&
          (canRecoverEagerly || img.dataset.webpFallbackTried === "true")
        ) {
          setHomeShotImageState(img, "fallback");
        }
      }
    }
  }

  const heroImg = document.getElementById(
    "home-hero-img",
  ) as HTMLImageElement | null;
  const chapterPictures = Array.from(
    homeLanding.querySelectorAll<HTMLPictureElement>(".home-chapter picture"),
  );

  const loadedIndices = new Set<number>();
  const startedIndices = new Set<number>();
  const inFlightIndices = new Set<number>();
  const visibleIndices = new Set<number>();
  let heroSettled = !heroImg;
  let anchorIndex = 0;
  let imagesReadyResolved = false;
  let resolveImagesReady: () => void = () => {};

  homeImagesReadyPromise = new Promise<void>((resolve) => {
    resolveImagesReady = () => {
      if (!imagesReadyResolved) {
        imagesReadyResolved = true;
        resolve();
      }
    };
  });

  if (chapterPictures.length === 0 && heroSettled) {
    resolveImagesReady();
  }

  if (typeof IntersectionObserver !== "undefined") {
    const chapterObserver = new IntersectionObserver(
      (entries) => {
        let sawVisible = false;
        let topmostVisible: number | null = null;
        for (const entry of entries) {
          const idxStr = entry.target.getAttribute("data-home-chapter-idx");
          const idx = idxStr ? Number(idxStr) : -1;
          if (idx < 0) continue;
          if (entry.isIntersecting) {
            visibleIndices.add(idx);
            sawVisible = true;
          } else {
            visibleIndices.delete(idx);
          }
        }
        for (const idx of visibleIndices) {
          if (topmostVisible === null || idx < topmostVisible) {
            topmostVisible = idx;
          }
        }
        if (topmostVisible !== null) {
          anchorIndex = topmostVisible;
        }
        if (sawVisible) {
          pumpSequentialChapters();
        }
      },
      { rootMargin: "240px 0px" },
    );

    chapterPictures.forEach((pic, idx) => {
      const target = pic.closest(".home-shot-fade") ?? pic;
      target.setAttribute("data-home-chapter-idx", String(idx));
      chapterObserver.observe(target);
    });
  }

  const maxPipelineConcurrency = skipOffscreenPrefetch
    ? 1
    : HOME_CHAPTER_PIPELINE_CONCURRENCY;

  const pumpSequentialChapters = (): void => {
    if (!heroSettled || !isHomeActive()) {
      return;
    }

    while (isHomeActive() && inFlightIndices.size < maxPipelineConcurrency) {
      const nextIdx = pickNextHomeChapterIndex(
        chapterPictures.length,
        startedIndices,
        visibleIndices,
        skipOffscreenPrefetch,
        anchorIndex,
      );
      if (nextIdx === null) {
        if (
          inFlightIndices.size === 0 &&
          (skipOffscreenPrefetch ||
            loadedIndices.size >= chapterPictures.length)
        ) {
          resolveImagesReady();
        }
        break;
      }

      startedIndices.add(nextIdx);
      const pic = chapterPictures[nextIdx];
      const img = pic.querySelector<HTMLImageElement>("img");
      if (!img) {
        loadedIndices.add(nextIdx);
        if (loadedIndices.size >= chapterPictures.length) {
          resolveImagesReady();
        }
        continue;
      }

      const isFrontOrVisible =
        inFlightIndices.size === 0 || visibleIndices.has(nextIdx);
      inFlightIndices.add(nextIdx);

      if (pic.getAttribute("data-deferred-picture") === "true") {
        activateDeferredHomePicture(
          pic,
          img,
          isFrontOrVisible ? "high" : "low",
        );
      }

      if (chapterPictures.length > 0 && visibleIndices.size === 0) {
        anchorIndex = (nextIdx + 1) % chapterPictures.length;
      }

      // Never cancel an in-flight download on scroll — let it finish into cache cleanly.
      void awaitHomeImageNetworkReady(img, 8000).then(() => {
        inFlightIndices.delete(nextIdx);
        loadedIndices.add(nextIdx);
        if (
          loadedIndices.size >= chapterPictures.length &&
          inFlightIndices.size === 0
        ) {
          resolveImagesReady();
        }
        pumpSequentialChapters();
      });
    }
  };

  wakeHomeSequentialImagePump = pumpSequentialChapters;

  const onHeroSettled = (): void => {
    heroSettled = true;
    if (skipOffscreenPrefetch || chapterPictures.length === 0) {
      resolveImagesReady();
    }
    pumpSequentialChapters();
  };

  if (typeof MutationObserver !== "undefined") {
    const routeObserver = new MutationObserver(() => {
      if (isHomeActive()) {
        if (heroImg && !heroSettled) {
          void awaitHomeImageNetworkReady(heroImg, 8000).then(onHeroSettled);
        } else {
          pumpSequentialChapters();
        }
      }
    });
    routeObserver.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-boot", "data-route"],
    });
  }

  if (isHomeActive()) {
    if (heroImg) {
      void awaitHomeImageNetworkReady(heroImg, 8000).then(onHeroSettled);
    } else {
      onHeroSettled();
    }
  }
}

function wireLoaderControls(): void {
  const { root, retryBtn, homeLink } = getLoaderElements();
  if (retryBtn) {
    retryBtn.addEventListener("click", () => {
      void recoverFromStaleServiceWorker({ force: true }).then(
        (recovering) => {
          if (!recovering) {
            void mountAppWithPreloadedIndex({ forceRefresh: true });
          }
        },
      );
    });
  }
  if (homeLink) {
    homeLink.addEventListener("click", (event) => {
      if (!shouldInterceptLinkClick(event)) {
        return;
      }
      event.preventDefault();
      dismissLoaderToHome();
    });
  }
  if (root) {
    root.addEventListener("click", (event) => {
      if (
        shouldDismissLoaderOnBackdropClick(
          event.target === root,
          root.dataset.state,
        )
      ) {
        dismissLoaderToHome();
      }
    });
  }
}

function bootstrapApp(): void {
  try {
    stripBootReloadParam();
    installWaitingServiceWorkerAdoptionListeners();
    window.__YGO_PWA__ = initPwaExperience();
    placePwaExperienceInTopbar();
    installPwaTopbarPlacementObserver();
    void registerServiceWorkerEarly().then(() => {
      scheduleWaitingServiceWorkerAdoption();
      if (document.getElementById("home-landing")) {
        queueHomeThemeAssetWarm();
      }
    });
    void scheduleBootcampAssetWarmup();
    scheduleBootcampRuntimeDependencyWarm();
    wireLoaderControls();
    wireBootTopbarAndHomeLinks();
    if (document.documentElement.dataset.homeTheme) {
      ensureHomeThemeApplied();
    }
    initHomePictureFallbacks();
    initHomeThemeAssetWarmup();
    void ensureHomeThemeOfflineCacheFallback();
    initHomeScrollReveals();
    initHomeScrollParallax();

    window.__YGO_BOOT__ = {
      isHomePath,
      isMounted: () => appMounted,
      isPreloadReady,
      startBackgroundPreload,
      mountAppWithPreloadedIndex,
      navigateFromStaticHome,
      dismissLoaderToHome,
    };

    const initialBrowseQuery = resolveInitialBrowseQuery(
      window.location.pathname,
      window.location.search,
    );
    let bootMode = resolveBootMode(window.location.pathname, window.location.search);
    if (window.location.pathname === "/browse") {
      window.history.replaceState(
        null,
        "",
        buildBrowseSearchUrl(initialBrowseQuery ?? ""),
      );
      pendingOpenBrowseQuery = initialBrowseQuery ?? "";
      bootMode = "app";
    } else if (bootMode === "app" && initialBrowseQuery !== null) {
      pendingOpenBrowseQuery = initialBrowseQuery;
    }
    const hasStaticHomeLanding = Boolean(
      document.getElementById("home-landing"),
    );

    if (bootMode === "home" && hasStaticHomeLanding) {
      setStaticHomeElementsVisible(true);
      setLoaderVisualState("hidden");
      clearAdoptedUpdateRelease();
      schedulePostLoadBackgroundPreload();
      return;
    }

    setStaticHomeElementsVisible(false);
    void mountAppWithPreloadedIndex();
  } catch (err: unknown) {
    console.error("[YGOCardCompiler] Bootstrap failed:", err);
    setLoaderVisualState("error", BOOT_ERROR_USER_MESSAGE);
  }
}

bootstrapApp();
