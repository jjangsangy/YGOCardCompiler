import {
  PWA_DATA_INDEX_ZST_URL,
  PWA_DATA_POPULARITY_URL,
  PWA_DATA_SCHEMA_VERSION,
  PWA_INDEX_SNAPSHOT_VERSION,
  PWA_RELEASE_MARKER_NAME,
  PWA_RELEASE_META_CACHE_NAME,
  PWA_RELEASE_SCHEMA_VERSION,
  PWA_SW_PROTOCOL_META_KEY,
  PWA_SW_PROTOCOL_VERSION,
  PWA_SW_SCOPE,
  PWA_SW_URL,
  PWA_WASM_ASSET_CACHE_NAME,
  SW_MESSAGE_TYPES,
  type SwArtTelemetry,
  type SwArtworkWarmResult,
  type SwBootcampWarmResult,
  type SwCachedDataStatus,
  type SwDataRevalidationRequest,
  type SwDataRevalidationResult,
  type SwHomeAssetWarmResult,
  type SwReleaseInfo,
  type SwRuntimeDataWarmResult,
  type SwUpdateState,
} from "./sw/protocol";
import {
  computeQuotaSnapshot,
  reportClientStoragePressureSnapshot,
  shouldAllowSpeculativeWarm,
} from "./sw/storage-governance";

export type {
  SwArtTelemetry,
  SwArtworkWarmResult,
  SwBootcampWarmResult,
  SwCachedDataStatus,
  SwDataRevalidationRequest,
  SwDataRevalidationResult,
  SwHomeAssetWarmResult,
  SwReleaseInfo,
  SwRuntimeDataWarmResult,
  SwUpdateState,
};
export { PWA_SW_SCOPE, PWA_SW_URL, PWA_WASM_ASSET_CACHE_NAME, SW_MESSAGE_TYPES };

export interface SwWorkerLike {
  state?: string;
  postMessage(message: unknown, transfer?: Transferable[]): void;
  addEventListener?(
    type: string,
    listener: () => void,
    options?: AddEventListenerOptions,
  ): void;
  removeEventListener?(type: string, listener: () => void): void;
}

export interface SwRegistrationLike {
  installing: SwWorkerLike | null;
  waiting: SwWorkerLike | null;
  active: SwWorkerLike | null;
  update?: () => Promise<unknown>;
  unregister?: () => Promise<boolean>;
  addEventListener?(type: "updatefound", listener: () => void): void;
}

export interface SwContainerLike {
  controller: SwWorkerLike | null;
  ready: Promise<SwRegistrationLike>;
  register(
    url: string,
    options?: RegistrationOptions,
  ): Promise<SwRegistrationLike>;
  getRegistration?(
    scope?: string,
  ): Promise<SwRegistrationLike | undefined>;
  addEventListener?(
    type: string,
    listener: () => void,
    options?: AddEventListenerOptions,
  ): void;
  removeEventListener?(type: string, listener: () => void): void;
}

export interface SwProtocolMarkerCacheLike {
  match(key: string): Promise<Response | undefined>;
}

export interface SwProtocolMarkerCacheStorageLike {
  open(name: string): Promise<SwProtocolMarkerCacheLike>;
}

export interface ServiceWorkerClientDeps {
  container: SwContainerLike | null;
  isDev: boolean;
  reload: () => void;
  setTimeoutFn?: typeof setTimeout;
  clearTimeoutFn?: typeof clearTimeout;
  nowFn?: () => number;
  dispatchUpdateAvailable?: (state: SwUpdateState) => void;
  cacheStorage?: SwProtocolMarkerCacheStorageLike | null;
}

export interface ActivateWaitingOptions {
  reload?: boolean;
  timeoutMs?: number;
}

export interface WarmHashedRuntimeAssetCacheLike {
  match(input: string): Promise<Response | undefined>;
  keys?(): Promise<unknown[]>;
  matchAll?(input?: unknown): Promise<unknown[]>;
  entries?(): Promise<unknown[]> | unknown[];
}

export interface WarmHashedRuntimeAssetStorageLike {
  open(name: string): Promise<WarmHashedRuntimeAssetCacheLike>;
}

export interface WarmHashedRuntimeAssetDeps {
  container?: SwContainerLike | null;
  cacheStorage?: WarmHashedRuntimeAssetStorageLike | null;
  fetchFn?: typeof fetch;
  online?: boolean;
  connection?: BootcampWarmConnectionHint | null;
  estimate?: BootcampWarmStorageEstimate | null;
  storageManager?: BootcampWarmStorageManagerLike | null;
  estimatedBytes?: number;
}

export interface BootCacheStorageLike {
  keys(): Promise<string[]>;
  delete(cacheName: string): Promise<boolean>;
}

export interface ResetStaleBootCachesDeps {
  cacheStorage?: BootCacheStorageLike | null;
  container?: SwContainerLike | null;
}

export interface ResetStaleBootCachesResult {
  deletedCaches: string[];
  unregistered: boolean;
}

export const BOOT_RECOVERY_STORAGE_KEY = "ygo:pwa-boot-recovery";

/**
 * Boot recovery must retain valid cached shell/WASM/static/data bytes and the
 * Service Worker registration across transient module-read/network failures
 * (obsolete opaque YGOPro artwork cleanup is owned by SW activation, never by
 * boot recovery). Recovery reloads a fresh shell/module boot with
 * cache-busting; entries may only be replaced/deleted when proven stale or
 * superseded by a newer release/revision/schema after fresh assets validate.
 * This helper therefore preserves all caches and registration and reports no
 * deletions.
 */
export async function resetStaleBootCaches(
  _deps: ResetStaleBootCachesDeps = {},
): Promise<ResetStaleBootCachesResult> {
  return { deletedCaches: [], unregistered: false };
}

const QUERY_TIMEOUT_MS = 800;
const ACTIVE_RELEASE_RETRY_BACKOFF_MS = 250;
const REVALIDATE_TIMEOUT_MS = 5000;
const RUNTIME_DATA_WARM_TIMEOUT_MS = 30000;
const BOOTCAMP_WARM_TIMEOUT_MS = 30000;
const ARTWORK_WARM_TIMEOUT_MS = 10000;
const READY_TIMEOUT_MS = 1200;
const CONTROLLER_CHANGE_TIMEOUT_MS = 350;
const ACTIVATE_TIMEOUT_MS = 4000;

