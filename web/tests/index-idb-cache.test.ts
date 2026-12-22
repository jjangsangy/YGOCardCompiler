import assert from "node:assert/strict";
import { describe, it } from "node:test";
import zlib from "node:zlib";
import {
  buildConditionalIndexHeaders,
  EXPECTED_INDEX_SNAPSHOT_VERSION,
  type IndexBlobStore,
  type IndexCacheRecord,
  isValidIndexBuffer,
  isValidPopularityBuffer,
  loadIndexBinWithCache,
  loadLocalPopularityWithCache,
  parseIndexCacheEntry,
} from "../src/index-idb-cache.ts";
import {
  PWA_DATA_SCHEMA_VERSION,
  PWA_SW_PROTOCOL_VERSION,
  type SwReleaseInfo,
} from "../src/sw/protocol.ts";

function makeValidIndexBuffer(markerByte: number, size = 2048): ArrayBuffer {
  const buf = new ArrayBuffer(size);
  const view = new DataView(buf);
  view.setUint32(0, EXPECTED_INDEX_SNAPSHOT_VERSION, true);
  new Uint8Array(buf)[4] = markerByte;
  return buf;
}

function makePopularityBuffer(
  entryCount = 2,
  bytesPerEntry = 8,
): ArrayBuffer {
  const buf = new ArrayBuffer(8 + entryCount * bytesPerEntry);
  const bytes = new Uint8Array(buf);
  bytes.set([0x59, 0x50, 0x4f, 0x50], 0);
  const view = new DataView(buf);
  view.setUint16(4, 1, true);
  view.setUint16(6, entryCount, true);
  if (buf.byteLength > 8) {
    bytes[8] = 0x59;
  }
  return buf;
}

function compressZstd(raw: ArrayBuffer): Uint8Array {
  const zst = zlib.zstdCompressSync(new Uint8Array(raw), {
    params: {
      [zlib.constants.ZSTD_c_compressionLevel]: 19,
      [zlib.constants.ZSTD_c_windowLog]: 23,
    },
  });
  const out = new Uint8Array(zst.byteLength);
  out.set(zst);
  return out;
}

function makeReleaseInfo(
  overrides: Partial<SwReleaseInfo> = {},
): SwReleaseInfo {
  return {
    releaseId: "release-1",
    swProtocolVersion: PWA_SW_PROTOCOL_VERSION,
    releaseSchemaVersion: 1,
    dataSchemaVersion: 1,
    indexSnapshotVersion: EXPECTED_INDEX_SNAPSHOT_VERSION,
    shellCacheName: "ygo-shell-v1-release-1",
    shellUrl: "/index.html",
    assetCount: 1,
    precacheCount: 1,
    precacheBytes: 1,
    precacheUrls: ["/index.html"],
    dataReleaseId: "release-1",
    dataRevisions: {
      "/data/cards-index.bin": "rev-raw",
      "/data/cards-index.bin.zst": "rev-zst",
      "/data/popularity.bin": "rev-pop",
    },
    dataCacheName: "ygo-data-v1",
    staticAssetCacheName: "ygo-static-assets-v1",
    ...overrides,
  };
}

class MemoryBlobStore implements IndexBlobStore {
  readonly map = new Map<string, unknown>();
  pruneCount = 0;
  readonly prunedPrefixes: Array<readonly string[] | undefined> = [];

  async get<T>(key: string): Promise<T | undefined> {
    return this.map.get(key) as T | undefined;
  }

  async put<T>(key: string, val: T): Promise<void> {
    this.map.set(key, val);
  }

  async prune(prefixes?: readonly string[]): Promise<void> {
    this.pruneCount += 1;
    this.prunedPrefixes.push(prefixes);
    const active = prefixes ?? [
      "cards-index-",
      "popularity-sidecar-",
      "ygoprodeck-popularity-overlay-",
    ];
    for (const key of [...this.map.keys()]) {
      if (active.some((prefix) => key.startsWith(prefix))) {
        this.map.delete(key);
      }
    }
  }
}

