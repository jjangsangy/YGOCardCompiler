const IDB_NAME = "ygo-psct-index-db";
const IDB_STORE = "index-blobs";
const INDEX_CACHE_KEY = "cards-index-r13-v3";
const POPULARITY_SIDECAR_CACHE_KEY = "popularity-sidecar-v2";

/** Expected little-endian `u32` header version at byte offset 0 of `cards-index.bin`. */
export const EXPECTED_INDEX_SNAPSHOT_VERSION = 3;

/** 24-hour TTL (86,400,000 ms) for client-side popularity caches in IndexedDB. */
export const POPULARITY_TTL_MS = 86_400_000;

export interface IndexLoadTelemetry {
  bytes: Uint8Array | null;
  source: "idb-hit" | "network-stored" | "builtin";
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
 * without blocking on `manifest.json`, validating the 4-byte binary schema version
 * header and supporting `forceRefresh` to self-heal if deserialization ever fails.
 */
export async function loadIndexBinWithCache(
  forceRefresh = false,
): Promise<IndexLoadTelemetry> {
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

  try {
    const resp = await fetch("/data/cards-index.bin", {
      cache: forceRefresh ? "no-cache" : "default",
    });
    if (!resp.ok) {
      throw new Error(`HTTP ${resp.status}`);
    }
    let buf = await maybeDecompressGzip(await resp.arrayBuffer());
    if (!isValidIndexBuffer(buf) && !forceRefresh) {
      const retryResp = await fetch("/data/cards-index.bin", {
        cache: "no-cache",
      });
      if (retryResp.ok) {
        buf = await maybeDecompressGzip(await retryResp.arrayBuffer());
      }
    }
    if (!isValidIndexBuffer(buf)) {
      throw new Error("Invalid cards-index.bin version header");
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
  } catch {
    return {
      bytes: null,
      source: "builtin",
      byteLength: 0,
    };
  }
}

/**
 * Loads `/data/popularity.bin` (or its 24h IDB cache) from IndexedDB.
 */
export async function loadLocalPopularityWithCache(): Promise<PopularityLoadTelemetry> {
  const nowMs = Date.now();
  let db: IDBDatabase | null = null;
  try {
    db = await openIndexIdb();
  } catch {
    db = null;
  }

  const sidecarRes = await loadPopularitySidecar(db, nowMs);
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
export async function loadPopularityDataWithCache(): Promise<PopularityLoadTelemetry> {
  return loadLocalPopularityWithCache();
}

async function loadPopularitySidecar(
  db: IDBDatabase | null,
  nowMs: number,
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
        const hasMetaFlagsTrailer =
          rec.buffer.byteLength >= 8 + entryCount * 7;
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
    const resp = await fetch("/data/popularity.bin");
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

function openIndexIdb(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    if (!("indexedDB" in window)) {
      reject(new Error("IndexedDB unavailable"));
      return;
    }
    const req = indexedDB.open(IDB_NAME, 1);
    req.onupgradeneeded = () => {
      if (!req.result.objectStoreNames.contains(IDB_STORE)) {
        req.result.createObjectStore(IDB_STORE);
      }
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error ?? new Error("IDB open failed"));
  });
}

function idbGet<T = ArrayBuffer>(
  db: IDBDatabase,
  key: string,
): Promise<T | undefined> {
  return new Promise((resolve, reject) => {
    const tx = db.transaction(IDB_STORE, "readonly");
    const req = tx.objectStore(IDB_STORE).get(key);
    req.onsuccess = () => resolve(req.result as T | undefined);
    req.onerror = () => reject(req.error ?? new Error("IDB get failed"));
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