function emptyUpdateState(supported: boolean): SwUpdateState {
  return {
    supported,
    registered: false,
    hasController: false,
    updateAvailable: false,
    waiting: false,
    installing: false,
    waitingReleaseId: null,
    activeReleaseId: null,
    waitingReleaseSchemaVersion: null,
    activeReleaseSchemaVersion: null,
  };
}

export class ServiceWorkerClient {
  private readonly deps: ServiceWorkerClientDeps;
  private registration: SwRegistrationLike | null = null;
  private registrationPromise: Promise<SwRegistrationLike | null> | null = null;
  private readyPromise: Promise<boolean> | null = null;
  private activationPromise: Promise<boolean> | null = null;
  private trackedWorkers = new WeakSet<object>();
  private protocolMarkerPromise: Promise<boolean | null> | null = null;
  private activeReleaseQueries = new WeakMap<
    object,
    Promise<SwReleaseInfo | null>
  >();
  private activeReleaseRetryAfter = new WeakMap<object, number>();
  private containerListenerAttached = false;
  private stateListeners = new Set<(state: SwUpdateState) => void>();
  private lastUpdateState: SwUpdateState;
  private lastNotifiedWaitingKey: string | null = null;

  constructor(deps: ServiceWorkerClientDeps) {
    this.deps = deps;
    this.lastUpdateState = emptyUpdateState(Boolean(deps.container));
  }

  get container(): SwContainerLike | null {
    return this.deps.container;
  }

  isSupported(): boolean {
    return Boolean(this.deps.container);
  }

  private get setTimeoutFn(): typeof setTimeout {
    const fn = this.deps.setTimeoutFn ?? setTimeout;
    return fn.bind(globalThis) as typeof setTimeout;
  }

  private get clearTimeoutFn(): typeof clearTimeout {
    const fn = this.deps.clearTimeoutFn ?? clearTimeout;
    return fn.bind(globalThis) as typeof clearTimeout;
  }

  private withTimeout<T>(
    promise: Promise<T>,
    timeoutMs: number,
  ): Promise<T | null> {
    return new Promise((resolve) => {
      let settled = false;
      const finish = (value: T | null) => {
        if (settled) {
          return;
        }
        settled = true;
        this.clearTimeoutFn(timer);
        resolve(value);
      };
      const timer = this.setTimeoutFn(() => finish(null), timeoutMs);
      promise.then(
        (value) => finish(value),
        () => finish(null),
      );
    });
  }

  private attachContainerListeners(): void {
    if (this.containerListenerAttached || !this.deps.container) {
      return;
    }
    this.containerListenerAttached = true;
    this.deps.container.addEventListener?.("controllerchange", () => {
      void this.refreshUpdateState();
    });
  }

  private watchWorker(worker: SwWorkerLike): void {
    if (this.trackedWorkers.has(worker)) {
      return;
    }
    this.trackedWorkers.add(worker);
    worker.addEventListener?.("statechange", () => {
      if (
        worker.state === "installed" ||
        worker === this.registration?.waiting
      ) {
        // Protocol detection is marker-gated: refreshUpdateState itself never
        // opens a MessageChannel port to an outgoing legacy active worker, so
        // this event refresh cannot defer waiting-worker activation.
        void this.refreshUpdateState();
      }
    });
  }

  private trackRegistration(registration: SwRegistrationLike): void {
    this.registration = registration;
    this.attachContainerListeners();
    registration.addEventListener?.("updatefound", () => {
      const installing = registration.installing;
      if (installing) {
        this.watchWorker(installing);
      }
      // Never transfer a MessageChannel port to the outgoing active worker
      // here: a pre-protocol legacy worker keeps that port open, and Chromium
      // defers activating the waiting takeover worker even after skipWaiting().
      // Protocol detection relies on the persisted marker instead.
    });
    if (registration.installing) {
      this.watchWorker(registration.installing);
    }
    if (registration.waiting) {
      this.watchWorker(registration.waiting);
      void this.refreshUpdateState();
    }
  }

  private async registerNow(): Promise<SwRegistrationLike | null> {
    const container = this.deps.container;
    if (!container || this.deps.isDev) {
      return null;
    }
    let existing: SwRegistrationLike | undefined;
    try {
      existing = await container.getRegistration?.(PWA_SW_SCOPE);
    } catch {
      existing = undefined;
    }
    const registration = await container.register(PWA_SW_URL, {
      scope: PWA_SW_SCOPE,
      updateViaCache: "none",
    });
    const resolved = existing ?? registration;
    this.trackRegistration(resolved);
    if (resolved !== registration) {
      this.trackRegistration(registration);
    }
    return registration;
  }

  /**
   * Registers `/sw.js` at scope `/` once. In development builds this resolves
   * to `null` so the dev server's self-unregistering stub is never used.
   */
  registerEarly(): Promise<SwRegistrationLike | null> {
    if (!this.isSupported() || this.deps.isDev) {
      return Promise.resolve(null);
    }
    if (!this.registrationPromise) {
      this.registrationPromise = this.registerNow().catch(() => {
        this.registrationPromise = null;
        return null;
      });
    }
    return this.registrationPromise;
  }

  async getRegistration(): Promise<SwRegistrationLike | null> {
    if (this.registration) {
      return this.registration;
    }
    if (!this.isSupported() || this.deps.isDev) {
      return null;
    }
    try {
      const existing = await this.deps.container?.getRegistration?.(
        PWA_SW_SCOPE,
      );
      if (existing) {
        this.trackRegistration(existing);
        return existing;
      }
    } catch {
      // Ignore lookup errors.
    }
    return null;
  }

  /**
   * Ensures the service worker is registered and controlling, bounded so
   * startup/warmup paths never block indefinitely.
   */
  ensureReady(): Promise<boolean> {
    if (!this.isSupported() || this.deps.isDev) {
      return Promise.resolve(false);
    }
    if (!this.readyPromise) {
      const attempt = (async () => {
        await this.registerEarly();
        const container = this.deps.container;
        if (!container) {
          return false;
        }
        await this.withTimeout(container.ready, READY_TIMEOUT_MS);
        if (!container.controller) {
          await new Promise<void>((resolve) => {
            let settled = false;
            const finish = () => {
              if (settled) {
                return;
              }
              settled = true;
              this.clearTimeoutFn(timer);
              container.removeEventListener?.("controllerchange", finish);
              resolve();
            };
            const timer = this.setTimeoutFn(
              finish,
              CONTROLLER_CHANGE_TIMEOUT_MS,
            );
            container.addEventListener?.("controllerchange", finish, {
              once: true,
            });
          });
        }
        return Boolean(container.controller);
      })()
        .catch(() => false)
        .then((ready) => {
          if (!ready && this.readyPromise === attempt) {
            this.readyPromise = null;
          }
          return ready;
        });
      this.readyPromise = attempt;
    }
    return this.readyPromise;
  }

