import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import {
  createInitialPwaUxState,
  createPwaExperience,
  disposePwaExperience,
  initPwaExperience,
  parseServiceWorkerMessage,
  placePwaExperienceInTopbar,
  reducePwaUxState,
  resolveConnectionStatus,
  type PwaDocumentLike,
  type PwaElementLike,
  type PwaInstallPromptEventLike,
  type PwaNavigatorLike,
  type PwaServiceWorkerContainerLike,
  type PwaWindowLike,
} from "../src/pwa-ux.ts";
import {
  SW_MESSAGE_TYPES,
  type SwUpdateState,
} from "../src/sw/protocol.ts";
import {
  computePwaIntrinsicWidths,
  computeTopbarGeometry,
  TOPBAR_PWA_COMPACT_LABELS,
  TOPBAR_PWA_STATES,
  type TopbarGeometry,
  type TopbarIntrinsicWidths,
  type TopbarPwaComponentWidths,
  type TopbarPwaState,
  type TopbarScenario,
} from "./topbar-layout-harness.ts";
import {
  STORAGE_PRESSURE_EVENT,
  type StorageManagerLike,
} from "../src/sw/storage-governance.ts";

const REPO_ROOT = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../..",
);

/** Live-measured compact PWA control widths per responsive token band. */
const topbarPwaComponentsFor = (
  width: number,
  height: number,
): TopbarPwaComponentWidths => {
  if (height <= 520 && width <= 860) {
    return {
      status: 24.8,
      install: 24.8,
      gap: 2.88,
      labels: {
        [TOPBAR_PWA_COMPACT_LABELS.update]: 46.31,
        [TOPBAR_PWA_COMPACT_LABELS.data]: 49.73,
        [TOPBAR_PWA_COMPACT_LABELS.storage]: 72.5,
      },
    };
  }
  if (width <= 600) {
    return {
      status: 27.2,
      install: 27.2,
      gap: 3.2,
      labels: {
        [TOPBAR_PWA_COMPACT_LABELS.update]: 48.13,
        [TOPBAR_PWA_COMPACT_LABELS.data]: 51.61,
        [TOPBAR_PWA_COMPACT_LABELS.storage]: 74.63,
      },
    };
  }
  if (width <= 680) {
    return {
      status: 29.59,
      install: 29.59,
      gap: 4.8,
      labels: {
        [TOPBAR_PWA_COMPACT_LABELS.update]: 55.31,
        [TOPBAR_PWA_COMPACT_LABELS.data]: 59.06,
        [TOPBAR_PWA_COMPACT_LABELS.storage]: 83.27,
      },
    };
  }
  if (width <= 960) {
    return {
      status: 32,
      install: 32,
      gap: 8.8,
      labels: {
        [TOPBAR_PWA_COMPACT_LABELS.update]: 62.48,
        [TOPBAR_PWA_COMPACT_LABELS.data]: 66.5,
        [TOPBAR_PWA_COMPACT_LABELS.storage]: 91.81,
      },
    };
  }
  return {
    status: 73.7,
    install: 74.25,
    gap: 8.8,
    labels: {
      [TOPBAR_PWA_COMPACT_LABELS.update]: 62.48,
      [TOPBAR_PWA_COMPACT_LABELS.data]: 66.5,
      [TOPBAR_PWA_COMPACT_LABELS.storage]: 91.81,
    },
  };
};

const topbarIntrinsicFor = (
  width: number,
  height: number,
): TopbarIntrinsicWidths => {
  const pwa = computePwaIntrinsicWidths(topbarPwaComponentsFor(width, height));
  if (height <= 520 && width <= 860) {
    return { brand: 20, actions: 107.8, pwa };
  }
  if (width <= 600) {
    return { brand: 22, actions: 118.4, pwa };
  }
  if (width <= 680) {
    return { brand: 26, actions: 132.8, pwa };
  }
  if (width <= 920) {
    return { brand: 32, actions: 154.4, pwa };
  }
  if (width <= 960) {
    return { brand: 218, actions: 154.4, pwa };
  }
  if (width <= 1360) {
    return { brand: 218, actions: 154.4, pwa };
  }
  return {
    brand: width > 2000 ? 323.5 : 316,
    actions: 397.2,
    pwa,
  };
};

type Listener = (event: unknown) => void;

interface FakeEmitter {
  addEventListener(type: string, listener: Listener, options?: unknown): void;
  removeEventListener(type: string, listener: Listener, options?: unknown): void;
  emit(type: string, event?: unknown): void;
  listenerCount(type: string): number;
  lastOptions(type: string): unknown;
}

function createFakeEmitter(): FakeEmitter {
  const listeners = new Map<string, Set<Listener>>();
  const options = new Map<string, unknown>();
  return {
    addEventListener(type, listener, optionsValue) {
      let set = listeners.get(type);
      if (!set) {
        set = new Set();
        listeners.set(type, set);
      }
      set.add(listener);
      options.set(type, optionsValue);
    },
    removeEventListener(type, listener) {
      listeners.get(type)?.delete(listener);
    },
    emit(type, event) {
      const set = listeners.get(type);
      if (!set) return;
      for (const listener of Array.from(set)) {
        listener(event);
      }
    },
    listenerCount(type) {
      return listeners.get(type)?.size ?? 0;
    },
    lastOptions(type) {
      return options.get(type);
    },
  };
}

interface FakeElement {
  el: PwaElementLike;
  attrs: Map<string, string>;
  clickListeners: number;
  click(event?: unknown): void;
}

function createFakeElement(): FakeElement {
  const attrs = new Map<string, string>();
  const clickListeners = new Set<Listener>();
  let hidden = false;
  const fake: FakeElement = {
    attrs,
    get clickListeners() {
      return clickListeners.size;
    },
    el: {
      get hidden() {
        return hidden;
      },
      set hidden(value) {
        hidden = value;
      },
      textContent: null,
      dataset: {},
      setAttribute(name, value) {
        attrs.set(name, value);
      },
      removeAttribute(name) {
        attrs.delete(name);
      },
      addEventListener(type, listener) {
        if (type === "click") {
          clickListeners.add(listener);
        }
      },
      removeEventListener(type, listener) {
        if (type === "click") {
          clickListeners.delete(listener);
        }
      },
    },
    click(event) {
      for (const listener of Array.from(clickListeners)) {
        listener(event ?? { preventDefault() {} });
      }
    },
  };
  return fake;
}

function baseUpdateState(overrides: Partial<SwUpdateState> = {}): SwUpdateState {
  return {
    supported: true,
    registered: true,
    hasController: true,
    updateAvailable: false,
    waiting: false,
    installing: false,
    waitingReleaseId: null,
    activeReleaseId: "release-active",
    waitingReleaseSchemaVersion: null,
    activeReleaseSchemaVersion: 1,
    ...overrides,
  };
}

async function settle(): Promise<void> {
  await Promise.resolve();
  await Promise.resolve();
  await new Promise((resolve) => setTimeout(resolve, 0));
}

interface HarnessOptions {
  navigatorOnline?: boolean;
  updateState?: SwUpdateState;
  getUpdateState?: () => Promise<SwUpdateState>;
  activateWaiting?: () => Promise<boolean>;
  requestPersist?: () => Promise<boolean>;
  persisted?: () => Promise<boolean>;
  storageEstimate?:
    | { quota?: number; usage?: number }
    | (() => Promise<{ quota?: number; usage?: number } | null>);
  pressureRecheckIntervalMs?: number;
}

function createHarness(options: HarnessOptions = {}) {
  const winEmitter = createFakeEmitter();
  const reloadCalls = { count: 0 };
  const win: PwaWindowLike = {
    addEventListener: winEmitter.addEventListener,
    removeEventListener: winEmitter.removeEventListener,
    location: {
      reload() {
        reloadCalls.count += 1;
      },
    },
  };
  const docEmitter = createFakeEmitter();
  const elements = {
    status: createFakeElement(),
    statusText: createFakeElement(),
    installBtn: createFakeElement(),
    updateBtn: createFakeElement(),
    dataUpdateBtn: createFakeElement(),
    storageNotice: createFakeElement(),
  };
  const byId = new Map<string, PwaElementLike>([
    ["pwa-status", elements.status.el],
    ["pwa-status-text", elements.statusText.el],
    ["pwa-install-btn", elements.installBtn.el],
    ["pwa-update-btn", elements.updateBtn.el],
    ["pwa-data-update-btn", elements.dataUpdateBtn.el],
    ["pwa-storage-notice", elements.storageNotice.el],
  ]);
  const documentElement = { dataset: {} as Record<string, string | undefined> };
  const doc: PwaDocumentLike = {
    documentElement,
    getElementById: (id) => byId.get(id) ?? null,
    addEventListener: docEmitter.addEventListener,
    removeEventListener: docEmitter.removeEventListener,
  };
  const swEmitter = createFakeEmitter();
  const sw: PwaServiceWorkerContainerLike = {
    controller: {},
    addEventListener: swEmitter.addEventListener,
    removeEventListener: swEmitter.removeEventListener,
  };
  const storageManager: StorageManagerLike = {
    estimate: async () => {
      const configured = options.storageEstimate;
      if (typeof configured === "function") {
        return configured();
      }
      return configured ?? { quota: 100 * 1024 * 1024, usage: 0 };
    },
    persisted:
      options.persisted ??
      (async () => true),
    persist: async () => true,
  };
  const nav: PwaNavigatorLike = {
    onLine: options.navigatorOnline !== false,
    serviceWorker: sw,
    storage: storageManager,
  };
  const activateCalls = { count: 0 };
  const persistCalls = { count: 0 };
  const updateListeners = new Set<(state: SwUpdateState) => void>();
  let unsubscribeCalls = 0;
  const controller = createPwaExperience({
    win,
    doc,
    nav,
    storageManager,
    activateWaiting:
      options.activateWaiting ??
      (async () => {
        activateCalls.count += 1;
        return true;
      }),
    subscribeUpdateState: (listener) => {
      updateListeners.add(listener);
      return () => {
        unsubscribeCalls += 1;
        updateListeners.delete(listener);
      };
    },
    getUpdateState:
      options.getUpdateState ??
      (async () => options.updateState ?? baseUpdateState()),
    requestPersist:
      options.requestPersist ??
      (async () => {
        persistCalls.count += 1;
        return true;
      }),
    pressureRecheckIntervalMs: options.pressureRecheckIntervalMs,
  });
  return {
    controller,
    win,
    winEmitter,
    doc,
    docEmitter,
    sw,
    swEmitter,
    elements,
    documentElement,
    reloadCalls,
    activateCalls,
    persistCalls,
    storageManager,
    updateListeners,
    unsubscribeCalls: () => unsubscribeCalls,
    emitUpdateState(state: SwUpdateState) {
      for (const listener of Array.from(updateListeners)) {
        listener(state);
      }
    },
  };
}

function makeInstallPromptEvent(options: {
  outcome?: string;
  prompt?: () => Promise<void>;
} = {}) {
  const calls = { preventDefault: 0, prompt: 0 };
  const event: PwaInstallPromptEventLike = {
    preventDefault() {
      calls.preventDefault += 1;
    },
    async prompt() {
      calls.prompt += 1;
      await options.prompt?.();
    },
    userChoice: Promise.resolve({ outcome: options.outcome ?? "accepted" }),
  };
  return { event, calls };
}

