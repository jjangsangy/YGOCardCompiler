import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { PWA_DATA_POPULARITY_URL } from "../src/sw/protocol.ts";
import { loadCachedLocalPopularityWithCache } from "../src/storage-cache.ts";

function cachedStatus(hasPopularity: boolean) {
  return {
    releaseId: "release-test",
    dataReleaseId: "release-test",
    dataSchemaVersion: 1,
    indexSnapshotVersion: 3,
    dataRevisions: {},
    cachedUrls: hasPopularity ? [PWA_DATA_POPULARITY_URL] : [],
  };
}

describe("cached-only popularity probe", () => {
  it("does not fetch popularity.bin when the Service Worker reports it uncached", async () => {
    let loadCalls = 0;
    const result = await loadCachedLocalPopularityWithCache(undefined, {
      getCachedData: async () => cachedStatus(false),
      loadPopularity: async () => {
        loadCalls += 1;
        return {
          sidecarBytes: new Uint8Array([1, 2, 3]),
          sidecarSource: "network-stored" as const,
          cachedAtMs: 0,
        };
      },
    });
    assert.equal(result, null);
    assert.equal(
      loadCalls,
      0,
      "uncached popularity must stay deferred until browse/sort needs it",
    );
  });

  it("applies cached popularity immediately when Cache Storage already has it", async () => {
    const bytes = new Uint8Array([4, 5, 6]);
    let loadCalls = 0;
    const result = await loadCachedLocalPopularityWithCache("low", {
      getCachedData: async () => cachedStatus(true),
      loadPopularity: async () => {
        loadCalls += 1;
        return {
          sidecarBytes: bytes,
          sidecarSource: "cache-hit" as const,
          cachedAtMs: 42,
        };
      },
    });
    assert.equal(loadCalls, 1);
    assert.deepEqual(result?.sidecarBytes, bytes);
    assert.equal(result?.sidecarSource, "cache-hit");
  });

  it("degrades to null when cached status lookup fails without touching the network", async () => {
    let loadCalls = 0;
    const result = await loadCachedLocalPopularityWithCache(undefined, {
      getCachedData: async () => {
        throw new Error("sw unavailable");
      },
      loadPopularity: async () => {
        loadCalls += 1;
        return {
          sidecarBytes: new Uint8Array([7]),
          sidecarSource: "cache-hit" as const,
          cachedAtMs: 0,
        };
      },
    });
    assert.equal(result, null);
    assert.equal(loadCalls, 0);
  });
});