  private queryWorker<T>(
    worker: SwWorkerLike | null | undefined,
    messageType: string,
    timeoutMs: number = QUERY_TIMEOUT_MS,
    payload?: Record<string, unknown>,
  ): Promise<T | null> {
    if (!worker || typeof MessageChannel === "undefined") {
      return Promise.resolve(null);
    }
    return new Promise((resolve) => {
      let settled = false;
      const channel = new MessageChannel();
      const finish = (value: T | null) => {
        if (settled) {
          return;
        }
        settled = true;
        this.clearTimeoutFn(timer);
        try {
          channel.port1.close?.();
        } catch {
          // Closing an already-closed port must not break queries.
        }
        resolve(value);
      };
      const timer = this.setTimeoutFn(() => finish(null), timeoutMs);
      channel.port1.onmessage = (event) => finish(event.data as T);
      try {
        worker.postMessage({ ...(payload ?? {}), type: messageType }, [
          channel.port2,
        ]);
      } catch {
        finish(null);
      }
    });
  }

  private get now(): number {
    return (this.deps.nowFn ?? Date.now)();
  }

  /**
   * Reads the protocol marker modern workers persist in `ygo-pwa-meta-v1` on
   * activation. `true` means the currently active worker speaks the current
   * MessageChannel protocol; `false` means it is a pre-protocol legacy worker
   * that must never receive transferred ports (open ports defer activation of
   * a waiting takeover worker); `null` means Cache Storage is unavailable, in
   * which case probing is left to existing behavior.
   */
  private resolveActiveWorkerProtocolMarker(): Promise<boolean | null> {
    if (!this.protocolMarkerPromise) {
      this.protocolMarkerPromise = (async () => {
        const storage =
          this.deps.cacheStorage !== undefined
            ? this.deps.cacheStorage
            : typeof caches !== "undefined"
              ? (caches as unknown as SwProtocolMarkerCacheStorageLike)
              : null;
        if (!storage) {
          return null;
        }
        try {
          const cache = await storage.open(PWA_RELEASE_META_CACHE_NAME);
          const response = await cache.match(PWA_SW_PROTOCOL_META_KEY);
          if (!response?.ok) {
            return false;
          }
          const data = (await response.json().catch(() => null)) as {
            swProtocolVersion?: unknown;
          } | null;
          return data?.swProtocolVersion === PWA_SW_PROTOCOL_VERSION;
        } catch {
          return null;
        }
      })();
    }
    return this.protocolMarkerPromise;
  }

  /**
   * Queries the active worker's release info while deduplicating concurrent
   * probes. Only a successful response is cached permanently; a timed-out or
   * unanswered probe (null) is evicted after a short backoff so a worker that
   * became responsive is re-probed instead of staying classified as legacy for
   * the rest of the page session.
   */
  private async queryActiveRelease(
    worker: SwWorkerLike | null | undefined,
    allowNewProbe = true,
  ): Promise<SwReleaseInfo | null> {
    if (!worker) {
      return null;
    }
    const cached = this.activeReleaseQueries.get(worker);
    if (cached) {
      return cached;
    }
    if (!allowNewProbe) {
      return null;
    }
    if ((await this.resolveActiveWorkerProtocolMarker()) === false) {
      return null;
    }
    const cachedAfterMarker = this.activeReleaseQueries.get(worker);
    if (cachedAfterMarker) {
      return cachedAfterMarker;
    }
    const retryAfter = this.activeReleaseRetryAfter.get(worker);
    if (retryAfter !== undefined && this.now < retryAfter) {
      return null;
    }
    const pending = this.queryWorker<SwReleaseInfo>(
      worker,
      SW_MESSAGE_TYPES.GET_RELEASE_INFO,
    ).then((info) => {
      if (info) {
        this.activeReleaseRetryAfter.delete(worker);
        return info;
      }
      this.activeReleaseQueries.delete(worker);
      this.activeReleaseRetryAfter.set(
        worker,
        this.now + ACTIVE_RELEASE_RETRY_BACKOFF_MS,
      );
      return info;
    });
    this.activeReleaseQueries.set(worker, pending);
    return pending;
  }

  private async getQueryableActiveWorker(): Promise<SwWorkerLike | null> {
    const worker = await this.getActiveWorker();
    if (!worker) {
      return null;
    }
    if ((await this.resolveActiveWorkerProtocolMarker()) === false) {
      return null;
    }
    return worker;
  }

  private async getActiveWorker(): Promise<SwWorkerLike | null> {
    const container = this.deps.container;
    if (!container) {
      return null;
    }
    if (container.controller) {
      return container.controller;
    }
    // Do not gate data/release queries on `container.ready`: during first-visit
    // install/activation that promise can stay pending and must not delay the
    // critical index fetch. Queries simply degrade until a worker is active.
    const registration = this.registration ?? (await this.getRegistration());
    return registration?.active ?? null;
  }

  async getTelemetry(): Promise<SwArtTelemetry | null> {
    const worker = await this.getQueryableActiveWorker();
    if (!worker) {
      return null;
    }
    const telemetry = await this.queryWorker<SwArtTelemetry>(
      worker,
      SW_MESSAGE_TYPES.GET_SW_TELEMETRY,
    );
    if (!telemetry) {
      return null;
    }
    if (
      telemetry.waitingRelease === null &&
      this.deps.container &&
      !this.deps.isDev
    ) {
      try {
        const updateState = await this.getUpdateState({
          allowActiveProbe: false,
        });
        return {
          ...telemetry,
          activeRelease:
            updateState.activeReleaseId ?? telemetry.activeRelease,
          waitingRelease: updateState.waitingReleaseId ?? null,
        };
      } catch {
        return telemetry;
      }
    }
    return telemetry;
  }

  async getReleaseInfo(): Promise<SwReleaseInfo | null> {
    const worker = await this.getQueryableActiveWorker();
    if (!worker) {
      return null;
    }
    return this.queryActiveRelease(worker);
  }

  async getCachedData(): Promise<SwCachedDataStatus | null> {
    const worker = await this.getQueryableActiveWorker();
    if (!worker) {
      return null;
    }
    return this.queryWorker<SwCachedDataStatus>(
      worker,
      SW_MESSAGE_TYPES.GET_CACHED_DATA,
    );
  }