describe("PWA offline/update UX state and controller", () => {
  it("resolves connection status from navigator and SW reports", () => {
    assert.equal(resolveConnectionStatus({}), "online");
    assert.equal(resolveConnectionStatus({ navigatorOnline: true }), "online");
    assert.equal(resolveConnectionStatus({ navigatorOnline: false }), "offline");
    assert.equal(
      resolveConnectionStatus({ navigatorOnline: true, swReportedOnline: false }),
      "online",
      "live navigator online must supersede a stale SW offline report",
    );
    assert.equal(
      resolveConnectionStatus({ navigatorOnline: false, swReportedOnline: true }),
      "offline",
    );
    assert.equal(
      resolveConnectionStatus({ navigatorOnline: true, swReportedOnline: true }),
      "online",
    );
    assert.equal(
      resolveConnectionStatus({ swReportedOnline: false }),
      "offline",
      "SW offline still surfaces when navigator state is unknown",
    );
    assert.equal(resolveConnectionStatus({ swReportedOnline: true }), "online");
  });

  it("creates initial state with nullable SW and persistence hints", () => {
    const online = createInitialPwaUxState();
    assert.deepEqual(online, {
      navigatorOnline: true,
      swReportedOnline: null,
      connection: "online",
      installable: false,
      installed: false,
      updateReady: false,
      updateReleaseId: null,
      dataUpdateAvailable: false,
      storagePressure: false,
      persistentStorage: null,
    });
    const offline = createInitialPwaUxState({
      navigatorOnline: false,
      persistentStorage: true,
    });
    assert.equal(offline.connection, "offline");
    assert.equal(offline.navigatorOnline, false);
    assert.equal(offline.persistentStorage, true);
  });

  it("parses direct and nested service worker messages defensively", () => {
    assert.deepEqual(
      parseServiceWorkerMessage({
        type: "SW_DATA_UPDATED",
        payload: { compatible: true },
      }),
      { type: "SW_DATA_UPDATED", payload: { compatible: true } },
    );
    assert.deepEqual(parseServiceWorkerMessage({ type: "PING" }), {
      type: "PING",
      payload: {},
    });
    assert.deepEqual(
      parseServiceWorkerMessage({ type: "PING", payload: "not-an-object" }),
      { type: "PING", payload: {} },
    );
    assert.deepEqual(
      parseServiceWorkerMessage({
        data: { type: "SW_CONNECTION_STATUS", payload: { online: false } },
      }),
      { type: "SW_CONNECTION_STATUS", payload: { online: false } },
    );
    assert.equal(parseServiceWorkerMessage(null), null);
    assert.equal(parseServiceWorkerMessage(undefined), null);
    assert.equal(parseServiceWorkerMessage("SW_DATA_UPDATED"), null);
    assert.equal(parseServiceWorkerMessage(42), null);
    assert.equal(parseServiceWorkerMessage({ payload: {} }), null);
    assert.equal(parseServiceWorkerMessage({ data: {} }), null);
  });

  it("reduces connection, install, update, data, and pressure transitions", () => {
    const initial = createInitialPwaUxState();
    const offline = reducePwaUxState(initial, {
      type: "navigator-online",
      online: false,
    });
    assert.equal(offline.connection, "offline");
    assert.equal(offline.navigatorOnline, false);

    const swOffline = reducePwaUxState(offline, {
      type: "sw-message",
      message: {
        type: SW_MESSAGE_TYPES.SW_CONNECTION_STATUS,
        payload: { online: false },
      },
    });
    assert.equal(swOffline.swReportedOnline, false);
    const backOnline = reducePwaUxState(swOffline, {
      type: "navigator-online",
      online: true,
    });
    assert.equal(
      backOnline.connection,
      "online",
      "page online event must clear a stale SW offline latch",
    );
    assert.equal(backOnline.swReportedOnline, null);
    const swOnline = reducePwaUxState(backOnline, {
      type: "sw-message",
      message: {
        type: SW_MESSAGE_TYPES.SW_CONNECTION_STATUS,
        payload: {},
      },
    });
    assert.equal(swOnline.swReportedOnline, true);
    assert.equal(swOnline.connection, "online");

    const unchanged = reducePwaUxState(swOnline, {
      type: "sw-message",
      message: { type: "SOMETHING_ELSE" },
    });
    assert.equal(unchanged, swOnline);
    assert.equal(
      reducePwaUxState(swOnline, { type: "sw-message", message: null }),
      swOnline,
    );

    const dataUpdate = reducePwaUxState(swOnline, {
      type: "sw-message",
      message: {
        type: SW_MESSAGE_TYPES.SW_DATA_UPDATED,
        payload: { compatible: true },
      },
    });
    assert.equal(dataUpdate.dataUpdateAvailable, true);
    const incompatible = reducePwaUxState(dataUpdate, {
      type: "sw-message",
      message: {
        type: SW_MESSAGE_TYPES.SW_DATA_UPDATED,
        payload: { compatible: false },
      },
    });
    assert.equal(incompatible.dataUpdateAvailable, true);
    assert.equal(
      reducePwaUxState(swOnline, {
        type: "sw-message",
        message: {
          type: SW_MESSAGE_TYPES.SW_DATA_UPDATED,
          payload: { compatible: false },
        },
      }).dataUpdateAvailable,
      false,
    );

    const pressure = reducePwaUxState(swOnline, {
      type: "storage-pressure",
      pressure: true,
    });
    assert.equal(pressure.storagePressure, true);
    assert.equal(
      reducePwaUxState(pressure, {
        type: "sw-message",
        message: {
          type: SW_MESSAGE_TYPES.SW_STORAGE_PRESSURE,
          payload: { pressure: false },
        },
      }).storagePressure,
      false,
      "an explicit clear from the worker clears confirmed pressure",
    );
    assert.equal(
      reducePwaUxState(swOnline, {
        type: "sw-message",
        message: {
          type: SW_MESSAGE_TYPES.SW_STORAGE_PRESSURE,
          payload: { pressure: true },
        },
      }).storagePressure,
      false,
      "an unconfirmed pressure message from a stale worker must never raise the notice",
    );
    assert.equal(
      reducePwaUxState(swOnline, {
        type: "sw-message",
        message: {
          type: SW_MESSAGE_TYPES.SW_STORAGE_PRESSURE,
          payload: {},
        },
      }).storagePressure,
      false,
      "missing pressure flag must not raise the notice without live-estimate confirmation",
    );

    const updateReady = reducePwaUxState(swOnline, {
      type: "sw-update-state",
      state: baseUpdateState({ waiting: true, waitingReleaseId: "release-b" }),
    });
    assert.equal(updateReady.updateReady, true);
    assert.equal(updateReady.updateReleaseId, "release-b");
    const updateAvailableOnly = reducePwaUxState(updateReady, {
      type: "sw-update-state",
      state: baseUpdateState({ updateAvailable: true }),
    });
    assert.equal(updateAvailableOnly.updateReady, true);
    assert.equal(
      updateAvailableOnly.updateReleaseId,
      "release-b",
      "update-ready without a new id keeps the last known release id",
    );
    const upToDate = reducePwaUxState(updateAvailableOnly, {
      type: "sw-update-state",
      state: baseUpdateState(),
    });
    assert.equal(upToDate.updateReady, false);
    assert.equal(upToDate.updateReleaseId, null);

    const installable = reducePwaUxState(swOnline, { type: "install-available" });
    assert.equal(installable.installable, true);
    assert.equal(installable.installed, false);
    const dismissed = reducePwaUxState(installable, { type: "install-dismissed" });
    assert.equal(dismissed.installable, false);
    const installed = reducePwaUxState(installable, { type: "app-installed" });
    assert.equal(installed.installed, true);
    assert.equal(installed.installable, false);
    const reinstallable = reducePwaUxState(installed, {
      type: "install-available",
    });
    assert.equal(reinstallable.installable, true);
    assert.equal(reinstallable.installed, false);

    assert.equal(
      reducePwaUxState(dataUpdate, { type: "data-update-dismissed" })
        .dataUpdateAvailable,
      false,
    );
    assert.equal(
      reducePwaUxState(swOnline, {
        type: "storage-pressure",
        pressure: true,
      }).storagePressure,
      true,
    );
    assert.equal(
      reducePwaUxState(pressure, { type: "persistent-storage", persisted: true })
        .persistentStorage,
      true,
    );
    assert.equal(
      reducePwaUxState(swOnline, { type: "unknown-action" } as never),
      swOnline,
    );
  });

  it("recovers from stale SW_CONNECTION_STATUS offline while the page is online", () => {
    const harness = createHarness();
    const { controller, elements, documentElement } = harness;
    assert.equal(controller.getState().connection, "online");

    controller.handleServiceWorkerMessage({
      type: SW_MESSAGE_TYPES.SW_CONNECTION_STATUS,
      payload: { online: false },
    });
    assert.equal(
      controller.getState().connection,
      "online",
      "stale SW offline must not latch while navigator.onLine is true",
    );
    assert.equal(documentElement.dataset.connection, "online");
    assert.equal(elements.statusText.el.textContent, "Online");

    harness.winEmitter.emit("online", {});
    assert.equal(controller.getState().connection, "online");
    assert.equal(documentElement.dataset.connection, "online");

    harness.winEmitter.emit("offline", {});
    assert.equal(controller.getState().connection, "offline");
    assert.equal(documentElement.dataset.connection, "offline");
    assert.equal(elements.statusText.el.textContent, "Offline");

    controller.handleServiceWorkerMessage({
      type: SW_MESSAGE_TYPES.SW_CONNECTION_STATUS,
      payload: { online: true },
    });
    assert.equal(
      controller.getState().connection,
      "offline",
      "navigator offline still prevents a false online state",
    );

    harness.winEmitter.emit("online", {});
    assert.equal(controller.getState().connection, "online");
    assert.equal(documentElement.dataset.connection, "online");
    assert.equal(elements.statusText.el.textContent, "Online");
    controller.dispose();
  });

  it("syncs status, update, install, data, and storage affordances to the DOM", async () => {
    const harness = createHarness();
    const { controller, elements, documentElement } = harness;
    assert.equal(elements.status.el.dataset?.connection, "online");
    assert.equal(elements.statusText.el.textContent, "Online");
    assert.equal(elements.status.attrs.get("aria-label"), "Online");
    assert.equal(elements.status.attrs.get("title"), "You are online");
    assert.equal(documentElement.dataset.connection, "online");
    assert.equal(elements.installBtn.el.hidden, true);
    assert.equal(elements.updateBtn.el.hidden, true);
    assert.equal(elements.dataUpdateBtn.el.hidden, true);
    assert.equal(elements.storageNotice.el.hidden, true);
    await settle();
    assert.equal(controller.getState().persistentStorage, true);

    harness.winEmitter.emit("offline", {});
    assert.equal(controller.getState().connection, "offline");
    assert.equal(elements.status.el.dataset?.connection, "offline");
    assert.equal(elements.statusText.el.textContent, "Offline");
    assert.equal(elements.status.attrs.get("aria-label"), "Offline");
    assert.equal(elements.status.attrs.get("title"), "You are offline");
    assert.equal(documentElement.dataset.connection, "offline");

    harness.winEmitter.emit("online", {});
    assert.equal(controller.getState().connection, "online");
    assert.equal(elements.statusText.el.textContent, "Online");

    // A stale SW offline report must not latch Offline while the page is online.
    harness.swEmitter.emit("message", {
      data: {
        type: SW_MESSAGE_TYPES.SW_CONNECTION_STATUS,
        payload: { online: false },
      },
    });
    assert.equal(controller.getState().connection, "online");
    assert.equal(elements.statusText.el.textContent, "Online");
    assert.equal(documentElement.dataset.connection, "online");
    harness.swEmitter.emit("message", {
      data: {
        type: SW_MESSAGE_TYPES.SW_CONNECTION_STATUS,
        payload: { online: true },
      },
    });
    assert.equal(controller.getState().connection, "online");

    // Genuine offline transitions still surface from both navigator and SW sources.
    harness.winEmitter.emit("offline", {});
    assert.equal(controller.getState().connection, "offline");
    assert.equal(elements.statusText.el.textContent, "Offline");
    harness.swEmitter.emit("message", {
      data: {
        type: SW_MESSAGE_TYPES.SW_CONNECTION_STATUS,
        payload: { online: false },
      },
    });
    assert.equal(controller.getState().connection, "offline");
    harness.swEmitter.emit("message", {
      data: {
        type: SW_MESSAGE_TYPES.SW_CONNECTION_STATUS,
        payload: { online: true },
      },
    });
    assert.equal(
      controller.getState().connection,
      "offline",
      "navigator offline still wins over an SW online report",
    );
    harness.winEmitter.emit("online", {});
    assert.equal(controller.getState().connection, "online");
    assert.equal(elements.statusText.el.textContent, "Online");

    harness.emitUpdateState(
      baseUpdateState({ waiting: true, waitingReleaseId: "release-next" }),
    );
    assert.equal(controller.getState().updateReady, true);
    assert.equal(elements.updateBtn.el.hidden, false);
    assert.equal(elements.updateBtn.el.dataset?.releaseId, "release-next");
    harness.emitUpdateState(baseUpdateState());
    assert.equal(controller.getState().updateReady, false);
    assert.equal(elements.updateBtn.el.hidden, true);

    harness.swEmitter.emit("message", {
      data: {
        type: SW_MESSAGE_TYPES.SW_DATA_UPDATED,
        payload: { compatible: true, changedUrls: ["/data/cards-index.bin.zst"] },
      },
    });
    assert.equal(controller.getState().dataUpdateAvailable, true);
    assert.equal(elements.dataUpdateBtn.el.hidden, false);
    harness.swEmitter.emit("message", {
      data: {
        type: SW_MESSAGE_TYPES.SW_DATA_UPDATED,
        payload: { compatible: false },
      },
    });
    assert.equal(controller.getState().dataUpdateAvailable, true);
    assert.equal(elements.dataUpdateBtn.el.hidden, false);

    harness.swEmitter.emit("message", {
      data: {
        type: SW_MESSAGE_TYPES.SW_STORAGE_PRESSURE,
        payload: { pressure: true },
      },
    });
    await settle();
    assert.equal(
      controller.getState().storagePressure,
      false,
      "a stale pressure message must be overridden by a healthy live storage estimate",
    );
    assert.equal(elements.storageNotice.el.hidden, true);
    harness.swEmitter.emit("message", {
      data: {
        type: SW_MESSAGE_TYPES.SW_STORAGE_PRESSURE,
        payload: { pressure: false },
      },
    });
    assert.equal(controller.getState().storagePressure, false);
    assert.equal(elements.storageNotice.el.hidden, true);

    harness.winEmitter.emit(STORAGE_PRESSURE_EVENT, { detail: { pressure: true } });
    await settle();
    assert.equal(
      controller.getState().storagePressure,
      false,
      "a client pressure event must be confirmed by the healthy live estimate",
    );
    assert.equal(elements.storageNotice.el.hidden, true);
    harness.winEmitter.emit(STORAGE_PRESSURE_EVENT, {
      detail: { pressure: false },
    });
    assert.equal(controller.getState().storagePressure, false);
    harness.winEmitter.emit(STORAGE_PRESSURE_EVENT, {});
    await settle();
    assert.equal(
      controller.getState().storagePressure,
      false,
      "detail-less pressure events cannot raise the notice on healthy storage",
    );
  });

  it("derives storage pressure solely from the live browser estimate and clears stale old-worker notices", async () => {
    let estimate = { quota: 147 * 1024 * 1024, usage: 3 * 1024 * 1024 };
    const harness = createHarness({ storageEstimate: async () => estimate });
    const { controller, elements, swEmitter } = harness;
    await settle();
    assert.equal(
      controller.getState().storagePressure,
      false,
      "3 MB used of 147 MB must never show a storage-full notice",
    );
    assert.equal(elements.storageNotice.el.hidden, true);

    // A stale pressure message from an old service worker cannot override a healthy estimate.
    swEmitter.emit("message", {
      data: {
        type: SW_MESSAGE_TYPES.SW_STORAGE_PRESSURE,
        payload: { pressure: true },
      },
    });
    await settle();
    assert.equal(controller.getState().storagePressure, false);
    assert.equal(elements.storageNotice.el.hidden, true);

    harness.winEmitter.emit(STORAGE_PRESSURE_EVENT, { detail: { pressure: true } });
    await settle();
    assert.equal(controller.getState().storagePressure, false);
    assert.equal(elements.storageNotice.el.hidden, true);

    // Genuine low remaining quota still surfaces pressure.
    estimate = { quota: 147 * 1024 * 1024, usage: 146.5 * 1024 * 1024 };
    swEmitter.emit("message", {
      data: {
        type: SW_MESSAGE_TYPES.SW_STORAGE_PRESSURE,
        payload: { pressure: true },
      },
    });
    await settle();
    assert.equal(controller.getState().storagePressure, true);
    assert.equal(elements.storageNotice.el.hidden, false);

    harness.winEmitter.emit(STORAGE_PRESSURE_EVENT, { detail: { pressure: true } });
    await settle();
    assert.equal(controller.getState().storagePressure, true);
    assert.equal(elements.storageNotice.el.hidden, false);

    // Update/activation controllerchange reprobes the estimate and clears the notice.
    estimate = { quota: 147 * 1024 * 1024, usage: 3 * 1024 * 1024 };
    swEmitter.emit("controllerchange");
    await settle();
    assert.equal(controller.getState().storagePressure, false);
    assert.equal(elements.storageNotice.el.hidden, true);
    controller.dispose();
  });

  it("clears a latched storage-full notice once live quota recovers without another worker message", async () => {
    let estimate = { quota: 147 * 1024 * 1024, usage: 146.5 * 1024 * 1024 };
    const harness = createHarness({
      storageEstimate: async () => estimate,
      pressureRecheckIntervalMs: 15,
    });
    const { controller, elements, swEmitter, winEmitter, docEmitter } = harness;
    await settle();
    assert.equal(controller.getState().storagePressure, true);
    assert.equal(elements.storageNotice.el.hidden, false);

    // Restoring healthy quota clears the notice through the live re-probe even
    // though no service-worker pressure=false message is delivered.
    estimate = { quota: 147 * 1024 * 1024, usage: 3 * 1024 * 1024 };
    await new Promise((resolve) => setTimeout(resolve, 120));
    assert.equal(
      controller.getState().storagePressure,
      false,
      "healthy restored quota must clear a stale latched pressure notice",
    );
    assert.equal(elements.storageNotice.el.hidden, true);

    // Focus/visibility/online events also reconcile a stale low-quota probe.
    estimate = { quota: 147 * 1024 * 1024, usage: 146.5 * 1024 * 1024 };
    swEmitter.emit("message", {
      data: {
        type: SW_MESSAGE_TYPES.SW_STORAGE_PRESSURE,
        payload: { pressure: true },
      },
    });
    await settle();
    assert.equal(controller.getState().storagePressure, true);
    estimate = { quota: 147 * 1024 * 1024, usage: 3 * 1024 * 1024 };
    winEmitter.emit("focus");
    await settle();
    assert.equal(controller.getState().storagePressure, false);
    assert.equal(elements.storageNotice.el.hidden, true);

    estimate = { quota: 147 * 1024 * 1024, usage: 146.5 * 1024 * 1024 };
    swEmitter.emit("message", {
      data: {
        type: SW_MESSAGE_TYPES.SW_STORAGE_PRESSURE,
        payload: { pressure: true },
      },
    });
    await settle();
    assert.equal(controller.getState().storagePressure, true);
    estimate = { quota: 147 * 1024 * 1024, usage: 3 * 1024 * 1024 };
    docEmitter.emit("visibilitychange");
    await settle();
    assert.equal(controller.getState().storagePressure, false);
    assert.equal(elements.storageNotice.el.hidden, true);
    controller.dispose();
  });

  it("never shows a storage-full notice when the browser estimate is unavailable", async () => {
    const harness = createHarness({ storageEstimate: async () => null });
    const { controller, elements, swEmitter, winEmitter } = harness;
    await settle();
    assert.equal(controller.getState().storagePressure, false);
    assert.equal(elements.storageNotice.el.hidden, true);

    swEmitter.emit("message", {
      data: {
        type: SW_MESSAGE_TYPES.SW_STORAGE_PRESSURE,
        payload: { pressure: true },
      },
    });
    await settle();
    assert.equal(
      controller.getState().storagePressure,
      false,
      "without a live estimate the app must not claim storage is full",
    );
    assert.equal(elements.storageNotice.el.hidden, true);

    winEmitter.emit(STORAGE_PRESSURE_EVENT, { detail: { pressure: true } });
    await settle();
    assert.equal(controller.getState().storagePressure, false);
    assert.equal(elements.storageNotice.el.hidden, true);
    controller.dispose();
  });

  it("does not suppress the browser install banner with beforeinstallprompt preventDefault", async () => {
    const harness = createHarness();
    const { controller, elements, winEmitter } = harness;
    const promptEvent = makeInstallPromptEvent({ outcome: "accepted" });
    winEmitter.emit("beforeinstallprompt", promptEvent.event);
    assert.equal(
      promptEvent.calls.preventDefault,
      0,
      "beforeinstallprompt must not call preventDefault() without calling prompt()",
    );
    assert.equal(controller.getState().installable, true);
    assert.equal(elements.installBtn.el.hidden, false);
    elements.installBtn.click();
    await settle();
    assert.equal(promptEvent.calls.prompt, 1);
    assert.equal(harness.persistCalls.count, 1);
    controller.dispose();
  });

  it("uses raw browser storage estimates without inspecting artwork caches or honoring legacy opaque padding hints", async () => {
    const MB = 1024 * 1024;
    let estimate = { quota: 147 * MB, usage: 3 * MB };
    const originalCaches = Object.getOwnPropertyDescriptor(
      globalThis,
      "caches",
    );
    let openCalls = 0;
    Object.defineProperty(globalThis, "caches", {
      configurable: true,
      writable: true,
      value: {
        open() {
          openCalls += 1;
          return Promise.reject(
            new Error("PWA UI must not inspect artwork Cache Storage"),
          );
        },
      },
    });
    const harness = createHarness({ storageEstimate: async () => estimate });
    const { controller, elements, swEmitter } = harness;
    try {
      await settle();
      assert.equal(
        controller.getState().storagePressure,
        false,
        "healthy storage must not show pressure",
      );
      assert.equal(elements.storageNotice.el.hidden, true);

      // A legacy worker message carrying opaque padding hints must not override
      // the live browser estimate.
      swEmitter.emit("message", {
        data: {
          type: SW_MESSAGE_TYPES.SW_STORAGE_PRESSURE,
          payload: { pressure: true, opaqueEntries: 22 },
        },
      });
      await settle();
      assert.equal(controller.getState().storagePressure, false);
      assert.equal(elements.storageNotice.el.hidden, true);

      // Genuine exhaustion in the browser estimate surfaces the low-storage notice.
      estimate = { quota: 147 * MB, usage: 146.5 * MB };
      swEmitter.emit("message", {
        data: {
          type: SW_MESSAGE_TYPES.SW_STORAGE_PRESSURE,
          payload: { pressure: true },
        },
      });
      await settle();
      assert.equal(controller.getState().storagePressure, true);
      assert.equal(elements.storageNotice.el.hidden, false);

      estimate = { quota: 147 * MB, usage: 3 * MB };
      swEmitter.emit("message", {
        data: {
          type: SW_MESSAGE_TYPES.SW_STORAGE_PRESSURE,
          payload: { pressure: false },
        },
      });
      await settle();
      assert.equal(controller.getState().storagePressure, false);
      assert.equal(elements.storageNotice.el.hidden, true);
      assert.equal(openCalls, 0);
    } finally {
      controller.dispose();
      if (originalCaches) {
        Object.defineProperty(globalThis, "caches", originalCaches);
      } else {
        delete (globalThis as { caches?: unknown }).caches;
      }
    }
  });

  it("prompts install, requests persistent storage on acceptance, and handles dismissal", async () => {
    const harness = createHarness();
    const { controller, elements, winEmitter } = harness;
    const accepted = makeInstallPromptEvent({ outcome: "accepted" });
    winEmitter.emit("beforeinstallprompt", accepted.event);
    assert.equal(
      accepted.calls.preventDefault,
      0,
      "beforeinstallprompt must not call preventDefault() without prompting (Chromium installability warning)",
    );
    assert.equal(controller.getState().installable, true);
    assert.equal(elements.installBtn.el.hidden, false);

    let clickPreventDefault = 0;
    elements.installBtn.click({
      preventDefault() {
        clickPreventDefault += 1;
      },
    });
    await settle();
    assert.equal(clickPreventDefault, 1);
    assert.equal(accepted.calls.prompt, 1);
    assert.equal(harness.persistCalls.count, 1);
    assert.equal(controller.getState().installable, false);
    assert.equal(controller.getState().persistentStorage, true);
    assert.equal(elements.installBtn.el.hidden, true);

    const dismissed = makeInstallPromptEvent({ outcome: "dismissed" });
    winEmitter.emit("beforeinstallprompt", dismissed.event);
    assert.equal(elements.installBtn.el.hidden, false);
    elements.installBtn.click();
    await settle();
    assert.equal(dismissed.calls.prompt, 1);
    assert.equal(
      harness.persistCalls.count,
      1,
      "dismissed install must not request persistent storage",
    );
    assert.equal(elements.installBtn.el.hidden, true);

    const cleared = makeInstallPromptEvent({ outcome: "accepted" });
    winEmitter.emit("beforeinstallprompt", cleared.event);
    winEmitter.emit("appinstalled", {});
    assert.equal(controller.getState().installed, true);
    assert.equal(controller.getState().installable, false);
    assert.equal(elements.installBtn.el.hidden, true);
    elements.installBtn.click();
    await settle();
    assert.equal(
      cleared.calls.prompt,
      0,
      "appinstalled must drop the deferred install prompt",
    );
  });

  it("treats rejected persistence requests as non-persistent without throwing", async () => {
    const harness = createHarness({
      requestPersist: async () => {
        throw new Error("persist denied");
      },
      persisted: async () => {
        throw new Error("persisted denied");
      },
    });
    await settle();
    assert.equal(harness.controller.getState().persistentStorage, null);
    harness.winEmitter.emit(
      "beforeinstallprompt",
      makeInstallPromptEvent({ outcome: "accepted" }).event,
    );
    harness.elements.installBtn.click();
    await settle();
    assert.equal(harness.controller.getState().persistentStorage, false);
    assert.equal(harness.elements.installBtn.el.hidden, true);
  });

  it("activates a waiting worker once per click, guards in-flight clicks, and never reloads directly", async () => {
    let resolveActivate: ((value: boolean) => void) | null = null;
    const pendingResolves: Array<(value: boolean) => void> = [];
    let activateCalls = 0;
    let rejectNext = false;
    const harness = createHarness({
      activateWaiting: () => {
        activateCalls += 1;
        if (rejectNext) {
          rejectNext = false;
          return Promise.reject(new Error("activate failed"));
        }
        return new Promise<boolean>((resolve) => {
          resolveActivate = resolve;
          pendingResolves.push(resolve);
        });
      },
    });
    const { elements } = harness;
    harness.emitUpdateState(
      baseUpdateState({ waiting: true, waitingReleaseId: "release-wait" }),
    );
    assert.equal(elements.updateBtn.el.hidden, false);

    elements.updateBtn.click();
    elements.updateBtn.click();
    assert.equal(activateCalls, 1, "in-flight activation must ignore repeat clicks");
    assert.ok(resolveActivate);
    assert.equal(pendingResolves.length, 1);
    pendingResolves[0](true);
    await settle();

    rejectNext = true;
    elements.updateBtn.click();
    await settle();
    assert.equal(activateCalls, 2);
    elements.updateBtn.click();
    assert.equal(activateCalls, 3);
    assert.equal(harness.reloadCalls.count, 0);
  });

  it("reloads only on explicit card-data update acknowledgement and dismisses the indicator", async () => {
    const harness = createHarness();
    const { controller, elements } = harness;
    controller.handleServiceWorkerMessage({
      type: SW_MESSAGE_TYPES.SW_DATA_UPDATED,
      payload: { compatible: true, changedUrls: ["/data/cards-index.bin.zst"] },
    });
    assert.equal(elements.dataUpdateBtn.el.hidden, false);
    let clickPreventDefault = 0;
    elements.dataUpdateBtn.click({
      preventDefault() {
        clickPreventDefault += 1;
      },
    });
    assert.equal(clickPreventDefault, 1);
    assert.equal(controller.getState().dataUpdateAvailable, false);
    assert.equal(elements.dataUpdateBtn.el.hidden, true);
    assert.equal(harness.reloadCalls.count, 1);
  });

  it("marks broken Bootcamp chain artwork on captured document error events", () => {
    const link = createFakeElement();
    const docEmitter = createFakeEmitter();
    const doc: PwaDocumentLike = {
      getElementById: () => null,
      addEventListener: docEmitter.addEventListener,
      removeEventListener: docEmitter.removeEventListener,
    };
    const controller = createPwaExperience({
      win: null,
      doc,
      nav: null,
      storageManager: null,
      subscribeUpdateState: () => () => {},
      getUpdateState: async () => baseUpdateState(),
    });
    assert.equal(docEmitter.listenerCount("error"), 1);
    assert.equal(
      docEmitter.lastOptions("error"),
      true,
      "error listener must use the capture phase for img load failures",
    );

    const target = {
      classList: { contains: (name: string) => name === "bootcamp-chain-art-img" },
      closest: (selector: string) =>
        selector === ".bootcamp-chain-art-link" ? link.el : null,
    };
    docEmitter.emit("error", { target });
    assert.equal(link.attrs.get("data-art-img-error"), "true");

    const unrelated = createFakeElement();
    docEmitter.emit("error", {
      target: {
        classList: { contains: () => false },
        closest: () => unrelated.el,
      },
    });
    assert.equal(unrelated.attrs.has("data-art-img-error"), false);
    assert.doesNotThrow(() => docEmitter.emit("error", { target: null }));
    assert.doesNotThrow(() => docEmitter.emit("error", null));
    controller.dispose();
  });

  it("disposes listeners, subscriptions, and click handlers idempotently", async () => {
    const harness = createHarness();
    const { controller, winEmitter, swEmitter, docEmitter, elements } = harness;
    assert.equal(winEmitter.listenerCount("offline"), 1);
    assert.equal(winEmitter.listenerCount("online"), 1);
    assert.equal(winEmitter.listenerCount("beforeinstallprompt"), 1);
    assert.equal(winEmitter.listenerCount("appinstalled"), 1);
    assert.equal(winEmitter.listenerCount(STORAGE_PRESSURE_EVENT), 1);
    assert.equal(swEmitter.listenerCount("message"), 1);
    assert.equal(docEmitter.listenerCount("error"), 1);
    assert.equal(elements.installBtn.clickListeners, 1);
    assert.equal(elements.updateBtn.clickListeners, 1);
    assert.equal(elements.dataUpdateBtn.clickListeners, 1);
    await settle();

    controller.dispose();
    controller.dispose();
    assert.equal(winEmitter.listenerCount("offline"), 0);
    assert.equal(winEmitter.listenerCount("online"), 0);
    assert.equal(winEmitter.listenerCount("beforeinstallprompt"), 0);
    assert.equal(winEmitter.listenerCount("appinstalled"), 0);
    assert.equal(winEmitter.listenerCount(STORAGE_PRESSURE_EVENT), 0);
    assert.equal(swEmitter.listenerCount("message"), 0);
    assert.equal(docEmitter.listenerCount("error"), 0);
    assert.equal(elements.installBtn.clickListeners, 0);
    assert.equal(elements.updateBtn.clickListeners, 0);
    assert.equal(elements.dataUpdateBtn.clickListeners, 0);
    assert.equal(harness.unsubscribeCalls(), 1);

    const stateAfterDispose = controller.getState();
    winEmitter.emit("offline", {});
    winEmitter.emit(STORAGE_PRESSURE_EVENT, { detail: { pressure: true } });
    controller.handleServiceWorkerMessage({
      type: SW_MESSAGE_TYPES.SW_DATA_UPDATED,
      payload: { compatible: true },
    });
    controller.dispatch({ type: "navigator-online", online: false });
    assert.equal(controller.getState(), stateAfterDispose);
  });

  it("renders updates from the initial update-state probe and tolerates failures", async () => {
    const harness = createHarness({
      getUpdateState: async () =>
        baseUpdateState({ waiting: true, waitingReleaseId: "release-initial" }),
    });
    await settle();
    assert.equal(harness.controller.getState().updateReady, true);
    assert.equal(harness.controller.getState().updateReleaseId, "release-initial");
    assert.equal(harness.elements.updateBtn.el.hidden, false);
    assert.equal(
      harness.elements.updateBtn.el.dataset?.releaseId,
      "release-initial",
    );
    harness.controller.dispose();

    const failing = createHarness({
      getUpdateState: async () => {
        throw new Error("sw unavailable");
      },
      persisted: async () => {
        throw new Error("storage unavailable");
      },
    });
    await settle();
    assert.equal(failing.controller.getState().updateReady, false);
    assert.equal(failing.controller.getState().persistentStorage, null);
  });

  it("boots the default controller only once and recreates it after disposal", async () => {
    const options = {
      win: null,
      doc: null,
      nav: null,
      storageManager: null,
      subscribeUpdateState: () => () => {},
      getUpdateState: async () => baseUpdateState(),
    };
    const initial = initPwaExperience(options);
    assert.equal(initPwaExperience(options), initial);
    disposePwaExperience();
    const recreated = initPwaExperience(options);
    assert.notEqual(recreated, initial);
    disposePwaExperience();
  });
});

