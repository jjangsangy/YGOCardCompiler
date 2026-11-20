import {
  FALLBACK_INDEX_RAW_BYTES,
  type FetchPriority,
  fetchInitWithPriority,
  readResponseBytesWithProgress,
  type StreamProgress,
} from "./streaming-progress";

const IDB_NAME = "ygo-psct-index-db";
const IDB_STORE = "index-blobs";
const INDEX_CACHE_KEY = "cards-index-r13-v3";
const POPULARITY_SIDECAR_CACHE_KEY = "popularity-sidecar-v2";

/** Expected little-endian `u32` header version at byte offset 0 of `cards-index.bin`. */
export const EXPECTED_INDEX_SNAPSHOT_VERSION = 3;

/** 24-hour TTL (86,400,000 ms) for client-side popularity caches in IndexedDB. */
export const POPULARITY_TTL_MS = 86_400_000;

export type { FetchPriority, StreamProgress };

export interface LoadIndexOptions {
  forceRefresh?: boolean;
  priority?: FetchPriority;
  onProgress?: (progress: StreamProgress) => void;
}

export interface IndexLoadTelemetry {
  bytes: Uint8Array;
  source: "idb-hit" | "network-stored";
  byteLength: number;
}

export interface PopularityLoadTelemetry {
  sidecarBytes: Uint8Array | null;
  sidecarSource: "idb-hit" | "network-stored" | "unavailable";
  cachedAtMs: number;
}

interface TimestampedCacheRecord {
  cachedAtMs: number;
  buffer: ArrayBuffer;
}

/**
 * Transparently decompresses a Gzip-encoded `ArrayBuffer` (magic bytes `0x1f 0x8b`)
 * via `DecompressionStream("gzip")`, returning already-decompressed buffers as-is.
 */
export async function maybeDecompressGzip(
  buf: ArrayBuffer,
): Promise<ArrayBuffer> {
  if (
    buf.byteLength >= 2 &&
    new Uint8Array(buf)[0] === 0x1f &&
    new Uint8Array(buf)[1] === 0x8b &&
    typeof DecompressionStream !== "undefined"
  ) {
    const stream = new Blob([buf])
      .stream()
      .pipeThrough(new DecompressionStream("gzip"));
    return await new Response(stream).arrayBuffer();
  }
  return buf;
}

function isValidIndexBuffer(
  buf: ArrayBuffer | undefined | null,
): buf is ArrayBuffer {
  if (!buf || buf.byteLength < 1024) {
    return false;
  }
  const view = new DataView(buf);
  return view.getUint32(0, true) === EXPECTED_INDEX_SNAPSHOT_VERSION;
}

/**
 * Fetches or retrieves `cards-index.bin` from IndexedDB (`ygo-psct-index-db`)
 * without blocking on `manifest.json`, streaming response bytes with progress
 * reporting, validating the 4-byte binary schema version header, and throwing
 * an explicit error on failure rather than degrading silently.
 */
