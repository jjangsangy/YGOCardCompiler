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
const POPULARITY_SIDECAR_CACHE_KEY = "popularity-sidecar-v3";

/** Expected little-endian `u32` header version at byte offset 0 of `cards-index.bin`. */
export const EXPECTED_INDEX_SNAPSHOT_VERSION = 3;

/** 24-hour TTL (86,400,000 ms) for client-side card index freshness checks in IndexedDB. */
export const INDEX_TTL_MS = 86_400_000;

/** 24-hour TTL (86,400,000 ms) for client-side popularity caches in IndexedDB. */
export const POPULARITY_TTL_MS = 86_400_000;

export type { FetchPriority, StreamProgress };

export interface IndexCacheRecord {
  cachedAtMs: number;
  buffer: ArrayBuffer;
  etag?: string;
  lastModified?: string;
}

export interface IndexBlobStore {
  get<T>(key: string): Promise<T | undefined>;
  put<T>(key: string, val: T): Promise<void>;
  prune(): Promise<void>;
}

export interface LoadIndexOptions {
  forceRefresh?: boolean;
  priority?: FetchPriority;
  onProgress?: (progress: StreamProgress) => void;
  /** Optional overrides for deterministic testing. */
  nowMs?: number;
  ttlMs?: number;
  store?: IndexBlobStore | null;
  fetchImpl?: (
    input: RequestInfo | URL,
    init?: RequestInit,
  ) => Promise<Response>;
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
 * Normalizes both legacy raw `ArrayBuffer` IDB entries (cached before TTL support,
 * assigned `cachedAtMs = 0` so returning visitors immediately revalidate once) and
 * structured `IndexCacheRecord` entries.
 */
export function parseIndexCacheEntry(
  raw: unknown,
): IndexCacheRecord | undefined {
  if (raw instanceof ArrayBuffer) {
    return isValidIndexBuffer(raw) ? { cachedAtMs: 0, buffer: raw } : undefined;
  }
  if (raw && typeof raw === "object") {
    const rec = raw as Partial<IndexCacheRecord>;
    if (
      typeof rec.cachedAtMs === "number" &&
      Number.isFinite(rec.cachedAtMs) &&
      isValidIndexBuffer(rec.buffer)
    ) {
      return {
        cachedAtMs: rec.cachedAtMs,
        buffer: rec.buffer,
        etag: typeof rec.etag === "string" && rec.etag ? rec.etag : undefined,
        lastModified:
          typeof rec.lastModified === "string" && rec.lastModified
            ? rec.lastModified
            : undefined,
      };
    }
  }
  return undefined;
}

export function isIndexCacheEntryFresh(
  entry: IndexCacheRecord,
  nowMs: number,
  ttlMs: number = INDEX_TTL_MS,
): boolean {
  return entry.cachedAtMs > 0 && nowMs - entry.cachedAtMs < ttlMs;
}

export function buildConditionalIndexHeaders(
  entry: IndexCacheRecord | undefined,
): Record<string, string> | undefined {
  if (!entry) {
    return undefined;
  }
  const headers: Record<string, string> = {};
  if (entry.etag) {
    headers["If-None-Match"] = entry.etag;
  } else if (entry.lastModified) {
    headers["If-Modified-Since"] = entry.lastModified;
  }
  return Object.keys(headers).length > 0 ? headers : undefined;
}

function createIdbBlobStore(db: IDBDatabase): IndexBlobStore {
  return {
    get: <T>(key: string) => idbGet<T>(db, key),
    put: <T>(key: string, val: T) => idbPut<T>(db, key, val),
    prune: () => pruneStaleIndexKeys(db),
  };
}

function makeIndexRecordFromResponse(
  buf: ArrayBuffer,
  resp: Response,
  nowMs: number,
): IndexCacheRecord {
  const etag = resp.headers.get("etag") ?? undefined;
  const lastModified = resp.headers.get("last-modified") ?? undefined;
  return {
    cachedAtMs: nowMs,
    buffer: buf,
    ...(etag ? { etag } : {}),
    ...(lastModified ? { lastModified } : {}),
  };
}

const INDEX_ZST_URL = "/data/cards-index.bin.zst";
const INDEX_RAW_URL = "/data/cards-index.bin";

/**
 * Fetches or retrieves `cards-index.bin` (preferring Zstandard-compressed
 * `/data/cards-index.bin.zst` with automatic 404 fallback to `/data/cards-index.bin`)
 * from IndexedDB (`ygo-psct-index-db`) without blocking on `manifest.json`,
 * streaming response bytes with progress reporting, validating the 4-byte binary
 * schema version header, and revalidating after 24 hours via conditional HTTP
 * (`If-None-Match` / `If-Modified-Since`) so returning visitors automatically
 * receive weekly card releases while keeping offline fallback intact.
 */
export async function loadIndexBinWithCache(
  options: boolean | LoadIndexOptions = false,
): Promise<IndexLoadTelemetry> {
  const opts: LoadIndexOptions =
    typeof options === "boolean" ? { forceRefresh: options } : options;
  const forceRefresh = Boolean(opts.forceRefresh);
  const priority = opts.priority;
  const onProgress = opts.onProgress;
  const nowMs = opts.nowMs ?? Date.now();
  const ttlMs = opts.ttlMs ?? INDEX_TTL_MS;
  const fetchFn = opts.fetchImpl ?? fetch;

  let store: IndexBlobStore | null = null;
  if (opts.store !== undefined) {
    store = opts.store;
  } else {
    try {
      const db = await openIndexIdb();
      store = createIdbBlobStore(db);
    } catch {
      store = null;
    }
  }

  let staleEntry: IndexCacheRecord | undefined;
  if (!forceRefresh && store) {
    try {
      const raw = await store.get<unknown>(INDEX_CACHE_KEY);
      const cached = parseIndexCacheEntry(raw);
      if (cached) {
        if (isIndexCacheEntryFresh(cached, nowMs, ttlMs)) {
          void store.prune().catch(() => {});
          onProgress?.({
            loadedBytes: cached.buffer.byteLength,
            totalBytes: cached.buffer.byteLength,
            ratio: 1,
            source: "idb-hit",
            isEstimated: false,
          });
          return {
            bytes: new Uint8Array(cached.buffer),
            source: "idb-hit",
            byteLength: cached.buffer.byteLength,
          };
        }
        staleEntry = cached;
      }
    } catch {
      // Fall through to network fetch if IDB read fails
    }
  }

  const returnStaleFallback = (entry: IndexCacheRecord): IndexLoadTelemetry => {
    onProgress?.({
      loadedBytes: entry.buffer.byteLength,
      totalBytes: entry.buffer.byteLength,
      ratio: 1,
      source: "idb-hit",
      isEstimated: false,
    });
    return {
      bytes: new Uint8Array(entry.buffer),
      source: "idb-hit",
      byteLength: entry.buffer.byteLength,
    };
  };

  const conditionalHeaders = forceRefresh
    ? undefined
    : buildConditionalIndexHeaders(staleEntry);
  const requestCacheMode: RequestCache =
    forceRefresh || staleEntry ? "no-cache" : "default";

  let activeUrl = INDEX_ZST_URL;
  let resp: Response;
  try {
    resp = await fetchFn(
      INDEX_ZST_URL,
      fetchInitWithPriority(
        {
          cache: requestCacheMode,
          ...(conditionalHeaders ? { headers: conditionalHeaders } : {}),
        },
        priority,
      ),
    );
    if (resp.status === 404) {
      activeUrl = INDEX_RAW_URL;
      resp = await fetchFn(
        INDEX_RAW_URL,
        fetchInitWithPriority(
          {
            cache: requestCacheMode,
            ...(conditionalHeaders ? { headers: conditionalHeaders } : {}),
          },
          priority,
        ),
      );
    }
  } catch (err) {
    if (staleEntry) {
      return returnStaleFallback(staleEntry);
    }
    throw err;
  }

  if (resp.status === 304 && staleEntry) {
    const refreshedRecord: IndexCacheRecord = {
      cachedAtMs: nowMs,
      buffer: staleEntry.buffer,
      etag: resp.headers.get("etag") ?? staleEntry.etag,
      lastModified:
        resp.headers.get("last-modified") ?? staleEntry.lastModified,
    };
    if (store) {
      void store.put(INDEX_CACHE_KEY, refreshedRecord).catch(() => {});
      void store.prune().catch(() => {});
    }
    return returnStaleFallback(refreshedRecord);
  }

  if (!resp.ok) {
    if (staleEntry) {
      return returnStaleFallback(staleEntry);
    }
    throw new Error(`Failed to fetch cards-index.bin (HTTP ${resp.status})`);
  }

  let activeResp = resp;
  let buf: ArrayBuffer;
  try {
    buf = await maybeDecompressGzip(
      await readResponseBytesWithProgress(
        activeResp,
        FALLBACK_INDEX_RAW_BYTES,
        onProgress,
      ),
    );
    if (!isValidIndexBuffer(buf) && !forceRefresh) {
      const retryResp = await fetchFn(
        activeUrl,
        fetchInitWithPriority({ cache: "no-cache" }, priority),
      );
      if (!retryResp.ok) {
        throw new Error(
          `Failed to refresh cards-index.bin (HTTP ${retryResp.status})`,
        );
      }
      activeResp = retryResp;
      buf = await maybeDecompressGzip(
        await readResponseBytesWithProgress(
          retryResp,
          FALLBACK_INDEX_RAW_BYTES,
          onProgress,
        ),
      );
    }
  } catch (err) {
    if (staleEntry) {
      return returnStaleFallback(staleEntry);
    }
    throw err;
  }

  if (!isValidIndexBuffer(buf)) {
    if (staleEntry) {
      return returnStaleFallback(staleEntry);
    }
    throw new Error(
      `Invalid cards-index.bin header (expected snapshot v${EXPECTED_INDEX_SNAPSHOT_VERSION})`,
    );
  }

  if (store) {
    const record = makeIndexRecordFromResponse(buf, activeResp, nowMs);
    void store.put(INDEX_CACHE_KEY, record).catch(() => {});
    void store.prune().catch(() => {});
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
        const hasMetaFlagsTrailer = rec.buffer.byteLength >= 8 + entryCount * 8;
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
