export interface SwArtTelemetry {
  interceptedSlices: number;
  memoryHits: number;
  regionBufferHits: number;
  cacheStorageHits: number;
  coalescedRangeRequests: number;
  coalescedBytesFetched: number;
  cachedSlicesCount: number;
  cachedRegionsCount: number;
  cachedRegionTotalBytes: number;
}

let swReadyPromise: Promise<boolean> | null = null;

/**
 * Registers the off-main-thread Artwork Range Coalescing Service Worker (`./sw.js`)
 * and awaits control so initial `<img src="./data/art-slice/...">` requests are
 * coalesced into minimal HTTP 206 Range fetches off the main UI thread.
 */
export async function ensureArtServiceWorkerReady(): Promise<boolean> {
  if (!("serviceWorker" in navigator)) {
    return false;
  }
  if (!swReadyPromise) {
    swReadyPromise = (async () => {
      try {
        await navigator.serviceWorker.register("./sw.js", { scope: "./" });
        await Promise.race([
          navigator.serviceWorker.ready,
          new Promise((resolve) => window.setTimeout(resolve, 1200)),
        ]);
        if (!navigator.serviceWorker.controller) {
          await new Promise<void>((resolve) => {
            const timer = window.setTimeout(resolve, 350);
            navigator.serviceWorker.addEventListener(
              "controllerchange",
              () => {
                window.clearTimeout(timer);
                resolve();
              },
              { once: true },
            );
          });
        }
        return Boolean(navigator.serviceWorker.controller);
      } catch {
        return false;
      }
    })();
  }
  return swReadyPromise;
}

/**
 * Queries live telemetry from the active Artwork Service Worker.
 */
export async function getSwArtTelemetry(): Promise<SwArtTelemetry | null> {
  if (!("serviceWorker" in navigator)) {
    return null;
  }
  const controller =
    navigator.serviceWorker.controller ??
    (await navigator.serviceWorker.ready
      .then((r) => r.active)
      .catch(() => null));
  if (!controller) {
    return null;
  }
  return new Promise((resolve) => {
    const channel = new MessageChannel();
    const timer = window.setTimeout(() => resolve(null), 800);
    channel.port1.onmessage = (evt) => {
      window.clearTimeout(timer);
      resolve(evt.data as SwArtTelemetry);
    };
    controller.postMessage({ type: "GET_SW_TELEMETRY" }, [channel.port2]);
  });
}