export async function loadIndexBinWithCache(
  options: boolean | LoadIndexOptions = false,
): Promise<IndexLoadTelemetry> {
  const opts: LoadIndexOptions =
    typeof options === "boolean" ? { forceRefresh: options } : options;
  const forceRefresh = Boolean(opts.forceRefresh);
  const priority = opts.priority;
  const onProgress = opts.onProgress;

  let db: IDBDatabase | null = null;
  try {
    db = await openIndexIdb();
  } catch {
    db = null;
  }

  if (!forceRefresh && db) {
    try {
      const cached = await idbGet<ArrayBuffer>(db, INDEX_CACHE_KEY);
      if (isValidIndexBuffer(cached)) {
        void pruneStaleIndexKeys(db).catch(() => {});
        onProgress?.({
          loadedBytes: cached.byteLength,
          totalBytes: cached.byteLength,
          ratio: 1,
          source: "idb-hit",
          isEstimated: false,
        });
        return {
          bytes: new Uint8Array(cached),
          source: "idb-hit",
          byteLength: cached.byteLength,
        };
      }
    } catch {
      // Fall through to network fetch if IDB read fails
    }
  }

  const resp = await fetch(
    "/data/cards-index.bin",
    fetchInitWithPriority(
      { cache: forceRefresh ? "no-cache" : "default" },
      priority,
    ),
  );
  if (!resp.ok) {
    throw new Error(`Failed to fetch cards-index.bin (HTTP ${resp.status})`);
  }

  let buf = await maybeDecompressGzip(
    await readResponseBytesWithProgress(
      resp,
      FALLBACK_INDEX_RAW_BYTES,
      onProgress,
    ),
  );
  if (!isValidIndexBuffer(buf) && !forceRefresh) {
    const retryResp = await fetch(
      "/data/cards-index.bin",
      fetchInitWithPriority({ cache: "no-cache" }, priority),
    );
    if (!retryResp.ok) {
      throw new Error(
        `Failed to refresh cards-index.bin (HTTP ${retryResp.status})`,
      );
    }
    buf = await maybeDecompressGzip(
      await readResponseBytesWithProgress(
        retryResp,
        FALLBACK_INDEX_RAW_BYTES,
        onProgress,
      ),
    );
  }
  if (!isValidIndexBuffer(buf)) {
    throw new Error(
      `Invalid cards-index.bin header (expected snapshot v${EXPECTED_INDEX_SNAPSHOT_VERSION})`,
    );
  }
  if (db) {
    void idbPut(db, INDEX_CACHE_KEY, buf).catch(() => {});
    void pruneStaleIndexKeys(db).catch(() => {});
  }
  return {
    bytes: new Uint8Array(buf),
    source: "network-stored",
    byteLength: buf.byteLength,
  };
}

/**
 * Loads `/data/popularity.bin` (or its 24h IDB cache) from IndexedDB.
 */
export async function loadLocalPopularityWithCache(
  priority?: FetchPriority,
): Promise<PopularityLoadTelemetry> {
  const nowMs = Date.now();
  let db: IDBDatabase | null = null;
  try {
    db = await openIndexIdb();
  } catch {
    db = null;
  }

  const sidecarRes = await loadPopularitySidecar(db, nowMs, priority);
  if (db) {
    void pruneStaleIndexKeys(db).catch(() => {});
  }

  return {
    sidecarBytes: sidecarRes.bytes,
    sidecarSource: sidecarRes.source,
    cachedAtMs: nowMs,
  };
}

/**
 * Loads `/data/popularity.bin` with a 24-hour (`86,400,000` ms) IndexedDB cache
 * and graceful offline fallback.
 */
export async function loadPopularityDataWithCache(
  priority?: FetchPriority,
): Promise<PopularityLoadTelemetry> {
  return loadLocalPopularityWithCache(priority);
}

async function loadPopularitySidecar(
  db: IDBDatabase | null,
  nowMs: number,
  priority?: FetchPriority,
): Promise<{
  bytes: Uint8Array | null;
  source: "idb-hit" | "network-stored" | "unavailable";
}> {
  let staleRecord: TimestampedCacheRecord | undefined;
  if (db) {
    try {
      const rec = await idbGet<TimestampedCacheRecord>(
        db,
        POPULARITY_SIDECAR_CACHE_KEY,
      );
      if (rec?.buffer && rec.buffer.byteLength >= 8) {
        const entryCount = new DataView(rec.buffer).getUint16(6, true);
        const hasMetaFlagsTrailer = rec.buffer.byteLength >= 8 + entryCount * 7;
        if (hasMetaFlagsTrailer && nowMs - rec.cachedAtMs < POPULARITY_TTL_MS) {
          return {
            bytes: new Uint8Array(rec.buffer),
            source: "idb-hit",
          };
        }
        staleRecord = rec;
      }
    } catch {
      // Ignore IDB read errors and fall through to network fetch
    }
  }

  try {
    const resp = await fetch(
      "/data/popularity.bin",
      fetchInitWithPriority({}, priority),
    );
    if (!resp.ok) {
      throw new Error(`HTTP ${resp.status}`);
    }
    const buf = await maybeDecompressGzip(await resp.arrayBuffer());
    if (buf.byteLength >= 8) {
      if (db) {
        const record: TimestampedCacheRecord = {
          cachedAtMs: nowMs,
          buffer: buf,
        };
        void idbPut(db, POPULARITY_SIDECAR_CACHE_KEY, record).catch(() => {});
      }
      return {
        bytes: new Uint8Array(buf),
        source: "network-stored",
      };
    }
  } catch {
    if (staleRecord && staleRecord.buffer.byteLength >= 8) {
      return {
        bytes: new Uint8Array(staleRecord.buffer),
        source: "idb-hit",
      };
    }
  }

  return {
    bytes: null,
    source: "unavailable",
  };
}