  async revalidateData(
    options: SwDataRevalidationRequest = {},
  ): Promise<SwDataRevalidationResult | null> {
    const worker = await this.getQueryableActiveWorker();
    if (!worker) {
      return null;
    }
    return this.queryWorker<SwDataRevalidationResult>(
      worker,
      SW_MESSAGE_TYPES.REVALIDATE_DATA,
      REVALIDATE_TIMEOUT_MS,
      { ...options },
    );
  }

  async warmBootcamp(): Promise<SwBootcampWarmResult | null> {
    const worker = await this.getQueryableActiveWorker();
    if (!worker) {
      return null;
    }
    return this.queryWorker<SwBootcampWarmResult>(
      worker,
      SW_MESSAGE_TYPES.WARM_BOOTCAMP,
      BOOTCAMP_WARM_TIMEOUT_MS,
    );
  }

  async warmHomeAssets(
    urls: string[],
  ): Promise<SwHomeAssetWarmResult | null> {
    const worker = await this.getQueryableActiveWorker();
    if (!worker) {
      return null;
    }
    return this.queryWorker<SwHomeAssetWarmResult>(
      worker,
      SW_MESSAGE_TYPES.WARM_HOME_ASSETS,
      ARTWORK_WARM_TIMEOUT_MS,
      { urls },
    );
  }


  async warmRuntimeData(urls: string[]): Promise<SwRuntimeDataWarmResult | null> {
    const worker = await this.getQueryableActiveWorker();
    if (!worker) {
      return null;
    }
    return this.queryWorker<SwRuntimeDataWarmResult>(
      worker,
      SW_MESSAGE_TYPES.WARM_RUNTIME_DATA,
      RUNTIME_DATA_WARM_TIMEOUT_MS,
      { urls },
    );
  }

  async getUpdateState(
    options: { allowActiveProbe?: boolean } = {},
  ): Promise<SwUpdateState> {
    const container = this.deps.container;
    const supported = Boolean(container);
    if (!container || this.deps.isDev) {
      return emptyUpdateState(supported);
    }
    const allowActiveProbe = options.allowActiveProbe ?? true;
    const registration = await this.getRegistration();
    const waiting = registration?.waiting ?? null;
    const installing = registration?.installing ?? null;
    const active = registration?.active ?? null;
    const queryWorker = this.queryWorker.bind(this);
    const [activeInfo, controllerInfo] = await Promise.all([
      this.queryActiveRelease(active, allowActiveProbe),
      container.controller && container.controller !== active
        ? this.queryActiveRelease(container.controller, allowActiveProbe)
        : Promise.resolve(null),
    ]);
    const activeRelease = activeInfo ?? controllerInfo;
    // Only query the waiting worker once the active worker proves it speaks the
    // current SW protocol. During legacy takeover the active worker predates
    // the handshake and never answers; posting MessageChannel queries to the
    // installing/waiting takeover worker at that point keeps Chromium from
    // activating it even after skipWaiting() runs. Skipping the query lets the
    // new worker take over and reload the page automatically.
    const activeSupportsProtocol =
      !active && !container.controller
        ? true
        : activeRelease?.swProtocolVersion === PWA_SW_PROTOCOL_VERSION;
    const waitingInfo =
      waiting && activeSupportsProtocol
        ? await queryWorker<SwReleaseInfo>(
            waiting,
            SW_MESSAGE_TYPES.GET_RELEASE_INFO,
          )
        : null;
    return {
      supported,
      registered: Boolean(registration),
      hasController: Boolean(container.controller),
      updateAvailable: Boolean(waiting),
      waiting: Boolean(waiting),
      installing: Boolean(installing),
      waitingReleaseId: waitingInfo?.releaseId ?? null,
      activeReleaseId: activeRelease?.releaseId ?? null,
      waitingReleaseSchemaVersion:
        waitingInfo?.releaseSchemaVersion ?? null,
      activeReleaseSchemaVersion:
        activeRelease?.releaseSchemaVersion ?? null,
    };
  }

  private publishState(state: SwUpdateState): void {
    this.lastUpdateState = state;
    for (const listener of this.stateListeners) {
      try {
        listener(state);
      } catch {
        // Listener failures must not break service worker tracking.
      }
    }
    if (state.updateAvailable) {
      const key = `${state.waitingReleaseId ?? "waiting"}`;
      if (key !== this.lastNotifiedWaitingKey) {
        this.lastNotifiedWaitingKey = key;
        try {
          this.deps.dispatchUpdateAvailable?.(state);
        } catch {
          // Ignore custom-event dispatch failures.
        }
      }
    }
  }

  async refreshUpdateState(
    options: { allowActiveProbe?: boolean } = {},
  ): Promise<SwUpdateState> {
    const state = await this.getUpdateState(options);
    this.publishState(state);
    return state;
  }

  getLastUpdateState(): SwUpdateState {
    return this.lastUpdateState;
  }

  subscribeUpdateState(
    listener: (state: SwUpdateState) => void,
  ): () => void {
    this.stateListeners.add(listener);
    return () => {
      this.stateListeners.delete(listener);
    };
  }

  async checkForUpdate(): Promise<boolean> {
    const registration =
      (await this.getRegistration()) ?? (await this.registerEarly());
    if (registration) {
      try {
        await registration.update?.();
      } catch {
        // Offline update checks are harmless.
      }
    }
    const state = await this.refreshUpdateState();
    return state.updateAvailable;
  }

  /**
   * Explicit user/page-approved activation. Sends SKIP_WAITING to the waiting
   * worker and, by default, reloads the page after controllerchange so the old
   * page never mixes cached chunks or data with the new release.
   */
  async activateWaiting(
    options: ActivateWaitingOptions = {},
  ): Promise<boolean> {
    if (!this.activationPromise) {
      this.activationPromise = this.activateWaitingNow(options).finally(() => {
        this.activationPromise = null;
      });
    }
    return this.activationPromise;
  }

