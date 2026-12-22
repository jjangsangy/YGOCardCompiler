import { SW_MESSAGE_TYPES, type SwUpdateState } from "./sw/protocol";
import {
  computeQuotaSnapshot,
  readStorageEstimate,
  requestPersistentStorage,
  readPersistentStorageState,
  SPECULATIVE_WARM_HEADROOM_BYTES,
  STORAGE_PRESSURE_EVENT,
  type NetworkConnectionHintLike,
  type StorageManagerLike,
} from "./sw/storage-governance";
import {
  activateWaitingServiceWorker,
  getServiceWorkerUpdateState,
  subscribeServiceWorkerUpdateState,
} from "./sw-client";

export type PwaConnectionStatus = "online" | "offline";

export interface PwaUxState {
  navigatorOnline: boolean;
  swReportedOnline: boolean | null;
  connection: PwaConnectionStatus;
  installable: boolean;
  installed: boolean;
  updateReady: boolean;
  updateReleaseId: string | null;
  dataUpdateAvailable: boolean;
  storagePressure: boolean;
  persistentStorage: boolean | null;
}

export function resolveConnectionStatus(options: {
  navigatorOnline?: boolean;
  swReportedOnline?: boolean | null;
}): PwaConnectionStatus {
  if (options.navigatorOnline === false) {
    return "offline";
  }
  // The page's live navigator.onLine === true is authoritative over a stale
  // worker broadcast. Both contexts observe the same browser connectivity flag,
  // so an earlier SW_CONNECTION_STATUS offline message can be left over after
  // the browser reconnects (for example when the worker's online event raced
  // with registration). Fall back to the SW report only when the page cannot
  // confirm it is online (navigator state unknown).
  if (options.navigatorOnline !== true && options.swReportedOnline === false) {
    return "offline";
  }
  return "online";
}

export function createInitialPwaUxState(options?: {
  navigatorOnline?: boolean;
  persistentStorage?: boolean | null;
}): PwaUxState {
  const navigatorOnline = options?.navigatorOnline !== false;
  return {
    navigatorOnline,
    swReportedOnline: null,
    connection: resolveConnectionStatus({
      navigatorOnline,
      swReportedOnline: null,
    }),
    installable: false,
    installed: false,
    updateReady: false,
    updateReleaseId: null,
    dataUpdateAvailable: false,
    storagePressure: false,
    persistentStorage: options?.persistentStorage ?? null,
  };
}

export type PwaUxAction =
  | { type: "navigator-online"; online: boolean }
  | { type: "sw-message"; message: unknown }
  | { type: "sw-update-state"; state: SwUpdateState }
  | { type: "install-available" }
  | { type: "install-dismissed" }
  | { type: "app-installed" }
  | { type: "data-update-dismissed" }
  | { type: "storage-pressure"; pressure: boolean }
  | { type: "persistent-storage"; persisted: boolean | null };

interface ParsedSwMessage {
  type: string;
  payload: Record<string, unknown>;
}

export function parseServiceWorkerMessage(
  message: unknown,
): ParsedSwMessage | null {
  if (!message || typeof message !== "object") {
    return null;
  }
  const record = message as {
    type?: unknown;
    payload?: unknown;
    data?: unknown;
  };
  const directType = typeof record.type === "string" ? record.type : null;
  if (directType) {
    const payload =
      record.payload && typeof record.payload === "object"
        ? (record.payload as Record<string, unknown>)
        : {};
    return { type: directType, payload };
  }
  if (record.data && typeof record.data === "object") {
    return parseServiceWorkerMessage(record.data);
  }
  return null;
}

function withConnection(
  state: PwaUxState,
  next: Partial<PwaUxState>,
): PwaUxState {
  const merged = { ...state, ...next };
  return {
    ...merged,
    connection: resolveConnectionStatus({
      navigatorOnline: merged.navigatorOnline,
      swReportedOnline: merged.swReportedOnline,
    }),
  };
}

