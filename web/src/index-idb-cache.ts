import {
  PWA_DATA_INDEX_RAW_URL,
  PWA_DATA_INDEX_ZST_URL,
  PWA_DATA_POPULARITY_URL,
  PWA_DATA_SCHEMA_VERSION,
  PWA_INDEX_SNAPSHOT_VERSION,
  type SwReleaseInfo,
} from "./sw/protocol";
import {
  getSwReleaseInfo,
  isPageReleaseCompatible,
  isSwReleaseSchemaCompatible,
  readPageReleaseId,
  requestRuntimeDataCacheWarm,
  revalidateSwData,
} from "./sw-client";
import {
  FALLBACK_INDEX_RAW_BYTES,
  type FetchPriority,
  fetchInitWithPriority,
  readResponseBytesWithProgress,
  type StreamProgress,
  type StreamProgressSource,
} from "./streaming-progress";

const IDB_NAME = "ygo-psct-index-db";
const IDB_STORE = "index-blobs";
const INDEX_CACHE_KEY = "cards-index-r13-v3";
const POPULARITY_SIDECAR_CACHE_KEY = "popularity-sidecar-v3";
const LEGACY_INDEX_KEY_PREFIXES = ["cards-index-"] as const;
const LEGACY_POPULARITY_KEY_PREFIXES = [
  "popularity-sidecar-",
  "ygoprodeck-popularity-overlay-",
] as const;
const ALL_LEGACY_BLOB_KEY_PREFIXES = [
  ...LEGACY_INDEX_KEY_PREFIXES,
  ...LEGACY_POPULARITY_KEY_PREFIXES,
] as const;

/** Expected little-endian `u32` header version at byte offset 0 of `cards-index.bin`. */
export const EXPECTED_INDEX_SNAPSHOT_VERSION = PWA_INDEX_SNAPSHOT_VERSION;

const INDEX_ZST_URL = PWA_DATA_INDEX_ZST_URL;
const INDEX_RAW_URL = PWA_DATA_INDEX_RAW_URL;
const POPULARITY_URL = PWA_DATA_POPULARITY_URL;

export type { FetchPriority, StreamProgress, StreamProgressSource };

export interface IndexCacheRecord {
  cachedAtMs: number;
  buffer: ArrayBuffer;
  etag?: string;
  lastModified?: string;
}

export interface IndexBlobStore {
  get<T>(key: string): Promise<T | undefined>;
  put<T>(key: string, val: T): Promise<void>;
  prune(prefixes?: readonly string[]): Promise<void>;
}

export interface LoadIndexOptions {
  forceRefresh?: boolean;
  priority?: FetchPriority;
  onProgress?: (progress: StreamProgress) => void;
  /** Optional overrides for deterministic testing. */
  nowMs?: number;
  store?: IndexBlobStore | null;
  fetchImpl?: (
    input: RequestInfo | URL,
    init?: RequestInit,
  ) => Promise<Response>;
  releaseInfo?: SwReleaseInfo | null;
  pageReleaseId?: string | null;
}

export interface LoadPopularityOptions {
  priority?: FetchPriority;
  forceRefresh?: boolean;
  nowMs?: number;
  store?: IndexBlobStore | null;
  fetchImpl?: (
    input: RequestInfo | URL,
    init?: RequestInit,
  ) => Promise<Response>;
  releaseInfo?: SwReleaseInfo | null;
  pageReleaseId?: string | null;
}

export type IndexLoadSource = "idb-hit" | "cache-hit" | "network-stored";
export type PopularityLoadSource =
  | "idb-hit"
  | "cache-hit"
  | "network-stored"
  | "unavailable";

export interface IndexLoadTelemetry {
  bytes: Uint8Array;
  source: IndexLoadSource;
  byteLength: number;
}

export interface PopularityLoadTelemetry {
  sidecarBytes: Uint8Array | null;
  sidecarSource: PopularityLoadSource;
  cachedAtMs: number;
}

interface TimestampedCacheRecord {
  cachedAtMs: number;
  buffer: ArrayBuffer;
}

