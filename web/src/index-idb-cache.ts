const IDB_NAME = "ygo-psct-index-db";
const IDB_STORE = "index-blobs";
const INDEX_CACHE_KEY = "cards-index-r12-v18";
const POPULARITY_SIDECAR_CACHE_KEY = "popularity-sidecar-v1";
const YGOPRODECK_OVERLAY_CACHE_KEY = "ygoprodeck-popularity-overlay-v2";

/** Expected little-endian `u32` header version at byte offset 0 of `cards-index.bin`. */
export const EXPECTED_INDEX_SNAPSHOT_VERSION = 2;

/** 24-hour TTL (86,400,000 ms) for client-side popularity caches in IndexedDB. */
export const POPULARITY_TTL_MS = 86_400_000;

export interface IndexLoadTelemetry {
  bytes: Uint8Array | null;
  source: "idb-hit" | "network-stored" | "builtin";
  byteLength: number;
}

export interface PopularityLoadTelemetry {
  sidecarBytes: Uint8Array | null;
  overlayTriplets: Uint32Array | null;
  sidecarSource: "idb-hit" | "network-stored" | "unavailable";
  overlaySource: "idb-hit" | "network-stored" | "unavailable";
  cachedAtMs: number;
}

interface TimestampedCacheRecord {
  cachedAtMs: number;
  buffer: ArrayBuffer;
}

interface YgoProDeckMiscEntry {
  views?: number;
  viewsweek?: number;
}

interface YgoProDeckImageEntry {
  id?: number;
}

export interface YgoProDeckCardRow {
  id?: number;
  card_images?: YgoProDeckImageEntry[];
  misc_info?: YgoProDeckMiscEntry[];
}

export interface YgoProDeckResponse {
  data?: YgoProDeckCardRow[];
}

/**
 * Formats the date 60 days prior to `nowMs` as `YYYY-MM-DD` for the YGOPRODeck `startdate` slice.
 */
