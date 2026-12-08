import assert from "node:assert/strict";
import { describe, it } from "node:test";
import zlib from "node:zlib";
import {
  buildConditionalIndexHeaders,
  EXPECTED_INDEX_SNAPSHOT_VERSION,
  INDEX_TTL_MS,
  type IndexBlobStore,
  type IndexCacheRecord,
  isIndexCacheEntryFresh,
  loadIndexBinWithCache,
  parseIndexCacheEntry,
} from "../src/index-idb-cache.ts";

function makeValidIndexBuffer(markerByte: number, size = 2048): ArrayBuffer {
  const buf = new ArrayBuffer(size);
  const view = new DataView(buf);
  view.setUint32(0, EXPECTED_INDEX_SNAPSHOT_VERSION, true);
  new Uint8Array(buf)[4] = markerByte;
  return buf;
}

class MemoryBlobStore implements IndexBlobStore {
  readonly map = new Map<string, unknown>();
  pruneCount = 0;

  async get<T>(key: string): Promise<T | undefined> {
    return this.map.get(key) as T | undefined;
  }

  async put<T>(key: string, val: T): Promise<void> {
    this.map.set(key, val);
  }

  async prune(): Promise<void> {
    this.pruneCount += 1;
  }
}

describe("cards-index.bin client freshness & weekly update pickup", () => {
  it("parses legacy raw ArrayBuffer entries with cachedAtMs=0 so existing visitors revalidate once", () => {
    const legacyBuf = makeValidIndexBuffer(0x11);
    const parsed = parseIndexCacheEntry(legacyBuf);
    assert.ok(parsed);
    assert.equal(parsed.cachedAtMs, 0);
    assert.equal(isIndexCacheEntryFresh(parsed, Date.now()), false);
  });

  it("builds conditional If-None-Match / If-Modified-Since headers accurately", () => {
    const buf = makeValidIndexBuffer(0x22);
    assert.deepEqual(
      buildConditionalIndexHeaders({
        cachedAtMs: 1_000,
        buffer: buf,
        etag: '"week-1"',
        lastModified: "Mon, 07 Dec 2026 06:00:00 GMT",
      }),
      { "If-None-Match": '"week-1"' },
    );
    assert.deepEqual(
      buildConditionalIndexHeaders({
        cachedAtMs: 1_000,
        buffer: buf,
        lastModified: "Mon, 07 Dec 2026 06:00:00 GMT",
      }),
      { "If-Modified-Since": "Mon, 07 Dec 2026 06:00:00 GMT" },
    );
    assert.equal(
      buildConditionalIndexHeaders({ cachedAtMs: 1_000, buffer: buf }),
      undefined,
    );
  });

  it("serves fresh cached index within 24h TTL without hitting the network", async () => {
    const store = new MemoryBlobStore();
    const week1Buf = makeValidIndexBuffer(0x31);
    const t0 = 1_700_000_000_000;
    await store.put<IndexCacheRecord>("cards-index-r13-v3", {
      cachedAtMs: t0,
      buffer: week1Buf,
      etag: '"week-1"',
    });

    let fetchCalls = 0;
    const res = await loadIndexBinWithCache({
      store,
      nowMs: t0 + INDEX_TTL_MS - 1_000,
      fetchImpl: async () => {
        fetchCalls += 1;
        throw new Error("Should not fetch while cache is fresh");
      },
    });

    assert.equal(fetchCalls, 0);
    assert.equal(res.source, "idb-hit");
    assert.equal(res.bytes[4], 0x31);
  });

  it("revalidates after 24h via If-None-Match, handles 304 Not Modified without downloading body, and refreshes TTL", async () => {
    const store = new MemoryBlobStore();
    const week1Buf = makeValidIndexBuffer(0x41);
    const t0 = 1_700_000_000_000;
    const tRevalidate = t0 + INDEX_TTL_MS + 60_000;
    await store.put<IndexCacheRecord>("cards-index-r13-v3", {
      cachedAtMs: t0,
      buffer: week1Buf,
      etag: '"week-1"',
    });

    let seenHeaders: Headers | undefined;
    let seenCache: RequestCache | undefined;
    const res = await loadIndexBinWithCache({
      store,
      nowMs: tRevalidate,
      fetchImpl: async (_url, init) => {
        seenHeaders = new Headers(init?.headers);
        seenCache = init?.cache;
        return new Response(null, {
          status: 304,
          headers: { ETag: '"week-1"' },
        });
      },
    });

    assert.equal(seenCache, "no-cache");
    assert.equal(seenHeaders?.get("if-none-match"), '"week-1"');
    assert.equal(res.source, "idb-hit");
    assert.equal(res.bytes[4], 0x41);

    // Wait a microtask for async IDB put to settle
    await Promise.resolve();
    const updated = (await store.get<IndexCacheRecord>(
      "cards-index-r13-v3",
    )) as IndexCacheRecord;
    assert.equal(updated.cachedAtMs, tRevalidate);
    assert.equal(updated.etag, '"week-1"');
  });

  it("downloads and persists new weekly cards when server returns 200 OK after TTL expires", async () => {
    const store = new MemoryBlobStore();
    const week1Buf = makeValidIndexBuffer(0x51);
    const week2Buf = makeValidIndexBuffer(0x52, 2304);
    const t0 = 1_700_000_000_000;
    const tWeek2 = t0 + INDEX_TTL_MS + 10_000;

    await store.put<IndexCacheRecord>("cards-index-r13-v3", {
      cachedAtMs: t0,
      buffer: week1Buf,
      etag: '"week-1"',
    });

    const res = await loadIndexBinWithCache({
      store,
      nowMs: tWeek2,
      fetchImpl: async (_url, init) => {
        const headers = new Headers(init?.headers);
        assert.equal(headers.get("if-none-match"), '"week-1"');
        return new Response(week2Buf, {
          status: 200,
          headers: {
            ETag: '"week-2"',
            "Last-Modified": "Mon, 14 Dec 2026 06:00:00 GMT",
          },
        });
      },
    });

    assert.equal(res.source, "network-stored");
    assert.equal(res.byteLength, 2304);
    assert.equal(res.bytes[4], 0x52);

    await Promise.resolve();
    const persisted = (await store.get<IndexCacheRecord>(
      "cards-index-r13-v3",
    )) as IndexCacheRecord;
    assert.equal(persisted.cachedAtMs, tWeek2);
    assert.equal(persisted.etag, '"week-2"');
    assert.equal(persisted.lastModified, "Mon, 14 Dec 2026 06:00:00 GMT");
    assert.equal(new Uint8Array(persisted.buffer)[4], 0x52);
  });

  it("migrates legacy untimestamped IDB ArrayBuffer visitors to new weekly cards on next visit", async () => {
    const store = new MemoryBlobStore();
    const legacyBuf = makeValidIndexBuffer(0x61);
    const freshBuf = makeValidIndexBuffer(0x62, 2560);
    const nowMs = 1_700_500_000_000;

    // Seed old pre-TTL raw ArrayBuffer format
    await store.put<ArrayBuffer>("cards-index-r13-v3", legacyBuf);

    const res = await loadIndexBinWithCache({
      store,
      nowMs,
      fetchImpl: async () =>
        new Response(freshBuf, {
          status: 200,
          headers: { ETag: '"migrated-week"' },
        }),
    });

    assert.equal(res.source, "network-stored");
    assert.equal(res.bytes[4], 0x62);

    await Promise.resolve();
    const migrated = (await store.get<IndexCacheRecord>(
      "cards-index-r13-v3",
    )) as IndexCacheRecord;
    assert.equal(migrated.cachedAtMs, nowMs);
    assert.equal(migrated.etag, '"migrated-week"');
  });

  it("falls back gracefully to stale cached index when returning visitor is offline", async () => {
    const store = new MemoryBlobStore();
    const staleBuf = makeValidIndexBuffer(0x71);
    const t0 = 1_700_000_000_000;
    await store.put<IndexCacheRecord>("cards-index-r13-v3", {
      cachedAtMs: t0,
      buffer: staleBuf,
      etag: '"week-1"',
    });

    const res = await loadIndexBinWithCache({
      store,
      nowMs: t0 + INDEX_TTL_MS * 10,
      fetchImpl: async () => {
        throw new Error("Network offline");
      },
    });

    assert.equal(res.source, "idb-hit");
    assert.equal(res.bytes[4], 0x71);
  });

  it("bypasses cache and conditional headers when forceRefresh is true", async () => {
    const store = new MemoryBlobStore();
    const staleBuf = makeValidIndexBuffer(0x81);
    const freshBuf = makeValidIndexBuffer(0x82);
    const t0 = 1_700_000_000_000;
    await store.put<IndexCacheRecord>("cards-index-r13-v3", {
      cachedAtMs: t0,
      buffer: staleBuf,
      etag: '"week-1"',
    });

    let seenHeaders: Headers | undefined;
    const res = await loadIndexBinWithCache({
      forceRefresh: true,
      store,
      nowMs: t0 + 1_000,
      fetchImpl: async (_url, init) => {
        seenHeaders = new Headers(init?.headers);
        assert.equal(init?.cache, "no-cache");
        return new Response(freshBuf, {
          status: 200,
          headers: { ETag: '"forced-week"' },
        });
      },
    });

    assert.equal(seenHeaders?.get("if-none-match"), null);
    assert.equal(res.source, "network-stored");
    assert.equal(res.bytes[4], 0x82);
  });

  it("fetches /data/cards-index.bin.zst and transparently decompresses Zstd payloads", async () => {
    const store = new MemoryBlobStore();
    const rawBuf = makeValidIndexBuffer(0x91, 4096);
    const zstBuf = zlib.zstdCompressSync(new Uint8Array(rawBuf), {
      params: {
        [zlib.constants.ZSTD_c_compressionLevel]: 19,
        [zlib.constants.ZSTD_c_windowLog]: 23,
      },
    });
    const requestedUrls: string[] = [];

    const res = await loadIndexBinWithCache({
      store,
      nowMs: 1_700_000_000_000,
      fetchImpl: async (url) => {
        requestedUrls.push(String(url));
        return new Response(new Uint8Array(zstBuf), {
          status: 200,
          headers: {
            "Content-Type": "application/zstd",
            ETag: '"zst-week-1"',
          },
        });
      },
    });

    assert.deepEqual(requestedUrls, ["/data/cards-index.bin.zst"]);
    assert.equal(res.source, "network-stored");
    assert.equal(res.byteLength, 4096);
    assert.equal(res.bytes[4], 0x91);

    await Promise.resolve();
    const persisted = (await store.get<IndexCacheRecord>(
      "cards-index-r13-v3",
    )) as IndexCacheRecord;
    assert.equal(persisted.etag, '"zst-week-1"');
    assert.equal(persisted.buffer.byteLength, 4096);
  });

  it("falls back to /data/cards-index.bin when /data/cards-index.bin.zst returns 404", async () => {
    const store = new MemoryBlobStore();
    const rawBuf = makeValidIndexBuffer(0x92, 2048);
    const requestedUrls: string[] = [];

    const res = await loadIndexBinWithCache({
      store,
      nowMs: 1_700_000_000_000,
      fetchImpl: async (url) => {
        const u = String(url);
        requestedUrls.push(u);
        if (u.endsWith(".zst")) {
          return new Response("Not Found", { status: 404 });
        }
        return new Response(rawBuf, {
          status: 200,
          headers: { ETag: '"raw-fallback"' },
        });
      },
    });

    assert.deepEqual(requestedUrls, [
      "/data/cards-index.bin.zst",
      "/data/cards-index.bin",
    ]);
    assert.equal(res.source, "network-stored");
    assert.equal(res.bytes[4], 0x92);
  });
});
