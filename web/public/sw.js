const CLIENT_ART_CACHE_NAME = "ygo-ygoprodeck-artwork-v1";
const S10_ASSET_CACHE_NAME = "ygo-s10-assets-v1";

const swTelemetry = {
  interceptedSlices: 0,
  memoryHits: 0,
  regionBufferHits: 0,
  cacheStorageHits: 0,
  coalescedRangeRequests: 0,
  coalescedBytesFetched: 0,
  rateLimitedRequests: 0,
};

const inFlightArtworkFetches = new Map();
const cachedArtworkUrls = new Set();

function isValidCachedArtworkResponse(response) {
  if (!response) return false;
  if (response.type === "opaque") return true;
  const contentType = response.headers.get("content-type") || "";
  if (contentType.startsWith("text/plain")) return false;
  return (
    response.ok && (contentType.startsWith("image/") || contentType === "")
  );
}

async function hydrateSwCacheIndex() {
  try {
    const cache = await caches.open(CLIENT_ART_CACHE_NAME);
    const keys = await cache.keys();
    for (const req of keys) {
      const resp = await cache.match(req);
      if (isValidCachedArtworkResponse(resp)) {
        cachedArtworkUrls.add(req.url);
      } else {
        await cache.delete(req);
      }
    }
  } catch {
    // Ignore cache hydration errors
  }
}

self.addEventListener("install", (event) => {
  event.waitUntil(self.skipWaiting());
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    (async () => {
      try {
        const keys = await caches.keys();
        await Promise.all(
          keys
            .filter(
              (k) =>
                (k.startsWith("ygo-art-") && k !== CLIENT_ART_CACHE_NAME) ||
                k.startsWith("ygo-frames-") ||
                (k.startsWith("ygo-s10-assets-") && k !== S10_ASSET_CACHE_NAME),
            )
            .map((k) => caches.delete(k)),
        );
      } catch {
        // Ignore cache cleanup errors
      }
      await hydrateSwCacheIndex();
      await self.clients.claim();
    })(),
  );
});

async function handleYgoProDeckArtworkRequest(request) {
  const canonicalUrl = request.url;
  swTelemetry.interceptedSlices += 1;

  try {
    const cache = await caches.open(CLIENT_ART_CACHE_NAME);
    const cached = await cache.match(canonicalUrl);
    if (isValidCachedArtworkResponse(cached)) {
      swTelemetry.cacheStorageHits += 1;
      cachedArtworkUrls.add(canonicalUrl);
      return cached;
    }
    if (cached) {
      await cache.delete(canonicalUrl);
    }
  } catch {
    // Fall through to network fetch if CacheStorage read fails
  }

  const existingInFlight = inFlightArtworkFetches.get(canonicalUrl);
  if (existingInFlight) {
    swTelemetry.coalescedRangeRequests += 1;
    const sharedResponse = await existingInFlight;
    return sharedResponse.clone();
  }

  const fetchPromise = (async () => {
    try {
      const fetchReq =
        request.mode === "no-cors"
          ? request
          : new Request(canonicalUrl, {
              mode: "no-cors",
              credentials: "omit",
            });
      const response = await fetch(fetchReq);
      if (isValidCachedArtworkResponse(response)) {
        try {
          const cache = await caches.open(CLIENT_ART_CACHE_NAME);
          await cache.put(canonicalUrl, response.clone());
          cachedArtworkUrls.add(canonicalUrl);
        } catch {
          // Ignore cache write quota errors
        }
      }
      return response;
    } finally {
      inFlightArtworkFetches.delete(canonicalUrl);
    }
  })();

  inFlightArtworkFetches.set(canonicalUrl, fetchPromise);
  const networkResponse = await fetchPromise;
  return networkResponse.clone();
}

async function handleSeries10AssetRequest(request) {
  try {
    const cache = await caches.open(S10_ASSET_CACHE_NAME);
    const cached = await cache.match(request);
    if (cached?.ok) {
      return cached;
    }
    const response = await fetch(request);
    if (response?.ok) {
      try {
        await cache.put(request, response.clone());
      } catch {
        // Ignore cache write quota errors
      }
    }
    return response;
  } catch {
    return fetch(request);
  }
}

self.addEventListener("fetch", (event) => {
  const req = event.request;
  if (req.method !== "GET") return;

  let parsedUrl;
  try {
    parsedUrl = new URL(req.url);
  } catch {
    return;
  }

  if (parsedUrl.hostname === "images.ygoprodeck.com") {
    event.respondWith(handleYgoProDeckArtworkRequest(req));
  } else if (
    parsedUrl.origin === self.location.origin &&
    parsedUrl.pathname.startsWith("/s10/")
  ) {
    event.respondWith(handleSeries10AssetRequest(req));
  }
});

self.addEventListener("message", (event) => {
  const data = event.data;
  if (!data || typeof data !== "object") return;

  if (data.type === "GET_SW_TELEMETRY") {
    const payload = {
      ...swTelemetry,
      cachedSlicesCount: cachedArtworkUrls.size,
      cachedRegionsCount: 0,
      cachedRegionTotalBytes: 0,
    };
    if (event.ports?.[0]) {
      event.ports[0].postMessage(payload);
    } else if (event.source && "postMessage" in event.source) {
      event.source.postMessage({ type: "SW_TELEMETRY", payload });
    }
  }
});
