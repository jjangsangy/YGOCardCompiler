import { PWA_SPECULATIVE_WARM_HEADROOM_BYTES } from "./protocol";

export const SPECULATIVE_WARM_HEADROOM_BYTES =
  PWA_SPECULATIVE_WARM_HEADROOM_BYTES;

export interface StorageEstimateLike {
  quota?: number;
  usage?: number;
  persisted?: boolean;
}

export interface StorageManagerLike {
  estimate?: () => Promise<StorageEstimateLike | null>;
  persist?: () => Promise<boolean>;
  persisted?: () => Promise<boolean>;
}

export interface NetworkConnectionHintLike {
  saveData?: boolean;
  effectiveType?: string;
}

export interface QuotaSnapshot {
  quota: number | null;
  usage: number | null;
  available: number | null;
  accountedUsage: number | null;
  persistent: boolean | null;
  pressure: boolean;
}

export function quotaEstimateHasRawHeadroom(
  estimate: StorageEstimateLike | null | undefined,
  requiredBytes: number = SPECULATIVE_WARM_HEADROOM_BYTES,
): boolean {
  if (!estimate) {
    return false;
  }
  const quota = estimate.quota;
  const usage = estimate.usage;
  if (
    typeof quota !== "number" ||
    !Number.isFinite(quota) ||
    quota <= 0 ||
    typeof usage !== "number" ||
    !Number.isFinite(usage) ||
    usage < 0
  ) {
    return false;
  }
  const required =
    typeof requiredBytes === "number" && requiredBytes >= 0
      ? requiredBytes
      : SPECULATIVE_WARM_HEADROOM_BYTES;
  return quota - usage >= required;
}

export function isQuotaExceededError(error: unknown): boolean {
  if (!error || typeof error !== "object") {
    return false;
  }
  const candidate = error as { name?: unknown; code?: unknown };
  return (
    candidate.name === "QuotaExceededError" ||
    candidate.name === "NS_ERROR_DOM_QUOTA_REACHED" ||
    candidate.code === 22 ||
    candidate.code === 1014
  );
}

/**
 * Builds a storage snapshot whose pressure is derived strictly from the
 * browser's reported storage usage/quota. YGOPro artwork is served directly by
 * the browser HTTP cache (not Cache Storage), so opaque-response padding is no
 * longer part of origin storage usage and never affects pressure or UI.
 */
export function computeQuotaSnapshot(
  estimate: StorageEstimateLike | null | undefined,
  options: {
    requiredBytes?: number;
    pressure?: boolean;
    persistent?: boolean | null;
  } = {},
): QuotaSnapshot {
  const quota =
    estimate && typeof estimate.quota === "number" && estimate.quota > 0
      ? estimate.quota
      : null;
  const accountedUsage =
    estimate && typeof estimate.usage === "number" && estimate.usage >= 0
      ? estimate.usage
      : null;
  const available =
    quota !== null
      ? accountedUsage !== null
        ? Math.max(0, quota - accountedUsage)
        : quota
      : null;
  const required =
    typeof options.requiredBytes === "number" && options.requiredBytes >= 0
      ? options.requiredBytes
      : SPECULATIVE_WARM_HEADROOM_BYTES;
  const pressure =
    options.pressure === true || (available !== null && available < required);
  return {
    quota,
    usage: accountedUsage,
    available,
    accountedUsage,
    persistent:
      typeof options.persistent === "boolean"
        ? options.persistent
        : typeof estimate?.persisted === "boolean"
          ? estimate.persisted
          : null,
    pressure,
  };
}

export function resolveStorageManager(
  manager?: StorageManagerLike | null,
): StorageManagerLike | null {
  if (manager !== undefined) {
    return manager;
  }
  if (typeof navigator === "undefined") {
    return null;
  }
  const candidate = (navigator as Navigator & { storage?: StorageManagerLike })
    .storage;
  return candidate ?? null;
}

export async function readStorageEstimate(
  manager?: StorageManagerLike | null,
): Promise<StorageEstimateLike | null> {
  const resolved = resolveStorageManager(manager);
  if (!resolved || typeof resolved.estimate !== "function") {
    return null;
  }
  try {
    const estimate = await resolved.estimate();
    return estimate && typeof estimate === "object" ? estimate : null;
  } catch {
    return null;
  }
}

export async function requestPersistentStorage(
  manager?: StorageManagerLike | null,
): Promise<boolean> {
  const resolved = resolveStorageManager(manager);
  if (!resolved || typeof resolved.persist !== "function") {
    return false;
  }
  try {
    return (await resolved.persist()) === true;
  } catch {
    return false;
  }
}

export async function readPersistentStorageState(
  manager?: StorageManagerLike | null,
): Promise<boolean | null> {
  const resolved = resolveStorageManager(manager);
  if (!resolved || typeof resolved.persisted !== "function") {
    return null;
  }
  try {
    return (await resolved.persisted()) === true;
  } catch {
    return null;
  }
}

export function connectionAllowsSpeculativeWarm(
  connection?: NetworkConnectionHintLike | null,
): boolean {
  if (!connection) {
    return true;
  }
  if (connection.saveData === true) {
    return false;
  }
  return (
    connection.effectiveType !== "slow-2g" &&
    connection.effectiveType !== "2g"
  );
}

export const STORAGE_PRESSURE_EVENT = "ygo:pwa-storage-pressure";

let clientStoragePressureActive = false;

/**
 * Surfaces client-side quota-pressure gating to the PWA status UI without
 * throwing or interrupting the current task. Passing `false` clears a stale
 * pressure notice once storage is healthy again (or gating failed only due to
 * offline/Save-Data/2G constraints, never quota exhaustion).
 */
export function notifyClientStoragePressure(pressure = true): void {
  if (typeof window === "undefined" || typeof CustomEvent !== "function") {
    return;
  }
  clientStoragePressureActive = pressure;
  try {
    window.dispatchEvent(
      new CustomEvent(STORAGE_PRESSURE_EVENT, { detail: { pressure } }),
    );
  } catch {
    // Pressure notifications must never break warming or rendering.
  }
}

/**
 * Clears a previously-shown client storage-pressure notice when quota gating
 * succeeds again. Never dispatches when no client pressure warning is active.
 */
export function clearClientStoragePressureIfActive(): void {
  if (!clientStoragePressureActive) {
    return;
  }
  notifyClientStoragePressure(false);
}

/**
 * Reports storage pressure from a resolved quota snapshot, keeping non-quota
 * gating reasons (offline/Save-Data/2G) from falsely showing a storage-full
 * notice and recovering the notice once the snapshot is healthy again.
 */
export function reportClientStoragePressureSnapshot(
  snapshot: QuotaSnapshot | null | undefined,
): void {
  if (!snapshot) {
    return;
  }
  if (snapshot.pressure) {
    notifyClientStoragePressure(true);
  } else {
    clearClientStoragePressureIfActive();
  }
}

export function shouldAllowSpeculativeWarm(options: {
  online?: boolean;
  connection?: NetworkConnectionHintLike | null;
  estimate?: StorageEstimateLike | null;
  estimatedBytes?: number;
  persistent?: boolean | null;
}): boolean {
  if (options.online === false) {
    return false;
  }
  if (!connectionAllowsSpeculativeWarm(options.connection)) {
    return false;
  }
  const snapshot = computeQuotaSnapshot(options.estimate, {
    requiredBytes: options.estimatedBytes,
    persistent: options.persistent,
  });
  return !snapshot.pressure;
}