export function reducePwaUxState(
  state: PwaUxState,
  action: PwaUxAction,
): PwaUxState {
  switch (action.type) {
    case "navigator-online":
      return withConnection(state, {
        navigatorOnline: action.online,
        // A page online event supersedes any stale offline latch from the worker.
        swReportedOnline:
          action.online && state.swReportedOnline === false
            ? null
            : state.swReportedOnline,
      });
    case "sw-message": {
      const parsed = parseServiceWorkerMessage(action.message);
      if (!parsed) {
        return state;
      }
      if (parsed.type === SW_MESSAGE_TYPES.SW_CONNECTION_STATUS) {
        const online = parsed.payload.online !== false;
        if (!online && state.navigatorOnline) {
          // Never latch Offline from a stale worker report while the page itself
          // reports online; drop the stale offline latch instead.
          return withConnection(state, { swReportedOnline: null });
        }
        return withConnection(state, { swReportedOnline: online });
      }
      if (parsed.type === SW_MESSAGE_TYPES.SW_DATA_UPDATED) {
        if (parsed.payload.compatible === false) {
          return state;
        }
        return { ...state, dataUpdateAvailable: true };
      }
      if (parsed.type === SW_MESSAGE_TYPES.SW_STORAGE_PRESSURE) {
        // A stale "storage full" message from an old/restarted worker must never
        // raise the notice on its own. Only an explicit clear is reduced here;
        // pressure=true is confirmed against the live browser estimate first.
        return parsed.payload.pressure === false
          ? { ...state, storagePressure: false }
          : state;
      }
      return state;
    }
    case "sw-update-state": {
      const updateReady = Boolean(
        action.state.waiting || action.state.updateAvailable,
      );
      return {
        ...state,
        updateReady,
        updateReleaseId: updateReady
          ? action.state.waitingReleaseId ?? state.updateReleaseId
          : null,
      };
    }
    case "install-available":
      return { ...state, installable: true, installed: false };
    case "install-dismissed":
      return { ...state, installable: false };
    case "app-installed":
      return { ...state, installed: true, installable: false };
    case "data-update-dismissed":
      return { ...state, dataUpdateAvailable: false };
    case "storage-pressure":
      return { ...state, storagePressure: action.pressure };
    case "persistent-storage":
      return { ...state, persistentStorage: action.persisted };
    default:
      return state;
  }
}

export interface PwaElementLike {
  hidden?: boolean;
  textContent?: string | null;
  dataset?: Record<string, string | undefined>;
  setAttribute?(name: string, value: string): void;
  removeAttribute?(name: string): void;
  addEventListener?(type: string, listener: (event: unknown) => void): void;
  removeEventListener?(type: string, listener: (event: unknown) => void): void;
  closest?(selector: string): PwaElementLike | null;
  appendChild?(child: PwaElementLike): void;
  classList?: { contains?(name: string): boolean };
}

export interface PwaDocumentLike {
  documentElement?: { dataset?: Record<string, string | undefined> };
  getElementById?(id: string): PwaElementLike | null;
  querySelector?(selector: string): PwaElementLike | null;
  addEventListener?(
    type: string,
    listener: (event: unknown) => void,
    capture?: boolean,
  ): void;
  removeEventListener?(
    type: string,
    listener: (event: unknown) => void,
    capture?: boolean,
  ): void;
}

export interface PwaWindowLike {
  addEventListener?(
    type: string,
    listener: (event: unknown) => void,
    options?: unknown,
  ): void;
  removeEventListener?(
    type: string,
    listener: (event: unknown) => void,
    options?: unknown,
  ): void;
  location?: { reload(): void };
}

export interface PwaServiceWorkerContainerLike {
  controller?: unknown;
  addEventListener?(type: string, listener: (event: unknown) => void): void;
  removeEventListener?(type: string, listener: (event: unknown) => void): void;
}

export interface PwaNavigatorLike {
  onLine?: boolean;
  storage?: StorageManagerLike;
  connection?: NetworkConnectionHintLike;
  serviceWorker?: PwaServiceWorkerContainerLike;
}

export interface PwaInstallPromptEventLike {
  prompt?: () => Promise<void>;
  userChoice?: Promise<{ outcome?: string; platform?: string }>;
  preventDefault?: () => void;
}