interface ReleaseContext {
  releaseInfo: SwReleaseInfo | null;
  schemaCompatible: boolean;
  pageCompatible: boolean;
  bypassSwCache: boolean;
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

export function isValidIndexBuffer(
  buf: ArrayBuffer | undefined | null,
): buf is ArrayBuffer {
  if (!buf || buf.byteLength < 1024) {
    return false;
  }
  const view = new DataView(buf);
  return view.getUint32(0, true) === EXPECTED_INDEX_SNAPSHOT_VERSION;
}

const POPULARITY_SIDECAR_MAGIC = [0x59, 0x50, 0x4f, 0x50] as const;
const POPULARITY_SIDECAR_VERSION = 1;

export function isValidPopularityBuffer(
  buf: ArrayBuffer | undefined | null,
): buf is ArrayBuffer {
  if (!buf || buf.byteLength < 8) {
    return false;
  }
  const header = new Uint8Array(buf, 0, 8);
  for (let i = 0; i < POPULARITY_SIDECAR_MAGIC.length; i += 1) {
    if (header[i] !== POPULARITY_SIDECAR_MAGIC[i]) {
      return false;
    }
  }
  const view = new DataView(buf);
  if (view.getUint16(4, true) !== POPULARITY_SIDECAR_VERSION) {
    return false;
  }
  const entryCount = view.getUint16(6, true);
  const minLength = 8 + entryCount * 6;
  const maxLength = 8 + entryCount * 8;
  return buf.byteLength >= minLength && buf.byteLength <= maxLength;
}

/**
 * Normalizes both legacy raw `ArrayBuffer` IDB entries (cached before TTL support,
 * assigned `cachedAtMs = 0`) and structured `IndexCacheRecord` entries.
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

function parsePopularityCacheEntry(
  raw: unknown,
): TimestampedCacheRecord | undefined {
  if (raw instanceof ArrayBuffer) {
    return isValidPopularityBuffer(raw)
      ? { cachedAtMs: 0, buffer: raw }
      : undefined;
  }
  if (raw && typeof raw === "object") {
    const rec = raw as Partial<TimestampedCacheRecord>;
    if (
      typeof rec.cachedAtMs === "number" &&
      Number.isFinite(rec.cachedAtMs) &&
      isValidPopularityBuffer(rec.buffer)
    ) {
      return { cachedAtMs: rec.cachedAtMs, buffer: rec.buffer };
    }
  }
  return undefined;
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
    prune: (prefixes?: readonly string[]) => pruneStaleIndexKeys(db, prefixes),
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

async function resolveReleaseContext(
  options: {
    releaseInfo?: SwReleaseInfo | null;
    pageReleaseId?: string | null;
    forceRefresh?: boolean;
  },
): Promise<ReleaseContext> {
  const releaseInfo =
    options.releaseInfo !== undefined
      ? options.releaseInfo
      : await getSwReleaseInfo().catch(() => null);
  const pageReleaseId =
    options.pageReleaseId !== undefined
      ? options.pageReleaseId
      : readPageReleaseId();
  const schemaCompatible = isSwReleaseSchemaCompatible(
    releaseInfo,
    EXPECTED_INDEX_SNAPSHOT_VERSION,
  );
  const pageCompatible = isPageReleaseCompatible(pageReleaseId, releaseInfo);
  const releaseMismatch =
    releaseInfo !== null && (!schemaCompatible || !pageCompatible);
  return {
    releaseInfo,
    schemaCompatible,
    pageCompatible,
    bypassSwCache: Boolean(options.forceRefresh) || releaseMismatch,
  };
}

function maybeNotifySwSchemaMismatch(ctx: ReleaseContext): void {
  if (ctx.releaseInfo !== null && !ctx.schemaCompatible) {
    void revalidateSwData({
      force: true,
      dataSchemaVersion: PWA_DATA_SCHEMA_VERSION,
      indexSnapshotVersion: EXPECTED_INDEX_SNAPSHOT_VERSION,
    }).catch(() => {});
  }
}

function buildDataRequestHeaders(
  options: {
    bypass: boolean;
    conditional?: Record<string, string>;
  },
): Record<string, string> {
  const headers: Record<string, string> = {
    "X-Ygo-Expected-Data-Schema": String(PWA_DATA_SCHEMA_VERSION),
    "X-Ygo-Expected-Index-Snapshot": String(EXPECTED_INDEX_SNAPSHOT_VERSION),
  };
  if (options.bypass) {
    headers["X-Ygo-Data-Bypass"] = "1";
  }
  if (!options.bypass && options.conditional) {
    Object.assign(headers, options.conditional);
  }
  return headers;
}

function progressSourceForResponse(resp: Response): StreamProgressSource {
  const source = resp.headers.get("x-ygo-data-source");
  if (source === "cache" || source === "stale") {
    return "cache-hit";
  }
  return "network";
}

function telemetrySourceForResponse(resp: Response): IndexLoadSource {
  return progressSourceForResponse(resp) === "cache-hit"
    ? "cache-hit"
    : "network-stored";
}

function isResponseVersionHeaderCompatible(
  resp: Response,
  headerName: string,
  expected: number,
): boolean {
  const raw = resp.headers.get(headerName);
  if (raw === null) {
    return true;
  }
  const trimmed = raw.trim();
  if (!/^\d+$/.test(trimmed)) {
    return false;
  }
  const parsed = Number(trimmed);
  if (!Number.isSafeInteger(parsed) || String(parsed) !== trimmed) {
    return false;
  }
  return parsed === expected;
}

function isResponseSchemaCompatible(resp: Response): boolean {
  return (
    isResponseVersionHeaderCompatible(
      resp,
      "x-ygo-data-schema",
      PWA_DATA_SCHEMA_VERSION,
    ) &&
    isResponseVersionHeaderCompatible(
      resp,
      "x-ygo-index-snapshot-version",
      EXPECTED_INDEX_SNAPSHOT_VERSION,
    )
  );
}

// Responses served from Cache Storage, or network responses the SW explicitly
// confirms it wrote to Cache Storage, prove that the SW owns a persistent copy.
// Streaming SW network responses no longer synchronously confirm persistence;
// absent that signal an existing legacy fallback is retained/updated until a
// cache/stale hit, while a first-load SW-managed network response must never
// create a new full duplicate IDB copy.
const SW_PERSISTED_DATA_SOURCES = new Set(["cache", "stale"]);

function isSwPersistedResponse(resp: Response): boolean {
  const persisted = resp.headers.get("x-ygo-data-persisted");
  if (persisted?.trim() === "1") {
    return true;
  }
  const source = resp.headers.get("x-ygo-data-source");
  return (
    source !== null &&
    SW_PERSISTED_DATA_SOURCES.has(source.trim().toLowerCase())
  );
}

function isSwManagedResponse(resp: Response): boolean {
  return resp.headers.get("x-ygo-data-source") !== null;
}

async function openDefaultStore(
  override: IndexBlobStore | null | undefined,
): Promise<IndexBlobStore | null> {
  if (override !== undefined) {
    return override;
  }
  try {
    const db = await openIndexIdb();
    return createIdbBlobStore(db);
  } catch {
    return null;
  }
}

async function readLegacyIndexEntry(
  store: IndexBlobStore | null,
): Promise<IndexCacheRecord | undefined> {
  if (!store) {
    return undefined;
  }
  try {
    return parseIndexCacheEntry(await store.get<unknown>(INDEX_CACHE_KEY));
  } catch {
    return undefined;
  }
}

async function readLegacyPopularityRecord(
  store: IndexBlobStore | null,
): Promise<TimestampedCacheRecord | undefined> {
  if (!store) {
    return undefined;
  }
  try {
    return parsePopularityCacheEntry(
      await store.get<unknown>(POPULARITY_SIDECAR_CACHE_KEY),
    );
  } catch {
    return undefined;
  }
}

async function pruneSwManagedLegacyKeys(
  store: IndexBlobStore | null,
  prefixes: readonly string[],
): Promise<void> {
  if (!store) {
    return;
  }
  try {
    await store.prune(prefixes);
  } catch {
    // Pruning legacy fallback keys is best-effort.
  }
}

async function storeNonSwFallback<T>(
  store: IndexBlobStore | null,
  key: string,
  value: T,
): Promise<void> {
  if (!store) {
    return;
  }
  try {
    await store.put(key, value);
  } catch {
    // Non-SW fallback persistence is best-effort.
  }
}

/**
 * Fetches or retrieves `cards-index.bin` (preferring Zstandard-compressed
 * `/data/cards-index.bin.zst` with automatic fallback to `/data/cards-index.bin`)
 * through the release-aware Service Worker Cache Storage policy.
 *
 * The Service Worker owns the canonical byte cache keyed by catalog revision +
 * schema; the client only transfers bytes when the SW cache misses (first load
 * or release change). Legacy IndexedDB buffers are validated and used as an
 * offline/first-load bridge, then pruned once Cache Storage owns the data.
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
  const fetchFn = opts.fetchImpl ?? fetch;

  const ctx = await resolveReleaseContext(opts);
  maybeNotifySwSchemaMismatch(ctx);
  const bypass = forceRefresh || ctx.bypassSwCache;

  const store = await openDefaultStore(opts.store);
  const legacyEntry = await readLegacyIndexEntry(store);

  const returnLegacyFallback = (
    entry: IndexCacheRecord,
  ): IndexLoadTelemetry => {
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

  const requestHeaders = buildDataRequestHeaders({
    bypass,
    conditional: buildConditionalIndexHeaders(legacyEntry),
  });
  const baseInit = fetchInitWithPriority(
    {
      cache: bypass ? "no-store" : "default",
      headers: requestHeaders,
    },
    priority,
  );
  const bypassInit = fetchInitWithPriority(
    {
      cache: "no-store",
      headers: buildDataRequestHeaders({ bypass: true }),
    },
    priority,
  );

  let activeUrl = INDEX_ZST_URL;
  let activeResp: Response | null = null;
  let lastError: unknown = null;

  const fetchSafely = async (
    url: string,
    init: RequestInit,
  ): Promise<Response | null> => {
    try {
      return await fetchFn(url, init);
    } catch (err) {
      lastError = err;
      return null;
    }
  };

  activeResp = await fetchSafely(INDEX_ZST_URL, baseInit);
  if (activeResp && activeResp.status === 404) {
    activeUrl = INDEX_RAW_URL;
    activeResp = await fetchSafely(INDEX_RAW_URL, baseInit);
  } else if (!activeResp) {
    activeUrl = INDEX_RAW_URL;
    activeResp = await fetchSafely(INDEX_RAW_URL, baseInit);
  }

  if (!activeResp) {
    if (legacyEntry) {
      return returnLegacyFallback(legacyEntry);
    }
    throw lastError instanceof Error
      ? lastError
      : new Error("Failed to fetch cards-index.bin");
  }

  if (activeResp.status === 304 && legacyEntry) {
    const refreshedRecord: IndexCacheRecord = {
      cachedAtMs: nowMs,
      buffer: legacyEntry.buffer,
      etag: activeResp.headers.get("etag") ?? legacyEntry.etag,
      lastModified:
        activeResp.headers.get("last-modified") ?? legacyEntry.lastModified,
    };
    await storeNonSwFallback(store, INDEX_CACHE_KEY, refreshedRecord);
    return returnLegacyFallback(refreshedRecord);
  }

  if (!activeResp.ok) {
    if (legacyEntry) {
      return returnLegacyFallback(legacyEntry);
    }
    throw new Error(
      `Failed to fetch cards-index.bin (HTTP ${activeResp.status})`,
    );
  }

  const parseIndexResponse = async (
    resp: Response,
  ): Promise<{ buf: ArrayBuffer; resp: Response }> => {
    const source = progressSourceForResponse(resp);
    const buf = await maybeDecompressGzip(
      await readResponseBytesWithProgress(
        resp,
        FALLBACK_INDEX_RAW_BYTES,
        onProgress,
        source,
      ),
    );
    return { buf, resp };
  };

  let parsed: { buf: ArrayBuffer; resp: Response };
  try {
    parsed = await parseIndexResponse(activeResp);
  } catch (err) {
    if (legacyEntry) {
      return returnLegacyFallback(legacyEntry);
    }
    throw err;
  }

  let needsBypassRetry =
    !isResponseSchemaCompatible(parsed.resp) ||
    !isValidIndexBuffer(parsed.buf);
  if (needsBypassRetry && !forceRefresh) {
    const retryResp = await fetchSafely(activeUrl, bypassInit);
    if (retryResp?.ok) {
      if (retryResp.status === 304 && legacyEntry) {
        return returnLegacyFallback(legacyEntry);
      }
      try {
        parsed = await parseIndexResponse(retryResp);
        needsBypassRetry =
          !isResponseSchemaCompatible(parsed.resp) ||
          !isValidIndexBuffer(parsed.buf);
      } catch (err) {
        if (legacyEntry) {
          return returnLegacyFallback(legacyEntry);
        }
        throw err;
      }
    }
  }

  if (needsBypassRetry || !isValidIndexBuffer(parsed.buf)) {
    if (legacyEntry) {
      return returnLegacyFallback(legacyEntry);
    }
    throw new Error(
      `Invalid cards-index.bin header (expected snapshot v${EXPECTED_INDEX_SNAPSHOT_VERSION})`,
    );
  }

  const swPersisted = isSwPersistedResponse(parsed.resp);
  if (swPersisted) {
    await pruneSwManagedLegacyKeys(store, LEGACY_INDEX_KEY_PREFIXES);
  } else {
    if (!isSwManagedResponse(parsed.resp)) {
      requestRuntimeDataCacheWarm(activeUrl);
    }
    if (!isSwManagedResponse(parsed.resp) || legacyEntry) {
      // Cache Storage owns SW-managed network bytes once the async write lands.
      // Never create a brand-new full IDB duplicate for a first SW network load;
      // only keep updating an already-existing legacy fallback until a cache hit
      // proves Cache Storage ownership and prunes it.
      const record = makeIndexRecordFromResponse(
        parsed.buf,
        parsed.resp,
        nowMs,
      );
      await storeNonSwFallback(store, INDEX_CACHE_KEY, record);
    }
  }
  return {
    bytes: new Uint8Array(parsed.buf),
    source: telemetrySourceForResponse(parsed.resp),
    byteLength: parsed.buf.byteLength,
  };
}

/**
 * Loads `/data/popularity.bin` through the Service Worker data cache (or the
 * legacy IndexedDB fallback when no SW/Cache Storage is available).
 */
export async function loadLocalPopularityWithCache(
  priority?: FetchPriority,
  options: LoadPopularityOptions = {},
): Promise<PopularityLoadTelemetry> {
  const nowMs = options.nowMs ?? Date.now();
  const store = await openDefaultStore(options.store);
  const sidecarRes = await loadPopularitySidecar(priority, store, options, nowMs);
  return {
    sidecarBytes: sidecarRes.bytes,
    sidecarSource: sidecarRes.source,
    cachedAtMs: nowMs,
  };
}

/**
 * Alias retained for existing callers; uses the same release-aware SW cache path.
 */
export async function loadPopularityDataWithCache(
  priority?: FetchPriority,
  options: LoadPopularityOptions = {},
): Promise<PopularityLoadTelemetry> {
  return loadLocalPopularityWithCache(priority, options);
}

async function loadPopularitySidecar(
  priority: FetchPriority | undefined,
  store: IndexBlobStore | null,
  options: LoadPopularityOptions,
  nowMs: number,
): Promise<{
  bytes: Uint8Array | null;
  source: PopularityLoadSource;
}> {
  const fetchFn = options.fetchImpl ?? fetch;
  const ctx = await resolveReleaseContext({
    releaseInfo: options.releaseInfo,
    pageReleaseId: options.pageReleaseId,
    forceRefresh: options.forceRefresh,
  });
  maybeNotifySwSchemaMismatch(ctx);
  const bypass = Boolean(options.forceRefresh) || ctx.bypassSwCache;
  const legacyRecord = await readLegacyPopularityRecord(store);

  const returnLegacyFallback = (entry: TimestampedCacheRecord) => ({
    bytes: new Uint8Array(entry.buffer),
    source: "idb-hit" as const,
  });

  const baseInit = fetchInitWithPriority(
    {
      cache: bypass ? "no-store" : "default",
      headers: buildDataRequestHeaders({ bypass }),
    },
    priority,
  );
  const bypassInit = fetchInitWithPriority(
    {
      cache: "no-store",
      headers: buildDataRequestHeaders({ bypass: true }),
    },
    priority,
  );

  const fetchSafely = async (init: RequestInit): Promise<Response | null> => {
    try {
      return await fetchFn(POPULARITY_URL, init);
    } catch {
      return null;
    }
  };

  let resp = await fetchSafely(baseInit);
  if (resp && resp.status === 304) {
    return legacyRecord ? returnLegacyFallback(legacyRecord) : {
      bytes: null,
      source: "unavailable",
    };
  }
  if (!resp?.ok) {
    if (legacyRecord) {
      return returnLegacyFallback(legacyRecord);
    }
    return { bytes: null, source: "unavailable" };
  }

  const parsePopularityResponse = async (
    response: Response,
  ): Promise<{ buf: ArrayBuffer; raw: boolean }> => {
    const raw = await response.arrayBuffer();
    const buf = await maybeDecompressGzip(raw);
    return { buf, raw: isValidPopularityBuffer(buf) };
  };

  let parsed: { buf: ArrayBuffer; raw: boolean };
  try {
    parsed = await parsePopularityResponse(resp);
  } catch {
    if (legacyRecord) {
      return returnLegacyFallback(legacyRecord);
    }
    return { bytes: null, source: "unavailable" };
  }

  let needsRetry =
    !isResponseSchemaCompatible(resp) || !isValidPopularityBuffer(parsed.buf);
  if (needsRetry && !options.forceRefresh) {
    const retryResp = await fetchSafely(bypassInit);
    if (retryResp?.ok) {
      try {
        parsed = await parsePopularityResponse(retryResp);
        resp = retryResp;
        needsRetry =
          !isResponseSchemaCompatible(retryResp) ||
          !isValidPopularityBuffer(parsed.buf);
      } catch {
        if (legacyRecord) {
          return returnLegacyFallback(legacyRecord);
        }
        return { bytes: null, source: "unavailable" };
      }
    }
  }

  if (needsRetry || !isValidPopularityBuffer(parsed.buf)) {
    if (legacyRecord) {
      return returnLegacyFallback(legacyRecord);
    }
    return { bytes: null, source: "unavailable" };
  }

  const swPersisted = isSwPersistedResponse(resp);
  if (swPersisted) {
    await pruneSwManagedLegacyKeys(store, LEGACY_POPULARITY_KEY_PREFIXES);
  } else {
    if (!isSwManagedResponse(resp)) {
      requestRuntimeDataCacheWarm(POPULARITY_URL);
    }
    if (!isSwManagedResponse(resp) || legacyRecord) {
      // Never create a brand-new full IDB duplicate for a first SW network load;
      // only keep updating an already-existing legacy fallback until a cache hit
      // proves Cache Storage ownership and prunes it.
      await storeNonSwFallback(store, POPULARITY_SIDECAR_CACHE_KEY, {
        cachedAtMs: nowMs,
        buffer: parsed.buf,
      } satisfies TimestampedCacheRecord);
    }
  }
  return {
    bytes: new Uint8Array(parsed.buf),
    source: telemetrySourceForResponse(resp),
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

function pruneStaleIndexKeys(
  db: IDBDatabase,
  prefixes: readonly string[] = ALL_LEGACY_BLOB_KEY_PREFIXES,
): Promise<void> {
  return new Promise((resolve, reject) => {
    const tx = db.transaction(IDB_STORE, "readwrite");
    const store = tx.objectStore(IDB_STORE);
    const keysReq = store.getAllKeys();
    keysReq.onsuccess = () => {
      const keys = keysReq.result;
      for (const k of keys) {
        if (
          typeof k === "string" &&
          prefixes.some((prefix) => k.startsWith(prefix))
        ) {
          store.delete(k);
        }
      }
    };
    tx.oncomplete = () => resolve();
    tx.onerror = () =>
      reject(tx.error ?? keysReq.error ?? new Error("IDB prune failed"));
    tx.onabort = () =>
      reject(tx.error ?? new Error("IDB prune transaction aborted"));
  });
}
