import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { PWA_SPECULATIVE_WARM_HEADROOM_BYTES } from "../src/sw/protocol.ts";
import {
  SPECULATIVE_WARM_HEADROOM_BYTES,
  STORAGE_PRESSURE_EVENT,
  clearClientStoragePressureIfActive,
  computeQuotaSnapshot,
  connectionAllowsSpeculativeWarm,
  isQuotaExceededError,
  notifyClientStoragePressure,
  readPersistentStorageState,
  reportClientStoragePressureSnapshot,
  readStorageEstimate,
  requestPersistentStorage,
  resolveStorageManager,
  shouldAllowSpeculativeWarm,
  type StorageManagerLike,
} from "../src/sw/storage-governance.ts";

const MB = 1024 * 1024;

describe("PWA storage governance", () => {
  it("keeps the active quota constant aligned with the service-worker protocol", () => {
    assert.equal(
      SPECULATIVE_WARM_HEADROOM_BYTES,
      PWA_SPECULATIVE_WARM_HEADROOM_BYTES,
    );
    assert.equal(SPECULATIVE_WARM_HEADROOM_BYTES, 2 * MB);
  });

  it("recognizes QuotaExceededError by name and legacy numeric code", () => {
    assert.equal(isQuotaExceededError({ name: "QuotaExceededError" }), true);
    assert.equal(
      isQuotaExceededError({ name: "NS_ERROR_DOM_QUOTA_REACHED" }),
      true,
    );
    assert.equal(isQuotaExceededError({ code: 22 }), true);
    assert.equal(isQuotaExceededError({ code: 1014 }), true);
    assert.equal(isQuotaExceededError({ name: "Error", code: 0 }), false);
    assert.equal(isQuotaExceededError(new Error("boom")), false);
    assert.equal(isQuotaExceededError("QuotaExceededError"), false);
    assert.equal(isQuotaExceededError(null), false);
    assert.equal(isQuotaExceededError(undefined), false);
  });

  it("computes quota snapshots purely from browser-reported usage and quota", () => {
    const empty = computeQuotaSnapshot(null);
    assert.deepEqual(empty, {
      quota: null,
      usage: null,
      available: null,
      accountedUsage: null,
      persistent: null,
      pressure: false,
    });

    const healthy = computeQuotaSnapshot({ quota: 100 * MB, usage: 10 * MB });
    assert.equal(healthy.quota, 100 * MB);
    assert.equal(healthy.usage, 10 * MB);
    assert.equal(healthy.accountedUsage, 10 * MB);
    assert.equal(healthy.available, 90 * MB);
    assert.equal(healthy.pressure, false);

    const boundary = computeQuotaSnapshot(
      { quota: 16 * MB, usage: 14 * MB },
      { requiredBytes: 2 * MB },
    );
    assert.equal(boundary.accountedUsage, 14 * MB);
    assert.equal(boundary.available, 2 * MB);
    assert.equal(
      boundary.pressure,
      false,
      "available equal to budget is allowed",
    );

    const pressured = computeQuotaSnapshot(
      { quota: 16 * MB, usage: 14 * MB },
      { requiredBytes: 2 * MB + 1 },
    );
    assert.equal(pressured.pressure, true);

    const nearQuota = computeQuotaSnapshot(
      { quota: 147 * MB, usage: 146.5 * MB },
      { requiredBytes: 2 * MB },
    );
    assert.equal(nearQuota.accountedUsage, 146.5 * MB);
    assert.equal(nearQuota.available, 0.5 * MB);
    assert.equal(
      nearQuota.pressure,
      true,
      "genuinely low remaining quota must surface pressure",
    );

    const explicitPressure = computeQuotaSnapshot(
      { quota: 100 * MB, usage: 0 },
      { pressure: true },
    );
    assert.equal(explicitPressure.pressure, true);
  });

  it("never inspects artwork Cache Storage or applies opaque padding when evaluating pressure", () => {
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
          return Promise.reject(new Error("storage governance must not scan caches"));
        },
      },
    });
    try {
      const healthy = computeQuotaSnapshot({
        quota: 147 * MB,
        usage: 3 * MB,
      });
      assert.equal(healthy.pressure, false);
      assert.equal(healthy.accountedUsage, 3 * MB);

      const pressured = computeQuotaSnapshot({
        quota: 8 * MB,
        usage: 7.5 * MB,
      });
      assert.equal(
        pressured.pressure,
        true,
        "raw browser usage near quota must still surface pressure without opaque adjustments",
      );

      assert.equal(
        shouldAllowSpeculativeWarm({
          online: true,
          estimate: {
            quota: 15 * MB,
            usage: 14.5 * MB + 14 * MB,
          },
        }),
        false,
        "legacy opaque padding is never subtracted from real browser usage",
      );
      assert.equal(
        shouldAllowSpeculativeWarm({
          online: true,
          estimate: { quota: 147 * MB, usage: 3 * MB },
        }),
        true,
      );
      assert.equal(openCalls, 0);
      assert.equal("opaqueEntries" in healthy, false);
      assert.equal("opaqueQuotaPaddingBytes" in healthy, false);
    } finally {
      if (originalCaches) {
        Object.defineProperty(globalThis, "caches", originalCaches);
      } else {
        delete (globalThis as { caches?: unknown }).caches;
      }
    }
  });

  it("derives persistence and availability from partial estimates", () => {
    const noQuota = computeQuotaSnapshot({ usage: 5 * MB, persisted: true });
    assert.equal(noQuota.quota, null);
    assert.equal(noQuota.usage, 5 * MB);
    assert.equal(noQuota.accountedUsage, 5 * MB);
    assert.equal(noQuota.available, null);
    assert.equal(noQuota.persistent, true);
    assert.equal(noQuota.pressure, false);

    const quotaOnly = computeQuotaSnapshot({ quota: 20 * MB });
    assert.equal(quotaOnly.usage, null);
    assert.equal(quotaOnly.accountedUsage, null);
    assert.equal(quotaOnly.available, 20 * MB);
    assert.equal(quotaOnly.pressure, false);

    const invalidEstimate = computeQuotaSnapshot({
      quota: -1,
      usage: -4,
      persisted: false,
    });
    assert.equal(invalidEstimate.quota, null);
    assert.equal(invalidEstimate.usage, null);
    assert.equal(invalidEstimate.persistent, false);
    assert.equal(invalidEstimate.available, null);

    assert.equal(
      computeQuotaSnapshot(
        { quota: 100 * MB, usage: 0, persisted: true },
        { persistent: false },
      ).persistent,
      false,
      "explicit persistent option overrides the estimate hint",
    );
    assert.equal(
      computeQuotaSnapshot(
        { quota: 100 * MB, usage: 0, persisted: true },
        { persistent: null },
      ).persistent,
      true,
      "null persistent option falls back to the estimate hint",
    );
    assert.equal(
      computeQuotaSnapshot(null).accountedUsage,
      null,
      "an unavailable estimate stays unavailable",
    );
    assert.equal(computeQuotaSnapshot(null).pressure, false);
  });

  it("persists snapshot pressure for explicit zero-byte budgets", () => {
    const snapshot = computeQuotaSnapshot(
      { quota: 10 * MB, usage: 10 * MB },
      { requiredBytes: 0 },
    );
    assert.equal(snapshot.available, 0);
    assert.equal(snapshot.pressure, false);
    const negativeIgnored = computeQuotaSnapshot(
      { quota: 10 * MB, usage: 9 * MB },
      { requiredBytes: -5 },
    );
    assert.equal(
      negativeIgnored.pressure,
      true,
      "negative budgets fall back to the 2 MB default headroom",
    );
  });

  it("reads storage estimates and persistence safely from storage managers", async () => {
    assert.equal(resolveStorageManager(null), null);
    const manager: StorageManagerLike = { estimate: async () => null };
    assert.equal(resolveStorageManager(manager), manager);

    assert.equal(await readStorageEstimate(manager), null);
    assert.equal(await readStorageEstimate(null), null);
    assert.equal(
      await readStorageEstimate({
        estimate: async () => ({ quota: 5 * MB, usage: MB }),
      }).then((estimate) => estimate?.quota),
      5 * MB,
    );
    assert.equal(
      await readStorageEstimate({
        estimate: async () => {
          throw new Error("denied");
        },
      }),
      null,
    );

    assert.equal(await requestPersistentStorage(null), false);
    assert.equal(await requestPersistentStorage({}), false);
    assert.equal(
      await requestPersistentStorage({ persist: async () => true }),
      true,
    );
    assert.equal(
      await requestPersistentStorage({ persist: async () => false }),
      false,
    );
    assert.equal(
      await requestPersistentStorage({
        persist: async () => {
          throw new Error("denied");
        },
      }),
      false,
    );

    assert.equal(await readPersistentStorageState(null), null);
    assert.equal(await readPersistentStorageState({}), null);
    assert.equal(
      await readPersistentStorageState({ persisted: async () => true }),
      true,
    );
    assert.equal(
      await readPersistentStorageState({ persisted: async () => false }),
      false,
    );
    assert.equal(
      await readPersistentStorageState({
        persisted: async () => {
          throw new Error("denied");
        },
      }),
      null,
    );
  });

  it("gates speculative warming on connection hints and quota headroom", () => {
    assert.equal(connectionAllowsSpeculativeWarm(undefined), true);
    assert.equal(connectionAllowsSpeculativeWarm(null), true);
    assert.equal(connectionAllowsSpeculativeWarm({}), true);
    assert.equal(connectionAllowsSpeculativeWarm({ effectiveType: "4g" }), true);
    assert.equal(connectionAllowsSpeculativeWarm({ effectiveType: "3g" }), true);
    assert.equal(
      connectionAllowsSpeculativeWarm({ saveData: true, effectiveType: "4g" }),
      false,
    );
    assert.equal(connectionAllowsSpeculativeWarm({ effectiveType: "2g" }), false);
    assert.equal(
      connectionAllowsSpeculativeWarm({ effectiveType: "slow-2g" }),
      false,
    );

    assert.equal(shouldAllowSpeculativeWarm({ online: false }), false);
    assert.equal(
      shouldAllowSpeculativeWarm({ connection: { saveData: true } }),
      false,
    );
    assert.equal(
      shouldAllowSpeculativeWarm({ connection: { effectiveType: "2g" } }),
      false,
    );
    assert.equal(
      shouldAllowSpeculativeWarm({ online: true }),
      true,
      "no estimate means quota is unknown, not zero",
    );
    assert.equal(
      shouldAllowSpeculativeWarm({
        online: true,
        estimate: { quota: 100 * MB, usage: 10 * MB },
      }),
      true,
    );
    assert.equal(
      shouldAllowSpeculativeWarm({
        online: true,
        estimate: { quota: 11 * MB, usage: 0 },
        estimatedBytes: 10 * MB,
      }),
      true,
    );
    assert.equal(
      shouldAllowSpeculativeWarm({
        online: true,
        estimate: { quota: 1 * MB, usage: 0 },
      }),
      false,
      "remaining quota below the default 2 MB headroom must skip warming",
    );
    assert.equal(
      shouldAllowSpeculativeWarm({
        online: true,
        estimate: { quota: 15 * MB, usage: 14.5 * MB },
      }),
      false,
      "genuinely low remaining quota must gate warming",
    );
    assert.equal(
      shouldAllowSpeculativeWarm({
        online: true,
        estimate: { quota: 19 * MB, usage: 0 },
        estimatedBytes: 5 * MB,
      }),
      true,
      "estimatedBytes overrides the default headroom",
    );
  });

  it("notifies storage pressure through a guarded window CustomEvent", () => {
    const descriptor = Object.getOwnPropertyDescriptor(globalThis, "window");
    const dispatched: Array<{ type: string; detail?: unknown }> = [];
    const fakeWindow = {
      dispatchEvent(event: { type: string; detail?: unknown }) {
        dispatched.push(event);
        return true;
      },
    };
    Object.defineProperty(globalThis, "window", {
      configurable: true,
      value: fakeWindow,
    });
    try {
      notifyClientStoragePressure();
      assert.equal(dispatched.length, 1);
      assert.equal(dispatched[0].type, STORAGE_PRESSURE_EVENT);
      assert.deepEqual(dispatched[0].detail, { pressure: true });

      Object.defineProperty(globalThis, "window", {
        configurable: true,
        value: {
          dispatchEvent() {
            throw new Error("dispatch failed");
          },
        },
      });
      assert.doesNotThrow(() => notifyClientStoragePressure());
    } finally {
      if (descriptor) {
        Object.defineProperty(globalThis, "window", descriptor);
      } else {
        delete (globalThis as { window?: unknown }).window;
      }
    }
  });

  it("reports snapshot pressure only for quota pressure and clears stale client notices", () => {
    const descriptor = Object.getOwnPropertyDescriptor(globalThis, "window");
    const dispatched: Array<{ type: string; detail?: unknown }> = [];
    const fakeWindow = {
      dispatchEvent(event: { type: string; detail?: unknown }) {
        dispatched.push(event);
        return true;
      },
    };
    Object.defineProperty(globalThis, "window", {
      configurable: true,
      value: fakeWindow,
    });
    try {
      const healthy = computeQuotaSnapshot({
        quota: 147 * MB,
        usage: 3 * MB,
      });
      const pressured = computeQuotaSnapshot({
        quota: 8 * MB,
        usage: 7.5 * MB,
      });
      // Reset any prior module-level notification state from earlier tests.
      reportClientStoragePressureSnapshot(healthy);
      dispatched.length = 0;

      reportClientStoragePressureSnapshot(healthy);
      assert.equal(
        dispatched.length,
        0,
        "healthy 3 MB / 147 MB storage must not show a pressure notice",
      );
      reportClientStoragePressureSnapshot(pressured);
      assert.equal(dispatched.at(-1)?.type, STORAGE_PRESSURE_EVENT);
      assert.deepEqual(dispatched.at(-1)?.detail, { pressure: true });
      reportClientStoragePressureSnapshot(healthy);
      assert.equal(dispatched.at(-1)?.type, STORAGE_PRESSURE_EVENT);
      assert.deepEqual(dispatched.at(-1)?.detail, { pressure: false });
      const countAfterClear = dispatched.length;
      reportClientStoragePressureSnapshot(healthy);
      assert.equal(
        dispatched.length,
        countAfterClear,
        "healthy snapshots must not repeatedly dispatch pressure events after clearing",
      );
      notifyClientStoragePressure(true);
      clearClientStoragePressureIfActive();
      assert.equal(dispatched.at(-1)?.type, STORAGE_PRESSURE_EVENT);
      assert.deepEqual(dispatched.at(-1)?.detail, { pressure: false });
      const countAfterExplicitClear = dispatched.length;
      clearClientStoragePressureIfActive();
      assert.equal(dispatched.length, countAfterExplicitClear);
    } finally {
      if (descriptor) {
        Object.defineProperty(globalThis, "window", descriptor);
      } else {
        delete (globalThis as { window?: unknown }).window;
      }
    }
  });
});
