import {
  applyHomeThemeToDocument,
  findHomeThemeBySlug,
  HOME_THEME_STORAGE_KEY,
  HOME_THEMES,
  pickRandomHomeTheme,
} from "./home-themes";
import {
  buildBrowseSearchUrl,
  extractInternalSpaHref,
  fallbackPictureAvifToWebp,
  isHomePath,
  resolveBootMode,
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

export interface BootController {
  isHomePath: typeof isHomePath;
  isMounted: () => boolean;
  isPreloadReady: () => boolean;
  startBackgroundPreload: (
    priority?: FetchPriority,
    forceRefresh?: boolean,
  ) => void;
  mountAppWithPreloadedIndex: (options?: MountOptions) => Promise<void>;
  navigateFromStaticHome: (href: string) => void;
  dismissLoaderToHome: () => void;
}

declare global {
  interface Window {
    __YGO_BOOT__?: BootController;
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
let artSwScheduled = false;
let pendingOpenShortcutsOnMount = false;
let cancelDeferredPreload: (() => void) | null = null;
let loaderDismissedToHome = false;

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
    if (els.errorMsg && errorMessage) {
      els.errorMsg.textContent = errorMessage;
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

/**
 * Starts downloading and pre-compiling the app module, `cards-index.bin` (IDB first),
 * and `popularity.bin` in the background without blocking main-thread TBT.
 */
export function startBackgroundPreload(
  priority: FetchPriority = "high",
  forceRefresh = false,
): void {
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
          progress.source === "idb-hit"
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

  if (!popularityTelemetryPromise) {
    // Popularity rankings are optional browse-sort metadata; keep at low priority
    // so they never contend with critical WASM or cards-index.bin boot fetches.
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

function scheduleArtServiceWorkerOnce(storageCache: StorageCacheModule): void {
  if (artSwScheduled) {
    return;
  }
  artSwScheduled = true;
  storageCache.scheduleIdleTask(() => {
    void storageCache.ensureArtServiceWorkerReady();
  }, 1500);
}

/**
 * On static HTML-first Home (`/`), waits until BOTH `window` `"load"` and the
 * initial paint + a short post-load breathing window have finished before
 * launching low-priority background downloads, so LCP/FCP never contend with
 * WASM or `cards-index.bin` on constrained mobile pipes. Any early user
 * interaction immediately wakes background preloading.
 */
function schedulePostLoadBackgroundPreload(delayMs = 1100): void {
  if (cancelDeferredPreload) {
    cancelDeferredPreload();
    cancelDeferredPreload = null;
  }

  let fired = false;
  let delayTimer: number | null = null;
  let raf1: number | null = null;
  let raf2: number | null = null;

  const cleanup = () => {
    window.removeEventListener("load", onWindowLoad);
    window.removeEventListener("pointerdown", triggerNow);
    window.removeEventListener("keydown", triggerNow);
    document.removeEventListener("focusin", triggerNow);
    if (delayTimer !== null) {
      window.clearTimeout(delayTimer);
      delayTimer = null;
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

  const triggerNow = () => {
    if (fired) {
      return;
    }
    fired = true;
    cleanup();
    startBackgroundPreload("low", false);
  };

  const scheduleAfterPaint = () => {
    if (fired) {
      return;
    }
    raf1 = window.requestAnimationFrame(() => {
      raf1 = null;
      raf2 = window.requestAnimationFrame(() => {
        raf2 = null;
        delayTimer = window.setTimeout(triggerNow, delayMs);
      });
    });
  };

  const onWindowLoad = () => {
    window.removeEventListener("load", onWindowLoad);
    scheduleAfterPaint();
  };

  cancelDeferredPreload = cleanup;

  window.addEventListener("pointerdown", triggerNow, {
    passive: true,
    once: true,
  });
  window.addEventListener("keydown", triggerNow, {
    passive: true,
    once: true,
  });
  document.addEventListener("focusin", triggerNow, {
    passive: true,
    once: true,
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
    }

    if (pendingOpenShortcutsOnMount && !loaderDismissedToHome) {
      pendingOpenShortcutsOnMount = false;
      storageCache.setPendingOpenShortcutsModal(true);
    }

    try {
      mount_dioxus_app(indexRes.bytes, resolvedPopularityBytes ?? undefined);
    } catch (decodeErr) {
      if (indexRes.source === "idb-hit" && !forceRefresh) {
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
    document.documentElement.dataset.appMounted = "true";
    const bootTopbar = document.getElementById("boot-topbar");
    if (bootTopbar) {
      bootTopbar.hidden = true;
      bootTopbar.remove();
    }
    const mountedOnHome = isHomePath(window.location.pathname);
    document.documentElement.dataset.route = mountedOnHome ? "home" : "app";
    document.documentElement.dataset.boot = mountedOnHome ? "home" : "app";
    const homeLanding = document.getElementById("home-landing");
    if (homeLanding) {
      homeLanding.hidden = !mountedOnHome;
    }
    setLoaderVisualState("hidden");
    if (window.location.pathname === "/browse") {
      storageCache.focusExplorerSearchInput();
    }
    if (pendingOpenShortcutsOnMount && !wasDismissedToHome) {
      pendingOpenShortcutsOnMount = false;
      const openBtn = document.getElementById("open-shortcuts-btn");
      if (openBtn instanceof HTMLElement) {
        openBtn.click();
      }
    }
    scheduleArtServiceWorkerOnce(storageCache);
  };

  const promise = runMount()
    .catch((err: unknown) => {
      const msg =
        err instanceof Error && err.message
          ? err.message
          : "Please check your connection and try again.";
      console.error("[YGOCardCompiler] Boot failed:", err);
      if (loaderDismissedToHome && isHomePath(window.location.pathname)) {
        loaderDismissedToHome = false;
        return;
      }
      setLoaderVisualState("error", msg);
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
  loaderDismissedToHome = true;

  // Blur before returning to Home so focus cannot bounce onto
  // `#boot-search-input` and immediately reopen `/browse`.
  if (document.activeElement instanceof HTMLElement) {
    document.activeElement.blur();
  }

  setLoaderVisualState("hidden");
  setStaticHomeElementsVisible(true);
}

export function navigateFromStaticHome(href: string): void {
  if (appMounted) {
    if (!resolvedStorageCache?.navigateSpaRoute(href)) {
      window.location.assign(href);
    }
    return;
  }

  const parsed = new URL(href, window.location.origin);
  if (isHomePath(parsed.pathname)) {
    if (window.location.pathname !== "/" || window.location.search) {
      window.history.pushState(null, "", "/");
    }
    pendingOpenShortcutsOnMount = false;
    loaderDismissedToHome = Boolean(inflightMountPromise);
    setStaticHomeElementsVisible(true);
    setLoaderVisualState("hidden");
    window.scrollTo(0, 0);
    return;
  }

  const cameFromStaticHome = document.documentElement.dataset.boot === "home";
  const nextHref = `${parsed.pathname}${parsed.search}`;
  window.history.pushState(null, "", nextHref);
  if (!cameFromStaticHome) {
    setStaticHomeElementsVisible(false);
  }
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
    if (
      !appMounted &&
      inflightMountPromise &&
      window.location.pathname === "/browse"
    ) {
      return;
    }
    const targetUrl = buildBrowseSearchUrl(searchInput?.value ?? "");
    navigateFromStaticHome(targetUrl);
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
    const mode = resolveBootMode(window.location.pathname);
    if (mode === "home") {
      dismissLoaderToHome({ fromPopstate: true });
    } else {
      setStaticHomeElementsVisible(false);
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

function initHomePictureFallbacks(): void {
  const homeLanding = document.getElementById("home-landing");
  if (!homeLanding) {
    return;
  }

  const pictureImages =
    homeLanding.querySelectorAll<HTMLImageElement>("picture img");
  for (const img of pictureImages) {
    img.addEventListener("error", () => {
      fallbackPictureAvifToWebp(img, { allowEmptyCurrentSrc: true });
    });

    // If an eager above-the-fold AVIF request already failed before this
    // deferred module executed, immediately fall back to its WebP <img> src.
    if (img.complete && img.naturalWidth === 0) {
      fallbackPictureAvifToWebp(img, {
        allowEmptyCurrentSrc: img.loading !== "lazy",
      });
    }
  }
}

function wireLoaderControls(): void {
  const { root, retryBtn, homeLink } = getLoaderElements();
  if (retryBtn) {
    retryBtn.addEventListener("click", () => {
      void mountAppWithPreloadedIndex({ forceRefresh: true });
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
    wireLoaderControls();
    wireBootTopbarAndHomeLinks();
    if (document.documentElement.dataset.homeTheme) {
      ensureHomeThemeApplied();
    }
    initHomePictureFallbacks();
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

    const bootMode = resolveBootMode(window.location.pathname);
    const hasStaticHomeLanding = Boolean(
      document.getElementById("home-landing"),
    );

    if (bootMode === "home" && hasStaticHomeLanding) {
      setStaticHomeElementsVisible(true);
      setLoaderVisualState("hidden");
      schedulePostLoadBackgroundPreload();
      return;
    }

    setStaticHomeElementsVisible(false);
    void mountAppWithPreloadedIndex();
  } catch (err: unknown) {
    const msg =
      err instanceof Error && err.message
        ? err.message
        : "Failed to initialize application.";
    console.error("[YGOCardCompiler] Bootstrap failed:", err);
    setLoaderVisualState("error", msg);
  }
}

bootstrapApp();