  private async activateWaitingNow(
    options: ActivateWaitingOptions = {},
  ): Promise<boolean> {
    const container = this.deps.container;
    if (!container || this.deps.isDev) {
      return false;
    }
    const registration =
      (await this.getRegistration()) ?? (await this.registerEarly());
    const waiting = registration?.waiting ?? null;
    if (!waiting) {
      return false;
    }
    const timeoutMs = options.timeoutMs ?? ACTIVATE_TIMEOUT_MS;
    const activated = await new Promise<boolean>((resolve) => {
      let settled = false;
      const finish = (value: boolean) => {
        if (settled) {
          return;
        }
        settled = true;
        this.clearTimeoutFn(timer);
        container.removeEventListener?.("controllerchange", onControllerChange);
        resolve(value);
      };
      const onControllerChange = () => finish(true);
      container.addEventListener?.(
        "controllerchange",
        onControllerChange,
        { once: true },
      );
      const timer = this.setTimeoutFn(() => finish(false), timeoutMs);
      try {
        waiting.postMessage({ type: SW_MESSAGE_TYPES.SKIP_WAITING });
      } catch {
        finish(false);
      }
    });
    if (!activated) {
      return false;
    }
    await this.refreshUpdateState();
    if (options.reload !== false) {
      this.deps.reload();
    }
    return true;
  }
}

function isDevEnvironment(): boolean {
  const env = (import.meta as ImportMeta & { env?: { DEV?: boolean } }).env;
  return env?.DEV === true;
}

function getDefaultContainer(): SwContainerLike | null {
  if (
    typeof navigator === "undefined" ||
    !("serviceWorker" in navigator)
  ) {
    return null;
  }
  return navigator.serviceWorker as unknown as SwContainerLike;
}

function createDefaultClient(): ServiceWorkerClient {
  return new ServiceWorkerClient({
    container: getDefaultContainer(),
    isDev: isDevEnvironment(),
    reload: () => {
      if (typeof window !== "undefined") {
        window.location.reload();
      }
    },
    dispatchUpdateAvailable: (state) => {
      if (
        typeof window !== "undefined" &&
        typeof CustomEvent === "function"
      ) {
        window.dispatchEvent(
          new CustomEvent("ygo:sw-update-available", { detail: state }),
        );
      }
    },
  });
}

let defaultClient: ServiceWorkerClient | null = null;

function getDefaultClient(): ServiceWorkerClient {
  if (!defaultClient) {
    defaultClient = createDefaultClient();
  }
  return defaultClient;
}

export function registerServiceWorkerEarly(): Promise<boolean> {
  return getDefaultClient()
    .registerEarly()
    .then((registration) => Boolean(registration))
    .catch(() => false);
}

/**
 * Kept as the existing lazy/background readiness API used by storage-cache
 * warming; registration itself now happens early in `bootstrapApp()`.
 */
export async function ensureArtServiceWorkerReady(): Promise<boolean> {
  return getDefaultClient().ensureReady();
}

export async function getSwArtTelemetry(): Promise<SwArtTelemetry | null> {
  return getDefaultClient().getTelemetry();
}

export async function getSwTelemetry(): Promise<SwArtTelemetry | null> {
  return getDefaultClient().getTelemetry();
}

export async function getSwReleaseInfo(): Promise<SwReleaseInfo | null> {
  return getDefaultClient().getReleaseInfo();
}

export async function getSwCachedData(): Promise<SwCachedDataStatus | null> {
  return getDefaultClient().getCachedData();
}

export function shouldPreloadPopularityFromCache(
  status: SwCachedDataStatus | null | undefined,
): boolean {
  return Boolean(status?.cachedUrls?.includes(PWA_DATA_POPULARITY_URL));
}

export async function revalidateSwData(
  options?: SwDataRevalidationRequest,
): Promise<SwDataRevalidationResult | null> {
  return getDefaultClient().revalidateData(options);
}

export function isSwReleaseSchemaCompatible(
  info: SwReleaseInfo | null | undefined,
  expectedIndexSnapshotVersion: number = PWA_INDEX_SNAPSHOT_VERSION,
): boolean {
  if (!info) {
    return false;
  }
  return (
    info.releaseSchemaVersion === PWA_RELEASE_SCHEMA_VERSION &&
    info.dataSchemaVersion === PWA_DATA_SCHEMA_VERSION &&
    info.indexSnapshotVersion === expectedIndexSnapshotVersion
  );
}

export function readPageReleaseId(
  doc: Document | null = typeof document !== "undefined" ? document : null,
): string | null {
  if (!doc) {
    return null;
  }
  const meta = doc.querySelector(
    `meta[name="${PWA_RELEASE_MARKER_NAME}"]`,
  );
  const content = meta?.getAttribute("content")?.trim() ?? "";
  return content || null;
}

export function isPageReleaseCompatible(
  pageReleaseId: string | null | undefined,
  info: SwReleaseInfo | null | undefined,
): boolean {
  if (!info) {
    return false;
  }
  if (!pageReleaseId) {
    return true;
  }
  return pageReleaseId === info.releaseId;
}

export async function getServiceWorkerUpdateState(): Promise<SwUpdateState> {
  return getDefaultClient().getUpdateState();
}

export function subscribeServiceWorkerUpdateState(
  listener: (state: SwUpdateState) => void,
): () => void {
  return getDefaultClient().subscribeUpdateState(listener);
}

export async function checkForServiceWorkerUpdate(): Promise<boolean> {
  return getDefaultClient().checkForUpdate();
}

export async function activateWaitingServiceWorker(
  options?: ActivateWaitingOptions,
): Promise<boolean> {
  return getDefaultClient().activateWaiting(options);
}

export interface RuntimeAssetWarmSchedulerOptions {
  warm: () => Promise<boolean>;
  ensureReady: () => Promise<boolean>;
  subscribeControllerChange?: (listener: () => void) => void;
  online?: boolean;
  connection?: BootcampWarmConnectionHint | null;
  estimate?: BootcampWarmStorageEstimate | null;
  storageManager?: BootcampWarmStorageManagerLike | null;
  estimatedBytes?: number;
  cacheStorage?: WarmHashedRuntimeAssetStorageLike | null;
}

/**
 * Schedules a one-shot runtime asset warm attempt, resetting the cached
 * promise when it fails so later triggers (such as `controllerchange`) can
 * retry once the Service Worker becomes controlling.
 */
export function createRuntimeAssetWarmScheduler(
  options: RuntimeAssetWarmSchedulerOptions,
): () => void {
  let warmPromise: Promise<boolean> | null = null;
  const schedule = (): void => {
    if (warmPromise) {
      return;
    }
    const attempt = (async () => {
      if (!(await runtimeAssetSpeculativeWarmAllowed(options))) {
        return false;
      }
      if (await options.warm()) {
        return true;
      }
      const ready = await options.ensureReady();
      if (!ready) {
        return false;
      }
      return await options.warm();
    })()
      .catch(() => false)
      .then((warmed) => {
        if (!warmed && warmPromise === attempt) {
          warmPromise = null;
        }
        return warmed;
      });
    warmPromise = attempt;
    void warmPromise;
  };
  options.subscribeControllerChange?.(() => {
    schedule();
  });
  return schedule;
}