export interface PwaExperienceOptions {
  win?: PwaWindowLike | null;
  doc?: PwaDocumentLike | null;
  nav?: PwaNavigatorLike | null;
  storageManager?: StorageManagerLike | null;
  activateWaiting?: () => Promise<boolean>;
  subscribeUpdateState?: (
    listener: (state: SwUpdateState) => void,
  ) => () => void;
  getUpdateState?: () => Promise<SwUpdateState>;
  requestPersist?: () => Promise<boolean>;
  reload?: () => void;
  pressureRecheckIntervalMs?: number;
}

export interface PwaExperienceController {
  getState(): PwaUxState;
  dispatch(action: PwaUxAction): void;
  applyServiceWorkerUpdateState(state: SwUpdateState): void;
  handleServiceWorkerMessage(message: unknown): void;
  dispose(): void;
}

function defaultWindow(): PwaWindowLike | null {
  return typeof window !== "undefined"
    ? (window as unknown as PwaWindowLike)
    : null;
}

function defaultDocument(): PwaDocumentLike | null {
  return typeof document !== "undefined"
    ? (document as unknown as PwaDocumentLike)
    : null;
}

function defaultNavigator(): PwaNavigatorLike | null {
  return typeof navigator !== "undefined"
    ? (navigator as unknown as PwaNavigatorLike)
    : null;
}

// Retains the single PWA experience element across shell transitions so it can
// be re-parented even if the static boot topbar is removed before the app
// topbar (or a re-rendered Dioxus topbar slot) mounts.
let retainedPwaExperienceElement: PwaElementLike | null = null;

/**
 * Moves the single PWA status/install/update experience into the active topbar
 * slot (static Home shell before mount, Dioxus AppShell after mount) so it never
 * floats over app content. If the element was temporarily detached during a
 * shell swap, the retained reference is re-attached to the new slot.
 */
export function placePwaExperienceInTopbar(
  doc: PwaDocumentLike | null = defaultDocument(),
): boolean {
  const experience =
    doc?.getElementById?.("pwa-experience") ?? retainedPwaExperienceElement;
  if (!experience) {
    return false;
  }
  retainedPwaExperienceElement = experience;
  const querySelector = doc?.querySelector?.bind(doc);
  if (typeof querySelector !== "function") {
    return false;
  }
  const appSlot = querySelector('[data-pwa-topbar-slot="app"]');
  const bootSlot = querySelector('[data-pwa-topbar-slot="boot"]');
  const slot = appSlot ?? bootSlot;
  if (!slot || typeof slot.appendChild !== "function") {
    return false;
  }
  try {
    slot.appendChild(experience);
    return true;
  } catch {
    return false;
  }
}

