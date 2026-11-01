const IDB_NAME = "ygo-psct-index-db";
const IDB_STORE = "index-blobs";
const INDEX_CACHE_KEY = "cards-index-r10-v15";

export interface IndexLoadTelemetry {
  bytes: Uint8Array | null;
  source: "idb-hit" | "network-stored" | "builtin";
  byteLength: number;
}

/**
 * Fetches or retrieves `cards-index.bin` from IndexedDB (`ygo-psct-index-db`)
 * without blocking on `manifest.json`, so repeat page loads require zero network transfer.
 */
export async function loadIndexBinWithCache(): Promise<IndexLoadTelemetry> {
  try {
    const db = await openIndexIdb();
    const cached = await idbGet(db, INDEX_CACHE_KEY);
    if (cached && cached.byteLength > 0) {
      return {
        bytes: new Uint8Array(cached),
        source: "idb-hit",
        byteLength: cached.byteLength,
      };
    }

    const resp = await fetch("/data/cards-index.bin");
    if (!resp.ok) {
      throw new Error(`HTTP ${resp.status}`);
    }
    const buf = await resp.arrayBuffer();
    void idbPut(db, INDEX_CACHE_KEY, buf).catch(() => {});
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

function idbGet(
  db: IDBDatabase,
  key: string,
): Promise<ArrayBuffer | undefined> {
  return new Promise((resolve, reject) => {
    const tx = db.transaction(IDB_STORE, "readonly");
    const req = tx.objectStore(IDB_STORE).get(key);
    req.onsuccess = () => resolve(req.result as ArrayBuffer | undefined);
    req.onerror = () => reject(req.error ?? new Error("IDB get failed"));
  });
}

function idbPut(
  db: IDBDatabase,
  key: string,
  val: ArrayBuffer,
): Promise<void> {
  return new Promise((resolve, reject) => {
    const tx = db.transaction(IDB_STORE, "readwrite");
    const req = tx.objectStore(IDB_STORE).put(val, key);
    req.onsuccess = () => resolve();
    req.onerror = () => reject(req.error ?? new Error("IDB put failed"));
  });
}