function hashedWasmAssetKindForUrl(url: string): "wasm" | "zstd" | null {
  let pathname = url;
  try {
    pathname = new URL(url, "https://placeholder.invalid").pathname;
  } catch {
    // Keep the raw URL when it cannot be parsed.
  }
  const lower = pathname.toLowerCase();
  if (/\.wasm(?:-[^/]+)?\.zst$/.test(lower)) {
    return "zstd";
  }
  if (lower.endsWith(".wasm")) {
    return "wasm";
  }
  return null;
}

function normalizeMimeType(value: string | null | undefined): string {
  if (!value) {
    return "";
  }
  return value.split(";")[0].trim().toLowerCase();
}

function matchesHashedWasmMagic(
  kind: "wasm" | "zstd",
  bytes: Uint8Array | null,
): boolean {
  if (!bytes || bytes.length < 4) {
    return false;
  }
  if (kind === "zstd") {
    return (
      bytes[0] === 0x28 &&
      bytes[1] === 0xb5 &&
      bytes[2] === 0x2f &&
      bytes[3] === 0xfd
    );
  }
  return (
    bytes[0] === 0x00 &&
    bytes[1] === 0x61 &&
    bytes[2] === 0x73 &&
    bytes[3] === 0x6d
  );
}

async function readResponseLeadingBytes(
  response: Response,
  count: number,
): Promise<Uint8Array | null> {
  try {
    const cloned = response.clone();
    const body = cloned.body;
    if (!body || typeof body.getReader !== "function") {
      const buffer = await cloned.arrayBuffer();
      return new Uint8Array(buffer, 0, Math.min(count, buffer.byteLength));
    }
    const reader = body.getReader();
    const out = new Uint8Array(count);
    let offset = 0;
    try {
      while (offset < count) {
        const { value, done } = await reader.read();
        if (done) {
          break;
        }
        if (!value || value.byteLength === 0) {
          continue;
        }
        const take = Math.min(value.byteLength, count - offset);
        out.set(value.subarray(0, take), offset);
        offset += take;
      }
    } finally {
      try {
        // Do not await cancel(): on a cloned/teed Response the branch cancel
        // promise stays pending until the sibling stream closes, which would
        // block streaming/inspection of the live response indefinitely.
        void reader.cancel().catch(() => {});
      } catch {
        // Ignore stream cancellation errors.
      }
    }
    return out.subarray(0, offset);
  } catch {
    return null;
  }
}

async function isValidHashedWasmRuntimeAssetResponse(
  url: string,
  response: Response | undefined,
): Promise<boolean> {
  if (!response?.ok || response.status !== 200) {
    return false;
  }
  const kind = hashedWasmAssetKindForUrl(url);
  if (!kind) {
    return false;
  }
  const mime = normalizeMimeType(response.headers.get("content-type"));
  const allowedGenericMime = mime === "" || mime === "application/octet-stream";
  const allowedKindMime =
    kind === "zstd"
      ? mime === "application/zstd" || mime === "application/x-zstd"
      : mime === "application/wasm";
  if (!allowedGenericMime && !allowedKindMime) {
    return false;
  }
  const leading = await readResponseLeadingBytes(response, 4);
  return matchesHashedWasmMagic(kind, leading);
}

/**
 * Ensures the currently loaded hashed WASM asset is present in the SW runtime
 * byte cache. A cached shell must stay bootable after a newer deployment
 * removes its old hashed WASM filename; the page only reads cache metadata,
 * while the controlling Service Worker owns the actual cache write.
 */
export async function warmHashedRuntimeAsset(
  url: string,
  deps: WarmHashedRuntimeAssetDeps = {},
): Promise<boolean> {
  const container =
    deps.container !== undefined ? deps.container : getDefaultContainer();
  if (!container?.controller) {
    return false;
  }
  const cacheStorage =
    deps.cacheStorage !== undefined
      ? deps.cacheStorage
      : typeof caches !== "undefined"
        ? (caches as unknown as WarmHashedRuntimeAssetStorageLike)
        : null;
  if (cacheStorage) {
    try {
      const cache = await cacheStorage.open(PWA_WASM_ASSET_CACHE_NAME);
      const existing = await cache.match(url);
      if (
        existing &&
        (await isValidHashedWasmRuntimeAssetResponse(url, existing))
      ) {
        return true;
      }
    } catch {
      // Fall through to a network-backed warm fetch when cache metadata is unavailable.
    }
  }
  const fetchFn =
    deps.fetchFn ??
    (typeof fetch === "function" ? fetch.bind(globalThis) : undefined);
  if (!fetchFn) {
    return false;
  }
  if (!(await runtimeAssetSpeculativeWarmAllowed(deps))) {
    return false;
  }
  try {
    const response = await fetchFn(url, { cache: "force-cache" });
    if (!(await isValidHashedWasmRuntimeAssetResponse(url, response))) {
      return false;
    }
    await response.arrayBuffer();
    return true;
  } catch {
    return false;
  }
}

export interface BootcampWarmConnectionHint {
  saveData?: boolean;
  effectiveType?: string;
}

export interface BootcampWarmStorageEstimate {
  quota?: number;
  usage?: number;
}

export interface BootcampWarmStorageManagerLike {
  estimate?: () => Promise<BootcampWarmStorageEstimate | null>;
  persist?: () => Promise<boolean>;
}

export interface WarmBootcampOfflineAssetsDeps {
  client?: Pick<ServiceWorkerClient, "warmBootcamp"> | null;
  ensureReady?: () => Promise<boolean>;
  online?: boolean;
  connection?: BootcampWarmConnectionHint | null;
  estimate?: BootcampWarmStorageEstimate | null;
  storageManager?: BootcampWarmStorageManagerLike | null;
  estimatedBytes?: number;
  cacheStorage?: WarmHashedRuntimeAssetStorageLike | null;
}

export const BOOTCAMP_WARM_ESTIMATED_BYTES = 2 * 1024 * 1024;
export const HOME_WARM_ESTIMATED_BYTES = 2 * 1024 * 1024;

export function shouldWarmBootcampAssets(options: {
  online?: boolean;
  connection?: BootcampWarmConnectionHint | null;
  estimate?: BootcampWarmStorageEstimate | null;
  estimatedBytes?: number;
}): boolean {
  return shouldAllowSpeculativeWarm({
    online: options.online,
    connection: options.connection,
    estimate: options.estimate,
    estimatedBytes: options.estimatedBytes ?? BOOTCAMP_WARM_ESTIMATED_BYTES,
  });
}