const IDB_OP_TIMEOUT_MS = 3_000;

function openIndexIdb(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    if (typeof window === "undefined" || !("indexedDB" in window)) {
      reject(new Error("IndexedDB unavailable"));
      return;
    }
    let settled = false;
    const finish = (fn: () => void) => {
      if (settled) {
        return;
      }
      settled = true;
      clearTimeout(timer);
      fn();
    };
    const timer = setTimeout(() => {
      finish(() => reject(new Error("IDB open timed out")));
    }, IDB_OP_TIMEOUT_MS);

    let req: IDBOpenDBRequest;
    try {
      req = indexedDB.open(IDB_NAME, 1);
    } catch (err) {
      finish(() => reject(err));
      return;
    }
    req.onupgradeneeded = () => {
      if (!req.result.objectStoreNames.contains(IDB_STORE)) {
        req.result.createObjectStore(IDB_STORE);
      }
    };
    req.onsuccess = () => {
      const db = req.result;
      db.onversionchange = () => db.close();
      finish(() => resolve(db));
    };
    req.onblocked = () =>
      finish(() => reject(new Error("IDB open blocked by another tab")));
    req.onerror = () =>
      finish(() => reject(req.error ?? new Error("IDB open failed")));
  });
}

function idbGet<T = ArrayBuffer>(
  db: IDBDatabase,
  key: string,
): Promise<T | undefined> {
  return new Promise((resolve, reject) => {
    let settled = false;
    const finish = (fn: () => void) => {
      if (settled) {
        return;
      }
      settled = true;
      clearTimeout(timer);
      fn();
    };
    const timer = setTimeout(() => {
      finish(() => reject(new Error("IDB get timed out")));
    }, IDB_OP_TIMEOUT_MS);

    let req: IDBRequest;
    try {
      const tx = db.transaction(IDB_STORE, "readonly");
      req = tx.objectStore(IDB_STORE).get(key);
    } catch (err) {
      finish(() => reject(err));
      return;
    }
    req.onsuccess = () => finish(() => resolve(req.result as T | undefined));
    req.onerror = () =>
      finish(() => reject(req.error ?? new Error("IDB get failed")));
  });
}

function idbPut<T>(db: IDBDatabase, key: string, val: T): Promise<void> {
  return new Promise((resolve, reject) => {
    const tx = db.transaction(IDB_STORE, "readwrite");
    const req = tx.objectStore(IDB_STORE).put(val, key);
    req.onsuccess = () => resolve();
    req.onerror = () => reject(req.error ?? new Error("IDB put failed"));
  });
}

function pruneStaleIndexKeys(db: IDBDatabase): Promise<void> {
  return new Promise((resolve, reject) => {
    const tx = db.transaction(IDB_STORE, "readwrite");
    const store = tx.objectStore(IDB_STORE);
    const keysReq = store.getAllKeys();
    keysReq.onsuccess = () => {
      const keys = keysReq.result;
      for (const k of keys) {
        if (
          typeof k === "string" &&
          ((k.startsWith("cards-index-") && k !== INDEX_CACHE_KEY) ||
            (k.startsWith("popularity-sidecar-") &&
              k !== POPULARITY_SIDECAR_CACHE_KEY) ||
            k.startsWith("ygoprodeck-popularity-overlay-"))
        ) {
          store.delete(k);
        }
      }
      resolve();
    };
    keysReq.onerror = () =>
      reject(keysReq.error ?? new Error("IDB prune failed"));
  });
}