describe("PWA offline UX shell wiring", () => {
  const indexHtml = fs.readFileSync(path.join(REPO_ROOT, "web/index.html"), "utf8");
  const pwaCss = fs.readFileSync(
    path.join(REPO_ROOT, "web/styles/pwa.css"),
    "utf8",
  );
  const shellCss = fs.readFileSync(
    path.join(REPO_ROOT, "web/styles/shell.css"),
    "utf8",
  );
  const landingCss = fs.readFileSync(
    path.join(REPO_ROOT, "web/styles/landing.css"),
    "utf8",
  );

  it("wires the PWA status region and IDs into the HTML shell", () => {
    assert.ok(indexHtml.includes('id="pwa-experience"'));
    for (const id of [
      "pwa-status",
      "pwa-status-text",
      "pwa-install-btn",
      "pwa-update-btn",
      "pwa-data-update-btn",
      "pwa-storage-notice",
    ]) {
      assert.ok(indexHtml.includes(`id="${id}"`), `missing #${id}`);
    }
    assert.ok(indexHtml.includes('rel="manifest"'));
    assert.ok(indexHtml.includes('name="apple-mobile-web-app-capable"'));
    assert.ok(indexHtml.includes('name="apple-mobile-web-app-status-bar-style"'));
    assert.ok(indexHtml.includes('name="apple-mobile-web-app-title"'));
  });

  it("integrates the PWA status experience into the topbar instead of a floating overlay", () => {
    const topbarStart = indexHtml.indexOf('id="boot-topbar"');
    const slotIndex = indexHtml.indexOf('data-pwa-topbar-slot="boot"', topbarStart);
    const experienceIndex = indexHtml.indexOf('id="pwa-experience"', topbarStart);
    const topbarEnd = indexHtml.indexOf("</header>", topbarStart);
    assert.ok(topbarStart >= 0 && topbarEnd > topbarStart);
    assert.ok(
      slotIndex > topbarStart && slotIndex < experienceIndex && experienceIndex < topbarEnd,
      "PWA experience must live inside the topbar slot, not as a floating overlay",
    );
    for (const id of [
      "pwa-status",
      "pwa-install-btn",
      "pwa-update-btn",
      "pwa-data-update-btn",
      "pwa-storage-notice",
    ]) {
      assert.match(
        indexHtml,
        new RegExp(`id="${id}"[\\s\\S]{0,320}?aria-label=`),
        `#${id} must keep an accessible aria-label`,
      );
      assert.match(
        indexHtml,
        new RegExp(`id="${id}"[\\s\\S]{0,320}?title=`),
        `#${id} must keep an accessible title`,
      );
    }
    assert.ok(
      indexHtml.includes('class="pwa-label-compact"'),
      "Compact mobile labels must be present for Install/Update/Refresh/Storage",
    );
  });

  it("renders an accessible install icon and compacts Install to an icon-only mobile button", () => {
    const buttonStart = indexHtml.indexOf('id="pwa-install-btn"');
    assert.ok(buttonStart >= 0, "expected #pwa-install-btn in the HTML shell");
    const buttonEnd = indexHtml.indexOf("</button>", buttonStart);
    assert.ok(buttonEnd > buttonStart, "expected closing tag for #pwa-install-btn");
    const buttonMarkup = indexHtml.slice(buttonStart, buttonEnd);
    assert.match(
      buttonMarkup,
      /<svg\b[\s\S]*?class="[^"]*\btopbar-action-icon\b[^"]*\bpwa-install-icon\b[^"]*"/s,
      "Install must render the shared topbar action icon SVG",
    );
    assert.match(
      buttonMarkup,
      /<svg\b[\s\S]*?viewBox="0 0 24 24"[\s\S]*?aria-hidden="true"[\s\S]*?<path\b/s,
      "Install icon must be a decorative accessible SVG glyph",
    );
    assert.match(buttonMarkup, /class="pwa-label-full"/);
    assert.match(buttonMarkup, /class="pwa-label-compact"/);
    assert.match(
      indexHtml,
      /id="pwa-install-btn"[\s\S]{0,320}?aria-label="Install app"/,
      "#pwa-install-btn must keep its accessible name on the icon-only state",
    );
    assert.match(
      indexHtml,
      /id="pwa-install-btn"[\s\S]{0,480}?title="Install app"/,
      "#pwa-install-btn must keep its title on the icon-only state",
    );

    const extractMediaBlocks = (css: string, condition: string): string[] => {
      const blocks: string[] = [];
      let cursor = 0;
      while (cursor < css.length) {
        const start = css.indexOf("@media", cursor);
        if (start < 0) break;
        const open = css.indexOf("{", start);
        if (open < 0) break;
        let depth = 0;
        let end = open;
        for (; end < css.length; end += 1) {
          if (css[end] === "{") depth += 1;
          else if (css[end] === "}") {
            depth -= 1;
            if (depth === 0) break;
          }
        }
        const header = css.slice(start, open).replace(/\s+/g, " ");
        if (header.includes(condition)) {
          blocks.push(css.slice(open + 1, end));
        }
        cursor = end + 1;
      }
      return blocks;
    };
    const mobileCss = extractMediaBlocks(pwaCss, "(max-width: 960px)").join("\n");
    assert.ok(mobileCss.length > 0, "expected compact mobile PWA styling");
    assert.match(
      mobileCss,
      /\.pwa-action-btn\.pwa-install-btn\s*\{[^}]*gap:\s*0;[^}]*min-width:\s*var\(--topbar-control-height[^}]*font-size:\s*0;/s,
      "mobile Install control must compact to an icon-only control with the shared height floor and zero text spacing",
    );
    assert.match(
      mobileCss,
      /\.pwa-action-btn\.pwa-install-btn \.pwa-label-full,\s*\.pwa-action-btn\.pwa-install-btn \.pwa-label-compact\s*\{[^}]*display:\s*none;/s,
      "mobile Install control must hide its text labels rather than relying on text overflow",
    );
    assert.match(
      mobileCss,
      /\.pwa-action-btn\.pwa-install-btn \.pwa-install-icon\s*\{[^}]*width:\s*1\.05rem;[^}]*height:\s*1\.05rem;/s,
      "mobile Install icon must match the compact topbar action icon dimensions",
    );
  });

  it("loads PWA styles on Home and provides static fallback and error visuals", () => {
    assert.ok(landingCss.includes('@import "./pwa.css";'));
    assert.ok(landingCss.includes('&[data-img-state="fallback"]'));
    assert.ok(pwaCss.includes('.bootcamp-chain-art-link[data-art-img-error="true"]'));
    assert.match(
      pwaCss,
      /\.topbar-pwa-slot\s*\{[^}]*display:\s*flex/,
      "PWA slot must flow inline inside the topbar",
    );
    assert.doesNotMatch(
      pwaCss,
      /\.pwa-experience\s*\{[^}]*position:\s*(?:fixed|absolute)/,
      "PWA experience must never be positioned as a floating overlay",
    );
    assert.match(
      pwaCss,
      /\.pwa-connection-pill\s*\{[^}]*background:/,
      "Online connection pill must render a green status treatment",
    );
    assert.match(
      pwaCss,
      /\.pwa-connection-pill\[data-connection="offline"\]\s*\{[^}]*background:/,
      "Offline connection pill must render a red status treatment",
    );
    assert.match(
      pwaCss,
      /@media\s*\(max-width:\s*680px\)[\s\S]*?#pwa-status-text\s*\{[^}]*display:\s*none/,
      "Mobile must collapse the connection status to a compact green/red indicator",
    );
    assert.match(
      pwaCss,
      /\.pwa-label-compact\s*\{[^}]*display:\s*inline/,
      "Action buttons must show compact topbar labels",
    );
    assert.match(
      pwaCss,
      /\.pwa-label-full\s*\{[^}]*display:\s*none/,
      "Verbose labels must stay hidden inside the compact topbar",
    );
    assert.match(
      pwaCss,
      /\.topbar-pwa-slot\s*\{[^}]*flex:\s*0\s+0\s+auto/,
      "PWA slot must keep its intrinsic control width instead of shrinking below content",
    );
    assert.match(
      pwaCss,
      /\.pwa-experience\s*\{[^}]*flex-wrap:\s*nowrap/,
      "PWA notices must stay on one line instead of wrapping internally under a squeezed slot",
    );
    assert.ok(
      !/animation\s*:[^;]*\binfinite\b/i.test(pwaCss),
      "PWA status UI must not run infinite animations at rest",
    );
  });

  it("keeps the topbar responsive with a PWA slot across tablet and landscape widths", () => {
    const topbarRule = shellCss.match(/\.topbar\s*\{[^}]*\}/)?.[0] ?? "";
    assert.match(
      topbarRule,
      /display:\s*grid/,
      "topbar must use a deterministic CSS grid row/column assignment",
    );
    assert.match(
      topbarRule,
      /grid-template-areas:\s*"brand search pwa actions"/,
      "wide desktop must tile brand, search, PWA, and actions on one deterministic row",
    );
    assert.match(
      pwaCss,
      /\.topbar-pwa-slot\s*\{[^}]*min-width:\s*max-content/,
      "PWA slot must keep its full intrinsic control width instead of reserving a smaller phantom slot",
    );
    assert.match(
      shellCss,
      /\.topbar\s*\{[^}]*column-gap:\s*var\(--action-gap\)/,
      "topbar column gaps must match the shared button action gap so PWA and nav controls tile uniformly",
    );
    assert.match(
      pwaCss,
      /\.pwa-experience\s*\{[^}]*gap:\s*var\(--action-gap/,
      "PWA controls must use the same inter-button gap as nav actions",
    );
    assert.match(
      pwaCss,
      /@media\s*\(max-width:\s*(?:1185|1200|1360)px\)[\s\S]*?\.tab-btn:not\(\.shortcuts-help-btn\)[\s\S]*?font-size:\s*0/,
      "tablet/landscape widths must collapse nav links to icon-only controls to make room for PWA controls",
    );
    assert.match(
      pwaCss,
      /@media\s*\(max-height:\s*520px\)[\s\S]*?\.pwa-connection-pill\s*\{[^}]*width:\s*var\(--topbar-control-height/,
      "short landscape viewports must collapse the connection pill to a square indicator",
    );
    assert.match(
      shellCss,
      /@media\s*\(max-height:\s*520px\)[\s\S]*?--topbar-control-height:/,
      "short landscape viewports must compact shared topbar control sizing",
    );
    assert.match(
      pwaCss,
      /@media\s*\(max-height:\s*520px\)[\s\S]*?\.pwa-pill,\s*\.pwa-action-btn/,
      "short landscape viewports must compact PWA controls alongside nav actions",
    );
  });

  it("tiles topbar groups deterministically without phantom gaps or PWA wrapping across viewports and states", () => {
    const topbarRule = shellCss.match(/\.topbar\s*\{[^}]*\}/)?.[0] ?? "";
    assert.ok(topbarRule.length > 0, "expected a base .topbar rule");
    assert.doesNotMatch(
      topbarRule,
      /justify-content:\s*space-between/,
      "topbar must not distribute leftover width into phantom gaps with space-between",
    );
    const searchRule = shellCss.match(/\.topbar-search-cluster\s*\{[^}]*\}/)?.[0] ?? "";
    assert.ok(searchRule.length > 0, "expected a base .topbar-search-cluster rule");
    assert.doesNotMatch(
      searchRule,
      /max-width:\s*\d+px/,
      "topbar search must grow to absorb free space at wide desktop widths instead of capping width and leaving phantom gaps",
    );
    assert.doesNotMatch(
      pwaCss,
      /\.topbar-pwa-slot\s*\{[^}]*margin-left:\s*auto/,
      "PWA slot must not insert auto-margin gaps; the grid tracks keep groups tiled",
    );

    for (const label of Object.values(TOPBAR_PWA_COMPACT_LABELS)) {
      assert.ok(
        indexHtml.includes(`>${label}<`),
        `expected compact PWA notice label "${label}" in index.html`,
      );
    }

    const viewportStates: Array<{
      width: number;
      height: number;
      states: TopbarPwaState[];
    }> = [
      { width: 305, height: 521, states: TOPBAR_PWA_STATES },
      { width: 305, height: 800, states: TOPBAR_PWA_STATES },
      { width: 311, height: 800, states: TOPBAR_PWA_STATES },
      { width: 320, height: 320, states: TOPBAR_PWA_STATES },
      { width: 320, height: 568, states: TOPBAR_PWA_STATES },
      { width: 360, height: 640, states: TOPBAR_PWA_STATES },
      { width: 375, height: 320, states: TOPBAR_PWA_STATES },
      { width: 375, height: 500, states: TOPBAR_PWA_STATES },
      { width: 375, height: 521, states: TOPBAR_PWA_STATES },
      { width: 381, height: 320, states: TOPBAR_PWA_STATES },
      { width: 381, height: 500, states: TOPBAR_PWA_STATES },
      { width: 381, height: 844, states: TOPBAR_PWA_STATES },
      { width: 382, height: 320, states: TOPBAR_PWA_STATES },
      { width: 383, height: 320, states: TOPBAR_PWA_STATES },
      { width: 384, height: 320, states: TOPBAR_PWA_STATES },
      { width: 390, height: 844, states: TOPBAR_PWA_STATES },
      { width: 410, height: 844, states: TOPBAR_PWA_STATES },
      { width: 411, height: 844, states: TOPBAR_PWA_STATES },
      { width: 433, height: 844, states: TOPBAR_PWA_STATES },
      { width: 434, height: 844, states: TOPBAR_PWA_STATES },
      { width: 439, height: 800, states: TOPBAR_PWA_STATES },
      { width: 440, height: 800, states: TOPBAR_PWA_STATES },
      { width: 441, height: 320, states: TOPBAR_PWA_STATES },
      { width: 441, height: 500, states: TOPBAR_PWA_STATES },
      { width: 441, height: 800, states: TOPBAR_PWA_STATES },
      { width: 458, height: 320, states: TOPBAR_PWA_STATES },
      { width: 459, height: 320, states: TOPBAR_PWA_STATES },
      { width: 480, height: 800, states: TOPBAR_PWA_STATES },
      { width: 481, height: 800, states: TOPBAR_PWA_STATES },
      { width: 500, height: 800, states: TOPBAR_PWA_STATES },
      { width: 516, height: 800, states: TOPBAR_PWA_STATES },
      { width: 517, height: 800, states: TOPBAR_PWA_STATES },
      { width: 520, height: 800, states: TOPBAR_PWA_STATES },
      { width: 521, height: 320, states: TOPBAR_PWA_STATES },
      { width: 521, height: 800, states: TOPBAR_PWA_STATES },
      { width: 522, height: 320, states: TOPBAR_PWA_STATES },
      { width: 522, height: 521, states: TOPBAR_PWA_STATES },
      { width: 522, height: 800, states: TOPBAR_PWA_STATES },
      { width: 568, height: 320, states: TOPBAR_PWA_STATES },
      { width: 600, height: 800, states: TOPBAR_PWA_STATES },
      { width: 601, height: 800, states: TOPBAR_PWA_STATES },
      { width: 650, height: 800, states: TOPBAR_PWA_STATES },
      { width: 681, height: 1024, states: TOPBAR_PWA_STATES },
      { width: 736, height: 414, states: TOPBAR_PWA_STATES },
      { width: 768, height: 1024, states: TOPBAR_PWA_STATES },
      { width: 812, height: 375, states: TOPBAR_PWA_STATES },
      { width: 844, height: 390, states: TOPBAR_PWA_STATES },
      { width: 900, height: 800, states: TOPBAR_PWA_STATES },
      { width: 921, height: 800, states: TOPBAR_PWA_STATES },
      { width: 924, height: 800, states: TOPBAR_PWA_STATES },
      { width: 926, height: 800, states: TOPBAR_PWA_STATES },
      { width: 927, height: 800, states: TOPBAR_PWA_STATES },
      { width: 960, height: 800, states: TOPBAR_PWA_STATES },
      { width: 961, height: 800, states: TOPBAR_PWA_STATES },
      { width: 1000, height: 800, states: TOPBAR_PWA_STATES },
      { width: 1001, height: 800, states: TOPBAR_PWA_STATES },
      { width: 1024, height: 768, states: TOPBAR_PWA_STATES },
      { width: 1440, height: 900, states: TOPBAR_PWA_STATES },
      { width: 2560, height: 1440, states: TOPBAR_PWA_STATES },
    ];

    const scenarios: TopbarScenario[] = viewportStates.flatMap(
      ({ width, height, states }) =>
        states.map((state) => ({
          name: `${width}x${height} ${state}`,
          width,
          height,
          state,
          intrinsic: topbarIntrinsicFor(width, height),
        })),
    );

    const failures: string[] = [];
    const fail = (scenario: TopbarScenario, message: string): void => {
      failures.push(`${scenario.name}: ${message}`);
    };

    for (const scenario of scenarios) {
      let geometry: TopbarGeometry;
      try {
        geometry = computeTopbarGeometry(
          { shell: shellCss, pwa: pwaCss },
          scenario,
        );
      } catch (err) {
        fail(scenario, err instanceof Error ? err.message : String(err));
        continue;
      }
      const pwaIntrinsic = scenario.intrinsic.pwa[scenario.state];

      for (const declaration of geometry.brandFlexDeclarations) {
        const [prop, rawValue] = declaration.split(":");
        const value = rawValue.trim();
        if (prop.trim() === "flex-grow") {
          if (Number(value) > 0) {
            fail(scenario, `brand flex-grow creates empty internal space (${declaration})`);
          }
          continue;
        }
        const grow = Number(value.split(/\s+/)[0]);
        if (Number.isFinite(grow) && grow > 0) {
          fail(scenario, `brand flex creates empty internal space (${declaration})`);
        }
      }

      if (geometry.overflow > 0.6) {
        fail(scenario, `grid overflows by ${geometry.overflow.toFixed(2)}px`);
      }
      if (geometry.rows < 1 || geometry.rows > 2) {
        fail(scenario, `expected deterministic 1-2 rows, got ${geometry.rows}`);
      }
      const expectsFallback =
        scenario.state !== "compact" && scenario.width <= 521;
      if (scenario.state === "compact" && geometry.rows !== 1) {
        fail(
          scenario,
          `normal status/install topbar must stay on one row, got ${geometry.rows}`,
        );
      }
      if (expectsFallback) {
        if (geometry.rows !== 2) {
          fail(
            scenario,
            `optional PWA notice state must use the deterministic centered second row below 522px, got ${geometry.rows} row(s) (areas=${geometry.gridTemplateAreas})`,
          );
        }
        if (!geometry.gridTemplateAreas.includes('"pwa pwa pwa"')) {
          fail(
            scenario,
            `fallback must place the PWA cluster on a full-width second row (areas=${geometry.gridTemplateAreas})`,
          );
        }
        if (
          geometry.boxes.pwa.colStart !== 0 ||
          geometry.boxes.pwa.colEnd !== geometry.columns.length - 1 ||
          Math.abs(geometry.boxes.pwa.width - geometry.contentWidth) > 0.8
        ) {
          fail(
            scenario,
            `fallback PWA row must span the full topbar width (pwa=${geometry.boxes.pwa.width.toFixed(2)}px, content=${geometry.contentWidth.toFixed(2)}px)`,
          );
        }
        if (geometry.pwaJustifyContent !== "center") {
          fail(
            scenario,
            `fallback PWA row must be centered, got justify-content=${geometry.pwaJustifyContent}`,
          );
        }
      } else if (
        geometry.rows !== 1 ||
        geometry.gridTemplateAreas.trim() !== '"brand search pwa actions"'
      ) {
        fail(
          scenario,
          `single-row topbar must tile brand/search/pwa/actions, got ${geometry.rows} row(s) areas=${geometry.gridTemplateAreas}`,
        );
      }
      for (const item of ["brand", "search", "pwa", "actions"] as const) {
        const box = geometry.boxes[item];
        if (box.x < -0.6 || box.right > geometry.contentWidth + 0.6) {
          fail(
            scenario,
            `group "${item}" escapes the topbar content box (x=${box.x.toFixed(2)}, right=${box.right.toFixed(2)}, content=${geometry.contentWidth.toFixed(2)})`,
          );
        }
      }
      if (scenario.width <= 920 && !geometry.wordmarkHidden) {
        fail(
          scenario,
          `compact/tablet widths must use the logo-only brand for both static and app topbars (boot wordmark position=${geometry.brandTitlePosition}, clip-path=${geometry.brandTitleClipPath}; app wordmark position=${geometry.appWordmarkPosition}, clip-path=${geometry.appWordmarkClipPath})`,
        );
      }
      if (scenario.width > 920 && (geometry.brandTitleHidden || geometry.appWordmarkHidden)) {
        fail(
          scenario,
          `desktop widths must keep the visible brand wordmark (boot hidden=${geometry.brandTitleHidden}, app hidden=${geometry.appWordmarkHidden})`,
        );
      }
      if (Math.abs(geometry.boxes.brand.width - scenario.intrinsic.brand) > 0.6) {
        fail(
          scenario,
          `brand box ${geometry.boxes.brand.width.toFixed(2)}px exposes ${(
            geometry.boxes.brand.width - scenario.intrinsic.brand
          ).toFixed(2)}px internal gap`,
        );
      }
      if (geometry.boxes.pwa.width + 0.6 < pwaIntrinsic) {
        fail(
          scenario,
          `PWA slot ${geometry.boxes.pwa.width.toFixed(2)}px is narrower than its ${pwaIntrinsic.toFixed(2)}px controls`,
        );
      }
      if (geometry.brandMinWidth !== "max-content") {
        fail(
          scenario,
          `brand track may shrink below its content (min-width=${geometry.brandMinWidth || "unset"})`,
        );
      }
      if (geometry.brandLinkMinWidth !== "max-content") {
        fail(
          scenario,
          `brand link may shrink below its content (min-width=${geometry.brandLinkMinWidth || "unset"})`,
        );
      }
      if (geometry.pwaExperienceFlexWrap !== "nowrap") {
        fail(
          scenario,
          `PWA controls may wrap internally (flex-wrap=${geometry.pwaExperienceFlexWrap})`,
        );
      }
      if (!/^0\s+0\s+auto/.test(geometry.pwaSlotFlex.trim())) {
        fail(
          scenario,
          `PWA slot must not shrink or grow (flex=${geometry.pwaSlotFlex || "unset"})`,
        );
      }
      if (geometry.pwaSlotMinWidth !== "max-content") {
        fail(
          scenario,
          `PWA slot min-width must be max-content (got ${geometry.pwaSlotMinWidth})`,
        );
      }
      if (geometry.searchBoxWidth < geometry.searchMinWidth - 0.4 || geometry.searchBoxWidth <= 0) {
        fail(
          scenario,
          `search box ${geometry.searchBoxWidth.toFixed(2)}px below grid min ${geometry.searchMinWidth}`,
        );
      }
      if (
        geometry.searchInputPaddingLeft <= 0 ||
        geometry.searchInputPaddingRight <= 0 ||
        geometry.searchInputBorderLeft <= 0 ||
        geometry.searchInputBorderRight <= 0
      ) {
        fail(
          scenario,
          `search input chrome was not resolved (padding=${geometry.searchInputPaddingLeft}/${geometry.searchInputPaddingRight}, border=${geometry.searchInputBorderLeft}/${geometry.searchInputBorderRight})`,
        );
      }
      // Usable editable text area after input padding, borders, and the
      // desktop shortcut-hint reservation. Normal compact phones retain at
      // least a small editable area; extra PWA states in the portrait
      // transition bands must keep a full usable search field.
      const minSearchContentWidth =
        scenario.state !== "compact" &&
        scenario.height > 520 &&
        scenario.width >= 381 &&
        scenario.width <= 600
          ? 64
          : 48;
      if (geometry.searchInputContentWidth < minSearchContentWidth - 0.01) {
        fail(
          scenario,
          `search input content area ${geometry.searchInputContentWidth.toFixed(2)}px is below the usable ${minSearchContentWidth}px minimum (outer=${geometry.searchBoxWidth.toFixed(2)}px, padding=${geometry.searchInputPaddingLeft.toFixed(2)}+${geometry.searchInputPaddingRight.toFixed(2)}px, border=${geometry.searchInputBorderLeft.toFixed(2)}+${geometry.searchInputBorderRight.toFixed(2)}px)`,
        );
      }

      const pwaSpansRow =
        geometry.boxes.pwa.colStart === 0 &&
        geometry.boxes.pwa.colEnd === geometry.columns.length - 1 &&
        geometry.boxes.pwa.width > pwaIntrinsic + 0.6;
      if (pwaSpansRow && geometry.pwaJustifyContent !== "center") {
        fail(
          scenario,
          `full-row PWA cluster must be centered, got justify-content=${geometry.pwaJustifyContent}`,
        );
      }

      for (let r = 0; r < geometry.rowGaps.length; r += 1) {
        const gaps = geometry.rowGaps[r];
        for (const gap of gaps) {
          if (gap < -0.2) {
            fail(scenario, `row ${r + 1} controls overlap by ${(-gap).toFixed(2)}px`);
          }
          if (Math.abs(gap - geometry.columnGap) > 0.8) {
            fail(
              scenario,
              `row ${r + 1} group gap ${gap.toFixed(2)}px does not match the shared ${geometry.columnGap.toFixed(2)}px column gap (phantom spacer track)`,
            );
          }
        }
        if (gaps.length > 1) {
          const spread = Math.max(...gaps) - Math.min(...gaps);
          if (spread > 0.8) {
            fail(
              scenario,
              `row ${r + 1} has uneven group gaps: ${gaps.map((g) => g.toFixed(2)).join(", ")}`,
            );
          }
        }
      }
      for (const trailing of geometry.trailingGaps) {
        if (Math.abs(trailing) > 0.6) {
          fail(
            scenario,
            `row ends with ${trailing.toFixed(2)}px of dead trailing space instead of filling/tiling the row`,
          );
        }
      }
    }

    assert.deepEqual(
      failures,
      [],
      `topbar geometry violations:\n${failures.join("\n")}`,
    );
  });

  const assertAllComboViewportGeometry = (
    label: string,
    viewports: Array<[number, number]>,
  ): void => {
    const MIN_USABLE_SEARCH_CONTENT_PX = 48;
    const failures: string[] = [];
    for (const [width, height] of viewports) {
      for (const state of TOPBAR_PWA_STATES) {
        const scenario: TopbarScenario = {
          name: `${width}x${height} ${state}`,
          width,
          height,
          state,
          intrinsic: topbarIntrinsicFor(width, height),
        };
        const geometry = computeTopbarGeometry(
          { shell: shellCss, pwa: pwaCss },
          scenario,
        );
        const expectedRows =
          state !== "compact" && width <= 521 ? 2 : 1;
        if (
          geometry.searchInputContentWidth <
          MIN_USABLE_SEARCH_CONTENT_PX - 0.01
        ) {
          failures.push(
            `${scenario.name}: input content ${geometry.searchInputContentWidth.toFixed(2)}px < ${MIN_USABLE_SEARCH_CONTENT_PX}px (outer=${geometry.searchBoxWidth.toFixed(2)}px, padding=${geometry.searchInputPaddingLeft.toFixed(2)}+${geometry.searchInputPaddingRight.toFixed(2)}px, border=${geometry.searchInputBorderLeft.toFixed(2)}+${geometry.searchInputBorderRight.toFixed(2)}px)`,
          );
        }
        if (geometry.rows !== expectedRows) {
          failures.push(
            `${scenario.name}: expected ${expectedRows} row(s), got ${geometry.rows} (areas=${geometry.gridTemplateAreas})`,
          );
        }
        if (geometry.overflow > 0.6) {
          failures.push(
            `${scenario.name}: topbar grid overflows by ${geometry.overflow.toFixed(2)}px`,
          );
        }
        if (expectedRows === 2) {
          if (!geometry.gridTemplateAreas.includes("\"pwa pwa pwa\"")) {
            failures.push(
              `${scenario.name}: fallback must place the PWA cluster on its own full-width row (areas=${geometry.gridTemplateAreas})`,
            );
          }
          if (
            geometry.boxes.pwa.colStart !== 0 ||
            geometry.boxes.pwa.colEnd !== geometry.columns.length - 1 ||
            Math.abs(geometry.boxes.pwa.width - geometry.contentWidth) > 0.8
          ) {
            failures.push(
              `${scenario.name}: fallback PWA row must span the full topbar width (pwa=${geometry.boxes.pwa.width.toFixed(2)}px, content=${geometry.contentWidth.toFixed(2)}px)`,
            );
          }
          if (geometry.pwaJustifyContent !== "center") {
            failures.push(
              `${scenario.name}: centered fallback row must center the PWA cluster (justify-content=${geometry.pwaJustifyContent})`,
            );
          }
        } else if (
          geometry.gridTemplateAreas.trim() !== '"brand search pwa actions"'
        ) {
          failures.push(
            `${scenario.name}: single-row topbar must tile brand/search/pwa/actions (areas=${geometry.gridTemplateAreas})`,
          );
        }
        for (const item of ["brand", "search", "pwa", "actions"] as const) {
          const box = geometry.boxes[item];
          if (box.x < -0.6 || box.right > geometry.contentWidth + 0.6) {
            failures.push(
              `${scenario.name}: group "${item}" escapes the topbar content box (x=${box.x.toFixed(2)}, right=${box.right.toFixed(2)}, content=${geometry.contentWidth.toFixed(2)})`,
            );
          }
        }
        if (geometry.pwaExperienceFlexWrap !== "nowrap") {
          failures.push(
            `${scenario.name}: PWA controls may wrap internally (flex-wrap=${geometry.pwaExperienceFlexWrap})`,
          );
        }
        if (width <= 920 && !geometry.wordmarkHidden) {
          failures.push(
            `${scenario.name}: compact/tablet widths must hide both static and app wordmarks (boot position=${geometry.brandTitlePosition}, clip=${geometry.brandTitleClipPath}; app position=${geometry.appWordmarkPosition}, clip=${geometry.appWordmarkClipPath})`,
          );
        }
      }
    }
    assert.deepEqual(
      failures,
      [],
      `${label}:\n${failures.join("\n")}`,
    );
  };

  it("guarantees usable search content and centered fallbacks for every PWA notice combination in portrait bands", () => {
    assertAllComboViewportGeometry("portrait usable search regression", [
      [305, 521],
      [305, 568],
      [305, 800],
      [306, 800],
      [307, 800],
      [308, 800],
      [309, 800],
      [310, 800],
      [311, 800],
      [320, 568],
      [360, 640],
      [375, 521],
      [381, 844],
      [390, 844],
      [410, 844],
      [440, 800],
      [441, 800],
      [481, 800],
      [500, 800],
      [516, 800],
      [520, 800],
      [521, 800],
      [522, 521],
      [522, 800],
    ]);
  });

  it("guarantees usable search content and centered fallbacks for every PWA notice combination in short-landscape narrow bands", () => {
    assertAllComboViewportGeometry("short-landscape usable search regression", [
      [320, 320],
      [375, 320],
      [375, 500],
      [381, 320],
      [381, 500],
      [382, 320],
      [383, 320],
      [384, 320],
      [441, 320],
      [441, 500],
      [458, 320],
      [459, 320],
      [521, 320],
      [522, 320],
      [568, 320],
      [736, 414],
      [812, 375],
      [844, 390],
    ]);
  });

  it("keeps >=48px editable search, single-row compact, and logo-only brand across the dense 305-630px sweep", () => {
    const viewports: Array<[number, number]> = [];
    for (let width = 305; width <= 630; width += 1) {
      for (const height of [320, 500, 800]) {
        viewports.push([width, height]);
      }
    }
    assertAllComboViewportGeometry("dense 305-630px all-state sweep", viewports);
  });

  it("uses deterministic grid row assignments in narrow landscape and compact phones", () => {
    const extractMediaBlocks = (css: string, condition: string): string[] => {
      const blocks: string[] = [];
      let cursor = 0;
      while (cursor < css.length) {
        const start = css.indexOf("@media", cursor);
        if (start < 0) break;
        const open = css.indexOf("{", start);
        if (open < 0) break;
        let depth = 0;
        let end = open;
        for (; end < css.length; end += 1) {
          if (css[end] === "{") depth += 1;
          else if (css[end] === "}") {
            depth -= 1;
            if (depth === 0) break;
          }
        }
        const header = css.slice(start, open).replace(/\s+/g, " ");
        if (header.includes(condition)) {
          blocks.push(css.slice(open + 1, end));
        }
        cursor = end + 1;
      }
      return blocks;
    };
    const landscape = extractMediaBlocks(
      shellCss,
      "(max-width: 860px) and (max-height: 520px)",
    ).join("\n");
    assert.ok(landscape.length > 0, "expected compact landscape topbar rules");
    assert.match(
      landscape,
      /\.topbar\s*\{[^}]*grid-template-areas:\s*"brand search pwa actions"/s,
      "landscape topbar must use a deterministic single-row grid assignment",
    );
    assert.match(
      landscape,
      /\.topbar\s*\{[^}]*grid-template-columns:\s*auto minmax\(40px, 1fr\) auto auto/s,
      "landscape search must keep a shrinkable grid track instead of flex-basis collapse",
    );
    const assertNoticeFallbackSelectors = (block: string, band: string): void => {
      assert.match(
        block,
        /grid-template-areas:\s*"brand search actions"\s*"pwa pwa pwa"/s,
        `${band} must let search absorb slack on row 1 and center the PWA cluster on row 2 without spacer columns`,
      );
      for (const id of [
        "pwa-update-btn",
        "pwa-data-update-btn",
        "pwa-storage-notice",
      ]) {
        assert.ok(
          block.includes(`.topbar:has(#${id}:not([hidden]))`),
          `${band} fallback must match any visible optional notice (${id})`,
        );
      }
      assert.match(
        block,
        /justify-content:\s*center/,
        `${band} fallback must center the PWA second row`,
      );
    };
    const narrowAll = extractMediaBlocks(
      shellCss,
      "(max-width: 521px) and (max-height: 520px)",
    ).join("\n");
    assertNoticeFallbackSelectors(
      narrowAll,
      "narrow landscape notice fallback",
    );
    const narrowPortrait = extractMediaBlocks(
      shellCss,
      "(max-width: 521px) and (min-height: 521px)",
    ).join("\n");
    assertNoticeFallbackSelectors(
      narrowPortrait,
      "narrow portrait notice fallback",
    );
    const pwaLandscape = extractMediaBlocks(
      pwaCss,
      "(max-width: 860px) and (max-height: 520px)",
    ).join("\n");
    assert.ok(pwaLandscape.length > 0, "expected compact landscape PWA styling");
    assert.doesNotMatch(
      pwaLandscape,
      /order:\s*3/,
      "landscape PWA controls must be placed by grid areas, not fragile flex order",
    );
  });

  it("normalizes topbar PWA and navigation control height and typography", () => {
    assert.match(
      shellCss,
      /\.tab-btn\s*\{[^}]*height:\s*var\(--topbar-control-height/,
      "topbar nav buttons must use the shared control height token",
    );
    assert.match(
      shellCss,
      /\.tab-btn\s*\{[^}]*font-size:\s*var\(--topbar-control-font-size/,
      "topbar nav buttons must use the shared control font-size token",
    );
    assert.match(
      shellCss,
      /:root\s*\{[^}]*--topbar-control-padding-x:/,
      "topbar controls must share a horizontal padding token",
    );
    assert.match(
      shellCss,
      /\.tab-btn\s*\{[^}]*padding:\s*0\s+var\(--topbar-control-padding-x/,
      "topbar nav buttons must use the shared horizontal padding token",
    );
    assert.match(
      pwaCss,
      /\.pwa-pill,\s*\.pwa-action-btn\s*\{[^}]*height:\s*var\(--topbar-control-height/,
      "PWA status/install/update controls must use the same control height token as nav buttons",
    );
    assert.match(
      pwaCss,
      /\.pwa-pill,\s*\.pwa-action-btn\s*\{[^}]*font-size:\s*var\(--topbar-control-font-size/,
      "PWA controls must use the same control typography token as nav buttons",
    );
    assert.match(
      pwaCss,
      /\.pwa-pill,\s*\.pwa-action-btn\s*\{[^}]*padding:\s*0\s+var\(--topbar-control-padding-x/,
      "PWA controls must use the shared horizontal padding token as nav buttons",
    );
    assert.match(
      pwaCss,
      /\.pwa-connection-pill\s*\{[^}]*width:\s*var\(--topbar-control-height/,
      "compact PWA connection indicator must stay square at the shared control height",
    );
  });

  it("uses a logo-only brand on compact/tablet widths and keeps the wordmark accessible", () => {
    const extractMediaBlocks = (css: string, condition: string): string[] => {
      const blocks: string[] = [];
      let cursor = 0;
      while (cursor < css.length) {
        const start = css.indexOf("@media", cursor);
        if (start < 0) break;
        const open = css.indexOf("{", start);
        if (open < 0) break;
        let depth = 0;
        let end = open;
        for (; end < css.length; end += 1) {
          if (css[end] === "{") depth += 1;
          else if (css[end] === "}") {
            depth -= 1;
            if (depth === 0) break;
          }
        }
        const header = css.slice(start, open).replace(/\s+/g, " ");
        if (header.includes(condition)) {
          blocks.push(css.slice(open + 1, end));
        }
        cursor = end + 1;
      }
      return blocks;
    };
    assert.match(
      indexHtml,
      /id="boot-brand-link"[\s\S]{0,160}?aria-label="YGO Card Compiler home"/,
      "compact logo-only brand link must preserve an accessible name",
    );
    assert.match(
      indexHtml,
      /id="boot-brand-link"[\s\S]{0,220}?title="YGO Card Compiler"/,
      "compact logo-only brand link must preserve an accessible title",
    );
    const compactBrand = extractMediaBlocks(shellCss, "(max-width: 920px)").join("\n");
    assert.ok(compactBrand.length > 0, "expected compact/tablet brand rules");
    assert.match(
      compactBrand,
      /\.brand-title,\s*\.brand-home-link\s*>\s*h1\s*\{[^}]*position:\s*absolute;[^}]*width:\s*1px;[^}]*height:\s*1px;[^}]*overflow:\s*hidden;[^}]*clip-path:\s*inset\(50%\);/s,
      "compact/tablet widths must visually hide both the static and app-topbar wordmarks and render the logo only",
    );
    assert.doesNotMatch(
      shellCss,
      /(?:brand-title|brand-home-link\s*>\s*h1)[^}]*clip-path:\s*none/s,
      "no compact rule may restore the wordmark over the logo-only brand",
    );
    const appRs = fs.readFileSync(
      path.join(REPO_ROOT, "crates/ygo-psct-wasm/src/app.rs"),
      "utf8",
    );
    const appTopbarStart = appRs.indexOf('header { class: "topbar"');
    const appBrandEnd = appRs.indexOf("topbar-search-cluster", appTopbarStart);
    const appBrandMarkup = appRs.slice(appTopbarStart, appBrandEnd);
    assert.ok(
      appTopbarStart >= 0 && appBrandEnd > appTopbarStart,
      "expected the Dioxus app topbar brand markup",
    );
    assert.match(
      appBrandMarkup,
      /class:\s*"brand-home-link"[\s\S]*?"aria-label":\s*"YGO Card Compiler home"[\s\S]*?title:\s*"YGO Card Compiler"/,
      "app topbar brand link must keep an accessible name and title when the wordmark is visually hidden",
    );
    assert.match(
      appBrandMarkup,
      /h1\s*\{\s*class:\s*"brand-title"\s*,\s*"YGO Card Compiler"\s*\}/s,
      "app topbar wordmark must carry the shared .brand-title contract hidden at compact widths",
    );
    const compactPhones = extractMediaBlocks(shellCss, "(max-width: 600px)").join("\n");
    assert.ok(compactPhones.length > 0, "expected compact-phone topbar rules");
    assert.match(
      compactPhones,
      /--topbar-control-height:\s*1\.7rem/,
      "compact phones must share the shrunk control height token across PWA and nav buttons",
    );
    const phoneDefault = extractMediaBlocks(shellCss, "(max-width: 680px)").join("\n");
    assert.match(
      phoneDefault,
      /\.topbar\s*\{[^}]*grid-template-columns:\s*auto minmax\(32px, 1fr\) auto auto/s,
      "compact phone topbar must keep brand, search, PWA, and actions on one row with shrinkable search",
    );
    assert.equal(
      extractMediaBlocks(shellCss, "(max-width: 680px) and (min-height: 521px)").length,
      0,
      "compact phone normal topbar must not use a two-row grid assignment",
    );
  });

  it("routes Bootcamp chain artwork through the shared placeholder-first artwork lifecycle", () => {
    const bootcampRs = fs.readFileSync(
      path.join(
        REPO_ROOT,
        "crates/ygo-psct-wasm/src/components/bootcamp.rs",
      ),
      "utf8",
    );
    assert.ok(
      bootcampRs.includes("resolve_card_placeholder_url"),
      "chain artwork must resolve a compiler placeholder for uncached/offline rendering",
    );
    const chainImgStart = bootcampRs.indexOf("if let Some(url) = art_url {");
    const chainImgEnd = bootcampRs.indexOf(
      'class: "bootcamp-chain-art-img"',
      chainImgStart,
    );
    assert.ok(
      chainImgStart >= 0 && chainImgEnd > chainImgStart,
      "expected Bootcamp chain artwork img markup",
    );
    const chainImgMarkup = bootcampRs.slice(chainImgStart, chainImgEnd);
    for (const token of [
      'src: "{placeholder_url}"',
      '"data-artwork-url": "{url}"',
      '"data-fallback-src": "{placeholder_url}"',
      '"data-artwork-state": "placeholder"',
      'width: "52"',
      'height: "52"',
    ]) {
      assert.ok(
        chainImgMarkup.includes(token),
        `chain artwork img must carry ${token}`,
      );
    }
  });

  it("moves the PWA experience into the active app topbar slot when present", () => {
    const experience: PwaElementLike = { appendChild() {} };
    const appendedTo: string[] = [];
    const bootSlot: PwaElementLike = {
      appendChild() {
        appendedTo.push("boot");
      },
    };
    const appSlot: PwaElementLike = {
      appendChild() {
        appendedTo.push("app");
      },
    };
    const doc: PwaDocumentLike = {
      documentElement: { dataset: {} },
      getElementById(id: string) {
        return id === "pwa-experience" ? experience : null;
      },
      querySelector(selector: string) {
        if (selector === '[data-pwa-topbar-slot="app"]') return appSlot;
        if (selector === '[data-pwa-topbar-slot="boot"]') return bootSlot;
        return null;
      },
    };
    assert.equal(placePwaExperienceInTopbar(doc), true);
    assert.deepEqual(appendedTo, ["app"], "app topbar slot takes precedence");

    appendedTo.length = 0;
    const bootOnlyDoc: PwaDocumentLike = {
      getElementById(id: string) {
        return id === "pwa-experience" ? experience : null;
      },
      querySelector(selector: string) {
        return selector === '[data-pwa-topbar-slot="boot"]' ? bootSlot : null;
      },
    };
    assert.equal(placePwaExperienceInTopbar(bootOnlyDoc), true);
    assert.deepEqual(appendedTo, ["boot"], "static boot topbar slot is used before mount");

    appendedTo.length = 0;
    const rerenderedSlot: PwaElementLike = {
      appendChild() {
        appendedTo.push("app-remounted");
      },
    };
    const detachedDoc: PwaDocumentLike = {
      getElementById() {
        return null;
      },
      querySelector(selector: string) {
        return selector === '[data-pwa-topbar-slot="app"]'
          ? rerenderedSlot
          : null;
      },
    };
    assert.equal(
      placePwaExperienceInTopbar(detachedDoc),
      true,
      "detached experience must be re-attached after the boot topbar is removed or the app topbar re-renders",
    );
    assert.deepEqual(appendedTo, ["app-remounted"]);
  });
});