export function shouldWarmHomeAssets(options: {
  online?: boolean;
  connection?: BootcampWarmConnectionHint | null;
  estimate?: BootcampWarmStorageEstimate | null;
  estimatedBytes?: number;
}): boolean {
  return shouldWarmBootcampAssets({
    ...options,
    estimatedBytes: options.estimatedBytes ?? HOME_WARM_ESTIMATED_BYTES,
  });
}

function reportEstimateStoragePressure(
  estimate: BootcampWarmStorageEstimate | null | undefined,
  options: { estimatedBytes?: number } = {},
): void {
  if (!estimate) {
    return;
  }
  reportClientStoragePressureSnapshot(
    computeQuotaSnapshot(estimate, {
      requiredBytes: options.estimatedBytes,
    }),
  );
}

interface SpeculativeWarmGateDeps {
  online?: boolean;
  connection?: BootcampWarmConnectionHint | null;
  estimate?: BootcampWarmStorageEstimate | null;
  storageManager?: BootcampWarmStorageManagerLike | null;
  cacheStorage?: WarmHashedRuntimeAssetStorageLike | null;
}

function resolveWarmOnline(deps: SpeculativeWarmGateDeps): boolean {
  if (deps.online !== undefined) {
    return deps.online;
  }
  return typeof navigator !== "undefined" ? navigator.onLine !== false : true;
}

function resolveWarmConnection(
  deps: SpeculativeWarmGateDeps,
): BootcampWarmConnectionHint | null {
  if (deps.connection !== undefined) {
    return deps.connection;
  }
  if (typeof navigator !== "undefined") {
    return (
      (navigator as Navigator & {
        connection?: BootcampWarmConnectionHint;
      }).connection ?? null
    );
  }
  return null;
}

async function resolveWarmEstimate(
  deps: SpeculativeWarmGateDeps,
): Promise<BootcampWarmStorageEstimate | null> {
  if (deps.estimate !== undefined) {
    return deps.estimate;
  }
  const storageManager =
    deps.storageManager !== undefined
      ? deps.storageManager
      : typeof navigator !== "undefined"
        ? ((navigator as Navigator & {
            storage?: BootcampWarmStorageManagerLike;
          }).storage ?? null)
        : null;
  if (!storageManager?.estimate) {
    return null;
  }
  try {
    return await storageManager.estimate();
  } catch {
    return null;
  }
}

async function runtimeAssetSpeculativeWarmAllowed(
  deps: SpeculativeWarmGateDeps & {
    estimatedBytes?: number;
  },
): Promise<boolean> {
  const online = resolveWarmOnline(deps);
  const connection = resolveWarmConnection(deps);
  if (
    !shouldAllowSpeculativeWarm({
      online,
      connection,
      estimate: null,
      estimatedBytes: deps.estimatedBytes,
    })
  ) {
    return false;
  }
  const estimate = await resolveWarmEstimate(deps);
  reportEstimateStoragePressure(estimate, {
    estimatedBytes: deps.estimatedBytes,
  });
  if (
    !shouldAllowSpeculativeWarm({
      online,
      connection,
      estimate,
      estimatedBytes: deps.estimatedBytes,
    })
  ) {
    return false;
  }
  return true;
}

export async function warmBootcampOfflineAssets(
  deps: WarmBootcampOfflineAssetsDeps = {},
): Promise<SwBootcampWarmResult | null> {
  const online = resolveWarmOnline(deps);
  const connection = resolveWarmConnection(deps);
  if (
    !shouldWarmBootcampAssets({
      online,
      connection,
      estimate: null,
      estimatedBytes: deps.estimatedBytes,
    })
  ) {
    return null;
  }
  const estimate = await resolveWarmEstimate(deps);
  reportEstimateStoragePressure(estimate, {
    estimatedBytes: deps.estimatedBytes ?? BOOTCAMP_WARM_ESTIMATED_BYTES,
  });
  if (
    !shouldWarmBootcampAssets({
      online,
      connection,
      estimate,
      estimatedBytes: deps.estimatedBytes,
    })
  ) {
    return null;
  }
  const client =
    deps.client !== undefined ? deps.client : getDefaultClient();
  if (!client) {
    return null;
  }
  const first = await client.warmBootcamp().catch(() => null);
  if (first) {
    return first;
  }
  const ensureReady =
    deps.ensureReady ??
    (deps.client === undefined
      ? () => getDefaultClient().ensureReady()
      : undefined);
  if (!ensureReady) {
    return null;
  }
  const ready = await ensureReady().catch(() => false);
  if (!ready) {
    return null;
  }
  return client.warmBootcamp().catch(() => null);
}

function isBootcampPathname(pathname: string): boolean {
  return pathname === "/bootcamp" || pathname.startsWith("/bootcamp/");
}

function currentPathnameIsBootcamp(): boolean {
  if (typeof window === "undefined") {
    return false;
  }
  return isBootcampPathname(window.location.pathname);
}

let bootcampWarmPromise: Promise<SwBootcampWarmResult | null> | null = null;
let bootcampControllerListenerAttached = false;

function attachBootcampWarmControllerListener(): void {
  if (bootcampControllerListenerAttached) {
    return;
  }
  if (typeof navigator === "undefined" || !("serviceWorker" in navigator)) {
    return;
  }
  const container = navigator.serviceWorker as unknown as
    | SwContainerLike
    | undefined;
  if (!container?.addEventListener) {
    return;
  }
  bootcampControllerListenerAttached = true;
  container.addEventListener("controllerchange", () => {
    if (currentPathnameIsBootcamp()) {
      scheduleBootcampAssetWarmup();
    }
  });
}

/**
 * Idempotently warms every Bootcamp dependency (SVGs, fonts, /s10/ frames) into
 * the Service Worker static asset cache when the current route is Bootcamp.
 * Non-blocking, revision-aware, and gated by online/Save-Data/2G/quota checks.
 */
export function scheduleBootcampAssetWarmup(): Promise<SwBootcampWarmResult | null> {
  if (!currentPathnameIsBootcamp()) {
    return Promise.resolve(null);
  }
  attachBootcampWarmControllerListener();
  if (bootcampWarmPromise) {
    return bootcampWarmPromise;
  }
  const attempt = warmBootcampOfflineAssets()
    .catch(() => null)
    .then((result) => {
      if (result && !result.skipped) {
        requestRuntimeDataCacheWarm(PWA_DATA_INDEX_ZST_URL);
      }
      if (!result && bootcampWarmPromise === attempt) {
        bootcampWarmPromise = null;
      }
      return result;
    });
  bootcampWarmPromise = attempt;
  return attempt;
}