export function createPwaExperience(
  options: PwaExperienceOptions = {},
): PwaExperienceController {
  const win = options.win !== undefined ? options.win : defaultWindow();
  const doc = options.doc !== undefined ? options.doc : defaultDocument();
  const nav = options.nav !== undefined ? options.nav : defaultNavigator();
  const storageManager =
    options.storageManager !== undefined
      ? options.storageManager
      : nav?.storage ?? null;
  const activateWaiting = options.activateWaiting ?? activateWaitingServiceWorker;
  const subscribeUpdateState =
    options.subscribeUpdateState ?? subscribeServiceWorkerUpdateState;
  const getUpdateState = options.getUpdateState ?? getServiceWorkerUpdateState;
  const requestPersist =
    options.requestPersist ??
    (() => requestPersistentStorage(storageManager));
  const reload =
    options.reload ??
    (() => {
      win?.location?.reload?.();
    });

  let state = createInitialPwaUxState({
    navigatorOnline: nav?.onLine !== false,
  });
  let deferredInstallPrompt: PwaInstallPromptEventLike | null = null;
  let disposed = false;
  let updateActivationInFlight = false;
  let storagePressureProbeSeq = 0;
  let storagePressureRecheckTimer: ReturnType<typeof setTimeout> | null = null;
  const pressureRecheckIntervalMs = Math.max(
    0,
    options.pressureRecheckIntervalMs ?? 4000,
  );
  const cleanups: Array<() => void> = [];

  retainedPwaExperienceElement =
    doc?.getElementById?.("pwa-experience") ?? retainedPwaExperienceElement;

  const elements = {
    status: doc?.getElementById?.("pwa-status") ?? null,
    statusText: doc?.getElementById?.("pwa-status-text") ?? null,
    installBtn: doc?.getElementById?.("pwa-install-btn") ?? null,
    updateBtn: doc?.getElementById?.("pwa-update-btn") ?? null,
    dataUpdateBtn: doc?.getElementById?.("pwa-data-update-btn") ?? null,
    storageNotice: doc?.getElementById?.("pwa-storage-notice") ?? null,
  };

  const syncDom = (next: PwaUxState): void => {
    if (elements.status) {
      if (elements.status.dataset) {
        elements.status.dataset.connection = next.connection;
      }
      elements.status.setAttribute?.("data-connection", next.connection);
      elements.status.setAttribute?.(
        "aria-label",
        next.connection === "offline" ? "Offline" : "Online",
      );
      elements.status.setAttribute?.(
        "title",
        next.connection === "offline" ? "You are offline" : "You are online",
      );
    }
    if (elements.statusText) {
      elements.statusText.textContent =
        next.connection === "offline" ? "Offline" : "Online";
    }
    if (doc?.documentElement?.dataset) {
      doc.documentElement.dataset.connection = next.connection;
    }
    if (elements.installBtn) {
      elements.installBtn.hidden = !(next.installable && !next.installed);
    }
    if (elements.updateBtn) {
      const visible = next.updateReady;
      elements.updateBtn.hidden = !visible;
      if (visible && next.updateReleaseId && elements.updateBtn.dataset) {
        elements.updateBtn.dataset.releaseId = next.updateReleaseId;
      }
    }
    if (elements.dataUpdateBtn) {
      elements.dataUpdateBtn.hidden = !next.dataUpdateAvailable;
    }
    if (elements.storageNotice) {
      elements.storageNotice.hidden = !next.storagePressure;
    }
  };

  const dispatch = (action: PwaUxAction): void => {
    if (disposed) {
      return;
    }
    state = reducePwaUxState(state, action);
    syncDom(state);
  };
  syncDom(state);

  const listen = (
    target:
      | PwaWindowLike
      | PwaDocumentLike
      | PwaServiceWorkerContainerLike
      | null
      | undefined,
    type: string,
    listener: (event: unknown) => void,
    optionsValue?: unknown,
  ): void => {
    if (!target) {
      return;
    }
    const add = target.addEventListener as
      | ((
          eventType: string,
          handler: (event: unknown) => void,
          options?: unknown,
        ) => void)
      | undefined;
    if (typeof add !== "function") {
      return;
    }
    add.call(target, type, listener, optionsValue);
    cleanups.push(() => {
      const remove = target.removeEventListener as
        | ((
            eventType: string,
            handler: (event: unknown) => void,
            options?: unknown,
          ) => void)
        | undefined;
      remove?.call(target, type, listener, optionsValue);
    });
  };

  const reprobeStoragePressure = (): void => {
    if (disposed) return;
    const visibility = (doc as { visibilityState?: string } | null)
      ?.visibilityState;
    if (visibility === "hidden") return;
    probeStoragePressureFromEstimate();
  };
  listen(win, "online", () => {
    dispatch({ type: "navigator-online", online: true });
    reprobeStoragePressure();
  });
  listen(win, "offline", () => {
    dispatch({ type: "navigator-online", online: false });
  });
  listen(win, "focus", reprobeStoragePressure);
  listen(doc, "visibilitychange", reprobeStoragePressure);
  // Capture the deferred prompt without calling preventDefault(): suppressing
  // the browser's install banner without prompting is a Chromium install error,
  // and the custom topbar Install control remains available on its own.
  listen(win, "beforeinstallprompt", (event) => {
    const promptEvent = event as PwaInstallPromptEventLike;
    deferredInstallPrompt = promptEvent;
    dispatch({ type: "install-available" });
  });
  listen(win, "appinstalled", () => {
    deferredInstallPrompt = null;
    dispatch({ type: "app-installed" });
  });
  // Pressure notifications from the client quota helpers are advisory: a
  // pressure=true claim is only surfaced after the browser's live storage
  // estimate confirms low remaining quota, and is always cleared immediately.
  const clearStoragePressureRecheck = (): void => {
    if (storagePressureRecheckTimer !== null) {
      clearTimeout(storagePressureRecheckTimer);
      storagePressureRecheckTimer = null;
    }
  };
  const applyStoragePressureState = (pressure: boolean): void => {
    dispatch({ type: "storage-pressure", pressure });
    if (!pressure) {
      clearStoragePressureRecheck();
      return;
    }
    if (
      disposed ||
      storagePressureRecheckTimer !== null ||
      pressureRecheckIntervalMs <= 0 ||
      !storageManager?.estimate
    ) {
      return;
    }
    const timer = setTimeout(() => {
      storagePressureRecheckTimer = null;
      if (disposed || !state.storagePressure) return;
      probeStoragePressureFromEstimate();
    }, pressureRecheckIntervalMs);
    (timer as { unref?: () => void }).unref?.();
    storagePressureRecheckTimer = timer;
  };
  const confirmStoragePressure = (pressure: boolean): void => {
    if (!pressure) {
      storagePressureProbeSeq += 1;
      applyStoragePressureState(false);
      return;
    }
    if (!storageManager?.estimate) {
      storagePressureProbeSeq += 1;
      applyStoragePressureState(false);
      return;
    }
    const seq = ++storagePressureProbeSeq;
    void readStorageEstimate(storageManager)
      .then((estimate) => {
        if (disposed || seq !== storagePressureProbeSeq) return;
        if (!estimate) {
          applyStoragePressureState(false);
          return;
        }
        const snapshot = computeQuotaSnapshot(estimate, {
          requiredBytes: SPECULATIVE_WARM_HEADROOM_BYTES,
        });
        applyStoragePressureState(snapshot.pressure);
      })
      .catch(() => {
        if (!disposed && seq === storagePressureProbeSeq) {
          applyStoragePressureState(false);
        }
      });
  };

  listen(win, STORAGE_PRESSURE_EVENT, (event) => {
    const detail = (
      event as { detail?: { pressure?: unknown } } | null
    )?.detail;
    confirmStoragePressure(detail?.pressure !== false);
  });

  const preventDefault = (event: unknown): void => {
    const candidate = event as { preventDefault?: () => void } | null;
    if (candidate && typeof candidate.preventDefault === "function") {
      candidate.preventDefault();
    }
  };

  const onInstallClick = (event: unknown): void => {
    preventDefault(event);
    const promptEvent = deferredInstallPrompt;
    if (!promptEvent) {
      return;
    }
    deferredInstallPrompt = null;
    void (async () => {
      try {
        await promptEvent.prompt?.();
        const choice = await promptEvent.userChoice;
        dispatch({ type: "install-dismissed" });
        if (choice?.outcome === "accepted") {
          const persisted = await requestPersist().catch(() => false);
          dispatch({ type: "persistent-storage", persisted });
        }
      } catch {
        dispatch({ type: "install-dismissed" });
      }
    })();
  };
  elements.installBtn?.addEventListener?.("click", onInstallClick);

  const onUpdateClick = (event: unknown): void => {
    preventDefault(event);
    if (updateActivationInFlight) {
      return;
    }
    updateActivationInFlight = true;
    void Promise.resolve(activateWaiting())
      .catch(() => false)
      .finally(() => {
        updateActivationInFlight = false;
      });
  };
  elements.updateBtn?.addEventListener?.("click", onUpdateClick);

  const onDataUpdateClick = (event: unknown): void => {
    preventDefault(event);
    dispatch({ type: "data-update-dismissed" });
    reload();
  };
  elements.dataUpdateBtn?.addEventListener?.("click", onDataUpdateClick);

  const handleServiceWorkerMessage = (message: unknown): void => {
    const parsed = parseServiceWorkerMessage(message);
    if (parsed?.type === SW_MESSAGE_TYPES.SW_STORAGE_PRESSURE) {
      // A real "storage full" state must always be confirmed by the browser's
      // actual storage estimate. Stale pressure messages from an old worker or
      // non-quota heuristics must never keep a false notice visible on a healthy
      // origin, and an unavailable estimate must not claim pressure.
      confirmStoragePressure(parsed.payload.pressure !== false);
      return;
    }
    dispatch({ type: "sw-message", message });
  };
  listen(
    nav?.serviceWorker,
    "message",
    (event) => {
      const data = (event as { data?: unknown } | null)?.data;
      handleServiceWorkerMessage(data);
    },
  );
  listen(nav?.serviceWorker, "controllerchange", () => {
    probeStoragePressureFromEstimate();
  });

  function probeStoragePressureFromEstimate(): void {
    if (!storageManager?.estimate) return;
    const seq = ++storagePressureProbeSeq;
    void readStorageEstimate(storageManager)
      .then((estimate) => {
        if (disposed || seq !== storagePressureProbeSeq) return;
        if (!estimate) {
          applyStoragePressureState(false);
          return;
        }
        const snapshot = computeQuotaSnapshot(estimate, {
          requiredBytes: SPECULATIVE_WARM_HEADROOM_BYTES,
        });
        applyStoragePressureState(snapshot.pressure);
      })
      .catch(() => {
        if (!disposed && seq === storagePressureProbeSeq) {
          applyStoragePressureState(false);
        }
      });
  }
  probeStoragePressureFromEstimate();

  const applyServiceWorkerUpdateState = (updateState: SwUpdateState): void => {
    dispatch({ type: "sw-update-state", state: updateState });
  };
  const unsubscribe = subscribeUpdateState((updateState) => {
    applyServiceWorkerUpdateState(updateState);
  });
  if (typeof unsubscribe === "function") {
    cleanups.push(unsubscribe);
  }
  void Promise.resolve(getUpdateState())
    .then((updateState) => {
      if (updateState) {
        applyServiceWorkerUpdateState(updateState);
      }
    })
    .catch(() => {});

  void readPersistentStorageState(storageManager)
    .then((persisted) => {
      if (persisted !== null) {
        dispatch({ type: "persistent-storage", persisted });
      }
    })
    .catch(() => {});

  const onDocumentError = (event: unknown): void => {
    const target = (event as { target?: PwaElementLike | null } | null)?.target;
    if (!target) {
      return;
    }
    if (target.classList?.contains?.("bootcamp-chain-art-img")) {
      const link = target.closest?.(".bootcamp-chain-art-link");
      link?.setAttribute?.("data-art-img-error", "true");
    }
  };
  listen(doc, "error", onDocumentError, true);

  return {
    getState: () => state,
    dispatch,
    applyServiceWorkerUpdateState,
    handleServiceWorkerMessage,
    dispose: () => {
      if (disposed) {
        return;
      }
      disposed = true;
      clearStoragePressureRecheck();
      elements.installBtn?.removeEventListener?.(
        "click",
        onInstallClick,
      );
      elements.updateBtn?.removeEventListener?.("click", onUpdateClick);
      elements.dataUpdateBtn?.removeEventListener?.(
        "click",
        onDataUpdateClick,
      );
      for (const cleanup of cleanups.splice(0)) {
        try {
          cleanup();
        } catch {
          // Cleanup failures must not prevent remaining listener removal.
        }
      }
    },
  };
}

let defaultPwaExperience: PwaExperienceController | null = null;

export function initPwaExperience(
  options?: PwaExperienceOptions,
): PwaExperienceController {
  if (!defaultPwaExperience) {
    defaultPwaExperience = createPwaExperience(options);
  }
  return defaultPwaExperience;
}

export function disposePwaExperience(): void {
  defaultPwaExperience?.dispose();
  defaultPwaExperience = null;
}