export function formatStartDate60DaysAgo(nowMs = Date.now()): string {
  const sixtyDaysMs = 60 * POPULARITY_TTL_MS;
  return new Date(nowMs - sixtyDaysMs).toISOString().slice(0, 10);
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
    let buf = await resp.arrayBuffer();
    if (!isValidIndexBuffer(buf) && !forceRefresh) {
      const retryResp = await fetch("/data/cards-index.bin", {
        cache: "no-cache",
      });
      if (retryResp.ok) {
        buf = await retryResp.arrayBuffer();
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
 * Loads local `/data/popularity.bin` (or its 24h IDB cache) and any already-cached
 * YGOPRODeck overlay from IndexedDB WITHOUT blocking on external `db.ygoprodeck.com` network fetches.
 */
export async function loadLocalPopularityWithCache(): Promise<PopularityLoadTelemetry> {
  const nowMs = Date.now();
  let db: IDBDatabase | null = null;
  try {
    db = await openIndexIdb();
  } catch {
    db = null;
  }

  const [sidecarRes, cachedOverlayRes] = await Promise.all([
    loadPopularitySidecar(db, nowMs),
    readCachedYgoProDeckOverlay(db, nowMs),
  ]);

  return {
    sidecarBytes: sidecarRes.bytes,
    overlayTriplets: cachedOverlayRes.triplets,
    sidecarSource: sidecarRes.source,
    overlaySource: cachedOverlayRes.isFresh ? "idb-hit" : "unavailable",
    cachedAtMs: nowMs,
  };
}

/**
 * Fetches fresh YGOPRODeck popularity overlay slices from `db.ygoprodeck.com` in the background
 * and persists them to IndexedDB for 24 hours.
 */
export async function loadPopularityOverlayFromNetwork(): Promise<Uint32Array | null> {
  const nowMs = Date.now();
  let db: IDBDatabase | null = null;
  try {
    db = await openIndexIdb();
  } catch {
    db = null;
  }
  const res = await fetchYgoProDeckOverlayNetwork(db, nowMs);
  return res.triplets;
}

/**
 * Loads Layer A (`/data/popularity.bin` weekly sidecar) and Layer B (lightweight CORS-enabled
 * YGOPRODeck slices: `staple=yes&misc=yes`, `banlist=tcg&misc=yes`, `startdate=<60_days_ago>&misc=yes`)
 * with a strict 24-hour (`86,400,000` ms) IndexedDB cache and graceful offline fallback.
 */
export async function loadPopularityDataWithCache(): Promise<PopularityLoadTelemetry> {
  const nowMs = Date.now();
  let db: IDBDatabase | null = null;
  try {
    db = await openIndexIdb();
  } catch {
    db = null;
  }

  const [sidecarRes, overlayRes] = await Promise.all([
    loadPopularitySidecar(db, nowMs),
    loadYgoProDeckOverlay(db, nowMs),
  ]);

  return {
    sidecarBytes: sidecarRes.bytes,
    overlayTriplets: overlayRes.triplets,
    sidecarSource: sidecarRes.source,
    overlaySource: overlayRes.source,
    cachedAtMs: nowMs,
  };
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
        if (nowMs - rec.cachedAtMs < POPULARITY_TTL_MS) {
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
    const buf = await resp.arrayBuffer();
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

export function extractYgoProDeckOverlayTriplets(
  responses: YgoProDeckResponse[],
): Uint32Array {
  const byId = new Map<number, [number, number]>();
  for (const resp of responses) {
    if (!Array.isArray(resp.data)) {
      continue;
    }
    for (const card of resp.data) {
      if (!Array.isArray(card.misc_info)) {
        continue;
      }
      const misc = card.misc_info[0];
      if (!misc) {
        continue;
      }
      const viewsWeek =
        typeof misc.viewsweek === "number" && misc.viewsweek > 0
          ? misc.viewsweek >>> 0
          : 0;
      const viewsTotal =
        typeof misc.views === "number" && misc.views > 0
          ? misc.views >>> 0
          : 0;
      if (viewsWeek === 0 && viewsTotal === 0) {
        continue;
      }

      const candidateIds: number[] = [];
      if (typeof card.id === "number" && card.id > 0) {
        candidateIds.push(card.id >>> 0);
      }
      if (Array.isArray(card.card_images)) {
        for (const img of card.card_images) {
          if (typeof img?.id === "number" && img.id > 0) {
            const imgId = img.id >>> 0;
            if (!candidateIds.includes(imgId)) {
              candidateIds.push(imgId);
            }
          }
        }
      }

      for (const cid of candidateIds) {
        const prev = byId.get(cid);
        if (!prev) {
          byId.set(cid, [viewsWeek, viewsTotal]);
        } else {
          byId.set(cid, [
            Math.max(prev[0], viewsWeek),
            Math.max(prev[1], viewsTotal),
          ]);
        }
      }
    }
  }

  const triplets = new Uint32Array(byId.size * 3);
  let offset = 0;
  for (const [id, [vw, vt]] of byId.entries()) {
    triplets[offset] = id;
    triplets[offset + 1] = vw;
    triplets[offset + 2] = vt;
    offset += 3;
  }
  return triplets;
}

async function readCachedYgoProDeckOverlay(
  db: IDBDatabase | null,
  nowMs: number,
): Promise<{
  triplets: Uint32Array | null;
  isFresh: boolean;
}> {
  if (db) {
    try {
      const rec = await idbGet<TimestampedCacheRecord>(
        db,
        YGOPRODECK_OVERLAY_CACHE_KEY,
      );
      if (
        rec?.buffer &&
        rec.buffer.byteLength >= 12 &&
        rec.buffer.byteLength % 12 === 0
      ) {
        const isFresh = nowMs - rec.cachedAtMs < POPULARITY_TTL_MS;
        return {
          triplets: new Uint32Array(rec.buffer),
          isFresh,
        };
      }
    } catch {
      // Ignore IDB read errors
    }
  }
  return {
    triplets: null,
    isFresh: false,
  };
}

async function fetchYgoProDeckOverlayNetwork(
  db: IDBDatabase | null,
  nowMs: number,
): Promise<{
  triplets: Uint32Array | null;
  source: "network-stored" | "unavailable";
}> {
  const startDate = formatStartDate60DaysAgo(nowMs);
  const sliceUrls = [
    "https://db.ygoprodeck.com/api/v7/cardinfo.php?staple=yes&misc=yes",
    "https://db.ygoprodeck.com/api/v7/cardinfo.php?banlist=tcg&misc=yes",
    `https://db.ygoprodeck.com/api/v7/cardinfo.php?startdate=${startDate}&misc=yes`,
  ];

  try {
    const settled = await Promise.allSettled(
      sliceUrls.map(async (url) => {
        const init: RequestInit =
          typeof AbortSignal !== "undefined" && "timeout" in AbortSignal
            ? { signal: AbortSignal.timeout(2500) }
            : {};
        const resp = await fetch(url, init);
        if (!resp.ok) {
          throw new Error(`HTTP ${resp.status}`);
        }
        return (await resp.json()) as YgoProDeckResponse;
      }),
    );

    const fulfilled: YgoProDeckResponse[] = [];
    for (const item of settled) {
      if (item.status === "fulfilled" && item.value) {
        fulfilled.push(item.value);
      }
    }

    const triplets = extractYgoProDeckOverlayTriplets(fulfilled);
    if (triplets.length > 0) {
      if (db) {
        const record: TimestampedCacheRecord = {
          cachedAtMs: nowMs,
          buffer: triplets.buffer.slice(0) as ArrayBuffer,
        };
        void idbPut(db, YGOPRODECK_OVERLAY_CACHE_KEY, record).catch(() => {});
      }
      return {
        triplets,
        source: "network-stored",
      };
    }
  } catch {
    // Graceful offline fallback
  }

  return {
    triplets: null,
    source: "unavailable",
  };
}

async function loadYgoProDeckOverlay(
  db: IDBDatabase | null,
  nowMs: number,
): Promise<{
  triplets: Uint32Array | null;
  source: "idb-hit" | "network-stored" | "unavailable";
}> {
  const cached = await readCachedYgoProDeckOverlay(db, nowMs);
  if (cached.isFresh && cached.triplets) {
    return {
      triplets: cached.triplets,
      source: "idb-hit",
    };
  }

  const net = await fetchYgoProDeckOverlayNetwork(db, nowMs);
  if (net.triplets) {
    return net;
  }

  if (cached.triplets) {
    return {
      triplets: cached.triplets,
      source: "idb-hit",
    };
  }

  return {
    triplets: null,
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
            (k.startsWith("ygoprodeck-popularity-overlay-") &&
              k !== YGOPRODECK_OVERLAY_CACHE_KEY))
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