export interface WarmArtworkCacheDeps {
  ensureReady?: () => Promise<boolean>;
  online?: boolean;
  connection?: BootcampWarmConnectionHint | null;
  estimate?: BootcampWarmStorageEstimate | null;
  storageManager?: BootcampWarmStorageManagerLike | null;
  estimatedBytes?: number;
  cacheStorage?: WarmHashedRuntimeAssetStorageLike | null;
}

export interface WarmHomeAssetCacheDeps {
  client?: Pick<ServiceWorkerClient, "warmHomeAssets"> | null;
  ensureReady?: () => Promise<boolean>;
  online?: boolean;
  connection?: BootcampWarmConnectionHint | null;
  estimate?: BootcampWarmStorageEstimate | null;
  storageManager?: BootcampWarmStorageManagerLike | null;
  estimatedBytes?: number;
  cacheStorage?: WarmHashedRuntimeAssetStorageLike | null;
}

export async function warmHomeAssetCacheUrls(
  urls: readonly string[],
  deps: WarmHomeAssetCacheDeps = {},
): Promise<SwHomeAssetWarmResult | null> {
  const list = Array.isArray(urls)
    ? urls
        .filter((url): url is string => typeof url === "string" && url.length > 0)
        .slice(0, 200)
    : [];
  if (list.length === 0) {
    return null;
  }
  const online = resolveWarmOnline(deps);
  const connection = resolveWarmConnection(deps);
  if (
    !shouldWarmHomeAssets({
      online,
      connection,
      estimate: null,
      estimatedBytes: deps.estimatedBytes,
    })
  ) {
    return null;
  }
  const estimate = await resolveWarmEstimate(deps);
  reportEstimateStoragePressure(estimate, {
    estimatedBytes: deps.estimatedBytes ?? HOME_WARM_ESTIMATED_BYTES,
  });
  if (
    !shouldWarmHomeAssets({
      online,
      connection,
      estimate,
      estimatedBytes: deps.estimatedBytes,
    })
  ) {
    return null;
  }
  const client = deps.client !== undefined ? deps.client : getDefaultClient();
  if (!client) {
    return null;
  }
  const first = await client.warmHomeAssets(list).catch(() => null);
  if (first) {
    return first;
  }
  const ensureReady =
    deps.ensureReady ??
    (deps.client === undefined
      ? () => getDefaultClient().ensureReady()
      : undefined);
  if (!ensureReady) {
    return null;
  }
  const ready = await ensureReady().catch(() => false);
  if (!ready) {
    return null;
  }
  return client.warmHomeAssets(list).catch(() => null);
}

export async function warmArtworkCacheUrls(
  urls: readonly string[],
  _deps: WarmArtworkCacheDeps = {},
): Promise<SwArtworkWarmResult | null> {
  const list = Array.isArray(urls)
    ? urls
        .filter((url): url is string => typeof url === "string" && url.length > 0)
        .slice(0, 500)
    : [];
  if (list.length === 0) {
    return null;
  }
  // YGOPro artwork bytes are owned by the browser HTTP cache. Never send
  // WARM_ARTWORK, fetch, or persist them through Cache Storage.
  return {
    total: list.length,
    cached: 0,
    fetched: 0,
    failed: 0,
    skipped: true,
  };
}

const pendingRuntimeDataWarmUrls = new Set<string>();
let runtimeDataWarmListenerAttached = false;
let runtimeDataWarmAttempt: Promise<SwRuntimeDataWarmResult | null> | null =
  null;

function attachRuntimeDataWarmListener(): void {
  if (runtimeDataWarmListenerAttached) {
    return;
  }
  if (typeof navigator === "undefined" || !("serviceWorker" in navigator)) {
    return;
  }
  const container = navigator.serviceWorker as unknown as
    | SwContainerLike
    | undefined;
  if (!container?.addEventListener) {
    return;
  }
  runtimeDataWarmListenerAttached = true;
  container.addEventListener("controllerchange", () => {
    if (pendingRuntimeDataWarmUrls.size > 0) {
      void flushRuntimeDataWarm();
    }
  });
}

interface RuntimeDataWarmDeps extends SpeculativeWarmGateDeps {
  client?: Pick<ServiceWorkerClient, "warmRuntimeData"> | null;
  estimatedBytes?: number;
}

function flushRuntimeDataWarm(
  deps: RuntimeDataWarmDeps = {},
): Promise<SwRuntimeDataWarmResult | null> {
  if (runtimeDataWarmAttempt) {
    return runtimeDataWarmAttempt;
  }
  if (pendingRuntimeDataWarmUrls.size === 0) {
    return Promise.resolve(null);
  }
  const attempt = (async () => {
    if (!(await runtimeAssetSpeculativeWarmAllowed(deps))) {
      return null;
    }
    const client = deps.client !== undefined ? deps.client : getDefaultClient();
    if (!client) {
      return null;
    }
    const urls = Array.from(pendingRuntimeDataWarmUrls);
    const result = await client.warmRuntimeData(urls).catch(() => null);
    if (!result) {
      return null;
    }
    for (const url of result.warmed) {
      pendingRuntimeDataWarmUrls.delete(url);
    }
    for (const url of result.cached) {
      pendingRuntimeDataWarmUrls.delete(url);
    }
    return result;
  })()
    .catch(() => null)
    .then((result) => {
      if (runtimeDataWarmAttempt === attempt) {
        runtimeDataWarmAttempt = null;
      }
      return result;
    });
  runtimeDataWarmAttempt = attempt;
  return attempt;
}

/**
 * Requests that bytes already loaded before the Service Worker took control
 * are captured into the SW data cache when the worker becomes available.
 */
export function requestRuntimeDataCacheWarm(
  url: string,
  deps: RuntimeDataWarmDeps = {},
): void {
  if (typeof url !== "string" || !url) {
    return;
  }
  const online = resolveWarmOnline(deps);
  const connection = resolveWarmConnection(deps);
  if (
    !shouldAllowSpeculativeWarm({
      online,
      connection,
      estimate: null,
      estimatedBytes: deps.estimatedBytes,
    })
  ) {
    return;
  }
  pendingRuntimeDataWarmUrls.add(url);
  attachRuntimeDataWarmListener();
  void flushRuntimeDataWarm(deps);
}