describe("cards-index.bin release-aware SW caching & legacy migration", () => {
  it("parses legacy raw ArrayBuffer entries and rejects invalid snapshots", () => {
    const legacyBuf = makeValidIndexBuffer(0x11);
    const parsed = parseIndexCacheEntry(legacyBuf);
    assert.ok(parsed);
    assert.equal(parsed.cachedAtMs, 0);
    assert.equal(isValidIndexBuffer(legacyBuf), true);

    const wrongVersion = new ArrayBuffer(2048);
    new DataView(wrongVersion).setUint32(0, 2, true);
    assert.equal(parseIndexCacheEntry(wrongVersion), undefined);
    assert.equal(isValidIndexBuffer(wrongVersion), false);

    const pop = makePopularityBuffer(2);
    assert.equal(isValidPopularityBuffer(pop), true);
    assert.equal(isValidPopularityBuffer(new ArrayBuffer(4)), false);
  });

  it("validates YPOP magic, version 1, and 6-8 byte entry bounds in popularity buffers", () => {
    assert.equal(isValidPopularityBuffer(makePopularityBuffer(2, 8)), true);
    assert.equal(isValidPopularityBuffer(makePopularityBuffer(2, 7)), true);
    assert.equal(isValidPopularityBuffer(makePopularityBuffer(2, 6)), true);

    const wrongMagic = makePopularityBuffer(2);
    new Uint8Array(wrongMagic).set([0x41, 0x42, 0x43, 0x44], 0);
    assert.equal(isValidPopularityBuffer(wrongMagic), false);

    const wrongVersion = makePopularityBuffer(2);
    new DataView(wrongVersion).setUint16(4, 99, true);
    assert.equal(isValidPopularityBuffer(wrongVersion), false);

    const truncated = makePopularityBuffer(2, 6).slice(0, 8 + 2 * 6 - 1);
    assert.equal(isValidPopularityBuffer(truncated), false);

    const overlong = new ArrayBuffer(8 + 2 * 8 + 1);
    const overlongBytes = new Uint8Array(overlong);
    overlongBytes.set([0x59, 0x50, 0x4f, 0x50], 0);
    const overlongView = new DataView(overlong);
    overlongView.setUint16(4, 1, true);
    overlongView.setUint16(6, 2, true);
    assert.equal(isValidPopularityBuffer(overlong), false);

    assert.equal(isValidPopularityBuffer(makePopularityBuffer(0, 8)), true);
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

  it("accepts SW-cached zstd responses with cache-hit progress and prunes legacy IDB copies", async () => {
    const store = new MemoryBlobStore();
    const rawBuf = makeValidIndexBuffer(0x31, 4096);
    const zstBuf = compressZstd(rawBuf);
    const legacyBuf = makeValidIndexBuffer(0x30, 2048);
    await store.put<IndexCacheRecord>("cards-index-r13-v3", {
      cachedAtMs: 1_000,
      buffer: legacyBuf,
      etag: '"legacy"',
    });

    const seen: Array<{
      url: string;
      cache?: RequestCache;
      headers: Headers;
    }> = [];
    const progressEvents: Array<{
      source: string;
      ratio: number;
      loadedBytes: number;
      totalBytes: number;
    }> = [];

    const res = await loadIndexBinWithCache({
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      onProgress: (progress) => progressEvents.push(progress),
      fetchImpl: async (url, init) => {
        seen.push({
          url: String(url),
          cache: init?.cache,
          headers: new Headers(init?.headers),
        });
        return new Response(zstBuf.buffer as ArrayBuffer, {
          status: 200,
          headers: {
            "Content-Type": "application/zstd",
            "Content-Length": String(zstBuf.byteLength),
            "X-Raw-Content-Length": String(rawBuf.byteLength),
            "X-Ygo-Data-Source": "cache",
            "X-Ygo-Data-Schema": "1",
            "X-Ygo-Index-Snapshot-Version": String(
              EXPECTED_INDEX_SNAPSHOT_VERSION,
            ),
          },
        });
      },
    });

    assert.equal(res.source, "cache-hit");
    assert.equal(res.byteLength, 4096);
    assert.equal(res.bytes[4], 0x31);
    assert.deepEqual(
      seen.map((call) => call.url),
      ["/data/cards-index.bin.zst"],
    );
    assert.equal(seen[0].cache, "default");
    assert.equal(seen[0].headers.get("x-ygo-data-bypass"), null);
    assert.equal(seen[0].headers.get("x-ygo-expected-data-schema"), "1");
    assert.equal(
      seen[0].headers.get("x-ygo-expected-index-snapshot"),
      String(EXPECTED_INDEX_SNAPSHOT_VERSION),
    );

    assert.ok(progressEvents.length >= 2);
    assert.equal(
      progressEvents.every((event) => event.source === "cache-hit"),
      true,
    );
    assert.equal(progressEvents.at(-1)?.ratio, 1);
    assert.equal(progressEvents.at(-1)?.loadedBytes, 4096);
    assert.equal(progressEvents[0].totalBytes, 4096);

    // Legacy IDB buffer is pruned once Cache Storage owns the response.
    assert.equal(store.map.size, 0);
    assert.ok(store.pruneCount >= 1);
  });

  it("bypasses SW cache when page release or SW schema is incompatible", async () => {
    for (const scenario of [
      {
        releaseInfo: makeReleaseInfo(),
        pageReleaseId: "release-newer",
      },
      {
        releaseInfo: makeReleaseInfo({ indexSnapshotVersion: 999 }),
        pageReleaseId: "release-1",
      },
    ]) {
      const store = new MemoryBlobStore();
      const freshBuf = makeValidIndexBuffer(0x42);
      const seenHeaders: Headers[] = [];
      const seenCache: Array<RequestCache | undefined> = [];

      const res = await loadIndexBinWithCache({
        store,
        ...scenario,
        fetchImpl: async (_url, init) => {
          seenHeaders.push(new Headers(init?.headers));
          seenCache.push(init?.cache);
          return new Response(freshBuf, {
            status: 200,
            headers: { ETag: '"fresh"' },
          });
        },
      });

      assert.equal(res.source, "network-stored");
      assert.equal(res.bytes[4], 0x42);
      assert.equal(seenCache[0], "no-store");
      assert.equal(seenHeaders[0].get("x-ygo-data-bypass"), "1");
      assert.equal(
        seenHeaders[0].get("x-ygo-expected-index-snapshot"),
        String(EXPECTED_INDEX_SNAPSHOT_VERSION),
      );
    }
  });

  it("handles 304 Not Modified by falling back to the legacy validated buffer without downloading body", async () => {
    const store = new MemoryBlobStore();
    const legacyBuf = makeValidIndexBuffer(0x51);
    const t0 = 1_700_000_000_000;
    await store.put<IndexCacheRecord>("cards-index-r13-v3", {
      cachedAtMs: t0,
      buffer: legacyBuf,
      etag: '"week-1"',
    });

    let seenHeaders: Headers | undefined;
    const res = await loadIndexBinWithCache({
      store,
      releaseInfo: null,
      pageReleaseId: null,
      nowMs: t0 + 60_000,
      fetchImpl: async (_url, init) => {
        seenHeaders = new Headers(init?.headers);
        return new Response(null, {
          status: 304,
          headers: { ETag: '"week-1"' },
        });
      },
    });

    assert.equal(seenHeaders?.get("if-none-match"), '"week-1"');
    assert.equal(res.source, "idb-hit");
    assert.equal(res.bytes[4], 0x51);
    const updated = store.map.get("cards-index-r13-v3") as IndexCacheRecord;
    assert.equal(updated.cachedAtMs, t0 + 60_000);
    assert.equal(updated.etag, '"week-1"');
  });

  it("serves stale legacy data offline, retains/updates fallback on SW network responses, and prunes only after a Cache Storage-proven load", async () => {
    const store = new MemoryBlobStore();
    const legacyBuf = makeValidIndexBuffer(0x61);
    await store.put<IndexCacheRecord>("cards-index-r13-v3", {
      cachedAtMs: 1_000,
      buffer: legacyBuf,
      etag: '"legacy"',
    });

    const offline = await loadIndexBinWithCache({
      store,
      releaseInfo: null,
      pageReleaseId: null,
      fetchImpl: async () => {
        throw new Error("Network offline");
      },
    });
    assert.equal(offline.source, "idb-hit");
    assert.equal(offline.bytes[4], 0x61);
    assert.equal(store.map.has("cards-index-r13-v3"), true);

    const liveRaw = makeValidIndexBuffer(0x62, 3072);
    const live = await loadIndexBinWithCache({
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async () =>
        new Response(liveRaw, {
          status: 200,
          headers: {
            "X-Ygo-Data-Source": "network",
            "X-Ygo-Data-Schema": "1",
          },
        }),
    });
    assert.equal(live.source, "network-stored");
    assert.equal(live.bytes[4], 0x62);
    assert.equal(
      store.pruneCount,
      0,
      "a network response does not prove Cache Storage persisted the bytes",
    );
    const retained = store.map.get("cards-index-r13-v3") as IndexCacheRecord;
    assert.ok(retained);
    assert.equal(new Uint8Array(retained.buffer)[4], 0x62);

    const confirmedRaw = makeValidIndexBuffer(0x63, 3072);
    const confirmed = await loadIndexBinWithCache({
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async () =>
        new Response(confirmedRaw, {
          status: 200,
          headers: {
            "X-Ygo-Data-Source": "cache",
            "X-Ygo-Data-Schema": "1",
          },
        }),
    });
    assert.equal(confirmed.source, "cache-hit");
    assert.equal(confirmed.bytes[4], 0x63);
    assert.equal(store.map.size, 0);
    assert.equal(store.pruneCount, 1);
    assert.deepEqual(store.prunedPrefixes.at(-1), ["cards-index-"]);
  });

  it("prunes the legacy index when the SW confirms a network response was persisted", async () => {
    const store = new MemoryBlobStore();
    const legacyBuf = makeValidIndexBuffer(0xd0, 2048);
    const freshBuf = makeValidIndexBuffer(0xd1, 3072);
    await store.put<IndexCacheRecord>("cards-index-r13-v3", {
      cachedAtMs: 1_000,
      buffer: legacyBuf,
    });

    const res = await loadIndexBinWithCache({
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async () =>
        new Response(freshBuf, {
          status: 200,
          headers: {
            "X-Ygo-Data-Source": "network",
            "X-Ygo-Data-Persisted": "1",
            "X-Ygo-Data-Schema": "1",
          },
        }),
    });

    assert.equal(res.source, "network-stored");
    assert.equal(res.bytes[4], 0xd1);
    assert.equal(
      store.map.has("cards-index-r13-v3"),
      false,
      "persisted SW response must prune the legacy index instead of writing a duplicate",
    );
    assert.equal(store.map.size, 0);
    assert.deepEqual(store.prunedPrefixes.at(-1), ["cards-index-"]);
  });

  it("prunes only legacy index keys on an index cache hit and keeps offline legacy popularity usable", async () => {
    const store = new MemoryBlobStore();
    const legacyIndex = makeValidIndexBuffer(0xc1, 2048);
    const legacyPop = makePopularityBuffer(2);
    await store.put<IndexCacheRecord>("cards-index-r13-v3", {
      cachedAtMs: 1_000,
      buffer: legacyIndex,
    });
    await store.put("popularity-sidecar-v3", {
      cachedAtMs: 1_000,
      buffer: legacyPop,
    });

    const indexRes = await loadIndexBinWithCache({
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async () =>
        new Response(makeValidIndexBuffer(0xc2, 3072), {
          status: 200,
          headers: {
            "X-Ygo-Data-Source": "cache",
            "X-Ygo-Data-Schema": "1",
          },
        }),
    });
    assert.equal(indexRes.source, "cache-hit");
    assert.equal(store.map.has("cards-index-r13-v3"), false);
    assert.equal(
      store.map.has("popularity-sidecar-v3"),
      true,
      "index cache hit must not prune legacy popularity owned separately",
    );

    const offlinePop = await loadLocalPopularityWithCache(undefined, {
      store,
      releaseInfo: null,
      pageReleaseId: null,
      fetchImpl: async () => {
        throw new Error("offline");
      },
    });
    assert.equal(offlinePop.sidecarSource, "idb-hit");
    assert.ok(offlinePop.sidecarBytes);
    assert.equal(
      new DataView(offlinePop.sidecarBytes.buffer).getUint16(6, true),
      2,
    );

    const persistedPop = await loadLocalPopularityWithCache(undefined, {
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async () =>
        new Response(makePopularityBuffer(5), {
          status: 200,
          headers: {
            "X-Ygo-Data-Source": "cache",
            "X-Ygo-Data-Schema": "1",
          },
        }),
    });
    assert.equal(persistedPop.sidecarSource, "cache-hit");
    assert.equal(store.map.has("popularity-sidecar-v3"), false);
    assert.deepEqual(store.prunedPrefixes.at(-1), [
      "popularity-sidecar-",
      "ygoprodeck-popularity-overlay-",
    ]);
  });

  it("retries with SW-cache bypass when a cached payload fails schema/snapshot validation", async () => {
    const store = new MemoryBlobStore();
    const legacyBuf = makeValidIndexBuffer(0x70);
    const invalidBuf = new ArrayBuffer(2048);
    new DataView(invalidBuf).setUint32(0, 1, true);
    const freshBuf = makeValidIndexBuffer(0x71, 3072);
    await store.put<IndexCacheRecord>("cards-index-r13-v3", {
      cachedAtMs: 1_000,
      buffer: legacyBuf,
      etag: '"legacy"',
    });

    const seenInits: Array<{ url: string; cache?: RequestCache; headers: Headers }> =
      [];
    const res = await loadIndexBinWithCache({
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async (url, init) => {
        seenInits.push({
          url: String(url),
          cache: init?.cache,
          headers: new Headers(init?.headers),
        });
        if (seenInits.length === 1) {
          return new Response(invalidBuf, {
            status: 200,
            headers: {
              "X-Ygo-Data-Source": "cache",
              "X-Ygo-Data-Schema": "1",
            },
          });
        }
        return new Response(freshBuf, {
          status: 200,
          headers: {
            ETag: '"fresh"',
            "X-Ygo-Data-Source": "network",
          },
        });
      },
    });

    assert.equal(seenInits.length, 2);
    assert.deepEqual(
      seenInits.map((call) => call.url),
      ["/data/cards-index.bin.zst", "/data/cards-index.bin.zst"],
    );
    assert.equal(seenInits[0].headers.get("x-ygo-data-bypass"), null);
    assert.equal(seenInits[1].headers.get("x-ygo-data-bypass"), "1");
    assert.equal(seenInits[1].cache, "no-store");
    assert.equal(res.source, "network-stored");
    assert.equal(res.bytes[4], 0x71);
    assert.equal(store.pruneCount, 0);
    const retained = store.map.get("cards-index-r13-v3") as IndexCacheRecord;
    assert.ok(retained);
    assert.equal(new Uint8Array(retained.buffer)[4], 0x71);
  });

  it("fails closed on malformed or unknown response schema/snapshot headers and bypasses without pruning legacy", async () => {
    const cases: Array<{ header: string; value: string }> = [
      { header: "X-Ygo-Data-Schema", value: "abc" },
      { header: "X-Ygo-Data-Schema", value: "1junk" },
      { header: "X-Ygo-Data-Schema", value: "" },
      { header: "X-Ygo-Data-Schema", value: "   " },
      { header: "X-Ygo-Data-Schema", value: "1.5" },
      { header: "X-Ygo-Data-Schema", value: "-1" },
      { header: "X-Ygo-Data-Schema", value: "01" },
      { header: "X-Ygo-Data-Schema", value: "999" },
      { header: "X-Ygo-Index-Snapshot-Version", value: "abc" },
      { header: "X-Ygo-Index-Snapshot-Version", value: "3junk" },
      { header: "X-Ygo-Index-Snapshot-Version", value: "" },
      { header: "X-Ygo-Index-Snapshot-Version", value: "   " },
      { header: "X-Ygo-Index-Snapshot-Version", value: "3.5" },
      { header: "X-Ygo-Index-Snapshot-Version", value: "-3" },
      { header: "X-Ygo-Index-Snapshot-Version", value: "03" },
    ];

    for (const { header, value } of cases) {
      const store = new MemoryBlobStore();
      const legacyBuf = makeValidIndexBuffer(0x41);
      const cachedBuf = makeValidIndexBuffer(0x42);
      const freshBuf = makeValidIndexBuffer(0x43);
      await store.put<IndexCacheRecord>("cards-index-r13-v3", {
        cachedAtMs: 1_000,
        buffer: legacyBuf,
        etag: '"legacy"',
      });

      const seenInits: Array<{ cache?: RequestCache; headers: Headers }> = [];
      const res = await loadIndexBinWithCache({
        store,
        releaseInfo: makeReleaseInfo(),
        pageReleaseId: "release-1",
        fetchImpl: async (_url, init) => {
          seenInits.push({
            cache: init?.cache,
            headers: new Headers(init?.headers),
          });
          if (seenInits.length === 1) {
            const headers: Record<string, string> = {
              "X-Ygo-Data-Source": "cache",
            };
            headers[header] = value;
            return new Response(cachedBuf, { status: 200, headers });
          }
          return new Response(freshBuf, {
            status: 200,
            headers: {
              "X-Ygo-Data-Source": "network",
              "X-Ygo-Data-Schema": String(PWA_DATA_SCHEMA_VERSION),
              "X-Ygo-Index-Snapshot-Version": String(
                EXPECTED_INDEX_SNAPSHOT_VERSION,
              ),
            },
          });
        },
      });

      assert.equal(
        seenInits.length,
        2,
        `${header}=${JSON.stringify(value)} should trigger a bypass retry`,
      );
      assert.equal(seenInits[1].headers.get("x-ygo-data-bypass"), "1");
      assert.equal(seenInits[1].cache, "no-store");
      assert.equal(res.source, "network-stored");
      assert.equal(res.bytes[4], 0x43);
      assert.equal(
        store.pruneCount,
        0,
        `${header}=${JSON.stringify(value)} must not prune legacy keys`,
      );
      const retained = store.map.get("cards-index-r13-v3") as IndexCacheRecord;
      assert.ok(retained);
      assert.equal(new Uint8Array(retained.buffer)[4], 0x43);
    }
  });

  it("keeps legacy index unpruned when malformed cached headers persist through bypass retry", async () => {
    const store = new MemoryBlobStore();
    const legacyBuf = makeValidIndexBuffer(0x49);
    await store.put<IndexCacheRecord>("cards-index-r13-v3", {
      cachedAtMs: 1_000,
      buffer: legacyBuf,
    });

    let fetches = 0;
    const res = await loadIndexBinWithCache({
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async () => {
        fetches += 1;
        return new Response(makeValidIndexBuffer(0x4a), {
          status: 200,
          headers: {
            "X-Ygo-Data-Source": "cache",
            "X-Ygo-Data-Schema": "1junk",
          },
        });
      },
    });

    assert.equal(fetches, 2);
    assert.equal(res.source, "idb-hit");
    assert.equal(res.bytes[4], 0x49);
    assert.equal(store.pruneCount, 0);
    assert.equal(store.map.has("cards-index-r13-v3"), true);
  });

  it("falls back to the legacy buffer when a cached payload stays invalid", async () => {
    const store = new MemoryBlobStore();
    const legacyBuf = makeValidIndexBuffer(0x73);
    const invalidBuf = new ArrayBuffer(2048);
    await store.put<IndexCacheRecord>("cards-index-r13-v3", {
      cachedAtMs: 1_000,
      buffer: legacyBuf,
    });

    const res = await loadIndexBinWithCache({
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async () =>
        new Response(invalidBuf, {
          status: 200,
          headers: {
            "X-Ygo-Data-Source": "cache",
            "X-Ygo-Data-Schema": "1",
          },
        }),
    });

    assert.equal(res.source, "idb-hit");
    assert.equal(res.bytes[4], 0x73);
    assert.equal(store.map.has("cards-index-r13-v3"), true);
  });

  it("bypasses cache and conditional headers when forceRefresh is true", async () => {
    const store = new MemoryBlobStore();
    const staleBuf = makeValidIndexBuffer(0x81);
    const freshBuf = makeValidIndexBuffer(0x82);
    await store.put<IndexCacheRecord>("cards-index-r13-v3", {
      cachedAtMs: 1_000,
      buffer: staleBuf,
      etag: '"week-1"',
    });

    let seenHeaders: Headers | undefined;
    let seenCache: RequestCache | undefined;
    const res = await loadIndexBinWithCache({
      forceRefresh: true,
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async (_url, init) => {
        seenHeaders = new Headers(init?.headers);
        seenCache = init?.cache;
        return new Response(freshBuf, {
          status: 200,
          headers: {
            ETag: '"forced-week"',
            "X-Ygo-Data-Source": "network",
          },
        });
      },
    });

    assert.equal(seenCache, "no-store");
    assert.equal(seenHeaders?.get("x-ygo-data-bypass"), "1");
    assert.equal(seenHeaders?.get("if-none-match"), null);
    assert.equal(res.source, "network-stored");
    assert.equal(res.bytes[4], 0x82);
    assert.equal(store.pruneCount, 0);
    const retained = store.map.get("cards-index-r13-v3") as IndexCacheRecord;
    assert.ok(retained);
    assert.equal(new Uint8Array(retained.buffer)[4], 0x82);
  });

  it("fetches /data/cards-index.bin.zst and transparently decompresses Zstd payloads", async () => {
    const store = new MemoryBlobStore();
    const rawBuf = makeValidIndexBuffer(0x91, 4096);
    const zstBuf = compressZstd(rawBuf);
    const requestedUrls: string[] = [];

    const res = await loadIndexBinWithCache({
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async (url) => {
        requestedUrls.push(String(url));
        return new Response(zstBuf.buffer as ArrayBuffer, {
          status: 200,
          headers: {
            "Content-Type": "application/zstd",
            ETag: '"zst-week-1"',
            "X-Ygo-Data-Source": "network",
          },
        });
      },
    });

    assert.deepEqual(requestedUrls, ["/data/cards-index.bin.zst"]);
    assert.equal(res.source, "network-stored");
    assert.equal(res.byteLength, 4096);
    assert.equal(res.bytes[4], 0x91);
    assert.equal(store.pruneCount, 0);
    assert.equal(
      store.map.size,
      0,
      "a first SW-managed network load must not create a duplicate full IDB index while Cache Storage owns the bytes",
    );
  });

  it("does not create a new full IDB index for a SW-managed network response and stays duplicate-free after a cache hit", async () => {
    const store = new MemoryBlobStore();
    const networkRaw = makeValidIndexBuffer(0x93, 2048);

    const first = await loadIndexBinWithCache({
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async () =>
        new Response(networkRaw, {
          status: 200,
          headers: {
            "X-Ygo-Data-Source": "network",
            "X-Ygo-Data-Schema": "1",
          },
        }),
    });
    assert.equal(first.source, "network-stored");
    assert.equal(first.bytes[4], 0x93);
    assert.equal(store.map.size, 0, "SW network load with no legacy entry must not write IDB");

    const cached = await loadIndexBinWithCache({
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async () =>
        new Response(makeValidIndexBuffer(0x94, 2048), {
          status: 200,
          headers: {
            "X-Ygo-Data-Source": "cache",
            "X-Ygo-Data-Schema": "1",
          },
        }),
    });
    assert.equal(cached.source, "cache-hit");
    assert.equal(store.map.size, 0);
    assert.equal(store.pruneCount, 1);
  });

  it("retains legacy IDB fallback when an active SW is compatible but responses are not SW-managed", async () => {
    const store = new MemoryBlobStore();
    const legacyIndex = makeValidIndexBuffer(0xa1, 2048);
    const legacyPop = makePopularityBuffer(1);
    const freshIndex = makeValidIndexBuffer(0xa2, 3072);
    const freshPop = makePopularityBuffer(4);
    await store.put<IndexCacheRecord>("cards-index-r13-v3", {
      cachedAtMs: 1_000,
      buffer: legacyIndex,
      etag: '"legacy"',
    });
    await store.put("popularity-sidecar-v3", {
      cachedAtMs: 1_000,
      buffer: legacyPop,
    });

    const indexRes = await loadIndexBinWithCache({
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async () =>
        new Response(freshIndex, {
          status: 200,
          headers: { "Content-Type": "application/octet-stream" },
        }),
    });
    assert.equal(indexRes.source, "network-stored");
    assert.equal(indexRes.bytes[4], 0xa2);
    assert.equal(store.pruneCount, 0);
    assert.equal(store.map.has("cards-index-r13-v3"), true);
    const retainedIndex = store.map.get("cards-index-r13-v3") as IndexCacheRecord;
    assert.equal(new Uint8Array(retainedIndex.buffer)[4], 0xa2);

    const popRes = await loadLocalPopularityWithCache(undefined, {
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async () =>
        new Response(freshPop, {
          status: 200,
          headers: { "Content-Type": "application/octet-stream" },
        }),
    });
    assert.equal(popRes.sidecarSource, "network-stored");
    assert.equal(store.pruneCount, 0);
    assert.equal(store.map.has("popularity-sidecar-v3"), true);
    const retainedPop = store.map.get("popularity-sidecar-v3") as {
      buffer: ArrayBuffer;
    };
    assert.equal(new DataView(retainedPop.buffer).getUint16(6, true), 4);

    const confirmed = await loadIndexBinWithCache({
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async () =>
        new Response(freshIndex, {
          status: 200,
          headers: {
            "X-Ygo-Data-Source": "cache",
            "X-Ygo-Data-Schema": "1",
          },
        }),
    });
    assert.equal(confirmed.source, "cache-hit");
    assert.equal(store.pruneCount, 1);
    assert.deepEqual(store.prunedPrefixes.at(-1), ["cards-index-"]);
    assert.equal(store.map.has("cards-index-r13-v3"), false);
    assert.equal(
      store.map.has("popularity-sidecar-v3"),
      true,
      "index cache hit must leave legacy popularity owned separately until popularity is SW-managed",
    );
  });

  it("falls back to /data/cards-index.bin when /data/cards-index.bin.zst returns 404", async () => {
    const store = new MemoryBlobStore();
    const rawBuf = makeValidIndexBuffer(0x92, 2048);
    const requestedUrls: string[] = [];

    const res = await loadIndexBinWithCache({
      store,
      releaseInfo: null,
      pageReleaseId: null,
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
    // No SW/Cache Storage managed this response, so IDB fallback is retained.
    assert.equal(store.map.has("cards-index-r13-v3"), true);
  });
});

describe("popularity.bin release-aware SW caching & legacy migration", () => {
  it("loads cached SW popularity hits as cache-hit and prunes legacy IDB records", async () => {
    const store = new MemoryBlobStore();
    const legacyPop = makePopularityBuffer(1);
    const freshPop = makePopularityBuffer(3);
    await store.put("popularity-sidecar-v3", {
      cachedAtMs: 1_000,
      buffer: legacyPop,
    });

    const res = await loadLocalPopularityWithCache("low", {
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async () =>
        new Response(freshPop, {
          status: 200,
          headers: {
            "Content-Type": "application/octet-stream",
            "X-Ygo-Data-Source": "cache",
            "X-Ygo-Data-Schema": "1",
          },
        }),
    });

    assert.equal(res.sidecarSource, "cache-hit");
    assert.ok(res.sidecarBytes);
    assert.equal(res.sidecarBytes.byteLength, freshPop.byteLength);
    assert.equal(new DataView(freshPop).getUint16(6, true), 3);
    assert.equal(store.map.size, 0);
  });

  it("falls back to legacy popularity offline and keeps it until an online SW-managed load", async () => {
    const store = new MemoryBlobStore();
    const legacyPop = makePopularityBuffer(2);
    await store.put("popularity-sidecar-v3", {
      cachedAtMs: 1_000,
      buffer: legacyPop,
    });

    const offline = await loadLocalPopularityWithCache(undefined, {
      store,
      releaseInfo: null,
      pageReleaseId: null,
      fetchImpl: async () => {
        throw new Error("offline");
      },
    });
    assert.equal(offline.sidecarSource, "idb-hit");
    assert.equal(offline.sidecarBytes?.byteLength, legacyPop.byteLength);
    assert.equal(store.map.has("popularity-sidecar-v3"), true);

    const freshPop = makePopularityBuffer(4);
    const live = await loadLocalPopularityWithCache(undefined, {
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async () =>
        new Response(freshPop, {
          status: 200,
          headers: {
            "X-Ygo-Data-Source": "network",
            "X-Ygo-Data-Schema": "1",
          },
        }),
    });
    assert.equal(live.sidecarSource, "network-stored");
    assert.equal(live.sidecarBytes?.byteLength, freshPop.byteLength);
    assert.equal(store.pruneCount, 0);
    const retainedPop = store.map.get("popularity-sidecar-v3") as {
      buffer: ArrayBuffer;
    };
    assert.ok(retainedPop);
    assert.equal(new DataView(retainedPop.buffer).getUint16(6, true), 4);

    const confirmedPop = makePopularityBuffer(6);
    const confirmed = await loadLocalPopularityWithCache(undefined, {
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async () =>
        new Response(confirmedPop, {
          status: 200,
          headers: {
            "X-Ygo-Data-Source": "cache",
            "X-Ygo-Data-Schema": "1",
          },
        }),
    });
    assert.equal(confirmed.sidecarSource, "cache-hit");
    assert.equal(store.map.size, 0);
    assert.equal(store.pruneCount, 1);
  });

  it("does not create a new full IDB popularity record for a SW-managed network response and prunes on a later cache hit", async () => {
    const store = new MemoryBlobStore();

    const first = await loadLocalPopularityWithCache(undefined, {
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async () =>
        new Response(makePopularityBuffer(2), {
          status: 200,
          headers: {
            "X-Ygo-Data-Source": "network",
            "X-Ygo-Data-Schema": "1",
          },
        }),
    });
    assert.equal(first.sidecarSource, "network-stored");
    assert.equal(
      store.map.size,
      0,
      "a first SW-managed network popularity load must not create a duplicate full IDB record",
    );
    assert.equal(store.pruneCount, 0);

    const cached = await loadLocalPopularityWithCache(undefined, {
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async () =>
        new Response(makePopularityBuffer(5), {
          status: 200,
          headers: {
            "X-Ygo-Data-Source": "cache",
            "X-Ygo-Data-Schema": "1",
          },
        }),
    });
    assert.equal(cached.sidecarSource, "cache-hit");
    assert.equal(store.map.size, 0);
    assert.equal(store.pruneCount, 1);
    assert.deepEqual(store.prunedPrefixes.at(-1), [
      "popularity-sidecar-",
      "ygoprodeck-popularity-overlay-",
    ]);
  });

  it("retains and updates an existing legacy popularity fallback on SW-managed network responses, then prunes on stale/cache hits", async () => {
    const store = new MemoryBlobStore();
    await store.put("popularity-sidecar-v3", {
      cachedAtMs: 1_000,
      buffer: makePopularityBuffer(1),
    });

    const network = await loadLocalPopularityWithCache(undefined, {
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async () =>
        new Response(makePopularityBuffer(4), {
          status: 200,
          headers: {
            "X-Ygo-Data-Source": "network",
            "X-Ygo-Data-Schema": "1",
          },
        }),
    });
    assert.equal(network.sidecarSource, "network-stored");
    assert.equal(store.pruneCount, 0);
    const retained = store.map.get("popularity-sidecar-v3") as {
      buffer: ArrayBuffer;
    };
    assert.ok(retained);
    assert.equal(new DataView(retained.buffer).getUint16(6, true), 4);

    const stale = await loadLocalPopularityWithCache(undefined, {
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async () =>
        new Response(makePopularityBuffer(7), {
          status: 200,
          headers: {
            "X-Ygo-Data-Source": "stale",
            "X-Ygo-Data-Schema": "1",
          },
        }),
    });
    assert.equal(store.map.size, 0, "stale SW response must prune legacy keys and stay duplicate-free");
    assert.equal(store.pruneCount, 1);
    assert.ok(stale.sidecarBytes);
  });

  it("rejects garbage network popularity sidecars and invalid legacy popularity records", async () => {
    const store = new MemoryBlobStore();
    const garbage = new ArrayBuffer(16);
    const bytes = new Uint8Array(garbage);
    bytes.set([0x41, 0x42, 0x43, 0x44, 0x64, 0x00, 0x00, 0x00], 0);
    await store.put("popularity-sidecar-v3", {
      cachedAtMs: 1_000,
      buffer: garbage.slice(0),
    });

    const offline = await loadLocalPopularityWithCache(undefined, {
      store,
      releaseInfo: null,
      pageReleaseId: null,
      fetchImpl: async () => {
        throw new Error("offline");
      },
    });
    assert.equal(offline.sidecarSource, "unavailable");
    assert.equal(offline.sidecarBytes, null);

    const freshStore = new MemoryBlobStore();
    const live = await loadLocalPopularityWithCache(undefined, {
      store: freshStore,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async () =>
        new Response(garbage.slice(0), {
          status: 200,
          headers: {
            "X-Ygo-Data-Source": "network",
            "X-Ygo-Data-Schema": "1",
            "Content-Type": "application/octet-stream",
          },
        }),
    });
    assert.equal(live.sidecarSource, "unavailable");
    assert.equal(live.sidecarBytes, null);
    assert.equal(freshStore.map.has("popularity-sidecar-v3"), false);
  });

  it("retains and updates legacy IDB when the SW returns an unpersisted unconfirmed network response", async () => {
    const store = new MemoryBlobStore();
    const legacyIndex = makeValidIndexBuffer(0xb1, 2048);
    const legacyPop = makePopularityBuffer(1);
    const freshIndex = makeValidIndexBuffer(0xb2, 3072);
    const freshPop = makePopularityBuffer(3);
    await store.put<IndexCacheRecord>("cards-index-r13-v3", {
      cachedAtMs: 1_000,
      buffer: legacyIndex,
    });
    await store.put("popularity-sidecar-v3", {
      cachedAtMs: 1_000,
      buffer: legacyPop,
    });

    const index = await loadIndexBinWithCache({
      forceRefresh: true,
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async () =>
        new Response(freshIndex, {
          status: 200,
          headers: {
            "X-Ygo-Data-Source": "network",
            "X-Ygo-Data-Revision": "unconfirmed",
            "X-Ygo-Data-Schema": "1",
          },
        }),
    });
    assert.equal(index.source, "network-stored");
    assert.equal(index.bytes[4], 0xb2);
    assert.equal(store.pruneCount, 0);
    const retainedIndex = store.map.get("cards-index-r13-v3") as IndexCacheRecord;
    assert.ok(retainedIndex, "legacy index fallback must remain when cache persistence is unconfirmed");
    assert.equal(new Uint8Array(retainedIndex.buffer)[4], 0xb2);

    const pop = await loadLocalPopularityWithCache(undefined, {
      forceRefresh: true,
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async () =>
        new Response(freshPop, {
          status: 200,
          headers: {
            "X-Ygo-Data-Source": "network",
            "X-Ygo-Data-Revision": "unconfirmed",
            "X-Ygo-Data-Schema": "1",
          },
        }),
    });
    assert.equal(pop.sidecarSource, "network-stored");
    assert.equal(store.pruneCount, 0);
    const retainedPop = store.map.get("popularity-sidecar-v3") as {
      buffer: ArrayBuffer;
    };
    assert.ok(retainedPop);
    assert.equal(new DataView(retainedPop.buffer).getUint16(6, true), 3);
  });

  it("fails closed on malformed or unknown popularity response schema/snapshot headers without pruning legacy", async () => {
    const cases: Array<{ header: string; value: string }> = [
      { header: "X-Ygo-Data-Schema", value: "abc" },
      { header: "X-Ygo-Data-Schema", value: "1junk" },
      { header: "X-Ygo-Data-Schema", value: "" },
      { header: "X-Ygo-Data-Schema", value: "   " },
      { header: "X-Ygo-Data-Schema", value: "1.5" },
      { header: "X-Ygo-Data-Schema", value: "-1" },
      { header: "X-Ygo-Data-Schema", value: "01" },
      { header: "X-Ygo-Data-Schema", value: "999" },
      { header: "X-Ygo-Index-Snapshot-Version", value: "abc" },
      { header: "X-Ygo-Index-Snapshot-Version", value: "3junk" },
      { header: "X-Ygo-Index-Snapshot-Version", value: "" },
      { header: "X-Ygo-Index-Snapshot-Version", value: "   " },
      { header: "X-Ygo-Index-Snapshot-Version", value: "3.5" },
      { header: "X-Ygo-Index-Snapshot-Version", value: "-3" },
      { header: "X-Ygo-Index-Snapshot-Version", value: "03" },
    ];

    for (const { header, value } of cases) {
      const store = new MemoryBlobStore();
      await store.put("popularity-sidecar-v3", {
        cachedAtMs: 1_000,
        buffer: makePopularityBuffer(2),
      });
      const seenHeaders: Headers[] = [];

      const res = await loadLocalPopularityWithCache(undefined, {
        store,
        releaseInfo: makeReleaseInfo(),
        pageReleaseId: "release-1",
        fetchImpl: async (_url, init) => {
          seenHeaders.push(new Headers(init?.headers));
          if (seenHeaders.length === 1) {
            const headers: Record<string, string> = {
              "X-Ygo-Data-Source": "cache",
            };
            headers[header] = value;
            return new Response(makePopularityBuffer(3), {
              status: 200,
              headers,
            });
          }
          return new Response(makePopularityBuffer(6), {
            status: 200,
            headers: {
              "X-Ygo-Data-Source": "network",
              "X-Ygo-Data-Schema": String(PWA_DATA_SCHEMA_VERSION),
              "X-Ygo-Index-Snapshot-Version": String(
                EXPECTED_INDEX_SNAPSHOT_VERSION,
              ),
            },
          });
        },
      });

      assert.equal(
        seenHeaders.length,
        2,
        `${header}=${JSON.stringify(value)} should trigger a bypass retry`,
      );
      assert.equal(seenHeaders[1].get("x-ygo-data-bypass"), "1");
      assert.equal(res.sidecarSource, "network-stored");
      assert.ok(res.sidecarBytes);
      assert.equal(new DataView(res.sidecarBytes.buffer).getUint16(6, true), 6);
      assert.equal(
        store.pruneCount,
        0,
        `${header}=${JSON.stringify(value)} must not prune legacy keys`,
      );
      const retainedPop = store.map.get("popularity-sidecar-v3") as {
        buffer: ArrayBuffer;
      };
      assert.ok(retainedPop);
      assert.equal(new DataView(retainedPop.buffer).getUint16(6, true), 6);
    }
  });

  it("keeps legacy popularity unpruned when malformed cached headers persist through bypass retry", async () => {
    const store = new MemoryBlobStore();
    await store.put("popularity-sidecar-v3", {
      cachedAtMs: 1_000,
      buffer: makePopularityBuffer(2),
    });

    let fetches = 0;
    const res = await loadLocalPopularityWithCache(undefined, {
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async () => {
        fetches += 1;
        return new Response(makePopularityBuffer(5), {
          status: 200,
          headers: {
            "X-Ygo-Data-Source": "cache",
            "X-Ygo-Index-Snapshot-Version": "3junk",
          },
        });
      },
    });

    assert.equal(fetches, 2);
    assert.equal(res.sidecarSource, "idb-hit");
    assert.ok(res.sidecarBytes);
    assert.equal(new DataView(res.sidecarBytes.buffer).getUint16(6, true), 2);
    assert.equal(store.pruneCount, 0);
    assert.equal(store.map.has("popularity-sidecar-v3"), true);
  });

  it("retries popularity with SW-cache bypass when cached schema metadata is incompatible", async () => {
    const store = new MemoryBlobStore();
    const cachedPop = makePopularityBuffer(2);
    const freshPop = makePopularityBuffer(5);
    const seenHeaders: Headers[] = [];

    const res = await loadLocalPopularityWithCache(undefined, {
      store,
      releaseInfo: makeReleaseInfo(),
      pageReleaseId: "release-1",
      fetchImpl: async (_url, init) => {
        seenHeaders.push(new Headers(init?.headers));
        if (seenHeaders.length === 1) {
          return new Response(cachedPop, {
            status: 200,
            headers: {
              "X-Ygo-Data-Source": "cache",
              "X-Ygo-Data-Schema": "999",
            },
          });
        }
        return new Response(freshPop, {
          status: 200,
          headers: {
            "X-Ygo-Data-Source": "network",
            "X-Ygo-Data-Schema": "1",
          },
        });
      },
    });

    assert.equal(seenHeaders.length, 2);
    assert.equal(seenHeaders[1].get("x-ygo-data-bypass"), "1");
    assert.equal(res.sidecarSource, "network-stored");
    assert.ok(res.sidecarBytes);
    assert.equal(new DataView(res.sidecarBytes.buffer).getUint16(6, true), 5);
  });
});
