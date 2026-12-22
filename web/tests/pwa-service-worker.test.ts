import assert from "node:assert/strict";
import crypto from "node:crypto";
import fs from "node:fs";
import type { IncomingMessage, ServerResponse } from "node:http";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import vm from "node:vm";
import zlib from "node:zlib";
import {
  buildPwaCatalog,
  buildPwaReleaseArtifacts,
  buildPwaReleaseDescriptor,
  classifyPwaAssetUrl,
  computeReleaseId,
  computeServiceWorkerIdentitySeed,
  generatePwaServiceWorker,
  injectPwaReleaseMarker,
  isDefaultPrecacheAsset,
  PRECACHE_BUDGET_BYTES,
  renderServiceWorker,
  validatePrecacheEntries,
  type PwaAssetCatalog,
  type PwaAssetCatalogEntry,
  type PwaSourceFile,
} from "../scripts/pwa-build.ts";
import {
  PWA_ART_CACHE_NAME,
  PWA_ARTWORK_TELEMETRY_INDEX_KEY,
  PWA_DATA_INDEX_RAW_URL,
  PWA_DATA_INDEX_ZST_URL,
  PWA_DATA_POPULARITY_URL,
  PWA_DATA_SCHEMA_VERSION,
  PWA_INDEX_SNAPSHOT_VERSION,
  PWA_OBSOLETE_ARTWORK_MIGRATION_META_KEY,
  PWA_OBSOLETE_ARTWORK_MIGRATION_VERSION,
  PWA_RELEASE_DESCRIPTOR_URL,
  PWA_RELEASE_MARKER_NAME,
  PWA_RELEASE_META_CACHE_NAME,
  PWA_RELEASE_SCHEMA_VERSION,
  PWA_RUNTIME_DATA_URLS,
  PWA_S10_CACHE_NAME,
  PWA_STATIC_ASSET_CACHE_NAME,
  PWA_SW_PROTOCOL_META_KEY,
  PWA_SW_PROTOCOL_VERSION,
  PWA_WASM_ASSET_CACHE_NAME,
  SW_MESSAGE_TYPES,
} from "../src/sw/protocol.ts";
import {
  BOOT_RECOVERY_STORAGE_KEY,
  createRuntimeAssetWarmScheduler,
  isPageReleaseCompatible,
  isSwReleaseSchemaCompatible,
  requestRuntimeDataCacheWarm,
  resetStaleBootCaches,
  ServiceWorkerClient,
  shouldPreloadPopularityFromCache,
  shouldWarmBootcampAssets,
  shouldWarmHomeAssets,
  warmArtworkCacheUrls,
  warmBootcampOfflineAssets,
  warmHomeAssetCacheUrls,
  warmHashedRuntimeAsset,
  type SwContainerLike,
  type SwRegistrationLike,
  type SwUpdateState,
  type SwWorkerLike,
} from "../src/sw-client.ts";
import {
  clearAdoptedUpdateRelease,
  hasAdoptedUpdateRelease,
  setAdoptedUpdateRelease,
  UPDATE_ADOPTION_STORAGE_KEY,
} from "../src/sw/update-adoption.ts";
import {
  handleMissingStaticAssetMiddleware,
  handleServiceWorkerMiddleware,
} from "../vite.config.ts";
import {
  type IndexBlobStore,
  loadIndexBinWithCache,
} from "../src/index-idb-cache.ts";

const SW_TEMPLATE = fs.readFileSync(
  fileURLToPath(new URL("../src/sw/service-worker.template.js", import.meta.url)),
  "utf8",
);

const ORIGIN = "https://ygocardcompiler.test";

function utf8(text: string): Buffer {
  return Buffer.from(text, "utf8");
}

function toArrayBufferBytes(bytes: Uint8Array): Uint8Array<ArrayBuffer> {
  const copy = new Uint8Array(bytes.byteLength);
  copy.set(bytes);
  return copy;
}

function withTestTimeout<T>(
  promise: Promise<T>,
  message: string,
  timeoutMs = 1000,
): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  return Promise.race([
    promise.finally(() => {
      if (timer) clearTimeout(timer);
    }),
    new Promise<never>((_, reject) => {
      timer = setTimeout(() => reject(new Error(message)), timeoutMs);
    }),
  ]);
}

function makeIndexRawBytes(marker: number, size = 2048): Uint8Array {
  const bytes = new Uint8Array(size);
  new DataView(bytes.buffer).setUint32(0, PWA_INDEX_SNAPSHOT_VERSION, true);
  bytes[4] = marker;
  return bytes;
}

function makeZstdPayload(...markerBytes: number[]): Uint8Array<ArrayBuffer> {
  return new Uint8Array([0x28, 0xb5, 0x2f, 0xfd, ...markerBytes]);
}

function makeWoff2Bytes(...markerBytes: number[]): Uint8Array<ArrayBuffer> {
  return new Uint8Array([
    0x77, 0x4f, 0x46, 0x32, 0x00, 0x01, 0x00, 0x00, ...markerBytes,
  ]);
}

function makeWebpBytes(...markerBytes: number[]): Uint8Array<ArrayBuffer> {
  return new Uint8Array([
    0x52, 0x49, 0x46, 0x46, 0x1a, 0x00, 0x00, 0x00, 0x57, 0x45, 0x42, 0x50,
    0x56, 0x50, 0x38, 0x20, ...markerBytes,
  ]);
}

function makeAvifBytes(...markerBytes: number[]): Uint8Array<ArrayBuffer> {
  return new Uint8Array([
    0x00, 0x00, 0x00, 0x1c, 0x66, 0x74, 0x79, 0x70, 0x61, 0x76, 0x69, 0x66,
    0x00, 0x00, 0x00, 0x00, ...markerBytes,
  ]);
}

function makePngBytes(...markerBytes: number[]): Uint8Array<ArrayBuffer> {
  return new Uint8Array([
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, ...markerBytes,
  ]);
}

function makeIcoBytes(...markerBytes: number[]): Uint8Array<ArrayBuffer> {
  return new Uint8Array([
    0x00, 0x00, 0x01, 0x00, ...markerBytes,
  ]);
}

function makePopularitySidecarBytes(
  entries: Array<[number, number]> = [
    [14558127, 1],
    [23434538, 2],
  ],
): Uint8Array<ArrayBuffer> {
  const count = Math.min(entries.length, 0xffff);
  const bytes = new Uint8Array(8 + count * 6);
  bytes.set([0x59, 0x50, 0x4f, 0x50], 0);
  const view = new DataView(bytes.buffer);
  view.setUint16(4, 1, true);
  view.setUint16(6, count, true);
  let offset = 8;
  for (let index = 0; index < count; index += 1) {
    const [cardId, rank] = entries[index];
    view.setUint32(offset, cardId, true);
    view.setUint16(offset + 4, rank, true);
    offset += 6;
  }
  return bytes;
}

function defaultStaticNetworkResponse(pathname: string): Response {
  const lower = pathname.toLowerCase();
  if (pathname === "/logo.svg") {
    return new Response(
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"></svg>',
      { status: 200, headers: { "Content-Type": "image/svg+xml" } },
    );
  }
  if (pathname === "/site.webmanifest") {
    return new Response('{"start_url":"/","scope":"/"}', {
      status: 200,
      headers: { "Content-Type": "application/manifest+json" },
    });
  }
  if (pathname === "/fonts/spectral-latin-400-normal.woff2") {
    return new Response(makeWoff2Bytes(1, 2, 3), {
      status: 200,
      headers: { "Content-Type": "font/woff2" },
    });
  }
  if (pathname === "/s10/arrow-active-top.webp") {
    return new Response(makeWebpBytes(4, 5, 6), {
      status: 200,
      headers: { "Content-Type": "image/webp" },
    });
  }
  if (pathname === "/bootcamp/battle-combat-replay.svg") {
    return new Response("<svg></svg>", {
      status: 200,
      headers: { "Content-Type": "image/svg+xml" },
    });
  }
  if (pathname === "/images/home/dragoon/effect-breakdown.webp") {
    return new Response(makeWebpBytes(7, 8, 9), {
      status: 200,
      headers: { "Content-Type": "image/webp" },
    });
  }
  if (pathname === "/images/home/sky-striker-raye/effect-breakdown.webp") {
    return new Response(makeWebpBytes(9, 8, 7), {
      status: 200,
      headers: { "Content-Type": "image/webp" },
    });
  }
  if (lower.endsWith(".svg")) {
    return new Response("<svg></svg>", {
      status: 200,
      headers: { "Content-Type": "image/svg+xml" },
    });
  }
  if (lower.endsWith(".avif")) {
    return new Response(makeAvifBytes(0x41), {
      status: 200,
      headers: { "Content-Type": "image/avif" },
    });
  }
  if (lower.endsWith(".png")) {
    return new Response(makePngBytes(0x50), {
      status: 200,
      headers: { "Content-Type": "image/png" },
    });
  }
  if (lower.endsWith(".ico")) {
    return new Response(makeIcoBytes(0x49), {
      status: 200,
      headers: { "Content-Type": "image/x-icon" },
    });
  }
  if (lower.endsWith(".webmanifest") || lower.endsWith(".json")) {
    return new Response('{"start_url":"/","scope":"/"}', {
      status: 200,
      headers: { "Content-Type": "application/manifest+json" },
    });
  }
  if (lower.startsWith("/fonts/")) {
    return new Response(makeWoff2Bytes(1, 2, 3), {
      status: 200,
      headers: { "Content-Type": "font/woff2" },
    });
  }
  return new Response(makeWebpBytes(0x57), {
    status: 200,
    headers: { "Content-Type": "image/webp" },
  });
}

function makeSourceFiles(options?: {
  dataZst?: Uint8Array;
  dataPopularity?: Uint8Array;
  dataRaw?: Uint8Array;
  font?: Uint8Array;
  s10?: Uint8Array;
}): PwaSourceFile[] {
  return [
    {
      url: "/index.html",
      bytes: utf8("<!doctype html><html><head><title>App</title></head><body>shell</body></html>"),
    },
    { url: "/404.html", bytes: utf8("<!doctype html><html><head></head><body>shell</body></html>") },
    { url: "/site.webmanifest", bytes: utf8('{"start_url":"/","scope":"/"}') },
    {
      url: "/logo.svg",
      bytes: utf8('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"></svg>'),
    },
    { url: "/assets/index-abc123.js", bytes: utf8("console.log('main');") },
    { url: "/assets/storage-cache-def456.js", bytes: utf8("export const x = 1;") },
    { url: "/assets/styles-789abc.css", bytes: utf8("body{color:#fff}") },
    { url: "/assets/ygo_psct_wasm-aaa.js", bytes: utf8("export default function init(){}") },
    { url: "/assets/ygo_psct_wasm_bg-bbb.wasm", bytes: new Uint8Array([0, 97, 115, 109]) },
    { url: "/assets/ygo_psct_wasm_bg.wasm-ccc.zst", bytes: new Uint8Array([0x28, 0xb5, 0x2f, 0xfd]) },
    {
      url: "/fonts/spectral-latin-400-normal.woff2",
      bytes: options?.font ?? makeWoff2Bytes(1, 2, 3),
    },
    {
      url: "/s10/arrow-active-top.webp",
      bytes: options?.s10 ?? makeWebpBytes(4, 5, 6),
    },
    { url: "/bootcamp/battle-combat-replay.svg", bytes: utf8("<svg></svg>") },
    { url: "/images/home/dragoon/effect-breakdown.webp", bytes: makeWebpBytes(7, 8, 9) },
    { url: "/images/home/sky-striker-raye/effect-breakdown.webp", bytes: makeWebpBytes(9, 8, 7) },
    {
      url: PWA_DATA_INDEX_RAW_URL,
      bytes: options?.dataRaw ?? makeIndexRawBytes(0x10),
    },
    {
      url: PWA_DATA_INDEX_ZST_URL,
      bytes: options?.dataZst ?? makeZstdPayload(10, 11, 12),
    },
    {
      url: PWA_DATA_POPULARITY_URL,
      bytes: options?.dataPopularity ?? makePopularitySidecarBytes(),
    },
  ];
}


function makeCatalog(options?: Parameters<typeof makeSourceFiles>[0]) {
  const artifacts = buildPwaReleaseArtifacts(makeSourceFiles(options));
  return {
    ...artifacts,
    swSource: renderServiceWorker(SW_TEMPLATE, artifacts.catalog, {
      indexSnapshotVersion: PWA_INDEX_SNAPSHOT_VERSION,
    }),
  };
}

function descriptorResponse(
  catalog: PwaAssetCatalog,
  overrides?: Partial<ReturnType<typeof buildPwaReleaseDescriptor>>,
): Response {
  const descriptor = buildPwaReleaseDescriptor(catalog, {
    indexSnapshotVersion: PWA_INDEX_SNAPSHOT_VERSION,
  });
  return new Response(JSON.stringify({ ...descriptor, ...overrides }), {
    status: 200,
    headers: { "Content-Type": "application/json" },
  });
}

function catalogDataRevisions(
  catalog: PwaAssetCatalog,
): Record<string, string> {
  const revisions: Record<string, string> = {};
  for (const entry of catalog.entries) {
    if ((PWA_RUNTIME_DATA_URLS as readonly string[]).includes(entry.url)) {
      revisions[entry.url] = entry.revision;
    }
  }
  return revisions;
}

function shellHtmlOf(files: ReadonlyArray<PwaSourceFile>): string {
  return Buffer.from(
    files.find((file) => file.url === "/index.html")?.bytes ?? new Uint8Array(),
  ).toString("utf8");
}

function staticKeyOfEntry(entry: PwaAssetCatalogEntry): string {
  return `${ORIGIN}${entry.url}?__ygo_static_rev=${encodeURIComponent(
    entry.revision,
  )}&__ygo_static_schema=${PWA_RELEASE_SCHEMA_VERSION}`;
}

function staticRevisionOfBytes(bytes: Uint8Array): string {
  return crypto
    .createHash("sha256")
    .update(Buffer.from(bytes))
    .digest("hex")
    .slice(0, 16);
}

function headersOfRequestInput(input: unknown): Headers | null {
  if (!input || typeof input !== "object") {
    return null;
  }
  const candidate = input as { headers?: unknown };
  if (candidate.headers instanceof Headers) {
    return candidate.headers;
  }
  if (candidate.headers && typeof candidate.headers === "object") {
    return new Headers(candidate.headers as Record<string, string>);
  }
  return null;
}

class MemoryCache {
  protected readonly store = new Map<string, Response>();
  private readonly storedRequestHeaders = new Map<string, Headers>();

  protected key(input: unknown): string {
    if (typeof input === "string") {
      return new URL(input, ORIGIN).href;
    }
    if (input instanceof URL) {
      return input.href;
    }
    if (input && typeof input === "object" && "url" in input) {
      return String((input as { url: string }).url);
    }
    return String(input);
  }

  async match(
    input: unknown,
    options?: { ignoreVary?: boolean },
  ): Promise<Response | undefined> {
    const response = this.store.get(this.key(input));
    if (!response) return undefined;
    if (!options?.ignoreVary) {
      const vary = (response.headers.get("vary") ?? "")
        .split(",")
        .map((name) => name.trim().toLowerCase())
        .filter(Boolean);
      if (vary.includes("origin")) {
        const stored = this.storedRequestHeaders.get(this.key(input));
        const lookup = headersOfRequestInput(input);
        const storedOrigin = stored?.get("origin") ?? null;
        const lookupOrigin = lookup?.get("origin") ?? null;
        if (storedOrigin !== lookupOrigin) {
          return undefined;
        }
      }
    }
    return response.clone();
  }

  async put(input: unknown, response: Response): Promise<void> {
    const key = this.key(input);
    this.storedRequestHeaders.set(
      key,
      new Headers(headersOfRequestInput(input) ?? undefined),
    );
    this.store.set(key, response.clone());
  }

  async keys(): Promise<string[]> {
    return [...this.store.keys()];
  }

  async delete(input: unknown): Promise<boolean> {
    const key = this.key(input);
    this.storedRequestHeaders.delete(key);
    return this.store.delete(key);
  }

  entries(): Array<[string, Response]> {
    return [...this.store.entries()];
  }
}

class GatedPutMemoryCache extends MemoryCache {
  putStarted = false;
  putFinished = false;
  private putGate: Promise<void> | null = null;
  private releasePutGateFn: (() => void) | null = null;

  armPutGate(): void {
    this.putStarted = false;
    this.putFinished = false;
    this.putGate = new Promise<void>((resolve) => {
      this.releasePutGateFn = resolve;
    });
  }

  releasePutGate(): void {
    const release = this.releasePutGateFn;
    this.releasePutGateFn = null;
    release?.();
  }

  override async put(input: unknown, response: Response): Promise<void> {
    const gate = this.putGate;
    if (gate) {
      this.putStarted = true;
      this.putGate = null;
      await gate;
    }
    await super.put(input, response);
    this.putFinished = true;
  }
}

class FlakyMatchMemoryCache extends MemoryCache {
  deleteCalls = 0;
  private overrideKey: string | null = null;
  private overrideFactory: (() => Response) | null = null;

  setMatchOverride(key: string, factory: () => Response): void {
    this.overrideKey = new URL(key, ORIGIN).href;
    this.overrideFactory = factory;
  }

  override async match(
    input: unknown,
    options?: { ignoreVary?: boolean },
  ): Promise<Response | undefined> {
    if (this.overrideFactory && this.key(input) === this.overrideKey) {
      return this.overrideFactory();
    }
    return super.match(input, options);
  }

  override async delete(input: unknown): Promise<boolean> {
    this.deleteCalls += 1;
    return super.delete(input);
  }
}

function makeTransientHashReadResponseFactory(
  bytes: Uint8Array,
  headers: Record<string, string>,
): () => Response {
  return () => {
    const base = new Response(toArrayBufferBytes(bytes), {
      status: 200,
      headers,
    });
    let cloneCount = 0;
    const baseClone = base.clone.bind(base);
    Object.defineProperty(base, "clone", {
      configurable: true,
      value: () => {
        cloneCount += 1;
        const working = baseClone();
        if (cloneCount >= 2) {
          Object.defineProperty(working, "arrayBuffer", {
            configurable: true,
            value: async () => {
              throw new TypeError("transient cache body read error");
            },
          });
        }
        return working;
      },
    });
    return base;
  };
}

function makeUnreadableWasmResponse(): Response {
  const fail = async (): Promise<ArrayBuffer> => {
    throw new TypeError("transient cache body read error");
  };
  return {
    ok: true,
    status: 200,
    type: "basic",
    headers: new Headers({ "Content-Type": "application/zstd" }),
    body: null,
    clone: () => ({ body: null, arrayBuffer: fail }),
    arrayBuffer: fail,
  } as unknown as Response;
}

function makeUnreadableCacheResponse(
  headers: Record<string, string>,
): Response {
  const fail = async (): Promise<ArrayBuffer> => {
    throw new TypeError("transient cache body read error");
  };
  const makeClone = () => ({
    ok: true,
    status: 200,
    statusText: "OK",
    type: "basic",
    headers: new Headers(headers),
    body: null,
    arrayBuffer: fail,
  });
  return {
    ok: true,
    status: 200,
    statusText: "OK",
    type: "basic",
    headers: new Headers(headers),
    body: null,
    clone: makeClone,
    arrayBuffer: fail,
  } as unknown as Response;
}

class MemoryCaches {
  readonly stores = new Map<string, MemoryCache>();
  private readonly createCache: () => MemoryCache;

  constructor(createCache: () => MemoryCache = () => new MemoryCache()) {
    this.createCache = createCache;
  }

  async open(name: string): Promise<MemoryCache> {
    let cache = this.stores.get(name);
    if (!cache) {
      cache = this.createCache();
      this.stores.set(name, cache);
    }
    return cache;
  }

  async keys(): Promise<string[]> {
    return [...this.stores.keys()];
  }

  async delete(name: string): Promise<boolean> {
    return this.stores.delete(name);
  }

  get(name: string): MemoryCache | undefined {
    return this.stores.get(name);
  }
}

interface FetchCall {
  url: string;
  init?: RequestInit;
}

interface SwHarness {
  caches: MemoryCaches;
  fetchCalls: FetchCall[];
  self: {
    skipWaitingCalls: number;
    claimCalls: number;
    skipWaiting: () => Promise<void>;
    listeners: Map<string, Array<(event: unknown) => void>>;
  };
  seedCache(name: string, entries: Record<string, Response>): Promise<void>;
  dispatchInstall(): Promise<void>;
  dispatchActivate(): Promise<void>;
  dispatchFetch(request: {
    url: string;
    method?: string;
    mode?: string;
    headers?: Record<string, string>;
  }): Promise<{
    response: Response | null;
    waitUntil: Promise<unknown>;
  }>;
  dispatchMessage(
    data: unknown,
    options?: { port?: { messages: unknown[] }; withWaitUntil?: boolean },
  ): Promise<{
    portMessages: unknown[];
    waitUntil: Promise<unknown>;
    waitUntilCount: number;
  }>;
  evaluate<T = unknown>(code: string): T;
}

function createSwHarness(
  swSource: string,
  shellHtml: string,
  options?: {
    revalidateShellHtml?: string;
    caches?: MemoryCaches;
    cacheFailures?: {
      open?: (name: string) => boolean;
      match?: (name: string) => boolean;
      put?: (name: string) => boolean;
    };
    fetchOverride?: (
      url: string,
      init?: RequestInit,
    ) =>
      | Response
      | undefined
      | Promise<Response | undefined>;
    activeWorker?: {
      postMessage(message: unknown, transfer?: Transferable[]): void;
    } | null;
    windowClients?: Array<{
      url: string;
      navigate?: (url?: string) => Promise<unknown>;
      postMessage?: (message: unknown) => void;
    }>;
    navigator?: unknown;
  },
): SwHarness {
  const memoryCaches = options?.caches ?? new MemoryCaches();
  const cacheFailures = options?.cacheFailures;
  const swCaches = cacheFailures
    ? {
        open: async (name: string) => {
          if (cacheFailures.open?.(name)) {
            throw new Error(`CacheStorage open failure for ${name}`);
          }
          const cache = await memoryCaches.open(name);
          return {
            async match(
              input: unknown,
              options?: { ignoreVary?: boolean },
            ): Promise<Response | undefined> {
              if (cacheFailures.match?.(name)) {
                throw new Error(`CacheStorage match failure for ${name}`);
              }
              return cache.match(input, options);
            },
            async put(input: unknown, response: Response): Promise<void> {
              if (cacheFailures.put?.(name)) {
                throw new Error(`CacheStorage put failure for ${name}`);
              }
              return cache.put(input, response);
            },
            keys: () => cache.keys(),
            delete: (input: unknown) => cache.delete(input),
          };
        },
        keys: () => memoryCaches.keys(),
        delete: (name: string) => memoryCaches.delete(name),
      }
    : memoryCaches;
  const fetchCalls: FetchCall[] = [];
  const listeners = new Map<string, Array<(event: unknown) => void>>();
  const selfState = {
    location: new URL(`${ORIGIN}/sw.js`),
    listeners,
    registration: {
      active: options?.activeWorker ?? null,
    },
    clients: {
      claim: async () => {
        selfState.claimCalls += 1;
      },
      matchAll: async () => options?.windowClients ?? [],
    },
    skipWaitingCalls: 0,
    claimCalls: 0,
    skipWaiting: async () => {
      selfState.skipWaitingCalls += 1;
    },
    addEventListener(type: string, listener: (event: unknown) => void) {
      const list = listeners.get(type) ?? [];
      list.push(listener);
      listeners.set(type, list);
    },
  };
  const fetchImpl = async (
    input: RequestInfo | URL,
    init?: RequestInit,
  ): Promise<Response> => {
    let url: string;
    if (typeof input === "string") {
      url = new URL(input, ORIGIN).href;
    } else if (input instanceof URL) {
      url = input.href;
    } else {
      url = input.url;
    }
    fetchCalls.push({ url, init });
    const override = await options?.fetchOverride?.(url, init);
    if (override) {
      return override;
    }
    if (init?.cache === "reload" && url.endsWith("/index.html")) {
      return new Response(shellHtml, {
        status: 200,
        headers: { "Content-Type": "text/html; charset=utf-8" },
      });
    }
    if (init?.cache === "no-cache" && url.endsWith("/index.html")) {
      return new Response(options?.revalidateShellHtml ?? shellHtml, {
        status: 200,
        headers: { "Content-Type": "text/html; charset=utf-8" },
      });
    }
    const parsedPath = new URL(url).pathname;
    const lowerPath = parsedPath.toLowerCase();
    const contentType =
      lowerPath.endsWith(".css")
        ? "text/css; charset=utf-8"
        : lowerPath.endsWith(".js") || lowerPath.endsWith(".mjs")
          ? "text/javascript; charset=utf-8"
          : "application/octet-stream";
    if (
      parsedPath.startsWith("/fonts/") ||
      parsedPath.startsWith("/s10/") ||
      parsedPath.startsWith("/bootcamp/") ||
      parsedPath.startsWith("/images/home/") ||
      lowerPath.endsWith(".svg") ||
      lowerPath.endsWith(".png") ||
      lowerPath.endsWith(".ico") ||
      lowerPath.endsWith(".webmanifest") ||
      lowerPath.endsWith(".avif") ||
      lowerPath.endsWith(".webp")
    ) {
      return defaultStaticNetworkResponse(parsedPath);
    }
    return new Response(`network:${parsedPath}`, {
      status: 200,
      headers: { "Content-Type": contentType },
    });
  };

  const context = vm.createContext({
    self: selfState,
    caches: swCaches,
    fetch: fetchImpl,
    Request,
    Response,
    Headers,
    URL,
    ReadableStream,
    TransformStream,
    MessageChannel,
    crypto: globalThis.crypto,
    setTimeout,
    clearTimeout,
    console,
    ...(options?.navigator !== undefined
      ? { navigator: options.navigator }
      : {}),
  });
  vm.runInContext(swSource, context, { filename: "generated-sw.js" });

  const dispatch = async (
    type: string,
    event: unknown,
  ): Promise<void> => {
    for (const listener of listeners.get(type) ?? []) {
      listener(event);
    }
    await Promise.resolve();
  };

  return {
    caches: memoryCaches,
    fetchCalls,
    self: selfState,
    async seedCache(name: string, entries: Record<string, Response>): Promise<void> {
      const cache = await memoryCaches.open(name);
      for (const [url, response] of Object.entries(entries)) {
        await cache.put(url, response);
      }
    },
    async dispatchInstall(): Promise<void> {
      const promises: Promise<unknown>[] = [];
      await dispatch("install", {
        waitUntil(promise: Promise<unknown>) {
          promises.push(Promise.resolve(promise));
        },
      });
      await Promise.all(promises);
    },
    async dispatchActivate(): Promise<void> {
      const promises: Promise<unknown>[] = [];
      await dispatch("activate", {
        waitUntil(promise: Promise<unknown>) {
          promises.push(Promise.resolve(promise));
        },
      });
      await Promise.all(promises);
    },
    async dispatchFetch(request) {
      let responsePromise: Promise<Response> | null = null;
      const waitPromises: Promise<unknown>[] = [];
      await dispatch("fetch", {
        request: {
          url: new URL(request.url, ORIGIN).href,
          method: request.method ?? "GET",
          mode: request.mode ?? "cors",
          headers: new Headers(request.headers),
        },
        respondWith(promise: Promise<Response>) {
          responsePromise = Promise.resolve(promise);
        },
        waitUntil(promise: Promise<unknown>) {
          waitPromises.push(Promise.resolve(promise));
        },
      });
      const response = responsePromise ? await responsePromise : null;
      return {
        response,
        waitUntil: Promise.all(waitPromises),
      };
    },
    async dispatchMessage(data, messageOptions) {
      const portMessages: unknown[] = [];
      const waitPromises: Promise<unknown>[] = [];
      const port = messageOptions?.port ?? {
        messages: portMessages,
        postMessage(payload: unknown) {
          portMessages.push(payload);
        },
      };
      await dispatch("message", {
        data,
        ports: [port],
        waitUntil:
          messageOptions?.withWaitUntil === false
            ? undefined
            : (promise: Promise<unknown>) => {
                waitPromises.push(Promise.resolve(promise));
              },
      });
      return {
        portMessages: messageOptions?.port?.messages ?? portMessages,
        waitUntil: Promise.all(waitPromises),
        waitUntilCount: waitPromises.length,
      };
    },
    evaluate<T = unknown>(code: string): T {
      return vm.runInContext(code, context) as T;
    },
  };
}

describe("PWA build-time asset catalog", () => {
  it("computes a deterministic releaseId and per-file revisions independent of input ordering", () => {
    const files = makeSourceFiles();
    const forward = buildPwaCatalog(files);
    const reversed = buildPwaCatalog([...files].reverse());
    assert.equal(forward.releaseId, reversed.releaseId);
    assert.deepEqual(forward.entries, reversed.entries);
    assert.equal(forward.releaseId.length, 16);
    assert.deepEqual(
      forward.entries.map((entry) => entry.url),
      [...forward.entries.map((entry) => entry.url)].sort(),
    );

    const changed = buildPwaCatalog(
      files.map((file) =>
        file.url === "/assets/index-abc123.js"
          ? { url: file.url, bytes: utf8("console.log('changed');") }
          : file,
      ),
    );
    assert.notEqual(changed.releaseId, forward.releaseId);
    const originalEntry = forward.entries.find(
      (entry) => entry.url === "/assets/index-abc123.js",
    );
    const changedEntry = changed.entries.find(
      (entry) => entry.url === "/assets/index-abc123.js",
    );
    assert.ok(originalEntry && changedEntry);
    assert.notEqual(originalEntry.revision, changedEntry.revision);
  });

  it("classifies every dist asset class and only precaches the shell plus hashed JS/CSS", () => {
    const catalog = buildPwaCatalog(makeSourceFiles());
    const byUrl = new Map(catalog.entries.map((entry) => [entry.url, entry]));

    assert.equal(byUrl.get("/index.html")?.kind, "shell");
    assert.equal(byUrl.get("/404.html")?.kind, "shell");
    assert.equal(byUrl.get("/site.webmanifest")?.kind, "shell-asset");
    assert.equal(byUrl.get("/logo.svg")?.kind, "shell-asset");
    assert.equal(byUrl.get("/assets/index-abc123.js")?.kind, "js");
    assert.equal(byUrl.get("/assets/styles-789abc.css")?.kind, "css");
    assert.equal(byUrl.get("/assets/ygo_psct_wasm_bg-bbb.wasm")?.kind, "wasm");
    assert.equal(
      byUrl.get("/assets/ygo_psct_wasm_bg.wasm-ccc.zst")?.kind,
      "wasm",
    );
    assert.equal(byUrl.get("/fonts/spectral-latin-400-normal.woff2")?.kind, "font");
    assert.equal(byUrl.get("/s10/arrow-active-top.webp")?.kind, "s10");
    assert.equal(byUrl.get("/bootcamp/battle-combat-replay.svg")?.kind, "bootcamp");
    assert.equal(
      byUrl.get("/images/home/dragoon/effect-breakdown.webp")?.kind,
      "home-image",
    );
    assert.equal(byUrl.get("/data/cards-index.bin.zst")?.kind, "data");
    assert.equal(byUrl.get("/data/popularity.bin")?.kind, "data");

    const precacheUrls = catalog.entries
      .filter((entry) => entry.precache)
      .map((entry) => entry.url);
    assert.deepEqual(precacheUrls, [
      "/assets/index-abc123.js",
      "/assets/storage-cache-def456.js",
      "/assets/styles-789abc.css",
      "/assets/ygo_psct_wasm-aaa.js",
      "/index.html",
      "/logo.svg",
      "/site.webmanifest",
    ]);
    assert.equal(isDefaultPrecacheAsset("home-image", "/images/home/a.webp"), false);
    assert.equal(isDefaultPrecacheAsset("wasm", "/assets/a.wasm"), false);
    assert.equal(isDefaultPrecacheAsset("data", "/data/a.bin"), false);
    assert.equal(isDefaultPrecacheAsset("shell-asset", "/logo.svg"), true);
    assert.equal(classifyPwaAssetUrl("/assets/glue-123.js"), "js");
    assert.equal(classifyPwaAssetUrl("/logo.svg"), "shell-asset");
    assert.equal(classifyPwaAssetUrl("/favicon.ico"), "shell-asset");
    assert.equal(classifyPwaAssetUrl("/apple-touch-icon.png"), "shell-asset");
    assert.equal(classifyPwaAssetUrl("/site.webmanifest"), "shell-asset");
    assert.equal(classifyPwaAssetUrl("/index.html"), "shell");
  });

  it("injects a deterministic release marker into shell HTML without duplicating it", () => {
    const artifacts = buildPwaReleaseArtifacts(makeSourceFiles());
    const indexFile = artifacts.files.find((file) => file.url === "/index.html");
    assert.ok(indexFile);
    const html = Buffer.from(indexFile.bytes).toString("utf8");
    assert.ok(
      html.includes(
        `<meta name="${PWA_RELEASE_MARKER_NAME}" content="${artifacts.releaseId}" />`,
      ),
    );
    const injectedTwice = injectPwaReleaseMarker(
      injectPwaReleaseMarker(html, artifacts.releaseId),
      artifacts.releaseId,
    );
    assert.equal(injectedTwice, html);
    assert.equal(
      html.split(`name="${PWA_RELEASE_MARKER_NAME}"`).length - 1,
      1,
    );
  });

  it("fails validation when forbidden classes, remote artwork, or the precache budget are violated", () => {
    const baseEntries: PwaAssetCatalogEntry[] = [
      {
        url: "/index.html",
        kind: "shell",
        revision: "0".repeat(16),
        bytes: 100,
        precache: true,
      },
    ];
    assert.deepEqual(validatePrecacheEntries(baseEntries, 100), {
      precacheCount: 1,
      precacheBytes: 100,
    });
    assert.throws(
      () => validatePrecacheEntries(baseEntries, 99),
      /Precache budget exceeded/,
    );
    assert.throws(
      () =>
        validatePrecacheEntries([
          ...baseEntries,
          {
            url: "/images/home/dragoon/effect-breakdown.webp",
            kind: "home-image",
            revision: "1".repeat(16),
            bytes: 5,
            precache: true,
          },
        ]),
      /Forbidden precache class/,
    );
    assert.throws(
      () =>
        validatePrecacheEntries([
          ...baseEntries,
          {
            url: "/images/home/dragoon/effect-breakdown.webp",
            kind: "shell",
            revision: "1".repeat(16),
            bytes: 5,
            precache: true,
          },
        ]),
      /Forbidden precache class/,
    );
    assert.throws(
      () =>
        validatePrecacheEntries([
          ...baseEntries,
          {
            url: "/assets/ygo_psct_wasm_bg-bbb.wasm",
            kind: "wasm",
            revision: "2".repeat(16),
            bytes: 5,
            precache: true,
          },
        ]),
      /Forbidden precache class wasm/,
    );
    assert.throws(
      () =>
        validatePrecacheEntries([
          ...baseEntries,
          {
            url: "/data/cards-index.bin.zst",
            kind: "data",
            revision: "3".repeat(16),
            bytes: 5,
            precache: true,
          },
        ]),
      /Forbidden precache class data/,
    );
    assert.throws(
      () =>
        validatePrecacheEntries([
          ...baseEntries,
          {
            url: "https://images.ygoprodeck.com/images/cards/123.jpg",
            kind: "shell",
            revision: "4".repeat(16),
            bytes: 5,
            precache: true,
          },
        ]),
      /Remote or scheme asset URL is not allowed/,
    );
    assert.equal(PRECACHE_BUDGET_BYTES, 1_500_000);
  });

  it("derives a different releaseId when only the service-worker template or schema version changes", () => {
    const files = makeSourceFiles();
    const base = buildPwaReleaseArtifacts(files, {
      releaseSeed: computeServiceWorkerIdentitySeed({ template: SW_TEMPLATE }),
    });
    const templateOnly = buildPwaReleaseArtifacts(files, {
      releaseSeed: computeServiceWorkerIdentitySeed({
        template: `${SW_TEMPLATE}\n// template revision`,
      }),
    });
    assert.notEqual(base.releaseId, templateOnly.releaseId);

    const releaseSchemaChanged = buildPwaReleaseArtifacts(files, {
      releaseSeed: computeServiceWorkerIdentitySeed({
        template: SW_TEMPLATE,
        releaseSchemaVersion: 2,
      }),
    });
    assert.notEqual(base.releaseId, releaseSchemaChanged.releaseId);

    const dataSchemaChanged = buildPwaReleaseArtifacts(files, {
      releaseSeed: computeServiceWorkerIdentitySeed({
        template: SW_TEMPLATE,
        dataSchemaVersion: 2,
      }),
    });
    assert.notEqual(base.releaseId, dataSchemaChanged.releaseId);
  });

  it("generatePwaServiceWorker derives releaseId from the rendered SW template", () => {
    const tmpRoot = fileURLToPath(
      new URL(
        `../../target/pwa-build-test-${process.pid}-${Date.now()}/`,
        import.meta.url,
      ),
    );
    try {
      const makeDist = (name: string): string => {
        const dir = path.join(tmpRoot, name);
        fs.mkdirSync(path.join(dir, "assets"), { recursive: true });
        fs.writeFileSync(
          path.join(dir, "index.html"),
          "<!doctype html><html><head></head><body>shell</body></html>",
        );
        fs.writeFileSync(
          path.join(dir, "assets", "index-abc123.js"),
          "console.log('main');",
        );
        return dir;
      };
      const templateA = path.join(tmpRoot, "sw-a.template.js");
      const templateB = path.join(tmpRoot, "sw-b.template.js");
      fs.mkdirSync(tmpRoot, { recursive: true });
      fs.writeFileSync(templateA, SW_TEMPLATE);
      fs.writeFileSync(templateB, `${SW_TEMPLATE}\n// changed template`);
      const first = generatePwaServiceWorker({
        distDir: makeDist("dist-a"),
        templatePath: templateA,
      });
      const second = generatePwaServiceWorker({
        distDir: makeDist("dist-b"),
        templatePath: templateB,
      });
      assert.notEqual(first.releaseId, second.releaseId);
    } finally {
      fs.rmSync(tmpRoot, { recursive: true, force: true });
    }
  });

  it("renders the generated service worker with releaseId and catalog inlined, and rejects incomplete templates", () => {
    const { catalog, swSource } = makeCatalog();
    assert.ok(swSource.includes(`const RELEASE_ID = ${JSON.stringify(catalog.releaseId)};`));
    assert.ok(swSource.includes(JSON.stringify(catalog.entries)));
    assert.equal(swSource.includes("__PWA_RELEASE_ID_JSON__"), false);
    assert.equal(swSource.includes("__PWA_ASSET_CATALOG_JSON__"), false);
    assert.ok(
      swSource.includes("const RELEASE_SCHEMA_VERSION = 1;"),
      "generated SW must carry release schema version",
    );
    assert.ok(
      swSource.includes("const ASSET_CATALOG = ["),
      "generated SW must embed the asset catalog array",
    );
    assert.ok(
      swSource.includes(
        `const INDEX_SNAPSHOT_VERSION = ${PWA_INDEX_SNAPSHOT_VERSION};`,
      ),
      "generated SW must carry the index snapshot version",
    );
    assert.throws(
      () => renderServiceWorker("missing tokens", catalog),
      /missing __PWA_RELEASE_ID_JSON__/,
    );
    assert.equal(
      computeReleaseId([{ url: "/b", hash: "2" }, { url: "/a", hash: "1" }]),
      computeReleaseId([{ url: "/a", hash: "1" }, { url: "/b", hash: "2" }]),
    );
  });

  it("emits a compact release.json descriptor and keeps the 824 KB manifest out of runtime deploy", () => {
    const tmpRoot = fileURLToPath(
      new URL(
        `../../target/pwa-descriptor-test-${process.pid}-${Date.now()}/`,
        import.meta.url,
      ),
    );
    try {
      const distDir = path.join(tmpRoot, "dist");
      fs.mkdirSync(path.join(distDir, "data"), { recursive: true });
      fs.mkdirSync(path.join(distDir, "assets"), { recursive: true });
      fs.writeFileSync(
        path.join(distDir, "index.html"),
        "<!doctype html><html><head></head><body>shell</body></html>",
      );
      fs.writeFileSync(
        path.join(distDir, "assets", "index-abc123.js"),
        "console.log('main');",
      );
      fs.writeFileSync(
        path.join(distDir, "data", "cards-index.bin"),
        makeIndexRawBytes(0x44),
      );
      fs.writeFileSync(
        path.join(distDir, "data", "cards-index.bin.zst"),
        new Uint8Array([10, 11, 12]),
      );
      fs.writeFileSync(
        path.join(distDir, "data", "popularity.bin"),
        makePopularitySidecarBytes(),
      );
      fs.writeFileSync(
        path.join(distDir, "data", "manifest.json"),
        JSON.stringify({ version: 7, huge: "x".repeat(2048) }),
      );
      const templatePath = path.join(tmpRoot, "sw.template.js");
      fs.writeFileSync(templatePath, SW_TEMPLATE);

      const result = generatePwaServiceWorker({
        distDir,
        templatePath,
      });

      assert.equal(result.indexSnapshotVersion, PWA_INDEX_SNAPSHOT_VERSION);
      assert.ok(result.releaseDescriptorBytes > 0);
      assert.ok(
        result.releaseDescriptorBytes < 600,
        `release descriptor must stay compact (got ${result.releaseDescriptorBytes} bytes)`,
      );
      assert.equal(
        fs.existsSync(path.join(distDir, "data", "manifest.json")),
        false,
        "full manifest.json must not ship in runtime deploy",
      );
      const descriptorPath = path.join(
        distDir,
        PWA_RELEASE_DESCRIPTOR_URL.slice(1),
      );
      assert.equal(fs.existsSync(descriptorPath), true);
      const descriptor = JSON.parse(fs.readFileSync(descriptorPath, "utf8")) as {
        releaseId: string;
        releaseSchemaVersion: number;
        dataSchemaVersion: number;
        indexSnapshotVersion: number;
        dataRevisions: Record<string, string>;
      };
      assert.equal(descriptor.releaseId, result.releaseId);
      assert.equal(descriptor.releaseSchemaVersion, PWA_RELEASE_SCHEMA_VERSION);
      assert.equal(descriptor.dataSchemaVersion, PWA_DATA_SCHEMA_VERSION);
      assert.equal(descriptor.indexSnapshotVersion, PWA_INDEX_SNAPSHOT_VERSION);
      assert.deepEqual(
        Object.keys(descriptor.dataRevisions).sort(),
        [...PWA_RUNTIME_DATA_URLS].sort(),
      );
      const swText = fs.readFileSync(path.join(distDir, "sw.js"), "utf8");
      assert.equal(swText.includes("/data/manifest.json"), false);
    } finally {
      fs.rmSync(tmpRoot, { recursive: true, force: true });
    }
  });
});

describe("Generated service worker runtime", () => {
  it("install precaches only the shell + hashed JS/CSS and never calls skipWaiting()", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const shellHtml = Buffer.from(
      files.find((file) => file.url === "/index.html")?.bytes ?? new Uint8Array(),
    ).toString("utf8");
    const harness = createSwHarness(swSource, shellHtml);

    await harness.dispatchInstall();

    assert.equal(harness.self.skipWaitingCalls, 0);
    const precacheUrls = catalog.entries
      .filter((entry) => entry.precache)
      .map((entry) => entry.url);
    const fetchedPaths = harness.fetchCalls.map((call) => new URL(call.url).pathname);
    assert.deepEqual(fetchedPaths, precacheUrls);
    assert.equal(fetchedPaths.includes("/images/home/dragoon/effect-breakdown.webp"), false);
    assert.equal(fetchedPaths.includes("/data/cards-index.bin.zst"), false);
    assert.equal(fetchedPaths.some((path) => path.endsWith(".wasm") || path.endsWith(".zst")), false);
    assert.ok(
      fetchedPaths.every((path) => !path.startsWith("/images/home/") && !path.startsWith("/data/")),
    );
    assert.equal(harness.fetchCalls.every((call) => call.init?.cache === "reload"), true);

    const shellCacheName = `ygo-shell-v1-${catalog.releaseId}`;
    const shellCache = harness.caches.get(shellCacheName);
    assert.ok(shellCache);
    const cachedUrls = (await shellCache.keys()).map((url) => new URL(url).pathname).sort();
    const shellAssetPrecacheUrls = catalog.entries
      .filter((entry) => entry.precache && entry.kind === "shell-asset")
      .map((entry) => entry.url)
      .sort();
    assert.deepEqual(
      cachedUrls,
      precacheUrls.filter((url) => !shellAssetPrecacheUrls.includes(url)).sort(),
    );
    const staticCache = harness.caches.get("ygo-static-assets-v1");
    assert.ok(staticCache);
    const staticPathnames = (await staticCache.keys())
      .map((url) => new URL(url).pathname)
      .sort();
    assert.deepEqual(staticPathnames, shellAssetPrecacheUrls);
  });

  it("takes over from a pre-protocol active worker once and reloads controlled windows without transferring a MessageChannel port", async () => {
    const { files, swSource } = makeCatalog();
    const legacyPostMessages: unknown[] = [];
    const legacyTransfers: Transferable[][] = [];
    const legacyActive = {
      postMessage(message: unknown, transfer?: Transferable[]) {
        legacyPostMessages.push(message);
        legacyTransfers.push(transfer ?? []);
      },
    };
    const navigated: string[] = [];
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      activeWorker: legacyActive,
      windowClients: [
        {
          url: `${ORIGIN}/studio`,
          navigate: async (url?: string) => {
            navigated.push(String(url));
          },
        },
      ],
    });

    await harness.dispatchInstall();
    assert.equal(
      harness.self.skipWaitingCalls,
      1,
      "a worker without the persisted SW protocol marker cannot coordinate updates, so the fully precached new worker must take over",
    );
    assert.equal(
      legacyPostMessages.length,
      0,
      "legacy takeover must not send MessageChannel probes to the outgoing active worker",
    );
    assert.equal(
      legacyTransfers.some((transfer) => transfer.length > 0),
      false,
      "no transferred MessagePort may remain on the legacy active worker",
    );
    await harness.dispatchActivate();
    assert.deepEqual(navigated, [`${ORIGIN}/studio`]);

    const metaCache = harness.caches.get(PWA_RELEASE_META_CACHE_NAME);
    assert.ok(metaCache);
    const marker = await metaCache.match(PWA_SW_PROTOCOL_META_KEY);
    assert.ok(marker, "modern activation must persist the SW protocol marker");
    const markerData = (await marker.json()) as { swProtocolVersion?: number };
    assert.equal(markerData.swProtocolVersion, PWA_SW_PROTOCOL_VERSION);

    await harness.dispatchActivate();
    assert.deepEqual(navigated, [`${ORIGIN}/studio`], "legacy takeover reload must run once");
  });

  it("legacy takeover activate settles even while a window navigation is still pending", async () => {
    const { files, swSource } = makeCatalog();
    const legacyActive = {
      postMessage(_message: unknown, transfer?: Transferable[]) {
        const port = transfer?.[0] as MessagePort | undefined;
        queueMicrotask(() => {
          port?.postMessage({ releaseId: "legacy-worker" });
        });
      },
    };
    let releaseNavigation: () => void = () => {};
    const navigationGate = new Promise<void>((resolve) => {
      releaseNavigation = () => resolve();
    });
    const navigated: string[] = [];
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      activeWorker: legacyActive,
      windowClients: [
        {
          url: `${ORIGIN}/studio`,
          navigate: async (url?: string) => {
            navigated.push(String(url));
            // Real browsers cannot dispatch the navigation fetch until the
            // activate event's lifetime settles. If activate awaits navigate,
            // this dependency deadlocks and the tab hangs forever.
            await navigationGate;
          },
        },
      ],
    });

    await harness.dispatchInstall();
    assert.equal(harness.self.skipWaitingCalls, 1);
    const activatePromise = harness.dispatchActivate();
    const outcome = await Promise.race([
      activatePromise.then(() => "activated" as const),
      new Promise<"timeout">((resolve) => {
        setTimeout(() => resolve("timeout"), 2000);
      }),
    ]);
    releaseNavigation();
    await activatePromise;
    assert.equal(
      outcome,
      "activated",
      "activate waitUntil must settle without awaiting pending window navigations",
    );
    assert.deepEqual(navigated, [`${ORIGIN}/studio`]);
  });

  it("replies to GET_RELEASE_INFO immediately without a blocking waitUntil while hydration is pending", async () => {
    const { files, swSource } = makeCatalog();
    class GatedMetaCaches extends MemoryCaches {
      releaseGate: () => void = () => {};
      readonly gate = new Promise<void>((resolve) => {
        this.releaseGate = resolve;
      });

      override async open(name: string): Promise<MemoryCache> {
        const cache = await super.open(name);
        if (name !== "ygo-pwa-meta-v1") {
          return cache;
        }
        const gate = this.gate;
        return {
          match: async (input: unknown, options?: { ignoreVary?: boolean }) => {
            await gate;
            return cache.match(input, options);
          },
          put: (input: unknown, response: Response) =>
            cache.put(input, response),
          keys: () => cache.keys(),
          delete: (input: unknown) => cache.delete(input),
        } as unknown as MemoryCache;
      }
    }
    const gatedCaches = new GatedMetaCaches();
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      caches: gatedCaches,
    });

    // Hydration's meta-cache match is still pending when the takeover waiting
    // worker receives GET_RELEASE_INFO. Extending this message event with
    // waitUntil() blocks Chromium activation even after skipWaiting().
    const reply = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.GET_RELEASE_INFO,
    });
    assert.equal(reply.portMessages.length, 1);
    assert.equal(
      (reply.portMessages[0] as { swProtocolVersion?: number }).swProtocolVersion,
      PWA_SW_PROTOCOL_VERSION,
    );
    assert.equal(
      reply.waitUntilCount,
      0,
      "GET_RELEASE_INFO must reply without extending the message event lifetime",
    );
    gatedCaches.releaseGate();
  });

  it("legacy takeover install waitUntil does not await activation-gated skipWaiting", async () => {
    const { files, swSource } = makeCatalog();
    const legacyActive = {
      postMessage(_message: unknown, transfer?: Transferable[]) {
        const port = transfer?.[0] as MessagePort | undefined;
        queueMicrotask(() => {
          port?.postMessage({ releaseId: "legacy-worker" });
        });
      },
    };
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      activeWorker: legacyActive,
    });
    let releaseSkipWaiting: () => void = () => {};
    const activationGate = new Promise<void>((resolve) => {
      releaseSkipWaiting = () => resolve();
    });
    harness.self.skipWaiting = async () => {
      harness.self.skipWaitingCalls += 1;
      // Real Chromium resolves skipWaiting() only once activation starts, but
      // activation cannot start until install waitUntil settles.
      await activationGate;
    };

    const installPromise = harness.dispatchInstall();
    const outcome = await Promise.race([
      installPromise.then(() => "installed" as const),
      new Promise<"deadlocked">((resolve) => {
        setTimeout(() => resolve("deadlocked"), 1000);
      }),
    ]);
    releaseSkipWaiting();
    await installPromise;
    assert.equal(
      outcome,
      "installed",
      "install waitUntil must settle without awaiting skipWaiting(), which only resolves after activation",
    );
    assert.equal(harness.self.skipWaitingCalls, 1);
  });

  it("keeps waiting without skipWaiting when the persisted protocol marker matches the active worker", async () => {
    const { files, swSource } = makeCatalog();
    const modernPostMessages: unknown[] = [];
    const modernActive = {
      postMessage(message: unknown) {
        modernPostMessages.push(message);
      },
    };
    const navigated: string[] = [];
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      activeWorker: modernActive,
      windowClients: [
        {
          url: `${ORIGIN}/studio`,
          navigate: async (url?: string) => {
            navigated.push(String(url));
          },
        },
      ],
    });
    await harness.seedCache(PWA_RELEASE_META_CACHE_NAME, {
      [PWA_SW_PROTOCOL_META_KEY]: new Response(
        JSON.stringify({ swProtocolVersion: PWA_SW_PROTOCOL_VERSION }),
        { headers: { "Content-Type": "application/json" } },
      ),
    });

    await harness.dispatchInstall();
    assert.equal(harness.self.skipWaitingCalls, 0);
    assert.equal(modernPostMessages.length, 0);
    await harness.dispatchActivate();
    assert.deepEqual(navigated, []);
  });

  it("activate claims clients, records release metadata, and retains current + previous shell caches while removing legacy caches", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const shellHtml = Buffer.from(
      files.find((file) => file.url === "/index.html")?.bytes ?? new Uint8Array(),
    ).toString("utf8");
    const harness = createSwHarness(swSource, shellHtml);
    await harness.dispatchInstall();

    const shellCacheName = `ygo-shell-v1-${catalog.releaseId}`;
    const s10Entry = catalog.entries.find(
      (entry) => entry.url === "/s10/arrow-active-top.webp",
    );
    assert.ok(s10Entry);
    const legacyArtworkUrl =
      "https://images.ygoprodeck.com/images/cards_cropped/89631139.jpg";
    const legacyFrameUrl = `${ORIGIN}/frames/legacy-frame.svg`;
    const legacyFrameBytes = new Uint8Array(
      utf8('<svg xmlns="http://www.w3.org/2000/svg"></svg>'),
    );
    const staleStaticBytes = makeWoff2Bytes(0xaa, 0xbb);
    const staleStaticRevision = staticRevisionOfBytes(staleStaticBytes);
    const staleStaticKey = `${ORIGIN}/fonts/spectral-latin-400-normal.woff2?__ygo_static_rev=${staleStaticRevision}&__ygo_static_schema=1`;
    await harness.seedCache("ygo-shell-v1-previousrelease", {
      "/index.html": new Response("previous", { status: 200 }),
    });
    await harness.seedCache("ygo-shell-v1-ancientrelease", {
      "/index.html": new Response("ancient", { status: 200 }),
    });
    const legacyOpaqueArtwork = () =>
      new Response(new Uint8Array([0xff, 0xd8, 0xff, 0xe0]), {
        status: 200,
        headers: { "Content-Type": "image/jpeg" },
      });
    await harness.seedCache("ygo-art-legacy", {
      [legacyArtworkUrl]: legacyOpaqueArtwork(),
    });
    await harness.seedCache(PWA_ART_CACHE_NAME, {
      [legacyArtworkUrl]: legacyOpaqueArtwork(),
    });
    await harness.seedCache("ygo-frames-v0", {
      [legacyFrameUrl]: new Response(legacyFrameBytes, {
        status: 200,
        headers: { "Content-Type": "image/svg+xml" },
      }),
    });
    await harness.seedCache("ygo-s10-assets-v0", {
      [`${ORIGIN}/s10/arrow-active-top.webp`]: new Response(
        makeWebpBytes(4, 5, 6),
        { status: 200, headers: { "Content-Type": "image/webp" } },
      ),
    });
    await harness.seedCache("ygo-s10-assets-v1", {
      [`${ORIGIN}/s10/arrow-active-top.webp`]: new Response(
        makeWebpBytes(0x91, 0x92),
        { status: 200, headers: { "Content-Type": "image/webp" } },
      ),
    });
    await harness.seedCache("ygo-data-v1", {
      [`${ORIGIN}/data/cards-index.bin.zst?__ygo_data_rev=old&__ygo_data_schema=1`]:
        new Response(new Uint8Array([1, 2, 3]), { status: 200 }),
    });
    await harness.seedCache("ygo-static-assets-v1", {
      [staleStaticKey]: new Response(staleStaticBytes, {
        status: 200,
        headers: { "Content-Type": "font/woff2" },
      }),
    });
    const metaCache = await harness.caches.open("ygo-pwa-meta-v1");
    await metaCache.put(
      "/__ygo_pwa_release_meta__",
      new Response(JSON.stringify({ releaseId: "previousrelease" }), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      }),
    );
    await metaCache.put(
      PWA_ARTWORK_TELEMETRY_INDEX_KEY,
      new Response(JSON.stringify({ version: 2, entries: {} }), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      }),
    );

    await harness.dispatchActivate();

    assert.equal(harness.self.claimCalls, 1);
    const keys = await harness.caches.keys();
    assert.ok(keys.includes(shellCacheName));
    assert.ok(keys.includes("ygo-shell-v1-previousrelease"));
    assert.equal(keys.includes("ygo-shell-v1-ancientrelease"), false);
    assert.equal(
      keys.includes("ygo-art-legacy"),
      false,
      "obsolete legacy opaque artwork cache must be removed on activation",
    );
    assert.equal(
      keys.includes(PWA_ART_CACHE_NAME),
      false,
      "obsolete opaque YGOPro artwork cache must be removed on activation",
    );
    assert.equal(
      keys.includes("ygo-frames-v0"),
      false,
      "legacy frames cache may be removed only after valid bytes migrate",
    );
    assert.equal(keys.includes("ygo-s10-assets-v0"), false);
    assert.ok(
      keys.includes("ygo-s10-assets-v1"),
      "legacy /s10/ cache must be retained when byte validation fails",
    );
    assert.ok(keys.includes("ygo-data-v1"));
    assert.ok(keys.includes("ygo-static-assets-v1"));
    const retainedData = harness.caches.get("ygo-data-v1");
    assert.ok(retainedData);
    assert.equal((await retainedData.keys()).length, 1);
    const retainedStatic = harness.caches.get("ygo-static-assets-v1");
    assert.ok(retainedStatic);
    const oldRevisionEntry = await retainedStatic.match(staleStaticKey);
    assert.ok(
      oldRevisionEntry,
      "activation must retain valid static bytes from an obsolete revision until replaced",
    );
    assert.deepEqual(
      Array.from(new Uint8Array(await oldRevisionEntry.arrayBuffer())),
      Array.from(staleStaticBytes),
    );
    const migratedS10 = await retainedStatic.match(
      `${ORIGIN}${s10Entry.url}?__ygo_static_rev=${encodeURIComponent(
        s10Entry.revision,
      )}&__ygo_static_schema=${PWA_RELEASE_SCHEMA_VERSION}`,
    );
    assert.ok(migratedS10, "matching legacy /s10/ bytes must migrate");
    const migratedFrame = await retainedStatic.match(legacyFrameUrl);
    assert.ok(migratedFrame, "valid legacy frame bytes must migrate");
    assert.deepEqual(
      Array.from(new Uint8Array(await migratedFrame.arrayBuffer())),
      Array.from(legacyFrameBytes),
    );
    assert.equal(
      await metaCache.match(PWA_ARTWORK_TELEMETRY_INDEX_KEY),
      undefined,
      "legacy artwork telemetry index must be removed during obsolete migration",
    );
    const migrationMarker = await metaCache.match(
      PWA_OBSOLETE_ARTWORK_MIGRATION_META_KEY,
    );
    assert.ok(migrationMarker);
    const migration = (await migrationMarker.json()) as {
      version: number;
      policy: string;
      removedCaches: string[];
      removedTelemetryIndex: boolean;
      completedAt: number;
    };
    assert.equal(migration.version, PWA_OBSOLETE_ARTWORK_MIGRATION_VERSION);
    assert.equal(
      migration.policy,
      "obsolete-opaque-ygopro-artwork-cache-storage",
    );
    assert.ok(migration.removedCaches.includes("ygo-art-legacy"));
    assert.ok(migration.removedCaches.includes(PWA_ART_CACHE_NAME));
    assert.equal(migration.removedTelemetryIndex, true);
    assert.equal(typeof migration.completedAt, "number");

    const storedMeta = await metaCache.match("/__ygo_pwa_release_meta__");
    assert.ok(storedMeta);
    const meta = (await storedMeta.json()) as {
      releaseId: string;
      previousReleaseId: string | null;
      releaseSchemaVersion: number;
      dataSchemaVersion: number;
    };
    assert.equal(meta.releaseId, catalog.releaseId);
    assert.equal(meta.previousReleaseId, "previousrelease");
    assert.equal(meta.releaseSchemaVersion, 1);
    assert.equal(meta.dataSchemaVersion, 1);
  });

  it("serves the cached index.html shell with HTTP 200 for /, /browse, /studio, and /bootcamp navigations and revalidates in background", async () => {
    const { files, swSource } = makeCatalog();
    const shellHtml = Buffer.from(
      files.find((file) => file.url === "/index.html")?.bytes ?? new Uint8Array(),
    ).toString("utf8");
    const harness = createSwHarness(swSource, shellHtml);
    await harness.dispatchInstall();

    for (const path of ["/", "/browse", "/studio", "/bootcamp"]) {
      const { response, waitUntil } = await harness.dispatchFetch({
        url: path,
        mode: "navigate",
      });
      assert.ok(response, `expected navigation response for ${path}`);
      assert.equal(response.status, 200, `expected 200 shell for ${path}`);
      assert.equal(await response.text(), shellHtml);
      await waitUntil;
    }

    const revalidations = harness.fetchCalls.filter(
      (call) => call.init?.cache === "no-cache",
    );
    assert.ok(revalidations.length >= 4);
    assert.equal(
      revalidations.every(
        (call) => new URL(call.url).pathname === "/index.html",
      ),
      true,
    );
  });

  it("does not overwrite the current shell cache with a newer release's HTML during background revalidation", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const shellHtml = Buffer.from(
      files.find((file) => file.url === "/index.html")?.bytes ?? new Uint8Array(),
    ).toString("utf8");
    const newerHtml = injectPwaReleaseMarker(
      "<!doctype html><html><head></head><body>newer release shell</body></html>",
      "newrelease123456",
    );
    const harness = createSwHarness(swSource, shellHtml, {
      revalidateShellHtml: newerHtml,
    });
    await harness.dispatchInstall();

    const { response, waitUntil } = await harness.dispatchFetch({
      url: "/studio",
      mode: "navigate",
    });
    assert.ok(response);
    assert.equal(await response.text(), shellHtml);
    await waitUntil;

    const shellCache = harness.caches.get(`ygo-shell-v1-${catalog.releaseId}`);
    assert.ok(shellCache);
    const cachedShell = await shellCache.match("/index.html");
    assert.ok(cachedShell);
    assert.equal(await cachedShell.text(), shellHtml);
  });

  it("caches the network shell when the shell cache is missing so recovery restores offline navigation", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const shellHtml = shellHtmlOf(files);
    const harness = createSwHarness(swSource, shellHtml, {
      fetchOverride: (url) => {
        if (new URL(url).pathname === "/studio") {
          return new Response(shellHtml, {
            status: 200,
            headers: { "Content-Type": "text/html; charset=utf-8" },
          });
        }
        return undefined;
      },
    });
    await harness.dispatchInstall();
    const shellCache = harness.caches.get(`ygo-shell-v1-${catalog.releaseId}`);
    assert.ok(shellCache);
    await shellCache.delete("/index.html");

    const nav = await harness.dispatchFetch({
      url: "/studio",
      mode: "navigate",
    });
    assert.ok(nav.response);
    assert.equal(await nav.response.text(), shellHtml);
    await nav.waitUntil;

    const cached = await shellCache.match("/index.html");
    assert.ok(cached);
    assert.equal(await cached.text(), shellHtml);
  });

  it("preserves existing shell + wasm + data + static caches and the SW registration during boot recovery", async () => {
    const cacheStorage = new MemoryCaches();
    await (await cacheStorage.open("ygo-shell-v1-old")).put(
      "/index.html",
      new Response("old shell", { status: 200 }),
    );
    await (await cacheStorage.open("ygo-shell-v1-newer")).put(
      "/index.html",
      new Response("newer shell", { status: 200 }),
    );
    await (await cacheStorage.open(PWA_WASM_ASSET_CACHE_NAME)).put(
      "https://ygocardcompiler.test/assets/ygo_psct_wasm_bg.wasm-ccc.zst",
      new Response("poison", { status: 200 }),
    );
    await (await cacheStorage.open("ygo-data-v1")).put(
      "/data/cards-index.bin.zst",
      new Response("data", { status: 200 }),
    );
    await (await cacheStorage.open("ygo-ygoprodeck-artwork-v1")).put(
      "/art.jpg",
      new Response("art", { status: 200 }),
    );
    await (await cacheStorage.open("ygo-static-assets-v1")).put(
      "/fonts/a.woff2",
      new Response("font", { status: 200 }),
    );

    let unregisterCalls = 0;
    const registration = {
      installing: null,
      waiting: null,
      active: null,
      async unregister() {
        unregisterCalls += 1;
        return true;
      },
    } as unknown as SwRegistrationLike;
    const container = {
      controller: null,
      ready: Promise.resolve(registration),
      register: async () => registration,
      getRegistration: async () => registration,
      addEventListener: () => {},
      removeEventListener: () => {},
    } as SwContainerLike;

    const result = await resetStaleBootCaches({ cacheStorage, container });
    assert.equal(result.unregistered, false);
    assert.equal(unregisterCalls, 0, "boot recovery must never unregister the SW on transient failures");
    assert.deepEqual(result.deletedCaches, []);
    assert.deepEqual((await cacheStorage.keys()).sort(), [
      "ygo-data-v1",
      "ygo-shell-v1-newer",
      "ygo-shell-v1-old",
      "ygo-static-assets-v1",
      PWA_WASM_ASSET_CACHE_NAME,
      "ygo-ygoprodeck-artwork-v1",
    ]);
    assert.equal(
      (await (await cacheStorage.open("ygo-shell-v1-old")).match("/index.html")) !== undefined,
      true,
      "cached shell bytes must remain intact",
    );
    assert.equal(BOOT_RECOVERY_STORAGE_KEY.length > 0, true);

    const failingCacheStorage = {
      async keys(): Promise<string[]> {
        throw new Error("cache storage unavailable");
      },
      async delete(): Promise<boolean> {
        return false;
      },
    };
    const noUnregisterRegistration = {
      installing: null,
      waiting: null,
      active: null,
    } as unknown as SwRegistrationLike;
    const fallback = await resetStaleBootCaches({
      cacheStorage: failingCacheStorage,
      container: {
        ...container,
        getRegistration: async () => noUnregisterRegistration,
      },
    });
    assert.deepEqual(fallback, { deletedCaches: [], unregistered: false });
  });

  it("serves hashed /assets/* cache-first and preserves /s10/ handling", async () => {
    const { files, swSource } = makeCatalog();
    const harness = createSwHarness(swSource, shellHtmlOf(files));
    await harness.dispatchInstall();

    const first = await harness.dispatchFetch({
      url: "/assets/chunk-runtime-12345.js",
      mode: "cors",
    });
    assert.ok(first.response);
    assert.equal(first.response.status, 200);
    assert.equal(await first.response.text(), "network:/assets/chunk-runtime-12345.js");
    const second = await harness.dispatchFetch({
      url: "/assets/chunk-runtime-12345.js",
      mode: "cors",
    });
    assert.ok(second.response);
    assert.equal(await second.response.text(), "network:/assets/chunk-runtime-12345.js");
    const networkAssetFetches = harness.fetchCalls.filter(
      (call) => new URL(call.url).pathname === "/assets/chunk-runtime-12345.js",
    );
    assert.equal(networkAssetFetches.length, 1);

    const s10 = await harness.dispatchFetch({
      url: "/s10/arrow-active-top.webp",
      mode: "no-cors",
    });
    assert.ok(s10.response);
    assert.equal(s10.response.headers.get("content-type"), "image/webp");
    assert.deepEqual(
      Array.from(new Uint8Array(await s10.response.arrayBuffer())),
      Array.from(makeWebpBytes(4, 5, 6)),
    );
    const s10Second = await harness.dispatchFetch({
      url: "/s10/arrow-active-top.webp",
      mode: "no-cors",
    });
    assert.ok(s10Second.response);
    assert.equal(s10Second.response.headers.get("content-type"), "image/webp");
    assert.deepEqual(
      Array.from(new Uint8Array(await s10Second.response.arrayBuffer())),
      Array.from(makeWebpBytes(4, 5, 6)),
    );
    assert.equal(
      harness.fetchCalls.filter(
        (call) => new URL(call.url).pathname === "/s10/arrow-active-top.webp",
      ).length,
      1,
    );
  });

  it("never stores WASM or data hashed assets in the release shell cache", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const harness = createSwHarness(swSource, shellHtmlOf(files));
    await harness.dispatchInstall();

    const forbidden = [
      "/assets/ygo_psct_wasm_bg-bbb.wasm",
      "/assets/ygo_psct_wasm_bg.wasm-ccc.zst",
      "/assets/unknown-chunk-xyz.wasm",
      "/assets/unknown-chunk.wasm-XYZ.zst",
    ];
    for (const assetPath of forbidden) {
      const { response } = await harness.dispatchFetch({
        url: assetPath,
        mode: "cors",
      });
      assert.ok(response, `expected network response for ${assetPath}`);
      assert.equal(
        response.status,
        404,
        `invalid hashed WASM bytes must not be returned as 200 for ${assetPath}`,
      );
      assert.equal(await response.text(), "Hashed WASM asset unavailable");
    }

    const shellCache = harness.caches.get(`ygo-shell-v1-${catalog.releaseId}`);
    assert.ok(shellCache);
    const cachedPaths = (await shellCache.keys()).map(
      (url) => new URL(url).pathname,
    );
    for (const assetPath of forbidden) {
      assert.equal(
        cachedPaths.includes(assetPath),
        false,
        `shell cache must not store ${assetPath}`,
      );
    }
    assert.equal(
      cachedPaths.some((p) => /\.wasm(?:-[^/]+)?\.zst$|\.wasm$/i.test(p)),
      false,
    );
    assert.equal(
      harness.fetchCalls.filter((call) =>
        forbidden.includes(new URL(call.url).pathname),
      ).length,
      forbidden.length,
    );
  });

  it("runtime-caches hashed WASM assets outside the shell cache so stale shells survive deployment", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const wasmPath = "/assets/ygo_psct_wasm_bg.wasm-ccc.zst";
    const wasmBytes = new Uint8Array([0x28, 0xb5, 0x2f, 0xfd, 9, 9]);
    let deployed = true;
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        if (new URL(url).pathname !== wasmPath) return undefined;
        if (!deployed) {
          return new Response("<!doctype html><html><body>spa</body></html>", {
            status: 200,
            headers: { "Content-Type": "text/html; charset=utf-8" },
          });
        }
        return new Response(wasmBytes, {
          status: 200,
          headers: { "Content-Type": "application/zstd" },
        });
      },
    });
    await harness.dispatchInstall();
    await harness.dispatchActivate();

    const first = await harness.dispatchFetch({ url: wasmPath, mode: "cors" });
    assert.ok(first.response);
    assert.equal(first.response.status, 200);
    assert.deepEqual(
      Array.from(new Uint8Array(await first.response.arrayBuffer())),
      Array.from(wasmBytes),
    );
    await first.waitUntil;

    deployed = false;
    const second = await harness.dispatchFetch({ url: wasmPath, mode: "cors" });
    assert.ok(second.response);
    assert.equal(second.response.status, 200);
    assert.deepEqual(
      Array.from(new Uint8Array(await second.response.arrayBuffer())),
      Array.from(wasmBytes),
      "stale cached shell must keep serving its previously cached hashed WASM",
    );
    await second.waitUntil;
    assert.equal(
      harness.fetchCalls.filter(
        (call) => new URL(call.url).pathname === wasmPath,
      ).length,
      1,
      "cached hashed WASM must not be refetched after deployment removes it",
    );

    const wasmCache = harness.caches.get(PWA_WASM_ASSET_CACHE_NAME);
    assert.ok(wasmCache);
    assert.equal(
      (await wasmCache.keys()).some(
        (key) => new URL(key).pathname === wasmPath,
      ),
      true,
    );
    const shellCache = harness.caches.get(`ygo-shell-v1-${catalog.releaseId}`);
    assert.ok(shellCache);
    assert.equal(
      (await shellCache.keys()).some(
        (key) => new URL(key).pathname === wasmPath,
      ),
      false,
      "hashed WASM stays out of the release shell cache",
    );
  });

  it("does not cache HTML SPA fallback responses for hashed WASM assets", async () => {
    const { files, swSource } = makeCatalog();
    const wasmPath = "/assets/ygo_psct_wasm_bg.wasm-ccc.zst";
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        if (new URL(url).pathname !== wasmPath) return undefined;
        return new Response("<!doctype html><html><body>spa</body></html>", {
          status: 200,
          headers: { "Content-Type": "text/html; charset=utf-8" },
        });
      },
    });
    await harness.dispatchInstall();
    await harness.dispatchActivate();

    const first = await harness.dispatchFetch({ url: wasmPath, mode: "cors" });
    assert.ok(first.response);
    assert.equal(first.response.status, 404);
    assert.equal(
      first.response.headers.get("content-type"),
      "text/plain; charset=utf-8",
    );
    assert.equal(
      await first.response.text(),
      "Hashed WASM asset unavailable",
      "SPA fallback HTML must never be exposed to the client as a successful WASM response",
    );
    await first.waitUntil;
    const second = await harness.dispatchFetch({ url: wasmPath, mode: "cors" });
    assert.ok(second.response);
    assert.equal(second.response.status, 404);
    assert.equal(await second.response.text(), "Hashed WASM asset unavailable");
    await second.waitUntil;
    assert.equal(
      harness.fetchCalls.filter(
        (call) => new URL(call.url).pathname === wasmPath,
      ).length,
      2,
      "SPA fallback HTML must never poison the hashed WASM runtime cache",
    );
    const wasmCache = harness.caches.get(PWA_WASM_ASSET_CACHE_NAME);
    assert.equal(wasmCache?.entries().length ?? 0, 0);
  });

  it("evicts a poisoned cached WASM entry and returns a non-OK response when the network payload is also invalid", async () => {
    const { files, swSource } = makeCatalog();
    const wasmPath = "/assets/ygo_psct_wasm_bg.wasm-ccc.zst";
    const wasmKey = new URL(wasmPath, ORIGIN).href;
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        if (new URL(url).pathname !== wasmPath) return undefined;
        return new Response("<!doctype html><html><body>spa</body></html>", {
          status: 200,
          headers: { "Content-Type": "text/html; charset=utf-8" },
        });
      },
    });
    await harness.dispatchInstall();
    await harness.dispatchActivate();
    await harness.seedCache(PWA_WASM_ASSET_CACHE_NAME, {
      [wasmKey]: new Response("<!doctype html><html><body>poison</body></html>", {
        status: 200,
        headers: { "Content-Type": "text/html; charset=utf-8" },
      }),
    });

    const result = await harness.dispatchFetch({ url: wasmPath, mode: "cors" });
    assert.ok(result.response);
    assert.equal(result.response.status, 404);
    assert.equal(await result.response.text(), "Hashed WASM asset unavailable");
    await result.waitUntil;
    const wasmCache = harness.caches.get(PWA_WASM_ASSET_CACHE_NAME);
    assert.equal(
      wasmCache?.entries().some(([key]) => new URL(key).pathname === wasmPath),
      false,
      "poisoned cached WASM entry must be evicted when the network replacement is invalid",
    );
  });

  it("serves removed hashed shell/WASM assets from retained previous-release caches instead of HTML fallback", async () => {
    const { files, swSource } = makeCatalog();
    const oldChunkPath = "/assets/old-chunk-deadbeef.js";
    const oldWasmPath = "/assets/ygo_psct_wasm_bg.wasm-oldhash.zst";
    const oldJs = "export const retained = true;";
    const oldWasmBytes = new Uint8Array([0x28, 0xb5, 0x2f, 0xfd, 4, 5, 6]);
    const htmlFallback = "<!doctype html><html><body>spa fallback</body></html>";
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === oldChunkPath || pathname === oldWasmPath) {
          return new Response(htmlFallback, {
            status: 200,
            headers: { "Content-Type": "text/html; charset=utf-8" },
          });
        }
        return undefined;
      },
    });
    await harness.dispatchInstall();
    await harness.dispatchActivate();
    await harness.seedCache("ygo-shell-v1-previousrelease", {
      [new URL(oldChunkPath, ORIGIN).href]: new Response(oldJs, {
        status: 200,
        headers: { "Content-Type": "text/javascript; charset=utf-8" },
      }),
      [new URL(oldWasmPath, ORIGIN).href]: new Response(oldWasmBytes, {
        status: 200,
        headers: { "Content-Type": "application/zstd" },
      }),
    });

    const jsResult = await harness.dispatchFetch({
      url: oldChunkPath,
      mode: "cors",
    });
    assert.ok(jsResult.response);
    assert.equal(jsResult.response.status, 200);
    assert.equal(await jsResult.response.text(), oldJs);
    await jsResult.waitUntil;

    const wasmResult = await harness.dispatchFetch({
      url: oldWasmPath,
      mode: "cors",
    });
    assert.ok(wasmResult.response);
    assert.equal(wasmResult.response.status, 200);
    assert.deepEqual(
      Array.from(new Uint8Array(await wasmResult.response.arrayBuffer())),
      Array.from(oldWasmBytes),
    );
    await wasmResult.waitUntil;
    const wasmCache = harness.caches.get(PWA_WASM_ASSET_CACHE_NAME);
    assert.equal(
      wasmCache?.entries().length ?? 0,
      0,
      "retained shell-cache WASM must not leak into the WASM runtime cache",
    );
  });

  it("ignores a cached shell whose release marker disagrees with the active worker", async () => {
    const { files, swSource } = makeCatalog();
    const shellHtml = shellHtmlOf(files);
    const staleShell = injectPwaReleaseMarker(
      "<!doctype html><html><head></head><body>stale shell</body></html>",
      "stale-release-id",
    );
    const harness = createSwHarness(swSource, shellHtml, {
      fetchOverride: (url) => {
        if (new URL(url).pathname === "/studio") {
          return new Response(shellHtml, {
            status: 200,
            headers: { "Content-Type": "text/html; charset=utf-8" },
          });
        }
        return undefined;
      },
    });
    await harness.dispatchInstall();
    await harness.seedCache("ygo-shell-v1-current", {
      "/index.html": new Response(staleShell, {
        status: 200,
        headers: { "Content-Type": "text/html; charset=utf-8" },
      }),
    });
    const { catalog } = makeCatalog();
    const shellCache = harness.caches.get(`ygo-shell-v1-${catalog.releaseId}`);
    assert.ok(shellCache);
    await shellCache.put(
      "/index.html",
      new Response(staleShell, {
        status: 200,
        headers: { "Content-Type": "text/html; charset=utf-8" },
      }),
    );

    const { response, waitUntil } = await harness.dispatchFetch({
      url: "/studio",
      mode: "navigate",
    });
    assert.ok(response);
    assert.equal(response.status, 200);
    assert.equal(await response.text(), shellHtml);
    await waitUntil;
    assert.equal(
      harness.fetchCalls.some(
        (call) => new URL(call.url).pathname === "/studio",
      ),
      true,
      "mismatched cached shell must fall through to the network",
    );
  });

  it("serves precached shell JS/CSS cache-first for Origin-bearing module-script requests despite Vary: Origin", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const shellHtml = shellHtmlOf(files);
    const jsText = "export const ok = true;";
    const cssText = "body{color:#fff}";
    const harness = createSwHarness(swSource, shellHtml, {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === "/assets/index-abc123.js") {
          return new Response(jsText, {
            status: 200,
            headers: {
              "Content-Type": "text/javascript; charset=utf-8",
              Vary: "Origin",
            },
          });
        }
        if (pathname === "/assets/styles-789abc.css") {
          return new Response(cssText, {
            status: 200,
            headers: {
              "Content-Type": "text/css; charset=utf-8",
              Vary: "Origin",
            },
          });
        }
        return undefined;
      },
    });
    await harness.dispatchInstall();

    const jsRequest = await harness.dispatchFetch({
      url: "/assets/index-abc123.js",
      mode: "cors",
      headers: { Origin: "http://localhost:8080" },
    });
    assert.ok(jsRequest.response);
    assert.equal(await jsRequest.response.text(), jsText);
    const cssRequest = await harness.dispatchFetch({
      url: "/assets/styles-789abc.css",
      mode: "cors",
      headers: { Origin: "http://localhost:8080" },
    });
    assert.ok(cssRequest.response);
    assert.equal(await cssRequest.response.text(), cssText);

    assert.equal(
      harness.fetchCalls.filter(
        (call) => new URL(call.url).pathname === "/assets/index-abc123.js",
      ).length,
      1,
      "precached JS must be served cache-first even when the module request carries Origin",
    );
    assert.equal(
      harness.fetchCalls.filter(
        (call) => new URL(call.url).pathname === "/assets/styles-789abc.css",
      ).length,
      1,
      "precached CSS must be served cache-first even when the request carries Origin",
    );
    const shellCache = harness.caches.get(`ygo-shell-v1-${catalog.releaseId}`);
    assert.ok(shellCache);
    const cachedJs = await shellCache.match(
      new URL("/assets/index-abc123.js", ORIGIN).href,
      { ignoreVary: true },
    );
    assert.ok(cachedJs);
    assert.equal(await cachedJs.text(), jsText);
  });

  it("never caches SPA fallback HTML for hashed shell assets and preserves valid cached entries", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const missingPath = "/assets/missing-hash-1234.js";
    const keepPath = "/assets/keep-hash-5678.js";
    const htmlFallback = "<!doctype html><html><body>spa fallback</body></html>";
    const keepJs = "export const keep = true;";
    let missingDeployed = false;
    let keepDeployed = true;
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === missingPath) {
          return missingDeployed
            ? new Response("export const fresh = true;", {
                status: 200,
                headers: {
                  "Content-Type": "text/javascript; charset=utf-8",
                  Vary: "Origin",
                },
              })
            : new Response(htmlFallback, {
                status: 200,
                headers: {
                  "Content-Type": "text/html; charset=utf-8",
                  Vary: "Origin",
                },
              });
        }
        if (pathname === keepPath) {
          return keepDeployed
            ? new Response(keepJs, {
                status: 200,
                headers: {
                  "Content-Type": "text/javascript; charset=utf-8",
                  Vary: "Origin",
                },
              })
            : new Response(htmlFallback, {
                status: 200,
                headers: {
                  "Content-Type": "text/html; charset=utf-8",
                  Vary: "Origin",
                },
              });
        }
        return undefined;
      },
    });
    await harness.dispatchInstall();
    const shellCache = harness.caches.get(`ygo-shell-v1-${catalog.releaseId}`);
    assert.ok(shellCache);
    const missingKey = new URL(missingPath, ORIGIN).href;
    const keepKey = new URL(keepPath, ORIGIN).href;

    const missingFirst = await harness.dispatchFetch({
      url: missingPath,
      mode: "cors",
      headers: { Origin: "http://localhost:8080" },
    });
    assert.ok(missingFirst.response);
    assert.equal(missingFirst.response.status, 404);
    assert.equal(await missingFirst.response.text(), "Hashed asset unavailable");
    await missingFirst.waitUntil;
    assert.equal(
      await shellCache.match(missingKey, { ignoreVary: true }),
      undefined,
      "SPA fallback HTML must never be stored for a hashed shell asset",
    );

    missingDeployed = true;
    const missingRecovered = await harness.dispatchFetch({
      url: missingPath,
      mode: "cors",
      headers: { Origin: "http://localhost:8080" },
    });
    assert.ok(missingRecovered.response);
    assert.equal(await missingRecovered.response.text(), "export const fresh = true;");
    await missingRecovered.waitUntil;
    const cachedFresh = await shellCache.match(missingKey, { ignoreVary: true });
    assert.ok(cachedFresh);
    assert.equal(await cachedFresh.text(), "export const fresh = true;");

    const keepFirst = await harness.dispatchFetch({
      url: keepPath,
      mode: "cors",
      headers: { Origin: "http://localhost:8080" },
    });
    assert.ok(keepFirst.response);
    assert.equal(await keepFirst.response.text(), keepJs);
    await keepFirst.waitUntil;

    keepDeployed = false;
    const keepSecond = await harness.dispatchFetch({
      url: keepPath,
      mode: "cors",
      headers: { Origin: "http://localhost:8080" },
    });
    assert.ok(keepSecond.response);
    assert.equal(await keepSecond.response.text(), keepJs);
    await keepSecond.waitUntil;
    const cachedKeep = await shellCache.match(keepKey, { ignoreVary: true });
    assert.ok(cachedKeep);
    assert.equal(await cachedKeep.text(), keepJs);
    assert.equal(
      harness.fetchCalls.filter(
        (call) => new URL(call.url).pathname === keepPath,
      ).length,
      1,
      "valid cached shell asset must not be overwritten by SPA fallback HTML",
    );
  });

  it("rejects invalid MIME/magic hashed WASM responses and replaces poisoned cache entries", async () => {
    const { files, swSource } = makeCatalog();
    const wasmPath = "/assets/ygo_psct_wasm_bg.wasm-ccc.zst";
    const validBytes = new Uint8Array([0x28, 0xb5, 0x2f, 0xfd, 7, 8, 9]);
    let upstream: "proxy" | "bad-magic" | "valid" = "proxy";
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        if (new URL(url).pathname !== wasmPath) return undefined;
        if (upstream === "proxy") {
          return new Response("upstream proxy error", {
            status: 200,
            headers: { "Content-Type": "text/plain; charset=utf-8" },
          });
        }
        if (upstream === "bad-magic") {
          return new Response("upstream proxy error", {
            status: 200,
            headers: { "Content-Type": "application/octet-stream" },
          });
        }
        return new Response(validBytes, {
          status: 200,
          headers: { "Content-Type": "application/octet-stream" },
        });
      },
    });
    await harness.dispatchInstall();
    await harness.dispatchActivate();

    const proxyFirst = await harness.dispatchFetch({ url: wasmPath, mode: "cors" });
    assert.ok(proxyFirst.response);
    assert.equal(proxyFirst.response.status, 404);
    assert.equal(await proxyFirst.response.text(), "Hashed WASM asset unavailable");
    await proxyFirst.waitUntil;
    const wasmCache = harness.caches.get(PWA_WASM_ASSET_CACHE_NAME);
    assert.equal(
      wasmCache?.entries().length ?? 0,
      0,
      "text/plain proxy payload must never be cached as hashed WASM",
    );

    upstream = "bad-magic";
    const badMagic = await harness.dispatchFetch({ url: wasmPath, mode: "cors" });
    assert.ok(badMagic.response);
    assert.equal(badMagic.response.status, 404);
    assert.equal(await badMagic.response.text(), "Hashed WASM asset unavailable");
    await badMagic.waitUntil;
    assert.equal(
      wasmCache?.entries().length ?? 0,
      0,
      "generic binary MIME without WASM/zstd magic must not be cached",
    );

    const wasmKey = new URL(wasmPath, ORIGIN).href;
    await harness.seedCache(PWA_WASM_ASSET_CACHE_NAME, {
      [wasmKey]: new Response("upstream proxy error", {
        status: 200,
        headers: { "Content-Type": "text/plain; charset=utf-8" },
      }),
    });
    upstream = "valid";
    const recovered = await harness.dispatchFetch({ url: wasmPath, mode: "cors" });
    assert.ok(recovered.response);
    assert.deepEqual(
      Array.from(new Uint8Array(await recovered.response.arrayBuffer())),
      Array.from(validBytes),
      "poisoned cached WASM must be treated as a miss and replaced when valid bytes appear",
    );
    await recovered.waitUntil;
    const cachedValid = await wasmCache?.match(wasmKey, { ignoreVary: true });
    assert.ok(cachedValid);
    assert.deepEqual(
      Array.from(new Uint8Array(await cachedValid.arrayBuffer())),
      Array.from(validBytes),
    );
    const fetchCountAfterRecovery = harness.fetchCalls.filter(
      (call) => new URL(call.url).pathname === wasmPath,
    ).length;
    const cacheHit = await harness.dispatchFetch({ url: wasmPath, mode: "cors" });
    assert.ok(cacheHit.response);
    assert.deepEqual(
      Array.from(new Uint8Array(await cacheHit.response.arrayBuffer())),
      Array.from(validBytes),
    );
    await cacheHit.waitUntil;
    assert.equal(
      harness.fetchCalls.filter(
        (call) => new URL(call.url).pathname === wasmPath,
      ).length,
      fetchCountAfterRecovery,
      "validated WASM must then be served cache-first",
    );
  });

  it("reports release info + cleaned telemetry over messages and only skipWaiting on explicit SKIP_WAITING", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const shellHtml = Buffer.from(
      files.find((file) => file.url === "/index.html")?.bytes ?? new Uint8Array(),
    ).toString("utf8");
    const harness = createSwHarness(swSource, shellHtml);
    await harness.dispatchInstall();
    await harness.dispatchActivate();

    const releaseReply = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.GET_RELEASE_INFO,
    });
    const releaseInfo = releaseReply.portMessages[0] as Record<string, unknown>;
    assert.equal(releaseInfo.releaseId, catalog.releaseId);
    assert.equal(releaseInfo.swProtocolVersion, PWA_SW_PROTOCOL_VERSION);
    assert.equal(releaseInfo.releaseSchemaVersion, PWA_RELEASE_SCHEMA_VERSION);
    assert.equal(releaseInfo.dataSchemaVersion, PWA_DATA_SCHEMA_VERSION);
    assert.equal(releaseInfo.indexSnapshotVersion, PWA_INDEX_SNAPSHOT_VERSION);
    assert.equal(releaseInfo.dataReleaseId, catalog.releaseId);
    assert.equal(releaseInfo.dataCacheName, "ygo-data-v1");
    assert.equal(releaseInfo.staticAssetCacheName, "ygo-static-assets-v1");
    assert.deepEqual(
      { ...(releaseInfo.dataRevisions as Record<string, string>) },
      catalogDataRevisions(catalog),
    );
    assert.equal(releaseInfo.shellUrl, "/index.html");
    assert.equal(releaseInfo.shellCacheName, `ygo-shell-v1-${catalog.releaseId}`);
    assert.equal(
      releaseInfo.precacheCount,
      catalog.entries.filter((entry) => entry.precache).length,
    );
    assert.equal(releaseInfo.assetCount, catalog.entries.length);
    assert.ok(Array.isArray(releaseInfo.precacheUrls));
    assert.equal(
      (releaseInfo.precacheUrls as string[]).includes(
        "/images/home/dragoon/effect-breakdown.webp",
      ),
      false,
    );

    const telemetryReply = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.GET_SW_TELEMETRY,
    });
    await telemetryReply.waitUntil;
    const telemetry = telemetryReply.portMessages[0] as Record<string, unknown>;
    assert.equal(telemetry.releaseId, catalog.releaseId);
    assert.equal(telemetry.activeRelease, catalog.releaseId);
    assert.equal(telemetry.waitingRelease, null);
    assert.equal(telemetry.shellCacheName, `ygo-shell-v1-${catalog.releaseId}`);
    for (const obsolete of [
      "regionBufferHits",
      "coalescedRangeRequests",
      "coalescedBytesFetched",
      "cachedRegionsCount",
      "cachedRegionTotalBytes",
      "memoryHits",
      "interceptedSlices",
      "artworkNetworkFetches",
      "artworkCoalescedFetches",
      "cacheStorageHits",
      "cachedSlicesCount",
      "rateLimitedRequests",
      "shellCacheHits",
      "shellRevalidations",
      "assetCacheHits",
      "assetNetworkFetches",
      "s10CacheHits",
      "s10NetworkFetches",
      "dataCacheHits",
      "dataStaleFallbacks",
      "dataNetworkFetches",
      "dataBypassFetches",
      "dataRevalidations",
      "dataRevisionSwaps",
      "staticAssetCacheHits",
      "staticAssetNetworkFetches",
      "staticAssetRevisionMisses",
    ]) {
      assert.equal(obsolete in telemetry, false, `obsolete field leaked: ${obsolete}`);
    }
    assert.equal(typeof telemetry.navigationRequests, "number");
    const classes = telemetry.classes as Record<string, Record<string, number>>;
    for (const className of [
      "shell",
      "assets",
      "staticAssets",
      "s10",
      "bootcamp",
      "homeAssets",
      "data",
      "artwork",
    ]) {
      const entry = classes[className];
      assert.ok(entry, `missing telemetry class ${className}`);
      for (const metric of [
        "cacheHits",
        "networkRequests",
        "networkBytes",
        "revalidations",
      ]) {
        assert.equal(
          typeof entry[metric],
          "number",
          `${className}.${metric} must be numeric`,
        );
      }
    }
    assert.equal(classes.artwork.entries, 0);
    assert.equal(classes.artwork.opaqueEntries, 0);
    const quota = telemetry.quota as Record<string, unknown>;
    for (const field of [
      "usage",
      "quota",
      "available",
      "accountedUsage",
      "opaqueEntries",
      "opaqueQuotaPaddingBytes",
      "persistent",
      "pressure",
      "lastQuotaErrorAt",
    ]) {
      assert.equal(field in quota, true, `quota.${field} missing`);
    }

    assert.equal(harness.self.skipWaitingCalls, 0);
    await harness.dispatchMessage({ type: SW_MESSAGE_TYPES.SKIP_WAITING });
    assert.equal(harness.self.skipWaitingCalls, 1);
  });

  it("caches /data/* byte bodies cache-first without decompressing and issues zero data transfers on unchanged releases", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const zstBytes = new Uint8Array([0x28, 0xb5, 0x2f, 0xfd]);
    const popBytes = makePopularitySidecarBytes([
      [14558127, 21],
      [23434538, 22],
    ]);
    const networkDataFetches: string[] = [];
    const descriptorFetches: string[] = [];
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
          descriptorFetches.push(pathname);
          return descriptorResponse(catalog);
        }
        if (pathname === PWA_DATA_INDEX_ZST_URL) {
          networkDataFetches.push(pathname);
          return new Response(zstBytes, {
            status: 200,
            headers: {
              "Content-Type": "application/zstd",
              "Content-Length": String(zstBytes.byteLength),
              "X-Raw-Content-Length": "2048",
            },
          });
        }
        if (pathname === PWA_DATA_POPULARITY_URL) {
          networkDataFetches.push(pathname);
          return new Response(popBytes, {
            status: 200,
            headers: {
              "Content-Type": "application/octet-stream",
              "Content-Length": String(popBytes.byteLength),
            },
          });
        }
        return undefined;
      },
    });

    const first = await harness.dispatchFetch({
      url: PWA_DATA_INDEX_ZST_URL,
      mode: "cors",
      headers: {
        "X-Ygo-Expected-Data-Schema": String(PWA_DATA_SCHEMA_VERSION),
        "X-Ygo-Expected-Index-Snapshot": String(PWA_INDEX_SNAPSHOT_VERSION),
      },
    });
    assert.ok(first.response);
    assert.equal(first.response.status, 200);
    assert.equal(first.response.headers.get("x-ygo-data-source"), "network");
    assert.equal(
      first.response.headers.get("x-ygo-data-persisted"),
      null,
      "streaming SW network response must not synchronously claim persistence",
    );
    assert.equal(
      first.response.headers.get("x-ygo-data-revision"),
      catalogDataRevisions(catalog)[PWA_DATA_INDEX_ZST_URL],
    );
    assert.equal(
      first.response.headers.get("x-ygo-data-schema"),
      String(PWA_DATA_SCHEMA_VERSION),
    );
    assert.equal(first.response.headers.get("content-length"), "4");
    assert.equal(first.response.headers.get("x-raw-content-length"), "2048");
    assert.deepEqual(
      Array.from(new Uint8Array(await first.response.arrayBuffer())),
      Array.from(zstBytes),
    );
    await first.waitUntil;

    const dataCache = harness.caches.get("ygo-data-v1");
    assert.ok(dataCache);
    const keysAfterFirst = await dataCache.keys();
    assert.equal(keysAfterFirst.length, 1);
    const parsedKey = new URL(keysAfterFirst[0]);
    assert.equal(parsedKey.pathname, PWA_DATA_INDEX_ZST_URL);
    assert.equal(
      parsedKey.searchParams.get("__ygo_data_rev"),
      catalogDataRevisions(catalog)[PWA_DATA_INDEX_ZST_URL],
    );
    assert.equal(
      parsedKey.searchParams.get("__ygo_data_schema"),
      String(PWA_DATA_SCHEMA_VERSION),
    );
    const cachedEntry = await dataCache.match(keysAfterFirst[0]);
    assert.ok(cachedEntry);
    assert.deepEqual(
      Array.from(new Uint8Array(await cachedEntry.arrayBuffer())),
      Array.from(zstBytes),
      "SW must cache compressed .zst bytes without decompressing",
    );

    const second = await harness.dispatchFetch({
      url: PWA_DATA_INDEX_ZST_URL,
      mode: "cors",
    });
    assert.ok(second.response);
    assert.equal(second.response.headers.get("x-ygo-data-source"), "cache");
    assert.deepEqual(
      Array.from(new Uint8Array(await second.response.arrayBuffer())),
      Array.from(zstBytes),
    );
    await second.waitUntil;

    const popFirst = await harness.dispatchFetch({
      url: PWA_DATA_POPULARITY_URL,
      mode: "cors",
    });
    assert.ok(popFirst.response);
    assert.deepEqual(
      Array.from(new Uint8Array(await popFirst.response.arrayBuffer())),
      Array.from(popBytes),
    );
    await popFirst.waitUntil;
    const popSecond = await harness.dispatchFetch({
      url: PWA_DATA_POPULARITY_URL,
      mode: "cors",
    });
    assert.ok(popSecond.response);
    assert.equal(popSecond.response.headers.get("x-ygo-data-source"), "cache");
    await popSecond.waitUntil;

    assert.deepEqual(networkDataFetches, [
      PWA_DATA_INDEX_ZST_URL,
      PWA_DATA_POPULARITY_URL,
    ]);
    assert.equal(descriptorFetches.length, 1);
  });

  it("retains legacy IDB on a SW network response and prunes it after the next cache hit proves Cache Storage ownership", async () => {
    const rawIndex = makeIndexRawBytes(0x44, 2048);
    const legacyRaw = makeIndexRawBytes(0x43, 2048);
    const zstIndex = new Uint8Array(zlib.zstdCompressSync(rawIndex));
    const { catalog, files, swSource } = makeCatalog({ dataZst: zstIndex });
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
          return descriptorResponse(catalog);
        }
        if (pathname === PWA_DATA_INDEX_ZST_URL) {
          return new Response(zstIndex, { status: 200 });
        }
        return undefined;
      },
    });
    const legacy = new Map<string, unknown>([
      [
        "cards-index-r13-v3",
        { cachedAtMs: 1_000, buffer: legacyRaw.buffer.slice(0) },
      ],
    ]);
    const store: IndexBlobStore = {
      async get<T>(key: string): Promise<T | undefined> {
        return legacy.get(key) as T | undefined;
      },
      async put<T>(key: string, val: T): Promise<void> {
        legacy.set(key, val);
      },
      async prune(prefixes?: readonly string[]): Promise<void> {
        const active = prefixes ?? [
          "cards-index-",
          "popularity-sidecar-",
          "ygoprodeck-popularity-overlay-",
        ];
        for (const key of [...legacy.keys()]) {
          if (active.some((prefix) => key.startsWith(prefix))) {
            legacy.delete(key);
          }
        }
      },
    };
    const result = await loadIndexBinWithCache({
      store,
      releaseInfo: {
        releaseId: catalog.releaseId,
        swProtocolVersion: PWA_SW_PROTOCOL_VERSION,
        releaseSchemaVersion: PWA_RELEASE_SCHEMA_VERSION,
        dataSchemaVersion: PWA_DATA_SCHEMA_VERSION,
        indexSnapshotVersion: PWA_INDEX_SNAPSHOT_VERSION,
        shellCacheName: `ygo-shell-v1-${catalog.releaseId}`,
        shellUrl: "/index.html",
        assetCount: catalog.entries.length,
        precacheCount: 1,
        precacheBytes: 1,
        precacheUrls: ["/index.html"],
        dataReleaseId: catalog.releaseId,
        dataRevisions: catalogDataRevisions(catalog),
        dataCacheName: "ygo-data-v1",
        staticAssetCacheName: "ygo-static-assets-v1",
      },
      pageReleaseId: catalog.releaseId,
      fetchImpl: async (url, init) => {
        const dispatched = await harness.dispatchFetch({
          url: String(url),
          mode: "cors",
          headers: Object.fromEntries(
            new Headers(init?.headers).entries(),
          ),
        });
        const response = dispatched.response;
        if (!response) {
          throw new Error("service worker returned no response");
        }
        const body = await response.arrayBuffer();
        await dispatched.waitUntil;
        return new Response(body, {
          status: response.status,
          headers: response.headers,
        });
      },
    });

    assert.equal(result.source, "network-stored");
    assert.equal(result.bytes[4], 0x44);
    const dataCache = harness.caches.get("ygo-data-v1");
    assert.ok(dataCache);
    const keys = await dataCache.keys();
    assert.equal(keys.length, 1);
    assert.equal(new URL(keys[0]).pathname, PWA_DATA_INDEX_ZST_URL);
    assert.equal(
      legacy.has("cards-index-r13-v3"),
      true,
      "streaming SW network response must retain the legacy fallback until persistence is proven by a cache hit",
    );
    const retained = legacy.get("cards-index-r13-v3") as {
      buffer: ArrayBuffer;
    };
    assert.equal(new Uint8Array(retained.buffer)[4], 0x44);

    const cachedResult = await loadIndexBinWithCache({
      store,
      releaseInfo: {
        releaseId: catalog.releaseId,
        swProtocolVersion: PWA_SW_PROTOCOL_VERSION,
        releaseSchemaVersion: PWA_RELEASE_SCHEMA_VERSION,
        dataSchemaVersion: PWA_DATA_SCHEMA_VERSION,
        indexSnapshotVersion: PWA_INDEX_SNAPSHOT_VERSION,
        shellCacheName: `ygo-shell-v1-${catalog.releaseId}`,
        shellUrl: "/index.html",
        assetCount: catalog.entries.length,
        precacheCount: 1,
        precacheBytes: 1,
        precacheUrls: ["/index.html"],
        dataReleaseId: catalog.releaseId,
        dataRevisions: catalogDataRevisions(catalog),
        dataCacheName: "ygo-data-v1",
        staticAssetCacheName: "ygo-static-assets-v1",
      },
      pageReleaseId: catalog.releaseId,
      fetchImpl: async (url, init) => {
        const dispatched = await harness.dispatchFetch({
          url: String(url),
          mode: "cors",
          headers: Object.fromEntries(
            new Headers(init?.headers).entries(),
          ),
        });
        const response = dispatched.response;
        if (!response) {
          throw new Error("service worker returned no response");
        }
        const body = await response.arrayBuffer();
        await dispatched.waitUntil;
        return new Response(body, {
          status: response.status,
          headers: response.headers,
        });
      },
    });
    assert.equal(cachedResult.source, "cache-hit");
    assert.equal(cachedResult.bytes[4], 0x44);
    assert.equal(
      legacy.has("cards-index-r13-v3"),
      false,
      "cache hit proving Cache Storage ownership must prune legacy IDB instead of duplicating the index",
    );
    assert.equal(legacy.size, 0);
    assert.equal((await dataCache.keys()).length, 1);
  });

  it("streams data network responses before the Cache Storage write finishes and persists them via waitUntil", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const sharedCaches = new MemoryCaches(() => new GatedPutMemoryCache());
    const dataCache = (await sharedCaches.open(
      "ygo-data-v1",
    )) as GatedPutMemoryCache;
    const bodyGateController = { release: () => {} };
    const bodyGate = new Promise<void>((resolve) => {
      bodyGateController.release = resolve;
    });
    const stream = new ReadableStream<Uint8Array>({
      async start(controller) {
        controller.enqueue(new Uint8Array([0x28, 0xb5, 0x2f, 0xfd, 0x11, 0x22]));
        await bodyGate;
        controller.enqueue(new Uint8Array([0x33, 0x44]));
        controller.close();
      },
    });
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      caches: sharedCaches,
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
          return descriptorResponse(catalog);
        }
        if (pathname === PWA_DATA_INDEX_ZST_URL) {
          return new Response(stream, {
            status: 200,
            headers: {
              "Content-Type": "application/zstd",
              "Content-Length": "8",
              "X-Raw-Content-Length": "2048",
            },
          });
        }
        return undefined;
      },
    });
    const withTimeout = <T,>(promise: Promise<T>, message: string): Promise<T> => {
      let timer: ReturnType<typeof setTimeout> | undefined;
      return Promise.race([
        promise.finally(() => {
          if (timer) clearTimeout(timer);
        }),
        new Promise<never>((_, reject) => {
          timer = setTimeout(() => reject(new Error(message)), 1000);
        }),
      ]);
    };

    dataCache.armPutGate();
    const dispatched = await withTimeout(
      harness.dispatchFetch({
        url: PWA_DATA_INDEX_ZST_URL,
        mode: "cors",
        headers: {
          "X-Ygo-Expected-Data-Schema": String(PWA_DATA_SCHEMA_VERSION),
          "X-Ygo-Expected-Index-Snapshot": String(PWA_INDEX_SNAPSHOT_VERSION),
        },
      }),
      "data response must resolve while the Cache Storage write is pending",
    );
    assert.ok(dispatched.response);
    assert.equal(dispatched.response.headers.get("x-ygo-data-source"), "network");
    assert.equal(dispatched.response.headers.get("x-ygo-data-persisted"), null);

    const reader = dispatched.response.body?.getReader();
    assert.ok(reader);
    const firstChunk = await withTimeout(
      reader.read(),
      "first data body chunk must stream before the body ends",
    );
    assert.equal(firstChunk.done, false);
    assert.deepEqual(Array.from(firstChunk.value ?? []), [
      0x28, 0xb5, 0x2f, 0xfd, 0x11, 0x22,
    ]);
    for (
      let index = 0;
      index < 100 && !dataCache.putStarted;
      index += 1
    ) {
      await new Promise((resolve) => setTimeout(resolve, 0));
    }
    assert.equal(
      dataCache.putStarted,
      true,
      "cloned cache write must be started without blocking the response",
    );
    assert.equal(
      dataCache.putFinished,
      false,
      "response/body must resolve before Cache Storage.put finishes",
    );

    bodyGateController.release();
    const remaining: number[] = [];
    while (true) {
      const { value, done } = await reader.read();
      if (done) break;
      remaining.push(...Array.from(value ?? []));
    }
    assert.deepEqual(remaining, [0x33, 0x44]);
    assert.equal(
      dataCache.putFinished,
      false,
      "cache write must still be pending until its gate is released",
    );

    dataCache.releasePutGate();
    await dispatched.waitUntil;
    assert.equal(dataCache.putFinished, true);
    const keys = await dataCache.keys();
    assert.equal(keys.length, 1);
    const cached = await dataCache.match(keys[0]);
    assert.ok(cached);
    assert.deepEqual(
      Array.from(new Uint8Array(await cached.arrayBuffer())),
      [0x28, 0xb5, 0x2f, 0xfd, 0x11, 0x22, 0x33, 0x44],
      "non-blocking waitUntil must persist the identical streamed bytes",
    );
  });

  it("streams hashed WASM network responses while the Cache Storage write is still pending", async () => {
    const { files, swSource } = makeCatalog();
    const sharedCaches = new MemoryCaches(() => new GatedPutMemoryCache());
    const wasmCache = (await sharedCaches.open(
      PWA_WASM_ASSET_CACHE_NAME,
    )) as GatedPutMemoryCache;
    const wasmPath = "/assets/ygo_psct_wasm_bg.wasm-ccc.zst";
    const wasmBytes = new Uint8Array([0x28, 0xb5, 0x2f, 0xfd, 21, 22]);
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      caches: sharedCaches,
      fetchOverride: (url) => {
        if (new URL(url).pathname !== wasmPath) return undefined;
        return new Response(wasmBytes, {
          status: 200,
          headers: { "Content-Type": "application/zstd" },
        });
      },
    });
    await harness.dispatchInstall();
    await harness.dispatchActivate();

    wasmCache.armPutGate();
    const dispatched = await withTestTimeout(
      harness.dispatchFetch({ url: wasmPath, mode: "cors" }),
      "hashed WASM response must resolve while cache.put is pending",
    );
    assert.ok(dispatched.response);
    assert.equal(dispatched.response.status, 200);
    assert.deepEqual(
      Array.from(new Uint8Array(await dispatched.response.arrayBuffer())),
      Array.from(wasmBytes),
    );
    for (let i = 0; i < 100 && !wasmCache.putStarted; i += 1) {
      await new Promise((resolve) => setTimeout(resolve, 0));
    }
    assert.equal(wasmCache.putStarted, true, "cloned WASM cache write must start");
    assert.equal(wasmCache.putFinished, false);
    wasmCache.releasePutGate();
    await dispatched.waitUntil;
    assert.equal(wasmCache.putFinished, true);
    const cached = await wasmCache.match(
      new URL(wasmPath, ORIGIN).href,
      { ignoreVary: true },
    );
    assert.ok(cached);
    assert.deepEqual(
      Array.from(new Uint8Array(await cached.arrayBuffer())),
      Array.from(wasmBytes),
    );
  });

  it("streams hashed static asset network responses while the Cache Storage write is still pending", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const sharedCaches = new MemoryCaches(() => new GatedPutMemoryCache());
    const shellCache = (await sharedCaches.open(
      `ygo-shell-v1-${catalog.releaseId}`,
    )) as GatedPutMemoryCache;
    const chunkPath = "/assets/lazy-chunk-deadbeef.js";
    const chunkBody = "export const streamed = true;";
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      caches: sharedCaches,
      fetchOverride: (url) => {
        if (new URL(url).pathname !== chunkPath) return undefined;
        return new Response(chunkBody, {
          status: 200,
          headers: { "Content-Type": "text/javascript; charset=utf-8" },
        });
      },
    });
    await harness.dispatchInstall();
    await harness.dispatchActivate();

    shellCache.armPutGate();
    const dispatched = await withTestTimeout(
      harness.dispatchFetch({ url: chunkPath, mode: "cors" }),
      "hashed static asset response must resolve while cache.put is pending",
    );
    assert.ok(dispatched.response);
    assert.equal(dispatched.response.status, 200);
    assert.equal(await dispatched.response.text(), chunkBody);
    for (let i = 0; i < 100 && !shellCache.putStarted; i += 1) {
      await new Promise((resolve) => setTimeout(resolve, 0));
    }
    assert.equal(shellCache.putStarted, true, "cloned static cache write must start");
    assert.equal(shellCache.putFinished, false);
    shellCache.releasePutGate();
    await dispatched.waitUntil;
    assert.equal(shellCache.putFinished, true);
    const cached = await shellCache.match(
      new URL(chunkPath, ORIGIN).href,
      { ignoreVary: true },
    );
    assert.ok(cached);
    assert.equal(await cached.text(), chunkBody);
  });

  it("serves stale data for the new release, swaps only changed data files atomically, and reuses unchanged cached files", async () => {
    const oldDataZst = makeZstdPayload(10, 11, 12);
    const newDataZst = makeZstdPayload(20, 21, 22);
    const popularityBytes = makePopularitySidecarBytes();
    const sharedCaches = new MemoryCaches();

    const catalogA = makeCatalog({
      dataZst: oldDataZst,
      dataPopularity: popularityBytes,
    });
    const catalogB = makeCatalog({
      dataZst: newDataZst,
      dataPopularity: popularityBytes,
    });
    const networkFetches: string[] = [];
    const harnessA = createSwHarness(
      catalogA.swSource,
      shellHtmlOf(catalogA.files),
      {
        caches: sharedCaches,
        fetchOverride: (url) => {
          const pathname = new URL(url).pathname;
          if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
            return descriptorResponse(catalogA.catalog);
          }
          if (pathname === PWA_DATA_INDEX_ZST_URL) {
            networkFetches.push(`A:${pathname}`);
            return new Response(oldDataZst, { status: 200 });
          }
          if (pathname === PWA_DATA_POPULARITY_URL) {
            networkFetches.push(`A:${pathname}`);
            return new Response(popularityBytes, { status: 200 });
          }
          return undefined;
        },
      },
    );

    const aZst = await harnessA.dispatchFetch({
      url: PWA_DATA_INDEX_ZST_URL,
      mode: "cors",
    });
    assert.ok(aZst.response);
    await aZst.waitUntil;
    const aPop = await harnessA.dispatchFetch({
      url: PWA_DATA_POPULARITY_URL,
      mode: "cors",
    });
    assert.ok(aPop.response);
    await aPop.waitUntil;

    const networkB: string[] = [];
    const harnessB = createSwHarness(
      catalogB.swSource,
      shellHtmlOf(catalogB.files),
      {
        caches: sharedCaches,
        fetchOverride: (url) => {
          const pathname = new URL(url).pathname;
          if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
            return descriptorResponse(catalogB.catalog);
          }
          if (pathname === PWA_DATA_INDEX_ZST_URL) {
            networkB.push(pathname);
            return new Response(newDataZst, { status: 200 });
          }
          if (pathname === PWA_DATA_POPULARITY_URL) {
            networkB.push(pathname);
            return new Response(popularityBytes, { status: 200 });
          }
          return undefined;
        },
      },
    );

    const stale = await harnessB.dispatchFetch({
      url: PWA_DATA_INDEX_ZST_URL,
      mode: "cors",
    });
    assert.ok(stale.response);
    assert.equal(stale.response.headers.get("x-ygo-data-source"), "stale");
    assert.deepEqual(
      Array.from(new Uint8Array(await stale.response.arrayBuffer())),
      Array.from(oldDataZst),
    );
    await stale.waitUntil;
    assert.deepEqual(networkB, [PWA_DATA_INDEX_ZST_URL]);

    const dataCache = sharedCaches.get("ygo-data-v1");
    assert.ok(dataCache);
    const zstKeys = (await dataCache.keys()).filter(
      (url) => new URL(String(url)).pathname === PWA_DATA_INDEX_ZST_URL,
    );
    assert.equal(
      zstKeys.length,
      1,
      "atomic swap must replace the old revision without duplicate copies",
    );
    assert.equal(
      new URL(zstKeys[0]).searchParams.get("__ygo_data_rev"),
      catalogDataRevisions(catalogB.catalog)[PWA_DATA_INDEX_ZST_URL],
    );

    const fresh = await harnessB.dispatchFetch({
      url: PWA_DATA_INDEX_ZST_URL,
      mode: "cors",
    });
    assert.ok(fresh.response);
    assert.equal(fresh.response.headers.get("x-ygo-data-source"), "cache");
    assert.deepEqual(
      Array.from(new Uint8Array(await fresh.response.arrayBuffer())),
      Array.from(newDataZst),
    );
    await fresh.waitUntil;
    assert.equal(networkB.filter((p) => p === PWA_DATA_INDEX_ZST_URL).length, 1);

    const unchangedPop = await harnessB.dispatchFetch({
      url: PWA_DATA_POPULARITY_URL,
      mode: "cors",
    });
    assert.ok(unchangedPop.response);
    assert.equal(
      unchangedPop.response.headers.get("x-ygo-data-source"),
      "cache",
    );
    assert.deepEqual(
      Array.from(new Uint8Array(await unchangedPop.response.arrayBuffer())),
      Array.from(popularityBytes),
    );
    await unchangedPop.waitUntil;
    assert.equal(
      networkB.includes(PWA_DATA_POPULARITY_URL),
      false,
      "unchanged data files must not be re-fetched",
    );
  });

  it("keeps stale data usable offline and swallows failed background revalidation", async () => {
    const oldDataZst = makeZstdPayload(31, 32, 33);
    const sharedCaches = new MemoryCaches();
    const catalogA = makeCatalog({ dataZst: oldDataZst });
    const catalogB = makeCatalog({ dataZst: makeZstdPayload(41, 42, 43) });
    const harnessA = createSwHarness(
      catalogA.swSource,
      shellHtmlOf(catalogA.files),
      {
        caches: sharedCaches,
        fetchOverride: (url) => {
          const pathname = new URL(url).pathname;
          if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
            return descriptorResponse(catalogA.catalog);
          }
          if (pathname === PWA_DATA_INDEX_ZST_URL) {
            return new Response(oldDataZst, { status: 200 });
          }
          return undefined;
        },
      },
    );
    const seeded = await harnessA.dispatchFetch({
      url: PWA_DATA_INDEX_ZST_URL,
      mode: "cors",
    });
    assert.ok(seeded.response);
    await seeded.waitUntil;

    const harnessB = createSwHarness(
      catalogB.swSource,
      shellHtmlOf(catalogB.files),
      {
        caches: sharedCaches,
        fetchOverride: (url) => {
          const pathname = new URL(url).pathname;
          if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
            return descriptorResponse(catalogB.catalog);
          }
          if (pathname === PWA_DATA_INDEX_ZST_URL) {
            throw new Error("Network offline");
          }
          return undefined;
        },
      },
    );
    for (let attempt = 0; attempt < 2; attempt += 1) {
      const offline = await harnessB.dispatchFetch({
        url: PWA_DATA_INDEX_ZST_URL,
        mode: "cors",
      });
      assert.ok(offline.response);
      assert.equal(offline.response.status, 200);
      assert.equal(offline.response.headers.get("x-ygo-data-source"), "stale");
      assert.deepEqual(
        Array.from(new Uint8Array(await offline.response.arrayBuffer())),
        Array.from(oldDataZst),
      );
      await offline.waitUntil;
    }
  });

  it("reuses a newer descriptor revision after SW restart without data transfers or key rewrites", async () => {
    const oldDataZst = makeZstdPayload(61, 62, 63);
    const newDataZst = makeZstdPayload(71, 72, 73);
    const sharedCaches = new MemoryCaches();
    const catalogA = makeCatalog({ dataZst: oldDataZst });
    const catalogB = makeCatalog({ dataZst: newDataZst });
    const revisionA = catalogDataRevisions(catalogA.catalog)[PWA_DATA_INDEX_ZST_URL];
    const revisionB = catalogDataRevisions(catalogB.catalog)[PWA_DATA_INDEX_ZST_URL];
    assert.notEqual(revisionA, revisionB);

    const harnessA = createSwHarness(
      catalogA.swSource,
      shellHtmlOf(catalogA.files),
      {
        caches: sharedCaches,
        fetchOverride: (url) => {
          const pathname = new URL(url).pathname;
          if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
            return descriptorResponse(catalogB.catalog);
          }
          if (pathname === PWA_DATA_INDEX_ZST_URL) {
            return new Response(newDataZst, { status: 200 });
          }
          return undefined;
        },
      },
    );

    const first = await harnessA.dispatchFetch({
      url: PWA_DATA_INDEX_ZST_URL,
      mode: "cors",
    });
    assert.ok(first.response);
    await first.response.arrayBuffer();
    await first.waitUntil;
    const revalidated = await harnessA.dispatchMessage({
      type: SW_MESSAGE_TYPES.REVALIDATE_DATA,
      force: true,
      dataSchemaVersion: PWA_DATA_SCHEMA_VERSION,
      indexSnapshotVersion: PWA_INDEX_SNAPSHOT_VERSION,
    });
    await revalidated.waitUntil;

    const dataCache = sharedCaches.get("ygo-data-v1");
    assert.ok(dataCache);
    const keysBeforeRestart = await dataCache.keys();
    const zstKeysBefore = keysBeforeRestart.filter(
      (url) => new URL(String(url)).pathname === PWA_DATA_INDEX_ZST_URL,
    );
    assert.equal(zstKeysBefore.length, 1);
    assert.equal(
      new URL(zstKeysBefore[0]).searchParams.get("__ygo_data_rev"),
      revisionB,
      "initial revalidation must swap the cache entry to the newer revision",
    );

    const restartedDataFetches: string[] = [];
    const harnessRestarted = createSwHarness(
      catalogA.swSource,
      shellHtmlOf(catalogA.files),
      {
        caches: sharedCaches,
        fetchOverride: (url) => {
          const pathname = new URL(url).pathname;
          if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
            return descriptorResponse(catalogB.catalog);
          }
          if (pathname === PWA_DATA_INDEX_ZST_URL) {
            restartedDataFetches.push(pathname);
            return new Response(newDataZst, { status: 200 });
          }
          return undefined;
        },
      },
    );

    const reused = await harnessRestarted.dispatchFetch({
      url: PWA_DATA_INDEX_ZST_URL,
      mode: "cors",
    });
    assert.ok(reused.response);
    assert.equal(reused.response.headers.get("x-ygo-data-source"), "cache");
    assert.equal(reused.response.headers.get("x-ygo-data-revision"), revisionB);
    assert.deepEqual(
      Array.from(new Uint8Array(await reused.response.arrayBuffer())),
      Array.from(newDataZst),
    );
    await reused.waitUntil;
    assert.deepEqual(
      restartedDataFetches,
      [],
      "restarted SW must not refetch data at the already-current revision",
    );
    const keysAfterRestart = await dataCache.keys();
    const zstKeysAfter = keysAfterRestart.filter(
      (url) => new URL(String(url)).pathname === PWA_DATA_INDEX_ZST_URL,
    );
    assert.equal(zstKeysAfter.length, 1);
    assert.equal(
      new URL(zstKeysAfter[0]).searchParams.get("__ygo_data_rev"),
      revisionB,
      "restarted SW must not rewrite the cache key back to the old catalog revision",
    );
  });

  it("does not persist bypass responses under an unconfirmed or mismatched revision", async () => {
    const payload = makeZstdPayload(81, 82, 83);
    const catalogA = makeCatalog({ dataZst: makeZstdPayload(84, 85, 86) });
    const catalogB = makeCatalog({ dataZst: makeZstdPayload(87, 88, 89) });
    const revisionA = catalogDataRevisions(catalogA.catalog)[PWA_DATA_INDEX_ZST_URL];
    const revisionB = catalogDataRevisions(catalogB.catalog)[PWA_DATA_INDEX_ZST_URL];
    assert.notEqual(revisionA, revisionB);
    let descriptorAvailable = false;
    const harness = createSwHarness(
      catalogA.swSource,
      shellHtmlOf(catalogA.files),
      {
        fetchOverride: (url) => {
          const pathname = new URL(url).pathname;
          if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
            return descriptorAvailable
              ? descriptorResponse(catalogB.catalog)
              : new Response("unavailable", { status: 503 });
          }
          if (pathname === PWA_DATA_INDEX_ZST_URL) {
            return new Response(payload, { status: 200 });
          }
          return undefined;
        },
      },
    );

    const unconfirmed = await harness.dispatchFetch({
      url: PWA_DATA_INDEX_ZST_URL,
      mode: "cors",
      headers: { "X-Ygo-Data-Bypass": "1" },
    });
    assert.ok(unconfirmed.response);
    assert.equal(unconfirmed.response.headers.get("x-ygo-data-source"), "network");
    assert.equal(
      unconfirmed.response.headers.get("x-ygo-data-schema"),
      null,
      "unconfirmed bypass must not be tagged with the SW data schema",
    );
    assert.equal(
      unconfirmed.response.headers.get("x-ygo-data-revision"),
      null,
      "unconfirmed bypass must not be tagged with a catalog revision",
    );
    assert.equal(
      unconfirmed.response.headers.get("x-ygo-data-persisted"),
      null,
    );
    await unconfirmed.waitUntil;
    const dataCache = harness.caches.get("ygo-data-v1");
    assert.equal(
      dataCache ? (await dataCache.keys()).length : 0,
      0,
      "bypass response must not be persisted when the revision is unconfirmed",
    );

    descriptorAvailable = true;
    const confirmed = await harness.dispatchFetch({
      url: PWA_DATA_INDEX_ZST_URL,
      mode: "cors",
      headers: { "X-Ygo-Data-Bypass": "1" },
    });
    assert.ok(confirmed.response);
    assert.equal(confirmed.response.headers.get("x-ygo-data-source"), "network");
    assert.equal(
      confirmed.response.headers.get("x-ygo-data-revision"),
      revisionB,
    );
    assert.equal(confirmed.response.headers.get("x-ygo-data-persisted"), null);
    await confirmed.waitUntil;
    const keys = dataCache ? await dataCache.keys() : [];
    assert.equal(keys.length, 1);
    assert.equal(
      new URL(keys[0]).searchParams.get("__ygo_data_rev"),
      revisionB,
      "confirmed bypass response must be stored under the descriptor revision, not the stale catalog revision",
    );
  });

  it("adopts a compatible cached entry's revision header instead of refetching under a stale revision", async () => {
    const newData = makeZstdPayload(91, 92, 93);
    const catalogA = makeCatalog({ dataZst: makeZstdPayload(94, 95, 96) });
    const catalogB = makeCatalog({ dataZst: newData });
    const revisionB = catalogDataRevisions(catalogB.catalog)[PWA_DATA_INDEX_ZST_URL];
    const sharedCaches = new MemoryCaches();
    const seededKey = `${ORIGIN}${PWA_DATA_INDEX_ZST_URL}?__ygo_data_rev=${encodeURIComponent(revisionB)}&__ygo_data_schema=${PWA_DATA_SCHEMA_VERSION}`;
    const seededResponse = new Response(newData, {
      status: 200,
      headers: {
        "X-Ygo-Data-Url": PWA_DATA_INDEX_ZST_URL,
        "X-Ygo-Data-Revision": revisionB,
        "X-Ygo-Data-Release-Id": catalogA.releaseId,
        "X-Ygo-Data-Schema": String(PWA_DATA_SCHEMA_VERSION),
        "X-Ygo-Index-Snapshot-Version": String(PWA_INDEX_SNAPSHOT_VERSION),
        "X-Ygo-Data-Fetched-At": "1000",
        "X-Ygo-Data-Source": "cache",
      },
    });
    const dataFetches: string[] = [];
    const harness = createSwHarness(
      catalogA.swSource,
      shellHtmlOf(catalogA.files),
      {
        caches: sharedCaches,
        fetchOverride: (url) => {
          const pathname = new URL(url).pathname;
          if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
            return descriptorResponse(catalogB.catalog);
          }
          if (pathname === PWA_DATA_INDEX_ZST_URL) {
            dataFetches.push(pathname);
            return new Response(newData, { status: 200 });
          }
          return undefined;
        },
      },
    );
    await harness.seedCache("ygo-data-v1", { [seededKey]: seededResponse });

    const res = await harness.dispatchFetch({
      url: PWA_DATA_INDEX_ZST_URL,
      mode: "cors",
    });
    assert.ok(res.response);
    assert.equal(res.response.headers.get("x-ygo-data-source"), "cache");
    assert.equal(res.response.headers.get("x-ygo-data-revision"), revisionB);
    assert.deepEqual(
      Array.from(new Uint8Array(await res.response.arrayBuffer())),
      Array.from(newData),
    );
    await res.waitUntil;
    assert.deepEqual(dataFetches, []);
    const dataCache = sharedCaches.get("ygo-data-v1");
    const keys = dataCache ? await dataCache.keys() : [];
    assert.equal(keys.length, 1);
    assert.equal(
      new URL(keys[0]).searchParams.get("__ygo_data_rev"),
      revisionB,
    );
  });

  it("bypasses cache for schema-mismatched clients and reports incompatible release descriptors", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const payload = makeZstdPayload(51, 52, 53);
    let descriptorOverride: {
      releaseSchemaVersion?: number;
      dataSchemaVersion?: number;
      indexSnapshotVersion?: number;
    } = {};
    const networkDataFetches: string[] = [];
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
          return descriptorResponse(catalog, descriptorOverride);
        }
        if (pathname === PWA_DATA_INDEX_ZST_URL) {
          networkDataFetches.push(pathname);
          return new Response(payload, { status: 200 });
        }
        return undefined;
      },
    });

    const incompatibleClient = await harness.dispatchFetch({
      url: PWA_DATA_INDEX_ZST_URL,
      mode: "cors",
      headers: {
        "X-Ygo-Expected-Data-Schema": "999",
        "X-Ygo-Expected-Index-Snapshot": String(PWA_INDEX_SNAPSHOT_VERSION),
      },
    });
    assert.ok(incompatibleClient.response);
    assert.equal(
      incompatibleClient.response.headers.get("x-ygo-data-schema"),
      null,
      "incompatible passthrough must not be tagged as this SW's schema",
    );
    assert.deepEqual(
      Array.from(new Uint8Array(await incompatibleClient.response.arrayBuffer())),
      Array.from(payload),
    );
    await incompatibleClient.waitUntil;
    const dataCache = harness.caches.get("ygo-data-v1");
    assert.equal(
      dataCache ? (await dataCache.keys()).length : 0,
      0,
      "incompatible client responses must not populate cache",
    );

    const cached = await harness.dispatchFetch({
      url: PWA_DATA_INDEX_ZST_URL,
      mode: "cors",
    });
    assert.ok(cached.response);
    await cached.waitUntil;

    const cachedDataReply = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.GET_CACHED_DATA,
    });
    await cachedDataReply.waitUntil;
    const cachedData = cachedDataReply.portMessages[0] as {
      cachedUrls: string[];
      dataRevisions: Record<string, string>;
      indexSnapshotVersion: number;
    };
    assert.deepEqual(Array.from(cachedData.cachedUrls), [PWA_DATA_INDEX_ZST_URL]);
    assert.deepEqual(
      { ...cachedData.dataRevisions },
      catalogDataRevisions(catalog),
    );
    assert.equal(cachedData.indexSnapshotVersion, PWA_INDEX_SNAPSHOT_VERSION);

    descriptorOverride = { dataSchemaVersion: 999 };
    const revalidated = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.REVALIDATE_DATA,
      force: true,
      dataSchemaVersion: PWA_DATA_SCHEMA_VERSION,
      indexSnapshotVersion: PWA_INDEX_SNAPSHOT_VERSION,
    });
    await revalidated.waitUntil;
    const payloadReply = revalidated.portMessages[0] as {
      compatible: boolean;
      changedUrls: string[];
      fetched: boolean;
    };
    assert.equal(payloadReply.fetched, true);
    assert.equal(payloadReply.compatible, false);
    assert.deepEqual(Array.from(payloadReply.changedUrls), []);
    assert.equal(
      networkDataFetches.length,
      2,
      "schema mismatch must not trigger data swaps",
    );

    descriptorOverride = { releaseSchemaVersion: 999 };
    const releaseMismatch = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.REVALIDATE_DATA,
      force: true,
      dataSchemaVersion: PWA_DATA_SCHEMA_VERSION,
      indexSnapshotVersion: PWA_INDEX_SNAPSHOT_VERSION,
    });
    await releaseMismatch.waitUntil;
    const releaseMismatchReply = releaseMismatch.portMessages[0] as {
      compatible: boolean;
      changedUrls: string[];
      fetched: boolean;
    };
    assert.equal(releaseMismatchReply.fetched, true);
    assert.equal(releaseMismatchReply.compatible, false);
    assert.deepEqual(Array.from(releaseMismatchReply.changedUrls), []);
    assert.equal(networkDataFetches.length, 2);
  });

  it("does not populate cache or emit matching schema headers when the release descriptor is incompatible on a cache miss", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const payload = makeZstdPayload(0x99, 0x98, 0x97);
    const dataFetches: string[] = [];
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
          return descriptorResponse(catalog, { dataSchemaVersion: 999 });
        }
        if (pathname === PWA_DATA_INDEX_ZST_URL) {
          dataFetches.push(pathname);
          return new Response(payload, { status: 200 });
        }
        return undefined;
      },
    });

    const headerVariants: Array<Record<string, string>> = [
      {
        "X-Ygo-Expected-Data-Schema": String(PWA_DATA_SCHEMA_VERSION),
        "X-Ygo-Expected-Index-Snapshot": String(PWA_INDEX_SNAPSHOT_VERSION),
      },
      {
        "X-Ygo-Expected-Data-Schema": String(PWA_DATA_SCHEMA_VERSION),
        "X-Ygo-Expected-Index-Snapshot": String(PWA_INDEX_SNAPSHOT_VERSION),
        "X-Ygo-Data-Bypass": "1",
      },
    ];
    for (const headers of headerVariants) {
      const res = await harness.dispatchFetch({
        url: PWA_DATA_INDEX_ZST_URL,
        mode: "cors",
        headers,
      });
      assert.ok(res.response);
      assert.equal(res.response.status, 200);
      assert.equal(res.response.headers.get("x-ygo-data-schema"), null);
      assert.equal(
        res.response.headers.get("x-ygo-index-snapshot-version"),
        null,
      );
      assert.equal(res.response.headers.get("x-ygo-data-revision"), null);
      assert.equal(res.response.headers.get("x-ygo-data-persisted"), null);
      assert.deepEqual(
        Array.from(new Uint8Array(await res.response.arrayBuffer())),
        Array.from(payload),
      );
      await res.waitUntil;
    }
    assert.equal(dataFetches.length, 2);
    const dataCache = harness.caches.get("ygo-data-v1");
    assert.equal(
      dataCache ? (await dataCache.keys()).length : 0,
      0,
      "incompatible descriptor must not populate ygo-data-v1",
    );
  });

  it("does not persist stale-fallback data when the release descriptor is incompatible or unconfirmed", async () => {
    const oldPayload = makeZstdPayload(0x31, 0x32, 0x33);
    const newPayload = makeZstdPayload(0x41, 0x42, 0x43);
    for (const descriptorMode of ["incompatible", "unavailable"] as const) {
      const { catalog, files, swSource } = makeCatalog({
        dataZst: makeZstdPayload(0x51, 0x52, 0x53),
      });
      const dataFetches: string[] = [];
      const harness = createSwHarness(swSource, shellHtmlOf(files), {
        fetchOverride: (url) => {
          const pathname = new URL(url).pathname;
          if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
            return descriptorMode === "incompatible"
              ? descriptorResponse(catalog, { dataSchemaVersion: 999 })
              : new Response("unavailable", { status: 503 });
          }
          if (pathname === PWA_DATA_INDEX_ZST_URL) {
            dataFetches.push(pathname);
            return new Response(newPayload, { status: 200 });
          }
          return undefined;
        },
      });
      const staleKey = `${ORIGIN}${PWA_DATA_INDEX_ZST_URL}?__ygo_data_rev=old-revision&__ygo_data_schema=${PWA_DATA_SCHEMA_VERSION}`;
      await harness.seedCache("ygo-data-v1", {
        [staleKey]: new Response(oldPayload, {
          status: 200,
          headers: {
            "Content-Type": "application/octet-stream",
            "X-Ygo-Data-Url": PWA_DATA_INDEX_ZST_URL,
            "X-Ygo-Data-Revision": "old-revision",
            "X-Ygo-Data-Release-Id": "previous-release",
            "X-Ygo-Data-Schema": String(PWA_DATA_SCHEMA_VERSION),
            "X-Ygo-Index-Snapshot-Version": String(PWA_INDEX_SNAPSHOT_VERSION),
            "X-Ygo-Data-Fetched-At": "1000",
            "X-Ygo-Data-Source": "cache",
          },
        }),
      });

      const result = await harness.dispatchFetch({
        url: PWA_DATA_INDEX_ZST_URL,
        mode: "cors",
      });
      assert.ok(result.response);
      assert.equal(result.response.headers.get("x-ygo-data-source"), "stale");
      assert.deepEqual(
        Array.from(new Uint8Array(await result.response.arrayBuffer())),
        Array.from(oldPayload),
      );
      await result.waitUntil;
      assert.equal(
        dataFetches.length,
        0,
        `${descriptorMode} descriptor must not trigger a stale-fallback data fetch`,
      );
      const dataCache = harness.caches.get("ygo-data-v1");
      const keys = dataCache ? await dataCache.keys() : [];
      assert.equal(
        keys.length,
        1,
        `${descriptorMode} descriptor must not populate the data cache`,
      );
      assert.equal(
        new URL(String(keys[0])).searchParams.get("__ygo_data_rev"),
        "old-revision",
        `${descriptorMode} descriptor must not replace the stale entry under a new revision`,
      );
    }
  });

  it("fails closed after a confirmed descriptor when later descriptor revalidation fails or is malformed", async () => {
    const failureModes = [
      "http-503",
      "http-500",
      "network-error",
      "malformed-html-200",
      "non-object-json",
      "missing-schema-field",
      "missing-data-revisions",
      "empty-data-revisions",
      "missing-popularity-revision",
      "blank-revision",
      "non-string-revision",
      "null-revision",
      "unknown-revision-key",
    ] as const;
    for (const failureMode of failureModes) {
      const oldPayload = makeZstdPayload(0x31, 0x32, 0x33);
      const newPayload = makeZstdPayload(0x41, 0x42, 0x43);
      const { catalog, files, swSource } = makeCatalog({
        dataZst: makeZstdPayload(0x51, 0x52, 0x53),
      });
      const descriptor = buildPwaReleaseDescriptor(catalog, {
        indexSnapshotVersion: PWA_INDEX_SNAPSHOT_VERSION,
      });
      let descriptorHealthy = true;
      let descriptorCalls = 0;
      const dataFetches: string[] = [];
      const harness = createSwHarness(swSource, shellHtmlOf(files), {
        fetchOverride: (url) => {
          const pathname = new URL(url).pathname;
          if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
            descriptorCalls += 1;
            if (descriptorHealthy) {
              return descriptorResponse(catalog);
            }
            if (failureMode === "http-503") {
              return new Response("unavailable", { status: 503 });
            }
            if (failureMode === "http-500") {
              return new Response("error", { status: 500 });
            }
            if (failureMode === "network-error") {
              throw new Error("Descriptor network offline");
            }
            if (failureMode === "malformed-html-200") {
              return new Response("<!doctype html><html><body>proxy</body></html>", {
                status: 200,
                headers: { "Content-Type": "text/html; charset=utf-8" },
              });
            }
            if (failureMode === "non-object-json") {
              return new Response(JSON.stringify(["not", "an", "object"]), {
                status: 200,
                headers: { "Content-Type": "application/json" },
              });
            }
            if (failureMode === "missing-schema-field") {
              const { indexSnapshotVersion: _omit, ...missingField } = descriptor;
              return new Response(JSON.stringify(missingField), {
                status: 200,
                headers: { "Content-Type": "application/json" },
              });
            }
            if (failureMode === "missing-data-revisions") {
              const { dataRevisions: _omitRevisions, ...missingRevisions } =
                descriptor;
              return new Response(JSON.stringify(missingRevisions), {
                status: 200,
                headers: { "Content-Type": "application/json" },
              });
            }
            let malformedRevisions: Record<string, unknown> = {
              ...descriptor.dataRevisions,
            };
            if (failureMode === "empty-data-revisions") {
              malformedRevisions = {};
            } else if (failureMode === "missing-popularity-revision") {
              delete malformedRevisions[PWA_DATA_POPULARITY_URL];
            } else if (failureMode === "blank-revision") {
              malformedRevisions[PWA_DATA_INDEX_ZST_URL] = "";
            } else if (failureMode === "non-string-revision") {
              malformedRevisions[PWA_DATA_POPULARITY_URL] = 42;
            } else if (failureMode === "null-revision") {
              malformedRevisions[PWA_DATA_POPULARITY_URL] = null;
            } else {
              malformedRevisions["/data/unknown.bin"] = "extra-revision";
            }
            return new Response(
              JSON.stringify({ ...descriptor, dataRevisions: malformedRevisions }),
              {
                status: 200,
                headers: { "Content-Type": "application/json" },
              },
            );
          }
          if (pathname === PWA_DATA_INDEX_ZST_URL) {
            dataFetches.push(pathname);
            return new Response(newPayload, { status: 200 });
          }
          return undefined;
        },
      });
      const staleKey = `${ORIGIN}${PWA_DATA_INDEX_ZST_URL}?__ygo_data_rev=old-revision&__ygo_data_schema=${PWA_DATA_SCHEMA_VERSION}`;
      await harness.seedCache("ygo-data-v1", {
        [staleKey]: new Response(oldPayload, {
          status: 200,
          headers: {
            "Content-Type": "application/octet-stream",
            "X-Ygo-Data-Url": PWA_DATA_INDEX_ZST_URL,
            "X-Ygo-Data-Revision": "old-revision",
            "X-Ygo-Data-Release-Id": "previous-release",
            "X-Ygo-Data-Schema": String(PWA_DATA_SCHEMA_VERSION),
            "X-Ygo-Index-Snapshot-Version": String(PWA_INDEX_SNAPSHOT_VERSION),
            "X-Ygo-Data-Fetched-At": "1000",
            "X-Ygo-Data-Source": "cache",
          },
        }),
      });

      const initial = await harness.dispatchMessage({
        type: SW_MESSAGE_TYPES.REVALIDATE_DATA,
        force: true,
        dataSchemaVersion: PWA_DATA_SCHEMA_VERSION,
        indexSnapshotVersion: PWA_INDEX_SNAPSHOT_VERSION,
      });
      await initial.waitUntil;
      const initialReply = initial.portMessages[0] as {
        compatible: boolean;
        fetched: boolean;
      };
      assert.equal(initialReply.compatible, true, `${failureMode}: initial descriptor must confirm`);
      assert.equal(initialReply.fetched, true);
      const callsAfterInitial = descriptorCalls;

      descriptorHealthy = false;
      const failed = await harness.dispatchMessage({
        type: SW_MESSAGE_TYPES.REVALIDATE_DATA,
        force: true,
        dataSchemaVersion: PWA_DATA_SCHEMA_VERSION,
        indexSnapshotVersion: PWA_INDEX_SNAPSHOT_VERSION,
      });
      await failed.waitUntil;
      const failedReply = failed.portMessages[0] as {
        compatible: boolean;
        fetched: boolean;
      };
      assert.equal(
        failedReply.compatible,
        false,
        `${failureMode}: failed descriptor must be reported incompatible/unconfirmed`,
      );
      assert.equal(descriptorCalls, callsAfterInitial + 1);

      const stale = await harness.dispatchFetch({
        url: PWA_DATA_INDEX_ZST_URL,
        mode: "cors",
      });
      assert.ok(stale.response);
      assert.equal(stale.response.headers.get("x-ygo-data-source"), "stale");
      assert.deepEqual(
        Array.from(new Uint8Array(await stale.response.arrayBuffer())),
        Array.from(oldPayload),
      );
      await stale.waitUntil;
      assert.equal(
        dataFetches.length,
        0,
        `${failureMode}: unconfirmed descriptor must gate stale-fallback background writes`,
      );
      assert.equal(
        descriptorCalls,
        callsAfterInitial + 2,
        `${failureMode}: failed descriptor must not suppress the next non-force revalidation`,
      );
      const dataCache = harness.caches.get("ygo-data-v1");
      assert.ok(dataCache);
      let keys = await dataCache.keys();
      assert.equal(keys.length, 1, `${failureMode}: cache must not gain a poisoned entry`);
      assert.equal(
        new URL(String(keys[0])).searchParams.get("__ygo_data_rev"),
        "old-revision",
      );

      descriptorHealthy = true;
      const recovered = await harness.dispatchFetch({
        url: PWA_DATA_INDEX_ZST_URL,
        mode: "cors",
      });
      assert.ok(recovered.response);
      assert.equal(recovered.response.headers.get("x-ygo-data-source"), "stale");
      await recovered.response.arrayBuffer();
      await recovered.waitUntil;
      assert.equal(dataFetches.length, 1, `${failureMode}: valid descriptor must recover background fill`);
      keys = await dataCache.keys();
      assert.equal(keys.length, 1);
      assert.equal(
        new URL(String(keys[0])).searchParams.get("__ygo_data_rev"),
        catalogDataRevisions(catalog)[PWA_DATA_INDEX_ZST_URL],
      );
      const stored = await dataCache.match(keys[0]);
      assert.ok(stored);
      assert.deepEqual(
        Array.from(new Uint8Array(await stored.arrayBuffer())),
        Array.from(newPayload),
      );
    }
  });

  it("evicts and refetches poisoned static cache entries while valid cached static assets still serve offline", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const fontPath = "/fonts/spectral-latin-400-normal.woff2";
    const s10Path = "/s10/arrow-active-top.webp";
    const homePath = "/images/home/sky-striker-raye/effect-breakdown.webp";
    const freshFont = makeWoff2Bytes(1, 2, 3);
    const s10Bytes = makeWebpBytes(4, 5, 6);
    let online = true;
    const staticFetches: string[] = [];
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === fontPath) {
          if (!online) throw new Error("Network offline");
          staticFetches.push(pathname);
          return new Response(freshFont, {
            status: 200,
            headers: { "Content-Type": "font/woff2" },
          });
        }
        if (pathname === s10Path) {
          if (!online) throw new Error("Network offline");
          staticFetches.push(pathname);
          return new Response(s10Bytes, {
            status: 200,
            headers: { "Content-Type": "image/webp" },
          });
        }
        return undefined;
      },
    });
    const revisionOf = (url: string) =>
      catalog.entries.find((entry) => entry.url === url)?.revision ?? "";
    const fontKey = `${ORIGIN}${fontPath}?__ygo_static_rev=${encodeURIComponent(
      revisionOf(fontPath),
    )}&__ygo_static_schema=${PWA_RELEASE_SCHEMA_VERSION}`;
    await harness.seedCache("ygo-static-assets-v1", {
      [fontKey]: new Response(
        "<!doctype html><html><body>SPA fallback</body></html>",
        {
          status: 200,
          headers: { "Content-Type": "text/html; charset=utf-8" },
        },
      ),
    });

    const healed = await harness.dispatchFetch({
      url: fontPath,
      mode: "no-cors",
    });
    assert.ok(healed.response);
    assert.equal(healed.response.status, 200);
    assert.equal(
      healed.response.headers.get("content-type"),
      "font/woff2",
      "poisoned HTML cache entry must be evicted and replaced by the network asset",
    );
    assert.deepEqual(
      Array.from(new Uint8Array(await healed.response.arrayBuffer())),
      Array.from(freshFont),
    );
    await healed.waitUntil;
    assert.deepEqual(staticFetches, [fontPath]);

    const s10 = await harness.dispatchFetch({ url: s10Path, mode: "no-cors" });
    assert.ok(s10.response);
    assert.equal(s10.response.status, 200);
    await s10.response.arrayBuffer();
    await s10.waitUntil;
    assert.deepEqual(staticFetches, [fontPath, s10Path]);

    online = false;
    for (const assetPath of [fontPath, s10Path]) {
      const offline = await harness.dispatchFetch({
        url: assetPath,
        mode: "no-cors",
      });
      assert.ok(offline.response);
      assert.equal(
        offline.response.status,
        200,
        `${assetPath} must still serve from a valid cache while offline`,
      );
      await offline.response.arrayBuffer();
      await offline.waitUntil;
    }
    assert.deepEqual(
      staticFetches,
      [fontPath, s10Path],
      "valid cached static assets must not refetch offline",
    );

    const pollutedHomeKey = `${ORIGIN}${homePath}?__ygo_static_rev=${encodeURIComponent(
      revisionOf(homePath),
    )}&__ygo_static_schema=${PWA_RELEASE_SCHEMA_VERSION}`;
    await harness.seedCache("ygo-static-assets-v1", {
      [pollutedHomeKey]: new Response(
        "<!doctype html><html><body>SPA fallback</body></html>",
        {
          status: 200,
          headers: { "Content-Type": "text/html; charset=utf-8" },
        },
      ),
    });
    await harness.dispatchActivate();
    const staticCache = harness.caches.get("ygo-static-assets-v1");
    assert.ok(staticCache);
    assert.equal(
      (await staticCache.keys()).includes(pollutedHomeKey),
      false,
      "activation pruning must evict polluted static HTML entries",
    );
    assert.equal(
      (await staticCache.keys()).includes(fontKey),
      true,
      "activation pruning must retain valid static entries",
    );
  });

  it("caches only requested static assets on-demand and invalidates fonts/static caches by catalog revision", async () => {
    const sharedCaches = new MemoryCaches();
    const fontA = makeWoff2Bytes(1, 1, 1);
    const fontB = makeWoff2Bytes(2, 2, 2);
    const s10Bytes = makeWebpBytes(4, 5, 6);
    const bootcampBytes = new TextEncoder().encode("<svg></svg>");
    const homeBytes = makeWebpBytes(7, 8, 9);
    const catalogA = makeCatalog({ font: fontA, s10: s10Bytes });
    const catalogB = makeCatalog({ font: fontB, s10: s10Bytes });
    const staticFetchesA: string[] = [];
    const harnessA = createSwHarness(
      catalogA.swSource,
      shellHtmlOf(catalogA.files),
      {
        caches: sharedCaches,
        fetchOverride: (url) => {
          const pathname = new URL(url).pathname;
          if (pathname === "/fonts/spectral-latin-400-normal.woff2") {
            staticFetchesA.push(pathname);
            return new Response(fontA, {
              status: 200,
              headers: { "Content-Type": "font/woff2" },
            });
          }
          if (pathname === "/s10/arrow-active-top.webp") {
            staticFetchesA.push(pathname);
            return new Response(s10Bytes, {
              status: 200,
              headers: { "Content-Type": "image/webp" },
            });
          }
          if (pathname === "/bootcamp/battle-combat-replay.svg") {
            staticFetchesA.push(pathname);
            return new Response(bootcampBytes, {
              status: 200,
              headers: { "Content-Type": "image/svg+xml" },
            });
          }
          if (pathname === "/images/home/dragoon/effect-breakdown.webp") {
            staticFetchesA.push(pathname);
            return new Response(homeBytes, {
              status: 200,
              headers: { "Content-Type": "image/webp" },
            });
          }
          if (pathname.startsWith("/images/home/missing-theme/")) {
            return new Response("Not Found", { status: 404 });
          }
          return undefined;
        },
      },
    );

    for (const assetPath of [
      "/fonts/spectral-latin-400-normal.woff2",
      "/s10/arrow-active-top.webp",
      "/bootcamp/battle-combat-replay.svg",
      "/images/home/dragoon/effect-breakdown.webp",
    ]) {
      const first = await harnessA.dispatchFetch({
        url: assetPath,
        mode: "no-cors",
      });
      assert.ok(first.response);
      assert.equal(first.response.status, 200);
      await first.response.arrayBuffer();
      await first.waitUntil;
      const second = await harnessA.dispatchFetch({
        url: assetPath,
        mode: "no-cors",
      });
      assert.ok(second.response);
      assert.equal(second.response.status, 200);
      await second.response.arrayBuffer();
      await second.waitUntil;
    }
    assert.equal(staticFetchesA.length, 4);

    const missing = await harnessA.dispatchFetch({
      url: "/images/home/missing-theme/effect-breakdown.webp",
      mode: "no-cors",
    });
    assert.ok(missing.response);
    assert.equal(missing.response.status, 404);
    await missing.waitUntil;

    const staticCache = sharedCaches.get("ygo-static-assets-v1");
    assert.ok(staticCache);
    const cachedPaths = (await staticCache.keys()).map(
      (url) => new URL(String(url)).pathname,
    );
    assert.deepEqual(
      [...cachedPaths].sort(),
      [
        "/bootcamp/battle-combat-replay.svg",
        "/fonts/spectral-latin-400-normal.woff2",
        "/images/home/dragoon/effect-breakdown.webp",
        "/s10/arrow-active-top.webp",
      ],
    );
    assert.equal(
      cachedPaths.includes("/images/home/sky-striker-raye/effect-breakdown.webp"),
      false,
      "only the selected Home theme's requested assets may be cached",
    );

    const staticFetchesB: string[] = [];
    const harnessB = createSwHarness(
      catalogB.swSource,
      shellHtmlOf(catalogB.files),
      {
        caches: sharedCaches,
        fetchOverride: (url) => {
          const pathname = new URL(url).pathname;
          staticFetchesB.push(pathname);
          if (pathname === "/fonts/spectral-latin-400-normal.woff2") {
            return new Response(fontB, {
              status: 200,
              headers: { "Content-Type": "font/woff2" },
            });
          }
          return new Response(makeWebpBytes(99), {
            status: 200,
            headers: { "Content-Type": "image/webp" },
          });
        },
      },
    );
    const changedFont = await harnessB.dispatchFetch({
      url: "/fonts/spectral-latin-400-normal.woff2",
      mode: "no-cors",
    });
    assert.ok(changedFont.response);
    assert.deepEqual(
      Array.from(new Uint8Array(await changedFont.response.arrayBuffer())),
      Array.from(fontB),
    );
    await changedFont.waitUntil;
    assert.deepEqual(staticFetchesB, ["/fonts/spectral-latin-400-normal.woff2"]);
    const fontKeys = (await staticCache.keys()).filter(
      (url) =>
        new URL(String(url)).pathname ===
        "/fonts/spectral-latin-400-normal.woff2",
    );
    assert.equal(fontKeys.length, 1);
    assert.equal(
      new URL(String(fontKeys[0])).searchParams.get("__ygo_static_rev"),
      catalogB.catalog.entries.find(
        (entry) => entry.url === "/fonts/spectral-latin-400-normal.woff2",
      )?.revision,
    );

    for (const unchangedPath of [
      "/s10/arrow-active-top.webp",
      "/images/home/dragoon/effect-breakdown.webp",
    ]) {
      const unchanged = await harnessB.dispatchFetch({
        url: unchangedPath,
        mode: "no-cors",
      });
      assert.ok(unchanged.response);
      assert.equal(unchanged.response.status, 200);
      await unchanged.response.arrayBuffer();
      await unchanged.waitUntil;
    }
    assert.deepEqual(staticFetchesB, ["/fonts/spectral-latin-400-normal.woff2"]);
  });

  it("rejects typeless, octet-stream HTML, HTML-with-kind-MIME, and wrong-magic static payloads for every static kind without caching", async () => {
    const { files, swSource } = makeCatalog();
    const assets = [
      { path: "/fonts/spectral-latin-400-normal.woff2", mime: "font/woff2" },
      { path: "/s10/arrow-active-top.webp", mime: "image/webp" },
      { path: "/bootcamp/battle-combat-replay.svg", mime: "image/svg+xml" },
      {
        path: "/images/home/sky-striker-raye/effect-breakdown.webp",
        mime: "image/webp",
      },
      { path: "/logo.svg", mime: "image/svg+xml" },
      { path: "/site.webmanifest", mime: "application/manifest+json" },
    ];
    const modes = [
      "typeless-html",
      "octet-stream-html",
      "kind-mime-html",
      "kind-mime-wrong-magic",
    ] as const;
    for (const mode of modes) {
      const poisonBody =
        mode === "kind-mime-wrong-magic"
          ? "not-a-font-or-image-payload"
          : "<!doctype html><html><body>SPA fallback</body></html>";
      const harness = createSwHarness(swSource, shellHtmlOf(files), {
        fetchOverride: (url) => {
          const pathname = new URL(url).pathname;
          const asset = assets.find((candidate) => candidate.path === pathname);
          if (!asset) return undefined;
          if (mode === "typeless-html") {
            return new Response(poisonBody, { status: 200 });
          }
          if (mode === "octet-stream-html") {
            return new Response(poisonBody, {
              status: 200,
              headers: { "Content-Type": "application/octet-stream" },
            });
          }
          return new Response(poisonBody, {
            status: 200,
            headers: { "Content-Type": asset.mime },
          });
        },
      });
      for (const asset of assets) {
        const result = await harness.dispatchFetch({
          url: asset.path,
          mode: "no-cors",
        });
        assert.ok(result.response);
        assert.equal(
          result.response.status,
          0,
          `${mode} ${asset.path}: invalid network response must use network-error semantics`,
        );
        assert.equal(result.response.type, "error");
        await result.waitUntil;
      }
      const staticCache = harness.caches.get("ygo-static-assets-v1");
      assert.equal(
        staticCache ? (await staticCache.keys()).length : 0,
        0,
        `${mode} must never cache invalid static payloads`,
      );
    }
  });

  it("heals cached octet-stream HTML poison for all static kinds and serves valid cached signatures offline", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const assets = [
      {
        path: "/fonts/spectral-latin-400-normal.woff2",
        mime: "font/woff2",
        bytes: makeWoff2Bytes(1, 2, 3),
      },
      {
        path: "/s10/arrow-active-top.webp",
        mime: "image/webp",
        bytes: makeWebpBytes(4, 5, 6),
      },
      {
        path: "/bootcamp/battle-combat-replay.svg",
        mime: "image/svg+xml",
        bytes: new Uint8Array(utf8("<svg></svg>")),
      },
      {
        path: "/images/home/sky-striker-raye/effect-breakdown.webp",
        mime: "image/webp",
        bytes: makeWebpBytes(9, 8, 7),
      },
      {
        path: "/logo.svg",
        mime: "image/svg+xml",
        bytes: new Uint8Array(
          utf8(
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"></svg>',
          ),
        ),
      },
      {
        path: "/site.webmanifest",
        mime: "application/manifest+json",
        bytes: new Uint8Array(utf8('{"start_url":"/","scope":"/"}')),
      },
    ];
    let online = true;
    const fetches: string[] = [];
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        const asset = assets.find((candidate) => candidate.path === pathname);
        if (!asset) return undefined;
        if (!online) throw new Error("Network offline");
        fetches.push(pathname);
        return new Response(asset.bytes, {
          status: 200,
          headers: { "Content-Type": asset.mime },
        });
      },
    });
    const keyFor = (assetPath: string) => {
      const revision =
        catalog.entries.find((entry) => entry.url === assetPath)?.revision ?? "";
      return `${ORIGIN}${assetPath}?__ygo_static_rev=${encodeURIComponent(
        revision,
      )}&__ygo_static_schema=${PWA_RELEASE_SCHEMA_VERSION}`;
    };
    const poisonEntries: Record<string, Response> = {};
    for (const asset of assets) {
      poisonEntries[keyFor(asset.path)] = new Response(
        "<!doctype html><html><body>poison</body></html>",
        {
          status: 200,
          headers: { "Content-Type": "application/octet-stream" },
        },
      );
    }
    await harness.seedCache("ygo-static-assets-v1", poisonEntries);

    for (const asset of assets) {
      const healed = await harness.dispatchFetch({
        url: asset.path,
        mode: "no-cors",
      });
      assert.ok(healed.response);
      assert.equal(healed.response.status, 200);
      assert.equal(healed.response.headers.get("content-type"), asset.mime);
      assert.deepEqual(
        Array.from(new Uint8Array(await healed.response.arrayBuffer())),
        Array.from(asset.bytes),
      );
      await healed.waitUntil;
    }
    assert.equal(fetches.length, assets.length);
    const staticCache = harness.caches.get("ygo-static-assets-v1");
    assert.ok(staticCache);
    const keys = await staticCache.keys();
    assert.equal(keys.length, assets.length);
    for (const key of keys) {
      const cached = await staticCache.match(key);
      assert.ok(cached);
      assert.notEqual(
        cached.headers.get("content-type"),
        "application/octet-stream",
        "poisoned octet-stream cache entries must be replaced after healing",
      );
    }

    online = false;
    for (const asset of assets) {
      const offline = await harness.dispatchFetch({
        url: asset.path,
        mode: "no-cors",
      });
      assert.ok(offline.response);
      assert.equal(offline.response.status, 200);
      assert.equal(offline.response.headers.get("content-type"), asset.mime);
      assert.deepEqual(
        Array.from(new Uint8Array(await offline.response.arrayBuffer())),
        Array.from(asset.bytes),
      );
      await offline.waitUntil;
    }
    assert.equal(
      fetches.length,
      assets.length,
      "valid cached static signatures must serve offline without refetching",
    );
  });

  it("activation prune evicts typeless and octet-stream HTML static poison across all static kinds", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const assets = [
      {
        path: "/fonts/spectral-latin-400-normal.woff2",
        mime: "font/woff2",
        bytes: makeWoff2Bytes(1, 2, 3),
      },
      {
        path: "/s10/arrow-active-top.webp",
        mime: "image/webp",
        bytes: makeWebpBytes(4, 5, 6),
      },
      {
        path: "/bootcamp/battle-combat-replay.svg",
        mime: "image/svg+xml",
        bytes: new Uint8Array(utf8("<svg></svg>")),
      },
      {
        path: "/images/home/sky-striker-raye/effect-breakdown.webp",
        mime: "image/webp",
        bytes: makeWebpBytes(9, 8, 7),
      },
      {
        path: "/logo.svg",
        mime: "image/svg+xml",
        bytes: new Uint8Array(
          utf8(
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"></svg>',
          ),
        ),
      },
      {
        path: "/site.webmanifest",
        mime: "application/manifest+json",
        bytes: new Uint8Array(utf8('{"start_url":"/","scope":"/"}')),
      },
    ];
    const keyFor = (assetPath: string) => {
      const revision =
        catalog.entries.find((entry) => entry.url === assetPath)?.revision ?? "";
      return `${ORIGIN}${assetPath}?__ygo_static_rev=${encodeURIComponent(
        revision,
      )}&__ygo_static_schema=${PWA_RELEASE_SCHEMA_VERSION}`;
    };

    const poisonHarness = createSwHarness(swSource, shellHtmlOf(files));
    const poisonEntries: Record<string, Response> = {};
    assets.forEach((asset, index) => {
      poisonEntries[keyFor(asset.path)] = new Response(
        "<!doctype html><html><body>poison</body></html>",
        {
          status: 200,
          headers:
            index % 2 === 0
              ? { "Content-Type": "application/octet-stream" }
              : {},
        },
      );
    });
    await poisonHarness.seedCache("ygo-static-assets-v1", poisonEntries);
    await poisonHarness.dispatchActivate();
    const poisonCache = poisonHarness.caches.get("ygo-static-assets-v1");
    assert.equal(
      poisonCache ? (await poisonCache.keys()).length : 0,
      0,
      "activate prune must evict typeless and octet-stream HTML static poison",
    );

    const validHarness = createSwHarness(swSource, shellHtmlOf(files));
    const validEntries: Record<string, Response> = {};
    for (const asset of assets) {
      validEntries[keyFor(asset.path)] = new Response(asset.bytes, {
        status: 200,
        headers: { "Content-Type": asset.mime },
      });
    }
    await validHarness.seedCache("ygo-static-assets-v1", validEntries);
    await validHarness.dispatchActivate();
    const validCache = validHarness.caches.get("ygo-static-assets-v1");
    assert.ok(validCache);
    const remaining = await validCache.keys();
    assert.equal(remaining.length, assets.length);
    for (const asset of assets) {
      assert.equal(
        remaining.includes(keyFor(asset.path)),
        true,
        `activate prune must retain valid ${asset.path}`,
      );
    }
  });

  it("precaches actual brand-logo, icon, and manifest repo assets with validation and serves them offline", async () => {
    const repoShellAssets = [
      { url: "/logo.svg", mime: "image/svg+xml" },
      { url: "/favicon.svg", mime: "image/svg+xml" },
      { url: "/favicon.ico", mime: "image/x-icon" },
      { url: "/favicon-16x16.png", mime: "image/png" },
      { url: "/favicon-32x32.png", mime: "image/png" },
      { url: "/apple-touch-icon.png", mime: "image/png" },
      { url: "/icon-192.png", mime: "image/png" },
      { url: "/icon-512.png", mime: "image/png" },
      { url: "/site.webmanifest", mime: "application/manifest+json" },
    ];
    const readRepoAsset = (url: string): Uint8Array<ArrayBuffer> =>
      toArrayBufferBytes(
        new Uint8Array(
          fs.readFileSync(
            fileURLToPath(new URL(`../public${url}`, import.meta.url)),
          ),
        ),
      );
    const files: PwaSourceFile[] = [
      {
        url: "/index.html",
        bytes: utf8(
          "<!doctype html><html><head></head><body>shell</body></html>",
        ),
      },
      ...repoShellAssets.map((asset) => ({
        url: asset.url,
        bytes: readRepoAsset(asset.url),
      })),
    ];
    const artifacts = buildPwaReleaseArtifacts(files);
    const swSource = renderServiceWorker(SW_TEMPLATE, artifacts.catalog, {
      indexSnapshotVersion: PWA_INDEX_SNAPSHOT_VERSION,
    });
    let online = true;
    const assetFetches: string[] = [];
    const harness = createSwHarness(swSource, shellHtmlOf(artifacts.files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        const asset = repoShellAssets.find(
          (candidate) => candidate.url === pathname,
        );
        if (!asset) return undefined;
        if (!online) throw new Error("Network offline");
        assetFetches.push(pathname);
        return new Response(readRepoAsset(pathname), {
          status: 200,
          headers: { "Content-Type": asset.mime },
        });
      },
    });

    await harness.dispatchInstall();
    assert.equal(assetFetches.length, repoShellAssets.length);
    const staticCache = harness.caches.get("ygo-static-assets-v1");
    assert.ok(staticCache);
    assert.equal((await staticCache.keys()).length, repoShellAssets.length);

    online = false;
    for (const asset of repoShellAssets) {
      const result = await harness.dispatchFetch({
        url: asset.url,
        mode: "no-cors",
      });
      assert.ok(result.response, `${asset.url} must be served by SW offline`);
      assert.equal(result.response.status, 200);
      assert.equal(result.response.headers.get("content-type"), asset.mime);
      assert.deepEqual(
        Buffer.from(new Uint8Array(await result.response.arrayBuffer())),
        Buffer.from(readRepoAsset(asset.url)),
      );
      await result.waitUntil;
    }
    assert.equal(
      assetFetches.length,
      repoShellAssets.length,
      "validated precached brand icons/manifest must not refetch offline",
    );
  });

  it("caches actual repo font, s10, bootcamp, and home-theme formats on demand and serves them offline", async () => {
    const repoStaticAssets = [
      {
        url: "/fonts/spectral-latin-400-normal.woff2",
        mime: "font/woff2",
      },
      { url: "/fonts/OFL-Spectral.txt", mime: "text/plain; charset=utf-8" },
      { url: "/s10/star-level.webp", mime: "image/webp" },
      { url: "/s10/orb-earth.svg", mime: "image/svg+xml" },
      { url: "/bootcamp/chain-blocking.svg", mime: "image/svg+xml" },
      {
        url: "/images/home/dragoon/effect-breakdown.webp",
        mime: "image/webp",
      },
      {
        url: "/images/home/dragoon/effect-breakdown.avif",
        mime: "image/avif",
      },
    ];
    const unselectedThemePath =
      "/images/home/mirrorjade/effect-breakdown.webp";
    const readRepoAsset = (url: string): Uint8Array<ArrayBuffer> =>
      toArrayBufferBytes(
        new Uint8Array(
          fs.readFileSync(
            fileURLToPath(new URL(`../public${url}`, import.meta.url)),
          ),
        ),
      );
    const files: PwaSourceFile[] = [
      {
        url: "/index.html",
        bytes: utf8(
          "<!doctype html><html><head></head><body>shell</body></html>",
        ),
      },
      ...repoStaticAssets.map((asset) => ({
        url: asset.url,
        bytes: readRepoAsset(asset.url),
      })),
      {
        url: unselectedThemePath,
        bytes: makeWebpBytes(0x7a),
      },
    ];
    const artifacts = buildPwaReleaseArtifacts(files);
    const swSource = renderServiceWorker(SW_TEMPLATE, artifacts.catalog, {
      indexSnapshotVersion: PWA_INDEX_SNAPSHOT_VERSION,
    });
    let online = true;
    const staticFetches: string[] = [];
    const harness = createSwHarness(swSource, shellHtmlOf(artifacts.files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        const asset = repoStaticAssets.find(
          (candidate) => candidate.url === pathname,
        );
        if (!asset) return undefined;
        if (!online) throw new Error("Network offline");
        staticFetches.push(pathname);
        return new Response(readRepoAsset(pathname), {
          status: 200,
          headers: { "Content-Type": asset.mime },
        });
      },
    });

    for (const asset of repoStaticAssets) {
      const first = await harness.dispatchFetch({
        url: asset.url,
        mode: "no-cors",
      });
      assert.ok(first.response, `${asset.url} must be handled by SW`);
      assert.equal(first.response.status, 200);
      assert.deepEqual(
        Buffer.from(new Uint8Array(await first.response.arrayBuffer())),
        Buffer.from(readRepoAsset(asset.url)),
      );
      await first.waitUntil;
    }
    assert.deepEqual(
      staticFetches,
      repoStaticAssets.map((asset) => asset.url),
    );
    const staticCache = harness.caches.get("ygo-static-assets-v1");
    assert.ok(staticCache);
    const cachedPathnames = (await staticCache.keys())
      .map((url) => new URL(String(url)).pathname)
      .sort();
    assert.deepEqual(
      cachedPathnames,
      repoStaticAssets.map((asset) => asset.url).sort(),
    );
    assert.equal(
      cachedPathnames.includes(unselectedThemePath),
      false,
      "unselected home themes must stay out of the cache",
    );

    online = false;
    for (const asset of repoStaticAssets) {
      const offline = await harness.dispatchFetch({
        url: asset.url,
        mode: "no-cors",
      });
      assert.ok(offline.response, `${asset.url} must serve offline`);
      assert.equal(offline.response.status, 200);
      assert.deepEqual(
        Buffer.from(new Uint8Array(await offline.response.arrayBuffer())),
        Buffer.from(readRepoAsset(asset.url)),
      );
      await offline.waitUntil;
    }
    assert.equal(staticFetches.length, repoStaticAssets.length);
  });

  it("rejects text/plain proxy bodies for binary fonts while keeping /fonts/*.txt licenses cacheable", async () => {
    const fontPath = "/fonts/spectral-latin-400-normal.woff2";
    const licensePath = "/fonts/OFL-Test.txt";
    const validFont = makeWoff2Bytes(1, 2, 3);
    const licenseBytes = toArrayBufferBytes(
      utf8("Spectral font license text\n"),
    );
    const files: PwaSourceFile[] = [
      ...makeSourceFiles(),
      { url: licensePath, bytes: licenseBytes },
    ];
    const artifacts = buildPwaReleaseArtifacts(files);
    const swSource = renderServiceWorker(SW_TEMPLATE, artifacts.catalog, {
      indexSnapshotVersion: PWA_INDEX_SNAPSHOT_VERSION,
    });
    let upstream: "proxy" | "valid" = "proxy";
    const fontFetches: string[] = [];
    const harness = createSwHarness(swSource, shellHtmlOf(artifacts.files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === fontPath) {
          fontFetches.push(pathname);
          if (upstream === "proxy") {
            return new Response("upstream proxy error: not a font", {
              status: 200,
              headers: { "Content-Type": "text/plain; charset=utf-8" },
            });
          }
          return new Response(validFont, {
            status: 200,
            headers: { "Content-Type": "font/woff2" },
          });
        }
        if (pathname === licensePath) {
          return new Response(licenseBytes, {
            status: 200,
            headers: { "Content-Type": "text/plain; charset=utf-8" },
          });
        }
        return undefined;
      },
    });

    const proxy = await harness.dispatchFetch({ url: fontPath, mode: "no-cors" });
    assert.ok(proxy.response);
    await proxy.response.arrayBuffer();
    await proxy.waitUntil;
    const staticCache = harness.caches.get("ygo-static-assets-v1");
    assert.equal(
      staticCache ? (await staticCache.keys()).length : 0,
      0,
      "text/plain proxy payload must never be cached for a binary font asset",
    );

    const license = await harness.dispatchFetch({
      url: licensePath,
      mode: "no-cors",
    });
    assert.ok(license.response);
    assert.equal(license.response.status, 200);
    assert.deepEqual(
      Buffer.from(new Uint8Array(await license.response.arrayBuffer())),
      Buffer.from(licenseBytes),
    );
    await license.waitUntil;
    const cachedAfterLicense = await staticCache?.keys();
    assert.equal(
      cachedAfterLicense?.some(
        (key) => new URL(String(key)).pathname === licensePath,
      ),
      true,
      "/fonts/*.txt license text must remain cacheable",
    );

    const revision =
      artifacts.catalog.entries.find((entry) => entry.url === fontPath)?.revision ?? "";
    const fontKey = `${ORIGIN}${fontPath}?__ygo_static_rev=${encodeURIComponent(
      revision,
    )}&__ygo_static_schema=${PWA_RELEASE_SCHEMA_VERSION}`;
    await harness.seedCache("ygo-static-assets-v1", {
      [fontKey]: new Response("upstream proxy error: not a font", {
        status: 200,
        headers: { "Content-Type": "text/plain; charset=utf-8" },
      }),
    });
    upstream = "valid";
    const healed = await harness.dispatchFetch({ url: fontPath, mode: "no-cors" });
    assert.ok(healed.response);
    assert.equal(healed.response.status, 200);
    assert.equal(healed.response.headers.get("content-type"), "font/woff2");
    assert.deepEqual(
      Array.from(new Uint8Array(await healed.response.arrayBuffer())),
      Array.from(validFont),
      "poisoned text/plain font cache entry must be evicted and replaced by the valid font",
    );
    await healed.waitUntil;
    assert.deepEqual(fontFetches, [fontPath, fontPath]);
    const healedCached = await staticCache?.match(fontKey);
    assert.ok(healedCached);
    assert.equal(healedCached.headers.get("content-type"), "font/woff2");
    assert.deepEqual(
      Array.from(new Uint8Array(await healedCached.arrayBuffer())),
      Array.from(validFont),
    );
  });

  it("serves the precached brand-logo offline and heals cached HTML poison", async () => {
    const { catalog, files, swSource } = makeCatalog();
    let online = true;
    const logoFetches: string[] = [];
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname !== "/logo.svg" && pathname !== "/site.webmanifest") {
          return undefined;
        }
        if (!online) throw new Error("Network offline");
        logoFetches.push(pathname);
        return defaultStaticNetworkResponse(pathname);
      },
    });
    await harness.dispatchInstall();
    assert.deepEqual(logoFetches.sort(), ["/logo.svg", "/site.webmanifest"]);

    online = false;
    for (const assetPath of ["/logo.svg", "/site.webmanifest"]) {
      const offline = await harness.dispatchFetch({
        url: assetPath,
        mode: "no-cors",
      });
      assert.ok(offline.response, `${assetPath} must be served offline`);
      assert.equal(offline.response.status, 200);
      await offline.response.arrayBuffer();
      await offline.waitUntil;
    }
    assert.equal(logoFetches.length, 2);

    const revision =
      catalog.entries.find((entry) => entry.url === "/logo.svg")?.revision ??
      "";
    const poisonKey = `${ORIGIN}/logo.svg?__ygo_static_rev=${encodeURIComponent(
      revision,
    )}&__ygo_static_schema=${PWA_RELEASE_SCHEMA_VERSION}`;
    await harness.seedCache("ygo-static-assets-v1", {
      [poisonKey]: new Response(
        "<!doctype html><html><body>SPA fallback</body></html>",
        {
          status: 200,
          headers: { "Content-Type": "image/svg+xml" },
        },
      ),
    });
    online = true;
    const healed = await harness.dispatchFetch({
      url: "/logo.svg",
      mode: "no-cors",
    });
    assert.ok(healed.response);
    assert.equal(healed.response.status, 200);
    assert.equal(
      healed.response.headers.get("content-type"),
      "image/svg+xml",
    );
    assert.ok((await healed.response.text()).includes("<svg"));
    await healed.waitUntil;
    assert.equal(
      logoFetches.filter((pathname) => pathname === "/logo.svg").length,
      2,
      "poisoned brand-logo cache entry must be evicted and refetched",
    );
  });

  it("keeps brand-logo markup and asset path wired to /logo.svg in HTML and WASM shell", () => {
    const html = fs.readFileSync(
      fileURLToPath(new URL("../index.html", import.meta.url)),
      "utf8",
    );
    assert.ok(html.includes('class="brand-logo"'));
    assert.ok(html.includes('src="/logo.svg"'));
    const appRs = fs.readFileSync(
      fileURLToPath(
        new URL("../../crates/ygo-psct-wasm/src/app.rs", import.meta.url),
      ),
      "utf8",
    );
    assert.ok(appRs.includes('class: "brand-logo"'));
    assert.ok(appRs.includes('src: "/logo.svg"'));
    const logoSvg = fs.readFileSync(
      fileURLToPath(new URL("../public/logo.svg", import.meta.url)),
      "utf8",
    );
    assert.ok(logoSvg.trimStart().startsWith("<svg"));
    assert.ok(logoSvg.includes("<title>YGO Card Compiler</title>"));
    assert.equal(classifyPwaAssetUrl("/logo.svg"), "shell-asset");
    assert.equal(isDefaultPrecacheAsset("shell-asset", "/logo.svg"), true);
  });

  it("coordinated stale/newer-descriptor fetch issues one transfer, keeps latest revision, and serves it on the next visit", async () => {
    const oldA = makeZstdPayload(11, 12, 13);
    const embeddedB = makeZstdPayload(21, 22, 23);
    const descriptorC = makeZstdPayload(31, 32, 33);
    const sharedCaches = new MemoryCaches();
    const catalogA = makeCatalog({ dataZst: oldA });
    const catalogB = makeCatalog({ dataZst: embeddedB });
    const catalogC = makeCatalog({ dataZst: descriptorC });
    const revisionA = catalogDataRevisions(catalogA.catalog)[PWA_DATA_INDEX_ZST_URL];
    const revisionC = catalogDataRevisions(catalogC.catalog)[PWA_DATA_INDEX_ZST_URL];
    assert.notEqual(revisionA, revisionC);

    const seededKey = `${ORIGIN}${PWA_DATA_INDEX_ZST_URL}?__ygo_data_rev=${encodeURIComponent(revisionA)}&__ygo_data_schema=${PWA_DATA_SCHEMA_VERSION}`;
    await (await sharedCaches.open("ygo-data-v1")).put(
      seededKey,
      new Response(oldA, {
        status: 200,
        headers: {
          "X-Ygo-Data-Url": PWA_DATA_INDEX_ZST_URL,
          "X-Ygo-Data-Revision": revisionA,
          "X-Ygo-Data-Release-Id": catalogA.releaseId,
          "X-Ygo-Data-Schema": String(PWA_DATA_SCHEMA_VERSION),
          "X-Ygo-Index-Snapshot-Version": String(PWA_INDEX_SNAPSHOT_VERSION),
          "X-Ygo-Data-Fetched-At": "1000",
          "X-Ygo-Data-Source": "cache",
        },
      }),
    );

    const dataFetches: string[] = [];
    const harness = createSwHarness(
      catalogB.swSource,
      shellHtmlOf(catalogB.files),
      {
        caches: sharedCaches,
        fetchOverride: (url) => {
          const pathname = new URL(url).pathname;
          if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
            return descriptorResponse(catalogC.catalog);
          }
          if (pathname === PWA_DATA_INDEX_ZST_URL) {
            dataFetches.push(pathname);
            return new Response(descriptorC, { status: 200 });
          }
          return undefined;
        },
      },
    );

    const first = await harness.dispatchFetch({
      url: PWA_DATA_INDEX_ZST_URL,
      mode: "cors",
    });
    assert.ok(first.response);
    assert.equal(first.response.headers.get("x-ygo-data-source"), "stale");
    assert.deepEqual(
      Array.from(new Uint8Array(await first.response.arrayBuffer())),
      Array.from(oldA),
    );
    await first.waitUntil;
    assert.deepEqual(
      dataFetches,
      [PWA_DATA_INDEX_ZST_URL],
      "single request must not download both the stale catalog revision and the descriptor revision",
    );

    const dataCache = sharedCaches.get("ygo-data-v1");
    assert.ok(dataCache);
    const zstKeys = (await dataCache.keys()).filter(
      (url) => new URL(String(url)).pathname === PWA_DATA_INDEX_ZST_URL,
    );
    assert.equal(zstKeys.length, 1);
    assert.equal(
      new URL(zstKeys[0]).searchParams.get("__ygo_data_rev"),
      revisionC,
    );

    const next = await harness.dispatchFetch({
      url: PWA_DATA_INDEX_ZST_URL,
      mode: "cors",
    });
    assert.ok(next.response);
    assert.equal(next.response.headers.get("x-ygo-data-source"), "cache");
    assert.equal(next.response.headers.get("x-ygo-data-revision"), revisionC);
    assert.deepEqual(
      Array.from(new Uint8Array(await next.response.arrayBuffer())),
      Array.from(descriptorC),
    );
    await next.waitUntil;
    assert.equal(dataFetches.length, 1);
  });

  it("resolves a newer descriptor revision before a cache-miss fetch and deduplicates concurrent logical-URL fetches", async () => {
    const embeddedB = makeZstdPayload(41, 42, 43);
    const descriptorC = makeZstdPayload(51, 52, 53);
    const catalogB = makeCatalog({ dataZst: embeddedB });
    const catalogC = makeCatalog({ dataZst: descriptorC });
    const revisionC = catalogDataRevisions(catalogC.catalog)[PWA_DATA_INDEX_ZST_URL];
    const dataFetches: string[] = [];
    const deferredFetch = { resolve: (_response: Response) => {} };
    const fetchGate = new Promise<Response>((resolve) => {
      deferredFetch.resolve = resolve;
    });
    const harness = createSwHarness(
      catalogB.swSource,
      shellHtmlOf(catalogB.files),
      {
        fetchOverride: (url) => {
          const pathname = new URL(url).pathname;
          if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
            return descriptorResponse(catalogC.catalog);
          }
          if (pathname === PWA_DATA_INDEX_ZST_URL) {
            dataFetches.push(pathname);
            return fetchGate;
          }
          return undefined;
        },
      },
    );

    const p1 = harness.dispatchFetch({
      url: PWA_DATA_INDEX_ZST_URL,
      mode: "cors",
    });
    const p2 = harness.dispatchFetch({
      url: PWA_DATA_INDEX_ZST_URL,
      mode: "cors",
    });
    for (let i = 0; i < 50 && dataFetches.length === 0; i += 1) {
      await new Promise((resolve) => setTimeout(resolve, 0));
    }
    assert.equal(dataFetches.length, 1);
    deferredFetch.resolve(new Response(descriptorC, { status: 200 }));
    const [first, second] = await Promise.all([p1, p2]);
    assert.ok(first.response);
    assert.ok(second.response);
    assert.deepEqual(
      Array.from(new Uint8Array(await first.response.arrayBuffer())),
      Array.from(descriptorC),
    );
    assert.deepEqual(
      Array.from(new Uint8Array(await second.response.arrayBuffer())),
      Array.from(descriptorC),
    );
    await Promise.all([first.waitUntil, second.waitUntil]);
    assert.deepEqual(dataFetches, [PWA_DATA_INDEX_ZST_URL]);
    const dataCache = harness.caches.get("ygo-data-v1");
    assert.ok(dataCache);
    const zstKeys = (await dataCache.keys()).filter(
      (url) => new URL(String(url)).pathname === PWA_DATA_INDEX_ZST_URL,
    );
    assert.equal(zstKeys.length, 1);
    assert.equal(
      new URL(zstKeys[0]).searchParams.get("__ygo_data_rev"),
      revisionC,
    );
  });

  it("serializes same-URL writes and rejects an older in-flight revision after descriptor advances", async () => {
    const oldA = makeZstdPayload(61, 62, 63);
    const embeddedB = makeZstdPayload(71, 72, 73);
    const newerC = makeZstdPayload(81, 82, 83);
    const sharedCaches = new MemoryCaches();
    const catalogA = makeCatalog({ dataZst: oldA });
    const catalogB = makeCatalog({ dataZst: embeddedB });
    const catalogC = makeCatalog({ dataZst: newerC });
    const revisionA = catalogDataRevisions(catalogA.catalog)[PWA_DATA_INDEX_ZST_URL];
    const revisionB = catalogDataRevisions(catalogB.catalog)[PWA_DATA_INDEX_ZST_URL];
    const revisionC = catalogDataRevisions(catalogC.catalog)[PWA_DATA_INDEX_ZST_URL];
    assert.notEqual(revisionA, revisionB);
    assert.notEqual(revisionB, revisionC);

    const seededKey = `${ORIGIN}${PWA_DATA_INDEX_ZST_URL}?__ygo_data_rev=${encodeURIComponent(revisionA)}&__ygo_data_schema=${PWA_DATA_SCHEMA_VERSION}`;
    await (await sharedCaches.open("ygo-data-v1")).put(
      seededKey,
      new Response(oldA, {
        status: 200,
        headers: {
          "X-Ygo-Data-Url": PWA_DATA_INDEX_ZST_URL,
          "X-Ygo-Data-Revision": revisionA,
          "X-Ygo-Data-Release-Id": catalogA.releaseId,
          "X-Ygo-Data-Schema": String(PWA_DATA_SCHEMA_VERSION),
          "X-Ygo-Index-Snapshot-Version": String(PWA_INDEX_SNAPSHOT_VERSION),
          "X-Ygo-Data-Fetched-At": "1000",
          "X-Ygo-Data-Source": "cache",
        },
      }),
    );

    let descriptorCalls = 0;
    const dataFetches: string[] = [];
    const deferredFirstFetch = { resolve: (_response: Response) => {} };
    const firstFetchGate = new Promise<Response>((resolve) => {
      deferredFirstFetch.resolve = resolve;
    });
    const harness = createSwHarness(
      catalogB.swSource,
      shellHtmlOf(catalogB.files),
      {
        caches: sharedCaches,
        fetchOverride: (url) => {
          const pathname = new URL(url).pathname;
          if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
            descriptorCalls += 1;
            return descriptorResponse(
              descriptorCalls === 1 ? catalogB.catalog : catalogC.catalog,
            );
          }
          if (pathname === PWA_DATA_INDEX_ZST_URL) {
            dataFetches.push(pathname);
            if (dataFetches.length === 1) return firstFetchGate;
            return new Response(newerC, { status: 200 });
          }
          return undefined;
        },
      },
    );

    const staleRequest = harness.dispatchFetch({
      url: PWA_DATA_INDEX_ZST_URL,
      mode: "cors",
    });
    for (let i = 0; i < 50 && dataFetches.length === 0; i += 1) {
      await new Promise((resolve) => setTimeout(resolve, 0));
    }
    assert.equal(dataFetches.length, 1, "stale catalog revision fetch should be in flight");

    const revalidation = harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.REVALIDATE_DATA,
      force: true,
      dataSchemaVersion: PWA_DATA_SCHEMA_VERSION,
      indexSnapshotVersion: PWA_INDEX_SNAPSHOT_VERSION,
    });
    for (let i = 0; i < 50 && descriptorCalls < 2; i += 1) {
      await new Promise((resolve) => setTimeout(resolve, 0));
    }
    assert.equal(descriptorCalls, 2);

    deferredFirstFetch.resolve(new Response(embeddedB, { status: 200 }));
    const stale = await staleRequest;
    assert.ok(stale.response);
    assert.equal(stale.response.headers.get("x-ygo-data-source"), "stale");
    assert.deepEqual(
      Array.from(new Uint8Array(await stale.response.arrayBuffer())),
      Array.from(oldA),
    );
    await stale.waitUntil;
    const revalidated = await revalidation;
    await revalidated.waitUntil;

    const dataCache = sharedCaches.get("ygo-data-v1");
    assert.ok(dataCache);
    const zstKeys = (await dataCache.keys()).filter(
      (url) => new URL(String(url)).pathname === PWA_DATA_INDEX_ZST_URL,
    );
    assert.equal(
      zstKeys.length,
      1,
      "an older in-flight revision must never create or survive beside the newer one",
    );
    assert.equal(
      new URL(zstKeys[0]).searchParams.get("__ygo_data_rev"),
      revisionC,
      "descriptor-confirmed newer revision must win over the stale in-flight write",
    );
    const stored = await dataCache.match(zstKeys[0]);
    assert.ok(stored);
    assert.deepEqual(
      Array.from(new Uint8Array(await stored.arrayBuffer())),
      Array.from(newerC),
    );
  });

  it("degrades data and static asset requests to network when Cache Storage open/match/put fails", async () => {
    const payload = makeZstdPayload(101, 102, 103);
    const fontBytes = makeWoff2Bytes(1, 2, 3);
    const { catalog, files, swSource } = makeCatalog();
    const scenarios: Array<{
      label: string;
      cacheFailures: {
        open?: (name: string) => boolean;
        match?: (name: string) => boolean;
        put?: (name: string) => boolean;
      };
    }> = [
      {
        label: "open",
        cacheFailures: {
          open: (name) =>
            name === "ygo-data-v1" || name === "ygo-static-assets-v1",
        },
      },
      {
        label: "match",
        cacheFailures: {
          match: (name) =>
            name === "ygo-data-v1" || name === "ygo-static-assets-v1",
        },
      },
      {
        label: "put",
        cacheFailures: {
          put: (name) =>
            name === "ygo-data-v1" || name === "ygo-static-assets-v1",
        },
      },
    ];

    for (const scenario of scenarios) {
      const harness = createSwHarness(swSource, shellHtmlOf(files), {
        cacheFailures: scenario.cacheFailures,
        fetchOverride: (url) => {
          const pathname = new URL(url).pathname;
          if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
            return descriptorResponse(catalog);
          }
          if (pathname === PWA_DATA_INDEX_ZST_URL) {
            return new Response(payload, { status: 200 });
          }
          if (pathname === "/fonts/spectral-latin-400-normal.woff2") {
            return new Response(fontBytes, {
              status: 200,
              headers: { "Content-Type": "font/woff2" },
            });
          }
          return undefined;
        },
      });

      const data = await harness.dispatchFetch({
        url: PWA_DATA_INDEX_ZST_URL,
        mode: "cors",
      });
      assert.ok(data.response, `data response missing for CacheStorage ${scenario.label} failure`);
      assert.equal(data.response.status, 200);
      assert.deepEqual(
        Array.from(new Uint8Array(await data.response.arrayBuffer())),
        Array.from(payload),
        `data body mismatch for CacheStorage ${scenario.label} failure`,
      );
      await data.waitUntil;

      const font = await harness.dispatchFetch({
        url: "/fonts/spectral-latin-400-normal.woff2",
        mode: "no-cors",
      });
      assert.ok(font.response, `static response missing for CacheStorage ${scenario.label} failure`);
      assert.equal(font.response.status, 200);
      assert.deepEqual(
        Array.from(new Uint8Array(await font.response.arrayBuffer())),
        Array.from(fontBytes),
        `static body mismatch for CacheStorage ${scenario.label} failure`,
      );
      await font.waitUntil;
    }
  });

  it("requires an exact release marker for precached, cached, and revalidated shell HTML", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const markedShell = shellHtmlOf(files);
    const unmarkedShell =
      "<!doctype html><html><head></head><body>unmarked old shell</body></html>";

    const unmarkedInstall = createSwHarness(swSource, unmarkedShell);
    await assert.rejects(
      () => unmarkedInstall.dispatchInstall(),
      /release mismatch/,
      "precache must fail install when /index.html has no release marker",
    );
    const unmarkedShellCache = unmarkedInstall.caches.get(
      `ygo-shell-v1-${catalog.releaseId}`,
    );
    if (unmarkedShellCache) {
      assert.equal(
        (await unmarkedShellCache.keys()).some(
          (key) => new URL(key).pathname === "/index.html",
        ),
        false,
        "an unmarked shell must never be cached as the current release",
      );
    }

    const wrongMimeAssetInstall = createSwHarness(swSource, markedShell, {
      fetchOverride: (url) => {
        if (new URL(url).pathname === "/assets/index-abc123.js") {
          return new Response("<!doctype html><html></html>", {
            status: 200,
            headers: { "Content-Type": "text/html; charset=utf-8" },
          });
        }
        return undefined;
      },
    });
    await assert.rejects(
      () => wrongMimeAssetInstall.dispatchInstall(),
      /invalid MIME/,
      "precache must validate hashed JS/CSS MIME types",
    );

    const harness = createSwHarness(swSource, markedShell, {
      revalidateShellHtml: unmarkedShell,
      fetchOverride: (url, init) => {
        const pathname = new URL(url).pathname;
        if (pathname === "/studio") {
          return new Response(markedShell, {
            status: 200,
            headers: { "Content-Type": "text/html; charset=utf-8" },
          });
        }
        if (pathname === "/index.html" && init?.cache === "no-cache") {
          return new Response(markedShell, {
            status: 200,
            headers: { "Content-Type": "text/plain; charset=utf-8" },
          });
        }
        return undefined;
      },
    });
    await harness.dispatchInstall();
    const shellCache = harness.caches.get(`ygo-shell-v1-${catalog.releaseId}`);
    assert.ok(shellCache);
    await shellCache.put(
      "/index.html",
      new Response(unmarkedShell, {
        status: 200,
        headers: { "Content-Type": "text/html; charset=utf-8" },
      }),
    );

    const nav = await harness.dispatchFetch({
      url: "/studio",
      mode: "navigate",
    });
    assert.ok(nav.response);
    assert.equal(await nav.response.text(), markedShell);
    await nav.waitUntil;
    assert.equal(
      harness.fetchCalls.some(
        (call) => new URL(call.url).pathname === "/studio",
      ),
      true,
      "an unmarked cached shell must fall through to the network",
    );
    const cached = await shellCache.match("/index.html");
    assert.ok(cached);
    assert.equal(
      await cached.text(),
      markedShell,
      "wrong-MIME or unmarked revalidation responses must not overwrite the cached shell",
    );
  });

  it("rejects HTML SPA fallbacks and invalid payloads for runtime data without caching them", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const html = "<!doctype html><html><body>spa fallback</body></html>";
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
          return descriptorResponse(catalog);
        }
        if (pathname === PWA_DATA_INDEX_ZST_URL) {
          return new Response(html, {
            status: 200,
            headers: { "Content-Type": "text/html; charset=utf-8" },
          });
        }
        if (pathname === PWA_DATA_INDEX_RAW_URL) {
          return new Response(html, {
            status: 200,
            headers: { "Content-Type": "application/octet-stream" },
          });
        }
        if (pathname === PWA_DATA_POPULARITY_URL) {
          return new Response(html, {
            status: 200,
            headers: { "Content-Type": "application/octet-stream" },
          });
        }
        return undefined;
      },
    });

    for (const dataUrl of [
      PWA_DATA_INDEX_ZST_URL,
      PWA_DATA_INDEX_RAW_URL,
      PWA_DATA_POPULARITY_URL,
    ]) {
      const result = await harness.dispatchFetch({ url: dataUrl, mode: "cors" });
      assert.ok(result.response);
      assert.equal(result.response.ok, false, `invalid data must not succeed: ${dataUrl}`);
      assert.equal(result.response.headers.get("cache-control"), "no-store");
      assert.equal(result.response.headers.get("x-ygo-data-persisted"), null);
      const body = await result.response.text();
      assert.equal(body.includes("<!doctype html"), false);
      await result.waitUntil;
    }
    const dataCache = harness.caches.get("ygo-data-v1");
    assert.equal(
      dataCache ? (await dataCache.keys()).length : 0,
      0,
      "invalid data responses must never populate ygo-data-v1",
    );
  });

  it("evicts invalid cached data entries instead of serving them as stale fallback", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const html = "<!doctype html><html><body>poisoned data</body></html>";
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
          return descriptorResponse(catalog);
        }
        if (pathname === PWA_DATA_INDEX_ZST_URL) {
          throw new Error("Network offline");
        }
        return undefined;
      },
    });
    const revision = catalogDataRevisions(catalog)[PWA_DATA_INDEX_ZST_URL];
    const makeInvalidEntry = (entryRevision: string) =>
      new Response(html, {
        status: 200,
        headers: {
          "Content-Type": "text/html; charset=utf-8",
          "X-Ygo-Data-Url": PWA_DATA_INDEX_ZST_URL,
          "X-Ygo-Data-Revision": entryRevision,
          "X-Ygo-Data-Release-Id": catalog.releaseId,
          "X-Ygo-Data-Schema": String(PWA_DATA_SCHEMA_VERSION),
          "X-Ygo-Index-Snapshot-Version": String(PWA_INDEX_SNAPSHOT_VERSION),
          "X-Ygo-Data-Fetched-At": "1000",
          "X-Ygo-Data-Source": "cache",
        },
      });
    const currentKey = `${ORIGIN}${PWA_DATA_INDEX_ZST_URL}?__ygo_data_rev=${encodeURIComponent(revision)}&__ygo_data_schema=${PWA_DATA_SCHEMA_VERSION}`;
    const oldKey = `${ORIGIN}${PWA_DATA_INDEX_ZST_URL}?__ygo_data_rev=old-revision&__ygo_data_schema=${PWA_DATA_SCHEMA_VERSION}`;
    await harness.seedCache("ygo-data-v1", {
      [currentKey]: makeInvalidEntry(revision),
      [oldKey]: makeInvalidEntry("old-revision"),
    });

    const result = await harness.dispatchFetch({
      url: PWA_DATA_INDEX_ZST_URL,
      mode: "cors",
    });
    assert.ok(result.response);
    assert.equal(result.response.ok, false);
    assert.equal(result.response.headers.get("cache-control"), "no-store");
    const body = await result.response.text();
    assert.equal(body.includes("<!doctype html"), false);
    await result.waitUntil;
    const dataCache = harness.caches.get("ygo-data-v1");
    assert.equal(
      dataCache
        ?.entries()
        .some(
          ([key]) =>
            new URL(key).pathname === PWA_DATA_INDEX_ZST_URL,
        ),
      false,
      "invalid cached data entries must be evicted and never served as stale fallback",
    );
  });

  it("skips and evicts stale data entries with incompatible schema/URL/snapshot metadata and selects the newest compatible entry", async () => {
    const { files, swSource } = makeCatalog();
    const compatiblePayload = makeZstdPayload(0x11, 0x22, 0x33);
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
          return new Response("unavailable", { status: 503 });
        }
        if (pathname === PWA_DATA_INDEX_ZST_URL) {
          throw new Error("Network offline");
        }
        return undefined;
      },
    });
    const keyFor = (rev: string, schema = String(PWA_DATA_SCHEMA_VERSION)) =>
      `${ORIGIN}${PWA_DATA_INDEX_ZST_URL}?__ygo_data_rev=${encodeURIComponent(rev)}&__ygo_data_schema=${schema}`;
    const entry = (
      payload: Uint8Array<ArrayBuffer>,
      fetchedAt: number,
      headers: Record<string, string>,
    ) =>
      new Response(payload, {
        status: 200,
        headers: {
          "Content-Type": "application/octet-stream",
          "X-Ygo-Data-Url": PWA_DATA_INDEX_ZST_URL,
          "X-Ygo-Data-Revision": "entry",
          "X-Ygo-Index-Snapshot-Version": String(PWA_INDEX_SNAPSHOT_VERSION),
          "X-Ygo-Data-Fetched-At": String(fetchedAt),
          "X-Ygo-Data-Source": "cache",
          ...headers,
        },
      });
    const compatibleKey = keyFor("compatible");
    const schemaBadKey = keyFor("schema-bad", "999");
    const urlBadKey = keyFor("url-bad");
    const snapshotBadKey = keyFor("snapshot-bad");
    await harness.seedCache("ygo-data-v1", {
      [compatibleKey]: entry(compatiblePayload, 1000, {
        "X-Ygo-Data-Schema": String(PWA_DATA_SCHEMA_VERSION),
      }),
      [schemaBadKey]: entry(makeZstdPayload(0x44), 4000, {
        "X-Ygo-Data-Schema": "999",
      }),
      [urlBadKey]: entry(makeZstdPayload(0x55), 3000, {
        "X-Ygo-Data-Schema": String(PWA_DATA_SCHEMA_VERSION),
        "X-Ygo-Data-Url": PWA_DATA_POPULARITY_URL,
      }),
      [snapshotBadKey]: entry(makeZstdPayload(0x66), 2000, {
        "X-Ygo-Data-Schema": String(PWA_DATA_SCHEMA_VERSION),
        "X-Ygo-Index-Snapshot-Version": "999",
      }),
    });

    const result = await harness.dispatchFetch({
      url: PWA_DATA_INDEX_ZST_URL,
      mode: "cors",
    });
    assert.ok(result.response);
    assert.equal(result.response.headers.get("x-ygo-data-source"), "stale");
    assert.equal(
      result.response.headers.get("x-ygo-data-schema"),
      String(PWA_DATA_SCHEMA_VERSION),
      "newest compatible stale entry must win over newer schema/URL/snapshot-mismatched entries",
    );
    assert.deepEqual(
      Array.from(new Uint8Array(await result.response.arrayBuffer())),
      Array.from(compatiblePayload),
    );
    await result.waitUntil;
    const dataCache = harness.caches.get("ygo-data-v1");
    const remaining = dataCache ? await dataCache.keys() : [];
    assert.equal(remaining.includes(compatibleKey), true);
    assert.equal(remaining.includes(schemaBadKey), false);
    assert.equal(remaining.includes(urlBadKey), false);
    assert.equal(remaining.includes(snapshotBadKey), false);
  });

  it("evicts incompatible cached data entries when revalidation detects changed catalog URLs", async () => {
    const catalogC = makeCatalog({ dataZst: makeZstdPayload(0x71, 0x72, 0x73) });
    const harnessCatalog = makeCatalog({ dataZst: makeZstdPayload(0x74, 0x75, 0x76) });
    const dataFetches: string[] = [];
    const sharedCaches = new MemoryCaches();
    const harness = createSwHarness(
      harnessCatalog.swSource,
      shellHtmlOf(harnessCatalog.files),
      {
        caches: sharedCaches,
        fetchOverride: (url) => {
          const pathname = new URL(url).pathname;
          if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
            return descriptorResponse(catalogC.catalog);
          }
          if (pathname === PWA_DATA_INDEX_ZST_URL) {
            dataFetches.push(pathname);
            return new Response(makeZstdPayload(0x77), { status: 200 });
          }
          return undefined;
        },
      },
    );
    const incompatibleKey = `${ORIGIN}${PWA_DATA_INDEX_ZST_URL}?__ygo_data_rev=stale-bad&__ygo_data_schema=${PWA_DATA_SCHEMA_VERSION}`;
    await harness.seedCache("ygo-data-v1", {
      [incompatibleKey]: new Response(makeZstdPayload(0x78), {
        status: 200,
        headers: {
          "Content-Type": "application/octet-stream",
          "X-Ygo-Data-Url": PWA_DATA_INDEX_ZST_URL,
          "X-Ygo-Data-Revision": "stale-bad",
          "X-Ygo-Data-Schema": "999",
          "X-Ygo-Index-Snapshot-Version": String(PWA_INDEX_SNAPSHOT_VERSION),
          "X-Ygo-Data-Fetched-At": "1000",
        },
      }),
    });

    const reply = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.REVALIDATE_DATA,
      force: true,
      dataSchemaVersion: PWA_DATA_SCHEMA_VERSION,
      indexSnapshotVersion: PWA_INDEX_SNAPSHOT_VERSION,
    });
    await reply.waitUntil;
    const payload = reply.portMessages[0] as {
      compatible: boolean;
      changedUrls: string[];
    };
    assert.equal(payload.compatible, true);
    assert.deepEqual(Array.from(payload.changedUrls), [PWA_DATA_INDEX_ZST_URL]);
    assert.equal(
      dataFetches.length,
      0,
      "incompatible stale entries must not trigger a changed-revision prefetch",
    );
    const dataCache = sharedCaches.get("ygo-data-v1");
    const remaining = dataCache ? await dataCache.keys() : [];
    assert.equal(
      remaining.some(
        (key) => new URL(String(key)).pathname === PWA_DATA_INDEX_ZST_URL,
      ),
      false,
      "hasAnyDataEntry must evict incompatible cached entries",
    );
  });

  it("validates popularity sidecar BOM, YPOP header, version, and count bounds before caching", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const validPopularity = makePopularitySidecarBytes();
    const wrongMagic = makePopularitySidecarBytes();
    wrongMagic[0] = 0x58;
    const wrongVersion = makePopularitySidecarBytes();
    new DataView(wrongVersion.buffer).setUint16(4, 2, true);
    const truncatedCount = makePopularitySidecarBytes([
      [14558127, 1],
      [23434538, 2],
    ]);
    new DataView(truncatedCount.buffer).setUint16(6, 3, true);
    const overlongCount = makePopularitySidecarBytes([
      [14558127, 1],
      [23434538, 2],
    ]);
    new DataView(overlongCount.buffer).setUint16(6, 1, true);
    const invalidPayloads: Array<{
      name: string;
      bytes: Uint8Array<ArrayBuffer>;
    }> = [
      {
        name: "bom-prefixed-html",
        bytes: toArrayBufferBytes(
          utf8("\ufeff<!doctype html><html><body>spa</body></html>"),
        ),
      },
      {
        name: "arbitrary-garbage",
        bytes: new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]),
      },
      { name: "wrong-magic", bytes: wrongMagic },
      { name: "wrong-version", bytes: wrongVersion },
      { name: "truncated-count", bytes: truncatedCount },
      { name: "overlong-count", bytes: overlongCount },
    ];
    let networkPayload: Uint8Array<ArrayBuffer> = validPopularity;
    let offline = false;
    let popularityFetches = 0;
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
          return descriptorResponse(catalog);
        }
        if (pathname === PWA_DATA_POPULARITY_URL) {
          if (offline) throw new Error("Network offline");
          popularityFetches += 1;
          return new Response(networkPayload, {
            status: 200,
            headers: { "Content-Type": "application/octet-stream" },
          });
        }
        return undefined;
      },
    });

    for (const testCase of invalidPayloads) {
      networkPayload = testCase.bytes;
      const result = await harness.dispatchFetch({
        url: PWA_DATA_POPULARITY_URL,
        mode: "cors",
      });
      assert.ok(result.response);
      assert.equal(
        result.response.ok,
        false,
        `${testCase.name}: invalid popularity payload must fail`,
      );
      await result.response.arrayBuffer();
      await result.waitUntil;
      const dataCache = harness.caches.get("ygo-data-v1");
      const popularityKeys = dataCache
        ? (await dataCache.keys()).filter(
            (key) => new URL(String(key)).pathname === PWA_DATA_POPULARITY_URL,
          )
        : [];
      assert.equal(
        popularityKeys.length,
        0,
        `${testCase.name}: invalid popularity payload must not be cached`,
      );
    }
    assert.equal(popularityFetches, invalidPayloads.length);

    networkPayload = validPopularity;
    const online = await harness.dispatchFetch({
      url: PWA_DATA_POPULARITY_URL,
      mode: "cors",
    });
    assert.ok(online.response);
    assert.equal(online.response.status, 200);
    assert.equal(online.response.headers.get("x-ygo-data-persisted"), null);
    assert.deepEqual(
      Array.from(new Uint8Array(await online.response.arrayBuffer())),
      Array.from(validPopularity),
    );
    await online.waitUntil;

    offline = true;
    const cached = await harness.dispatchFetch({
      url: PWA_DATA_POPULARITY_URL,
      mode: "cors",
    });
    assert.ok(cached.response);
    assert.equal(cached.response.status, 200);
    assert.equal(cached.response.headers.get("x-ygo-data-source"), "cache");
    assert.deepEqual(
      Array.from(new Uint8Array(await cached.response.arrayBuffer())),
      Array.from(validPopularity),
    );
    await cached.waitUntil;
    assert.equal(popularityFetches, invalidPayloads.length + 1);
  });

  it("coalesces concurrent static cache-miss fetches into one network transfer", async () => {
    const { files, swSource } = makeCatalog();
    const assetPath = "/s10/arrow-active-top.webp";
    const bytes = makeWebpBytes(4, 5, 6);
    const staticFetches: string[] = [];
    const deferredFetch = { resolve: (_response: Response) => {} };
    const fetchGate = new Promise<Response>((resolve) => {
      deferredFetch.resolve = resolve;
    });
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === assetPath) {
          staticFetches.push(pathname);
          return fetchGate;
        }
        return undefined;
      },
    });
    const firstRequest = harness.dispatchFetch({
      url: assetPath,
      mode: "no-cors",
    });
    const secondRequest = harness.dispatchFetch({
      url: assetPath,
      mode: "no-cors",
    });
    for (
      let index = 0;
      index < 50 && staticFetches.length === 0;
      index += 1
    ) {
      await new Promise((resolve) => setTimeout(resolve, 0));
    }
    assert.equal(staticFetches.length, 1);
    await new Promise((resolve) => setTimeout(resolve, 10));
    deferredFetch.resolve(
      new Response(bytes, {
        status: 200,
        headers: { "Content-Type": "image/webp" },
      }),
    );
    const [first, second] = await Promise.all([
      firstRequest,
      secondRequest,
    ]);
    assert.ok(first.response);
    assert.ok(second.response);
    assert.equal(first.response.status, 200);
    assert.equal(second.response.status, 200);
    assert.deepEqual(
      Array.from(new Uint8Array(await first.response.arrayBuffer())),
      Array.from(bytes),
    );
    assert.deepEqual(
      Array.from(new Uint8Array(await second.response.arrayBuffer())),
      Array.from(bytes),
    );
    await Promise.all([first.waitUntil, second.waitUntil]);
    assert.equal(
      staticFetches.length,
      1,
      "concurrent static cache misses must share a single network transfer",
    );
    const staticCache = harness.caches.get("ygo-static-assets-v1");
    assert.ok(staticCache);
    assert.equal((await staticCache.keys()).length, 1);
  });

  it("caches SVG static assets with long leading XML comments while rejecting long-comment HTML", async () => {
    const svgPath = "/bootcamp/battle-combat-replay.svg";
    const longComment = `<!-- ${"license header ".repeat(60)} -->\n`;
    const validSvg = toArrayBufferBytes(
      utf8(
        `<?xml version="1.0"?>\n${longComment}<svg xmlns="http://www.w3.org/2000/svg"></svg>`,
      ),
    );
    assert.ok(validSvg.length > 512);
    const htmlWithLongComment = toArrayBufferBytes(
      utf8(
        `<!-- ${"comment ".repeat(80)} --><!doctype html><html><body>spa</body></html>`,
      ),
    );
    const files = makeSourceFiles().map((file) =>
      file.url === svgPath ? { ...file, bytes: validSvg } : file,
    );
    const artifacts = buildPwaReleaseArtifacts(files);
    const swSource = renderServiceWorker(SW_TEMPLATE, artifacts.catalog, {
      indexSnapshotVersion: PWA_INDEX_SNAPSHOT_VERSION,
    });
    const payload = validSvg;
    let online = true;
    const staticFetches: string[] = [];
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname !== svgPath) return undefined;
        if (!online) throw new Error("Network offline");
        staticFetches.push(pathname);
        return new Response(payload, {
          status: 200,
          headers: { "Content-Type": "image/svg+xml" },
        });
      },
    });

    const first = await harness.dispatchFetch({
      url: svgPath,
      mode: "no-cors",
    });
    assert.ok(first.response);
    assert.equal(first.response.status, 200);
    assert.deepEqual(
      Array.from(new Uint8Array(await first.response.arrayBuffer())),
      Array.from(validSvg),
    );
    await first.waitUntil;
    const staticCache = harness.caches.get("ygo-static-assets-v1");
    assert.ok(staticCache);
    assert.equal((await staticCache.keys()).length, 1);

    online = false;
    const offline = await harness.dispatchFetch({
      url: svgPath,
      mode: "no-cors",
    });
    assert.ok(offline.response);
    assert.equal(offline.response.status, 200);
    assert.deepEqual(
      Array.from(new Uint8Array(await offline.response.arrayBuffer())),
      Array.from(validSvg),
    );
    await offline.waitUntil;
    assert.equal(staticFetches.length, 1);

    online = true;
    const htmlHarness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        if (new URL(url).pathname !== svgPath) return undefined;
        return new Response(htmlWithLongComment, {
          status: 200,
          headers: { "Content-Type": "image/svg+xml" },
        });
      },
    });
    const poison = await htmlHarness.dispatchFetch({
      url: svgPath,
      mode: "no-cors",
    });
    assert.ok(poison.response);
    assert.equal(poison.response.status, 0);
    assert.equal(poison.response.type, "error");
    await poison.waitUntil;
    const htmlCache = htmlHarness.caches.get("ygo-static-assets-v1");
    assert.equal(
      htmlCache ? (await htmlCache.keys()).length : 0,
      0,
      "HTML hidden behind a long comment must still be rejected",
    );
  });

  it("bypasses cache fail-closed for present malformed schema or snapshot headers while absent or empty stays unspecified", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const cachedPayload = makeZstdPayload(0x61, 0x62, 0x63);
    const networkPayload = makeZstdPayload(0x71, 0x72, 0x73);
    const revision = catalogDataRevisions(catalog)[PWA_DATA_INDEX_ZST_URL];
    let dataFetches = 0;
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
          return descriptorResponse(catalog);
        }
        if (pathname === PWA_DATA_INDEX_ZST_URL) {
          dataFetches += 1;
          return new Response(networkPayload, {
            status: 200,
            headers: { "Content-Type": "application/zstd" },
          });
        }
        return undefined;
      },
    });
    const key = `${ORIGIN}${PWA_DATA_INDEX_ZST_URL}?__ygo_data_rev=${encodeURIComponent(
      revision,
    )}&__ygo_data_schema=${PWA_DATA_SCHEMA_VERSION}`;
    await harness.seedCache("ygo-data-v1", {
      [key]: new Response(cachedPayload, {
        status: 200,
        headers: {
          "Content-Type": "application/octet-stream",
          "X-Ygo-Data-Url": PWA_DATA_INDEX_ZST_URL,
          "X-Ygo-Data-Revision": revision,
          "X-Ygo-Data-Release-Id": catalog.releaseId,
          "X-Ygo-Data-Schema": String(PWA_DATA_SCHEMA_VERSION),
          "X-Ygo-Index-Snapshot-Version": String(PWA_INDEX_SNAPSHOT_VERSION),
          "X-Ygo-Data-Fetched-At": "1000",
          "X-Ygo-Data-Source": "cache",
        },
      }),
    });

    const malformedCases: Array<{
      name: string;
      headers: Record<string, string>;
    }> = [
      {
        name: "schema-nan",
        headers: {
          "X-Ygo-Expected-Data-Schema": "NaN",
          "X-Ygo-Expected-Index-Snapshot": String(PWA_INDEX_SNAPSHOT_VERSION),
        },
      },
      {
        name: "schema-nonnumeric",
        headers: {
          "X-Ygo-Expected-Data-Schema": "abc",
          "X-Ygo-Expected-Index-Snapshot": String(PWA_INDEX_SNAPSHOT_VERSION),
        },
      },
      {
        name: "schema-zero",
        headers: {
          "X-Ygo-Expected-Data-Schema": "0",
          "X-Ygo-Expected-Index-Snapshot": String(PWA_INDEX_SNAPSHOT_VERSION),
        },
      },
      {
        name: "snapshot-infinity",
        headers: {
          "X-Ygo-Expected-Data-Schema": String(PWA_DATA_SCHEMA_VERSION),
          "X-Ygo-Expected-Index-Snapshot": "Infinity",
        },
      },
      {
        name: "snapshot-fraction",
        headers: {
          "X-Ygo-Expected-Data-Schema": String(PWA_DATA_SCHEMA_VERSION),
          "X-Ygo-Expected-Index-Snapshot": "1.5",
        },
      },
    ];
    for (const testCase of malformedCases) {
      const before = dataFetches;
      const result = await harness.dispatchFetch({
        url: PWA_DATA_INDEX_ZST_URL,
        mode: "cors",
        headers: testCase.headers,
      });
      assert.ok(result.response);
      assert.equal(result.response.status, 200);
      assert.equal(
        result.response.headers.get("x-ygo-data-source"),
        null,
        `${testCase.name}: malformed header must bypass cache fail-closed`,
      );
      assert.equal(result.response.headers.get("x-ygo-data-schema"), null);
      assert.deepEqual(
        Array.from(new Uint8Array(await result.response.arrayBuffer())),
        Array.from(networkPayload),
        `${testCase.name}: bypass must fetch network data`,
      );
      await result.waitUntil;
      assert.equal(dataFetches, before + 1, `${testCase.name}: network fetch count`);
    }

    const dataCache = harness.caches.get("ygo-data-v1");
    assert.ok(dataCache);
    const cachedKeys = await dataCache.keys();
    assert.equal(cachedKeys.length, 1);
    const retained = await dataCache.match(cachedKeys[0]);
    assert.ok(retained);
    assert.deepEqual(
      Array.from(new Uint8Array(await retained.arrayBuffer())),
      Array.from(cachedPayload),
      "bypass responses must not overwrite cached data",
    );

    const unspecifiedHeaderCases: Array<Record<string, string>> = [
      {},
      {
        "X-Ygo-Expected-Data-Schema": "",
        "X-Ygo-Expected-Index-Snapshot": "",
      },
    ];
    for (const headers of unspecifiedHeaderCases) {
      const before = dataFetches;
      const result = await harness.dispatchFetch({
        url: PWA_DATA_INDEX_ZST_URL,
        mode: "cors",
        headers,
      });
      assert.ok(result.response);
      assert.equal(result.response.status, 200);
      assert.equal(result.response.headers.get("x-ygo-data-source"), "cache");
      assert.deepEqual(
        Array.from(new Uint8Array(await result.response.arrayBuffer())),
        Array.from(cachedPayload),
      );
      await result.waitUntil;
      assert.equal(
        dataFetches,
        before,
        "absent or empty expected headers must stay unspecified",
      );
    }
  });

  it("detects a modern active worker from the persisted marker without MessageChannel probes, even if it is slow", async () => {
    const { files, swSource } = makeCatalog();
    let probes = 0;
    const slowModernActive = {
      postMessage() {
        probes += 1;
      },
    };
    const navigated: string[] = [];
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      activeWorker: slowModernActive,
      windowClients: [
        {
          url: `${ORIGIN}/studio`,
          navigate: async (url?: string) => {
            navigated.push(String(url));
          },
        },
      ],
    });
    await harness.seedCache(PWA_RELEASE_META_CACHE_NAME, {
      [PWA_SW_PROTOCOL_META_KEY]: new Response(
        JSON.stringify({ swProtocolVersion: PWA_SW_PROTOCOL_VERSION }),
        { headers: { "Content-Type": "application/json" } },
      ),
    });

    await harness.dispatchInstall();
    assert.equal(
      harness.self.skipWaitingCalls,
      0,
      "a modern active worker must not be auto-skipped",
    );
    assert.equal(probes, 0, "modern detection must not transfer MessageChannel ports");
    assert.deepEqual(navigated, []);
  });

  it("takes over when the persisted protocol marker predates the current protocol", async () => {
    const { files, swSource } = makeCatalog();
    const oldModernPostMessages: unknown[] = [];
    const oldModernActive = {
      postMessage(message: unknown) {
        oldModernPostMessages.push(message);
      },
    };
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      activeWorker: oldModernActive,
    });
    await harness.seedCache(PWA_RELEASE_META_CACHE_NAME, {
      [PWA_SW_PROTOCOL_META_KEY]: new Response(
        JSON.stringify({ swProtocolVersion: PWA_SW_PROTOCOL_VERSION - 1 }),
        { headers: { "Content-Type": "application/json" } },
      ),
    });

    await harness.dispatchInstall();
    assert.equal(harness.self.skipWaitingCalls, 1);
    assert.equal(oldModernPostMessages.length, 0);
  });
});

class FakeWorker implements SwWorkerLike {
  state = "installed";
  messages: unknown[] = [];
  private readonly listeners = new Map<string, Array<() => void>>();
  onMessage?: (message: unknown, transfer?: Transferable[]) => void;

  postMessage(message: unknown, transfer?: Transferable[]): void {
    this.messages.push(message);
    this.onMessage?.(message, transfer);
  }

  addEventListener(type: string, listener: () => void): void {
    const list = this.listeners.get(type) ?? [];
    list.push(listener);
    this.listeners.set(type, list);
  }

  emit(type: string): void {
    for (const listener of this.listeners.get(type) ?? []) {
      listener();
    }
  }
}

class FakeRegistration implements SwRegistrationLike {
  installing: SwWorkerLike | null = null;
  waiting: SwWorkerLike | null = null;
  active: SwWorkerLike | null = null;
  updateCalls = 0;
  update = async (): Promise<void> => {
    this.updateCalls += 1;
  };
  private readonly listeners = new Map<string, Array<() => void>>();

  addEventListener(type: "updatefound", listener: () => void): void {
    const list = this.listeners.get(type) ?? [];
    list.push(listener);
    this.listeners.set(type, list);
  }

  emit(type: "updatefound"): void {
    for (const listener of this.listeners.get(type) ?? []) {
      listener();
    }
  }
}

class FakeContainer implements SwContainerLike {
  controller: SwWorkerLike | null = null;
  registration: FakeRegistration | null = new FakeRegistration();
  ready: Promise<FakeRegistration>;
  registerCalls: Array<{ url: string; options?: RegistrationOptions }> = [];
  private readonly listeners = new Map<
    string,
    Array<{ listener: () => void; once: boolean }>
  >();

  constructor(registration: FakeRegistration | null) {
    this.registration = registration;
    this.ready = registration
      ? Promise.resolve(registration)
      : Promise.reject(new Error("no registration"));
  }

  async register(
    url: string,
    options?: RegistrationOptions,
  ): Promise<SwRegistrationLike> {
    this.registerCalls.push({ url, options });
    if (!this.registration) {
      this.registration = new FakeRegistration();
    }
    return this.registration;
  }

  async getRegistration(): Promise<SwRegistrationLike | undefined> {
    return this.registration ?? undefined;
  }

  addEventListener(
    type: string,
    listener: () => void,
    options?: AddEventListenerOptions,
  ): void {
    const list = this.listeners.get(type) ?? [];
    list.push({ listener, once: Boolean(options?.once) });
    this.listeners.set(type, list);
  }

  removeEventListener(type: string, listener: () => void): void {
    const list = this.listeners.get(type);
    if (!list) return;
    this.listeners.set(
      type,
      list.filter((entry) => entry.listener !== listener),
    );
  }

  emit(type: string): void {
    const list = [...(this.listeners.get(type) ?? [])];
    this.listeners.set(
      type,
      list.filter((entry) => !entry.once),
    );
    for (const entry of list) {
      entry.listener();
    }
  }
}

function makeReleaseWorker(releaseId: string, schema = 1): FakeWorker {
  const worker = new FakeWorker();
  worker.onMessage = (message, transfer) => {
    const type = (message as { type?: string }).type;
    const port = transfer?.[0] as MessagePort | undefined;
    if (!port) return;
    if (type === SW_MESSAGE_TYPES.GET_RELEASE_INFO) {
      queueMicrotask(() => {
        port.postMessage({
          releaseId,
          swProtocolVersion: PWA_SW_PROTOCOL_VERSION,
          releaseSchemaVersion: schema,
          dataSchemaVersion: 1,
          indexSnapshotVersion: PWA_INDEX_SNAPSHOT_VERSION,
          dataReleaseId: releaseId,
          dataRevisions: {
            [PWA_DATA_INDEX_RAW_URL]: releaseId,
            [PWA_DATA_INDEX_ZST_URL]: releaseId,
            [PWA_DATA_POPULARITY_URL]: releaseId,
          },
          dataCacheName: "ygo-data-v1",
          staticAssetCacheName: "ygo-static-assets-v1",
          shellCacheName: `ygo-shell-v1-${releaseId}`,
          shellUrl: "/index.html",
          assetCount: 10,
          precacheCount: 5,
          precacheBytes: 1000,
          precacheUrls: ["/index.html"],
        });
      });
    } else if (type === SW_MESSAGE_TYPES.GET_CACHED_DATA) {
      queueMicrotask(() => {
        port.postMessage({
          releaseId,
          dataReleaseId: releaseId,
          dataSchemaVersion: 1,
          indexSnapshotVersion: PWA_INDEX_SNAPSHOT_VERSION,
          dataRevisions: {
            [PWA_DATA_INDEX_RAW_URL]: releaseId,
            [PWA_DATA_INDEX_ZST_URL]: releaseId,
            [PWA_DATA_POPULARITY_URL]: releaseId,
          },
          cachedUrls: [PWA_DATA_POPULARITY_URL],
        });
      });
    } else if (type === SW_MESSAGE_TYPES.REVALIDATE_DATA) {
      queueMicrotask(() => {
        port.postMessage({
          releaseId,
          dataReleaseId: releaseId,
          dataSchemaVersion: 1,
          indexSnapshotVersion: PWA_INDEX_SNAPSHOT_VERSION,
          dataRevisions: {
            [PWA_DATA_INDEX_RAW_URL]: releaseId,
            [PWA_DATA_INDEX_ZST_URL]: releaseId,
            [PWA_DATA_POPULARITY_URL]: releaseId,
          },
          cachedUrls: [PWA_DATA_POPULARITY_URL],
          changedUrls: [],
          compatible: true,
          fetched: true,
        });
      });
    } else if (type === SW_MESSAGE_TYPES.GET_SW_TELEMETRY) {
      const emptyClass = () => ({
        cacheHits: 0,
        networkRequests: 0,
        networkBytes: 0,
        revalidations: 0,
      });
      queueMicrotask(() => {
        port.postMessage({
          releaseId,
          activeRelease: releaseId,
          waitingRelease: null,
          shellCacheName: `ygo-shell-v1-${releaseId}`,
          navigationRequests: 1,
          classes: {
            shell: {
              cacheHits: 1,
              networkRequests: 0,
              networkBytes: 0,
              revalidations: 1,
            },
            assets: emptyClass(),
            staticAssets: emptyClass(),
            s10: emptyClass(),
            bootcamp: emptyClass(),
            homeAssets: emptyClass(),
            data: {
              ...emptyClass(),
              staleFallbacks: 0,
              bypassRequests: 0,
              revisionSwaps: 0,
            },
            artwork: {
              ...emptyClass(),
              entries: 0,
              bytes: 0,
              opaqueEntries: 0,
              opaqueQuotaPaddingBytes: 0,
              coalescedRequests: 0,
            },
          },
          quota: {
            usage: null,
            quota: null,
            available: null,
            accountedUsage: null,
            opaqueEntries: 0,
            opaqueQuotaPaddingBytes: 0,
            persistent: null,
            pressure: false,
            lastQuotaErrorAt: null,
          },
        });
      });
    }
  };
  return worker;
}

describe("Service worker client lifecycle and early registration", () => {
  it("registers early at scope / for app and Home routes without automatically skipping waiting", async () => {
    const active = makeReleaseWorker("release-active");
    active.state = "activated";
    const waiting = makeReleaseWorker("release-waiting");
    waiting.state = "installed";
    const registration = new FakeRegistration();
    registration.active = active;
    registration.waiting = waiting;
    const container = new FakeContainer(registration);
    container.controller = active;
    const client = new ServiceWorkerClient({
      container,
      isDev: false,
      reload: () => {},
    });

    const reg = await client.registerEarly();
    assert.ok(reg);
    assert.deepEqual(container.registerCalls, [
      {
        url: "/sw.js",
        options: { scope: "/", updateViaCache: "none" },
      },
    ]);
    assert.equal(waiting.messages.some((msg) => (msg as { type?: string }).type === SW_MESSAGE_TYPES.SKIP_WAITING), false);

    const state = await client.refreshUpdateState();
    assert.equal(state.supported, true);
    assert.equal(state.registered, true);
    assert.equal(state.hasController, true);
    assert.equal(state.updateAvailable, true);
    assert.equal(state.waiting, true);
    assert.equal(state.waitingReleaseId, "release-waiting");
    assert.equal(state.activeReleaseId, "release-active");
    assert.equal(waiting.messages.some((msg) => (msg as { type?: string }).type === SW_MESSAGE_TYPES.SKIP_WAITING), false);
  });

  it("does not register in dev or when service workers are unsupported", async () => {
    const registration = new FakeRegistration();
    const devContainer = new FakeContainer(registration);
    const devClient = new ServiceWorkerClient({
      container: devContainer,
      isDev: true,
      reload: () => {},
    });
    assert.equal(await devClient.registerEarly(), null);
    assert.equal(devContainer.registerCalls.length, 0);
    assert.equal(await devClient.ensureReady(), false);

    const unsupported = new ServiceWorkerClient({
      container: null,
      isDev: false,
      reload: () => {},
    });
    assert.equal(await unsupported.registerEarly(), null);
    assert.equal(await unsupported.ensureReady(), false);
    const state = await unsupported.getUpdateState();
    assert.equal(state.supported, false);
  });

  it("activates a waiting worker only via explicit SKIP_WAITING and reloads the page on controllerchange", async () => {
    const active = makeReleaseWorker("release-active");
    active.state = "activated";
    const waiting = makeReleaseWorker("release-waiting");
    waiting.state = "installed";
    const registration = new FakeRegistration();
    registration.active = active;
    registration.waiting = waiting;
    const container = new FakeContainer(registration);
    container.controller = active;
    let reloads = 0;
    waiting.onMessage = (message, transfer) => {
      const type = (message as { type?: string }).type;
      if (type === SW_MESSAGE_TYPES.SKIP_WAITING) {
        queueMicrotask(() => {
          registration.waiting = null;
          registration.active = waiting;
          container.controller = waiting;
          container.emit("controllerchange");
        });
        return;
      }
      if (transfer?.[0]) {
        (transfer[0] as MessagePort).postMessage({ releaseId: "release-waiting" });
      }
    };
    const client = new ServiceWorkerClient({
      container,
      isDev: false,
      reload: () => {
        reloads += 1;
      },
    });

    const activated = await client.activateWaiting();
    assert.equal(activated, true);
    assert.equal(reloads, 1);
    const skipMessages = waiting.messages.filter(
      (message) =>
        (message as { type?: string }).type === SW_MESSAGE_TYPES.SKIP_WAITING,
    );
    assert.equal(skipMessages.length, 1);
  });

  it("returns false without messaging or reloading when no waiting worker exists", async () => {
    const active = makeReleaseWorker("release-active");
    active.state = "activated";
    const registration = new FakeRegistration();
    registration.active = active;
    const container = new FakeContainer(registration);
    container.controller = active;
    let reloads = 0;
    const client = new ServiceWorkerClient({
      container,
      isDev: false,
      reload: () => {
        reloads += 1;
      },
    });
    assert.equal(await client.activateWaiting(), false);
    assert.equal(reloads, 0);
    assert.deepEqual(active.messages, []);
  });

  it("checkForUpdate reports true only when a waiting worker is present", async () => {
    const active = makeReleaseWorker("release-active");
    active.state = "activated";
    const registration = new FakeRegistration();
    registration.active = active;
    const container = new FakeContainer(registration);
    container.controller = active;
    const client = new ServiceWorkerClient({
      container,
      isDev: false,
      reload: () => {},
    });

    assert.equal(await client.checkForUpdate(), false);
    assert.equal(registration.updateCalls, 1);

    const waiting = makeReleaseWorker("release-waiting");
    waiting.state = "installed";
    registration.waiting = waiting;
    assert.equal(await client.checkForUpdate(), true);
    assert.equal(registration.updateCalls, 2);
  });

  it("publishes waiting state when an installing worker reaches installed after updatefound", async () => {
    const active = makeReleaseWorker("release-active");
    active.state = "activated";
    const registration = new FakeRegistration();
    registration.active = active;
    const container = new FakeContainer(registration);
    container.controller = active;
    const client = new ServiceWorkerClient({
      container,
      isDev: false,
      reload: () => {},
    });
    const states: SwUpdateState[] = [];
    client.subscribeUpdateState((state) => states.push(state));
    await client.registerEarly();

    const installing = makeReleaseWorker("release-new");
    installing.state = "installing";
    registration.installing = installing;
    registration.emit("updatefound");
    installing.state = "installed";
    registration.installing = null;
    registration.waiting = installing;
    installing.emit("statechange");
    for (
      let i = 0;
      i < 50 &&
      !states.some(
        (state) => state.waiting && state.waitingReleaseId === "release-new",
      );
      i += 1
    ) {
      await new Promise((resolve) => setTimeout(resolve, 0));
    }
    assert.equal(
      states.some(
        (state) => state.waiting && state.waitingReleaseId === "release-new",
      ),
      true,
      "event-driven statechange/updatefound must surface the waiting release for boot adoption",
    );
    assert.equal(
      installing.messages.some(
        (message) =>
          (message as { type?: string }).type ===
          SW_MESSAGE_TYPES.SKIP_WAITING,
      ),
      false,
    );
  });

  it("does not transfer MessageChannel ports to a legacy active or waiting takeover worker", async () => {
    const legacyActive = new FakeWorker();
    legacyActive.state = "activated";
    const waiting = makeReleaseWorker("release-new");
    waiting.state = "installing";
    const registration = new FakeRegistration();
    registration.active = legacyActive;
    const container = new FakeContainer(registration);
    container.controller = legacyActive;
    const client = new ServiceWorkerClient({
      container,
      isDev: false,
      reload: () => {},
      cacheStorage: {
        async open() {
          return {
            async match(): Promise<Response | undefined> {
              return undefined;
            },
          };
        },
      },
    });
    const states: SwUpdateState[] = [];
    client.subscribeUpdateState((state) => states.push(state));
    await client.registerEarly();

    registration.installing = waiting;
    registration.emit("updatefound");
    waiting.state = "installed";
    registration.installing = null;
    registration.waiting = waiting;
    waiting.emit("statechange");
    await client.getUpdateState();
    for (let i = 0; i < 20; i += 1) {
      await new Promise((resolve) => setTimeout(resolve, 0));
    }

    assert.equal(
      legacyActive.messages.length,
      0,
      "legacy active worker must receive no MessageChannel port probe during updatefound/install",
    );
    assert.equal(
      waiting.messages.some(
        (message) =>
          (message as { type?: string }).type ===
          SW_MESSAGE_TYPES.GET_RELEASE_INFO,
      ),
      false,
      "MessageChannel queries to a waiting takeover worker block Chromium activation",
    );
    assert.equal(
      waiting.messages.some(
        (message) =>
          (message as { type?: string }).type ===
          SW_MESSAGE_TYPES.SKIP_WAITING,
      ),
      false,
      "the page must not rely on manual SKIP_WAITING for legacy takeover",
    );
    assert.equal(
      states.some((state) => state.waiting),
      true,
      "waiting state must still be published from registration state without querying the worker",
    );
  });

  it("allows protocol queries to a modern active worker only when the persisted marker matches", async () => {
    const active = makeReleaseWorker("release-active");
    active.state = "activated";
    const registration = new FakeRegistration();
    registration.active = active;
    const container = new FakeContainer(registration);
    container.controller = active;
    const client = new ServiceWorkerClient({
      container,
      isDev: false,
      reload: () => {},
      cacheStorage: {
        async open(name: string) {
          assert.equal(name, PWA_RELEASE_META_CACHE_NAME);
          return {
            async match(key: string): Promise<Response | undefined> {
              assert.equal(key, PWA_SW_PROTOCOL_META_KEY);
              return new Response(
                JSON.stringify({ swProtocolVersion: PWA_SW_PROTOCOL_VERSION }),
                { headers: { "Content-Type": "application/json" } },
              );
            },
          };
        },
      },
    });
    const state = await client.getUpdateState();
    assert.equal(state.activeReleaseId, "release-active");
    assert.equal(
      (await client.getCachedData())?.releaseId,
      "release-active",
      "marker-confirmed modern workers keep their protocol queries",
    );
    assert.equal(
      active.messages.some(
        (message) =>
          (message as { type?: string }).type ===
          SW_MESSAGE_TYPES.SKIP_WAITING,
      ),
      false,
    );
  });

  it("re-probes a slow active worker after timeout so waiting release adoption recovers", async () => {
    let now = 1000;
    const timers: Array<{ id: number; at: number; callback: () => void }> = [];
    let nextTimerId = 1;
    const fakeSetTimeout = ((
      callback: (...args: unknown[]) => void,
      timeoutMs?: number,
    ) => {
      const id = nextTimerId;
      nextTimerId += 1;
      timers.push({
        id,
        at: now + Number(timeoutMs ?? 0),
        callback: () => callback(),
      });
      return id;
    }) as unknown as typeof setTimeout;
    const fakeClearTimeout = ((id: number) => {
      const index = timers.findIndex((timer) => timer.id === id);
      if (index >= 0) timers.splice(index, 1);
    }) as unknown as typeof clearTimeout;
    const advanceNow = (ms: number) => {
      now += ms;
      const due = timers
        .filter((timer) => timer.at <= now)
        .sort((a, b) => a.at - b.at);
      for (const timer of due) {
        const index = timers.indexOf(timer);
        if (index >= 0) timers.splice(index, 1);
        timer.callback();
      }
    };

    const active = makeReleaseWorker("release-active");
    active.state = "activated";
    const forwardActive = active.onMessage;
    let activeResponsive = false;
    active.onMessage = (message, transfer) => {
      const type = (message as { type?: string }).type;
      if (type === SW_MESSAGE_TYPES.GET_RELEASE_INFO && !activeResponsive) {
        return;
      }
      forwardActive?.(message, transfer);
    };
    const waiting = makeReleaseWorker("release-waiting");
    waiting.state = "installed";
    const registration = new FakeRegistration();
    registration.active = active;
    const container = new FakeContainer(registration);
    container.controller = active;
    const client = new ServiceWorkerClient({
      container,
      isDev: false,
      reload: () => {},
      setTimeoutFn: fakeSetTimeout,
      clearTimeoutFn: fakeClearTimeout,
      nowFn: () => now,
    });
    await client.registerEarly();
    registration.waiting = waiting;

    const countReleaseQueries = (worker: FakeWorker) =>
      worker.messages.filter(
        (message) =>
          (message as { type?: string }).type ===
          SW_MESSAGE_TYPES.GET_RELEASE_INFO,
      ).length;

    const firstStatePromise = client.getUpdateState();
    for (let i = 0; i < 10 && countReleaseQueries(active) === 0; i += 1) {
      await Promise.resolve();
    }
    assert.equal(countReleaseQueries(active), 1);
    advanceNow(800);
    const firstState = await firstStatePromise;
    assert.equal(firstState.waiting, true);
    assert.equal(firstState.activeReleaseId, null);
    assert.equal(firstState.waitingReleaseId, null);
    assert.equal(countReleaseQueries(active), 1);
    assert.equal(countReleaseQueries(waiting), 0);

    activeResponsive = true;
    advanceNow(100);
    const duringBackoff = await client.getUpdateState();
    assert.equal(duringBackoff.activeReleaseId, null);
    assert.equal(
      countReleaseQueries(active),
      1,
      "retry is suppressed during the short backoff window",
    );

    advanceNow(200);
    const recovered = await client.getUpdateState();
    assert.equal(recovered.waiting, true);
    assert.equal(recovered.updateAvailable, true);
    assert.equal(recovered.activeReleaseId, "release-active");
    assert.equal(recovered.waitingReleaseId, "release-waiting");
    assert.equal(countReleaseQueries(active), 2);
    assert.equal(countReleaseQueries(waiting), 1);

    const cached = await client.getUpdateState();
    assert.equal(cached.activeReleaseId, "release-active");
    assert.equal(
      countReleaseQueries(active),
      2,
      "successful active release info stays cached",
    );
    assert.equal(countReleaseQueries(waiting), 2);
  });

  it("exposes typed telemetry and release-info queries", async () => {
    const active = makeReleaseWorker("release-active");
    active.state = "activated";
    const registration = new FakeRegistration();
    registration.active = active;
    const container = new FakeContainer(registration);
    container.controller = active;
    const client = new ServiceWorkerClient({
      container,
      isDev: false,
      reload: () => {},
    });

    const release = await client.getReleaseInfo();
    assert.ok(release);
    assert.equal(release.releaseId, "release-active");
    assert.equal(release.releaseSchemaVersion, 1);
    assert.equal(release.precacheCount, 5);
    assert.equal(isSwReleaseSchemaCompatible(release), true);
    assert.equal(
      isSwReleaseSchemaCompatible({ ...release, dataSchemaVersion: 999 }),
      false,
    );
    assert.equal(
      isSwReleaseSchemaCompatible({
        ...release,
        indexSnapshotVersion: PWA_INDEX_SNAPSHOT_VERSION + 1,
      }),
      false,
    );
    assert.equal(isPageReleaseCompatible("release-active", release), true);
    assert.equal(isPageReleaseCompatible("release-stale", release), false);

    const cachedData = await client.getCachedData();
    assert.ok(cachedData);
    assert.equal(shouldPreloadPopularityFromCache(cachedData), true);
    assert.equal(
      shouldPreloadPopularityFromCache({ ...cachedData, cachedUrls: [] }),
      false,
    );
    assert.equal(shouldPreloadPopularityFromCache(null), false);
    const revalidated = await client.revalidateData({ force: true });
    assert.ok(revalidated);
    assert.equal(revalidated.compatible, true);
    assert.equal(revalidated.fetched, true);

    const telemetry = await client.getTelemetry();
    assert.ok(telemetry);
    assert.equal(telemetry.releaseId, "release-active");
    assert.equal(telemetry.navigationRequests, 1);
    assert.equal("regionBufferHits" in telemetry, false);
  });

  it("invokes injected browser-style receiver-checked timers with a valid receiver", async () => {
    const realSetTimeout = globalThis.setTimeout;
    const realClearTimeout = globalThis.clearTimeout;
    const receiverCheckedSetTimeout = function (
      this: unknown,
      ...args: Parameters<typeof setTimeout>
    ): ReturnType<typeof setTimeout> {
      if (this !== undefined && this !== globalThis) {
        throw new TypeError("Illegal invocation");
      }
      return realSetTimeout(...args);
    } as typeof setTimeout;
    const receiverCheckedClearTimeout = function (
      this: unknown,
      ...args: Parameters<typeof clearTimeout>
    ): void {
      if (this !== undefined && this !== globalThis) {
        throw new TypeError("Illegal invocation");
      }
      realClearTimeout(...args);
    } as typeof clearTimeout;

    const active = makeReleaseWorker("release-active");
    active.state = "activated";
    const waiting = makeReleaseWorker("release-waiting");
    waiting.state = "installed";
    const registration = new FakeRegistration();
    registration.active = active;
    registration.waiting = waiting;
    const container = new FakeContainer(registration);
    container.controller = active;
    waiting.onMessage = (message, transfer) => {
      const type = (message as { type?: string }).type;
      if (type === SW_MESSAGE_TYPES.SKIP_WAITING) {
        queueMicrotask(() => {
          registration.waiting = null;
          registration.active = waiting;
          container.controller = waiting;
          container.emit("controllerchange");
        });
        return;
      }
      if (transfer?.[0]) {
        (transfer[0] as MessagePort).postMessage({
          releaseId: "release-waiting",
        });
      }
    };
    const client = new ServiceWorkerClient({
      container,
      isDev: false,
      reload: () => {},
      setTimeoutFn: receiverCheckedSetTimeout,
      clearTimeoutFn: receiverCheckedClearTimeout,
    });

    const release = await client.getReleaseInfo();
    assert.ok(release);
    assert.equal(release.releaseId, "release-active");
    const cachedData = await client.getCachedData();
    assert.ok(cachedData);
    assert.equal(shouldPreloadPopularityFromCache(cachedData), true);
    const telemetry = await client.getTelemetry();
    assert.ok(telemetry);
    assert.equal(telemetry.releaseId, "release-active");
    const revalidated = await client.revalidateData({ force: true });
    assert.ok(revalidated);
    assert.equal(revalidated.compatible, true);
    assert.equal(await client.ensureReady(), true);
    assert.equal(await client.activateWaiting(), true);
  });

  it("invokes default browser-style receiver-checked timers with a valid receiver", async () => {
    const realSetTimeout = globalThis.setTimeout;
    const realClearTimeout = globalThis.clearTimeout;
    const receiverCheckedSetTimeout = function (
      this: unknown,
      ...args: Parameters<typeof setTimeout>
    ): ReturnType<typeof setTimeout> {
      if (this !== undefined && this !== globalThis) {
        throw new TypeError("Illegal invocation");
      }
      return realSetTimeout(...args);
    } as typeof setTimeout;
    const receiverCheckedClearTimeout = function (
      this: unknown,
      ...args: Parameters<typeof clearTimeout>
    ): void {
      if (this !== undefined && this !== globalThis) {
        throw new TypeError("Illegal invocation");
      }
      realClearTimeout(...args);
    } as typeof clearTimeout;

    const active = makeReleaseWorker("release-active");
    active.state = "activated";
    const registration = new FakeRegistration();
    registration.active = active;
    const container = new FakeContainer(registration);
    container.controller = active;
    globalThis.setTimeout = receiverCheckedSetTimeout;
    globalThis.clearTimeout = receiverCheckedClearTimeout;
    try {
      const client = new ServiceWorkerClient({
        container,
        isDev: false,
        reload: () => {},
      });

      const release = await client.getReleaseInfo();
      assert.ok(release);
      assert.equal(release.releaseId, "release-active");
      const cachedData = await client.getCachedData();
      assert.ok(cachedData);
      const telemetry = await client.getTelemetry();
      assert.ok(telemetry);
      const revalidated = await client.revalidateData({ force: true });
      assert.ok(revalidated);
      assert.equal(revalidated.compatible, true);
      assert.equal(await client.ensureReady(), true);
    } finally {
      globalThis.setTimeout = realSetTimeout;
      globalThis.clearTimeout = realClearTimeout;
    }
  });

  it("starts loadIndexBinWithCache promptly while service worker activation is still pending", async () => {
    const originalNavigator = Object.getOwnPropertyDescriptor(
      globalThis,
      "navigator",
    );
    const pendingRegistration = {
      installing: null,
      waiting: null,
      active: null,
      update: async () => undefined,
      addEventListener: () => {},
    };
    const pendingServiceWorker = {
      controller: null,
      ready: new Promise(() => {}),
      register: async () => pendingRegistration,
      getRegistration: async () => pendingRegistration,
      addEventListener: () => {},
      removeEventListener: () => {},
    };
    Object.defineProperty(globalThis, "navigator", {
      value: { serviceWorker: pendingServiceWorker },
      configurable: true,
    });
    try {
      const legacy = new Map<string, unknown>();
      const store: IndexBlobStore = {
        async get<T>(key: string): Promise<T | undefined> {
          return legacy.get(key) as T | undefined;
        },
        async put<T>(key: string, val: T): Promise<void> {
          legacy.set(key, val);
        },
        async prune(prefixes?: readonly string[]): Promise<void> {
          const active = prefixes ?? ["cards-index-"];
          for (const key of [...legacy.keys()]) {
            if (active.some((prefix) => key.startsWith(prefix))) {
              legacy.delete(key);
            }
          }
        },
      };
      const freshBytes = makeIndexRawBytes(0xe1, 2048);
      const startedAt = Date.now();
      let fetchStartedAt = -1;
      const res = await loadIndexBinWithCache({
        store,
        fetchImpl: async () => {
          fetchStartedAt = Date.now();
          return new Response(freshBytes.buffer as ArrayBuffer, {
            status: 200,
            headers: {
              "X-Ygo-Data-Source": "network",
              "X-Ygo-Data-Persisted": "1",
              "X-Ygo-Data-Schema": String(PWA_DATA_SCHEMA_VERSION),
            },
          });
        },
      });
      const elapsed = Date.now() - startedAt;
      assert.equal(res.source, "network-stored");
      assert.equal(res.bytes[4], 0xe1);
      assert.ok(fetchStartedAt >= 0, "index fetch must have started");
      assert.ok(
        fetchStartedAt - startedAt < 400,
        `index fetch waited ${fetchStartedAt - startedAt}ms for pending SW activation`,
      );
      assert.ok(elapsed < 500, `loadIndexBinWithCache took ${elapsed}ms`);
    } finally {
      if (originalNavigator) {
        Object.defineProperty(globalThis, "navigator", originalNavigator);
      } else {
        delete (globalThis as { navigator?: unknown }).navigator;
      }
    }
  });

  it("registers the service worker early in bootstrapApp before route branching and removes late-only scheduling", () => {
    const mainTs = fs.readFileSync(
      fileURLToPath(new URL("../src/main.ts", import.meta.url)),
      "utf8",
    );
    const bootstrapStart = mainTs.indexOf("function bootstrapApp()");
    assert.ok(bootstrapStart >= 0);
    const bootstrapSlice = mainTs.slice(bootstrapStart);
    const registerIndex = bootstrapSlice.indexOf("registerServiceWorkerEarly()");
    const routeBranchIndex = bootstrapSlice.indexOf(
      "if (bootMode === \"home\" && hasStaticHomeLanding)",
    );
    assert.ok(registerIndex >= 0, "bootstrapApp must call registerServiceWorkerEarly()");
    assert.ok(
      routeBranchIndex > registerIndex,
      "early registration must run before the Home/app route branch",
    );
    assert.equal(mainTs.includes("scheduleArtServiceWorkerOnce"), false);
    assert.equal(mainTs.includes("artSwScheduled"), false);
    assert.ok(
      mainTs.includes("scheduleWasmRuntimeCacheWarm") &&
        mainTs.includes("warmHashedRuntimeAsset"),
      "compiled WASM must be warmed into the SW runtime cache for stale-shell boot resilience",
    );
    assert.ok(
      mainTs.includes("recoverFromStaleServiceWorker") &&
        mainTs.includes("activateWaitingServiceWorker"),
      "boot failure and retry must be able to activate a waiting SW after a deployment",
    );
    assert.ok(
      mainTs.includes("adoptWaitingServiceWorkerOnBoot") &&
        mainTs.includes("readPageReleaseId") &&
        mainTs.includes("UPDATE_ADOPTION_STORAGE_KEY") &&
        mainTs.includes("void adoptWaitingServiceWorkerOnBoot()"),
      "boot must coordinate waiting-worker adoption on the next navigation without relying only on a boot failure",
    );
    assert.ok(
      mainTs.includes("subscribeServiceWorkerUpdateState") &&
        mainTs.includes("installWaitingServiceWorkerAdoptionListeners") &&
        mainTs.includes("scheduleWaitingServiceWorkerAdoption") &&
        mainTs.includes("if (state.waiting)"),
      "waiting-worker adoption must be event-driven so a worker reaching waiting after boot is adopted on the same page session",
    );
    assert.ok(
      mainTs.includes("recoverFromStaleServiceWorker({ force: true })") &&
        mainTs.includes("BOOT_RECOVERY_STORAGE_KEY") &&
        mainTs.includes("hasBootRecoveryMarker") &&
        mainTs.includes("setBootRecoveryMarker") &&
        mainTs.includes("clearBootRecoveryMarker") &&
        mainTs.includes("buildCacheBustReloadUrl") &&
        mainTs.includes("stripBootReloadParam") &&
        mainTs.includes("window.location.replace(buildCacheBustReloadUrl())"),
      "boot failure and Retry must retry with a loop-guarded cache-busting reload instead of looping on cached assets",
    );
    assert.equal(
      mainTs.includes("resetStaleBootCaches") ||
        mainTs.includes(".unregister(") ||
        mainTs.includes("caches.delete("),
      false,
      "boot recovery must not delete cached entries or the SW registration on transient failures",
    );
  });

  it("clears the adopted-release guard on every successful static Home boot", () => {
    const mainTs = fs.readFileSync(
      fileURLToPath(new URL("../src/main.ts", import.meta.url)),
      "utf8",
    );
    const branchStart = mainTs.indexOf(
      'if (bootMode === "home" && hasStaticHomeLanding) {',
    );
    assert.ok(branchStart >= 0, "static Home boot branch must exist");
    const branchEnd = mainTs.indexOf(
      "setStaticHomeElementsVisible(false);",
      branchStart,
    );
    assert.ok(branchEnd > branchStart, "static Home branch must end with return");
    const branch = mainTs.slice(branchStart, branchEnd);
    assert.ok(
      branch.includes("clearAdoptedUpdateRelease()"),
      "static Home boot must clear ygo:pwa-update-adopted before returning without mounting",
    );
  });

  it("allows the same waiting release to be activated again after the adopted-release guard is cleared", () => {
    const sessionMap = new Map<string, string>();
    const storage = {
      getItem: (key: string) => sessionMap.get(key) ?? null,
      setItem: (key: string, value: string) => {
        sessionMap.set(key, value);
      },
      removeItem: (key: string) => {
        sessionMap.delete(key);
      },
    };

    setAdoptedUpdateRelease("release-r2", storage);
    assert.equal(
      sessionMap.get(UPDATE_ADOPTION_STORAGE_KEY),
      "release-r2",
    );
    assert.equal(hasAdoptedUpdateRelease("release-r2", storage), true);

    clearAdoptedUpdateRelease(storage);
    assert.equal(sessionMap.get(UPDATE_ADOPTION_STORAGE_KEY), undefined);
    assert.equal(
      hasAdoptedUpdateRelease("release-r2", storage),
      false,
      "a waiting worker with the same releaseId must be adoptable after the guard is cleared",
    );
  });

  it("warms hashed WASM from an open/teed streaming cache response without hanging on cancel", async () => {
    const active = makeReleaseWorker("release-active");
    active.state = "activated";
    const registration = new FakeRegistration();
    registration.active = active;
    const container = new FakeContainer(registration);
    container.controller = active;

    const wasmBytes = new Uint8Array([0x28, 0xb5, 0x2f, 0xfd, 1, 2, 3]);
    const openStreamResponse = () => {
      const stream = new ReadableStream<Uint8Array>({
        start(controller) {
          controller.enqueue(wasmBytes);
          // Intentionally stay open: cloning tees the body and awaiting
          // reader.cancel() would wait forever for this sibling to close.
        },
      });
      return new Response(stream, {
        status: 200,
        headers: { "Content-Type": "application/zstd" },
      });
    };
    let fetches = 0;
    const fetchFn = (async () => {
      fetches += 1;
      return openStreamResponse();
    }) as typeof fetch;

    const url = "/assets/ygo_psct_wasm_bg.wasm-ccc.zst";
    const warmed = await withTestTimeout(
      warmHashedRuntimeAsset(url, {
        container,
        cacheStorage: {
          async open() {
            return {
              async match(): Promise<Response | undefined> {
                return openStreamResponse();
              },
            };
          },
        },
        fetchFn,
      }),
      "open streaming cache response must not hang warmHashedRuntimeAsset",
      1000,
    );
    assert.equal(warmed, true);
    assert.equal(fetches, 0, "valid streamed cache bytes must not refetch");

    const networkWarmed = await withTestTimeout(
      warmHashedRuntimeAsset(url, {
        container,
        cacheStorage: {
          async open() {
            return { async match(): Promise<Response | undefined> { return undefined; } };
          },
        },
        fetchFn: (async () =>
          new Response(wasmBytes, {
            status: 200,
            headers: { "Content-Type": "application/zstd" },
          })) as typeof fetch,
      }),
      "network streaming warm must complete without cancel stall",
      1000,
    );
    assert.equal(networkWarmed, true);
  });

  it("warms the hashed WASM runtime cache through the controlling SW without redundant fetches", async () => {
    const active = makeReleaseWorker("release-active");
    active.state = "activated";
    const registration = new FakeRegistration();
    registration.active = active;
    const container = new FakeContainer(registration);
    container.controller = active;

    const wasmBytes = new Uint8Array([0x28, 0xb5, 0x2f, 0xfd, 1, 2, 3]);
    const validWasmResponse = () =>
      new Response(wasmBytes, {
        status: 200,
        headers: { "Content-Type": "application/zstd" },
      });
    let stored = false;
    const opens: string[] = [];
    const cacheStorage = {
      async open(name: string) {
        opens.push(name);
        return {
          async match(): Promise<Response | undefined> {
            return stored ? validWasmResponse() : undefined;
          },
        };
      },
    };
    const fetches: Array<{ url: string; cache?: RequestCache }> = [];
    const fetchFn = (async (input: RequestInfo | URL, init?: RequestInit) => {
      fetches.push({ url: String(input), cache: init?.cache });
      stored = true;
      return validWasmResponse();
    }) as typeof fetch;

    const url = "/assets/ygo_psct_wasm_bg.wasm-ccc.zst";
    assert.equal(
      await warmHashedRuntimeAsset(url, {
        container,
        cacheStorage,
        fetchFn,
      }),
      true,
    );
    assert.deepEqual(opens, [PWA_WASM_ASSET_CACHE_NAME]);
    assert.deepEqual(fetches, [{ url, cache: "force-cache" }]);

    assert.equal(
      await warmHashedRuntimeAsset(url, {
        container,
        cacheStorage,
        fetchFn,
      }),
      true,
    );
    assert.equal(fetches.length, 1, "already-cached WASM must skip the fetch");

    const noController = new FakeContainer(new FakeRegistration());
    assert.equal(
      await warmHashedRuntimeAsset(url, {
        container: noController,
        cacheStorage,
        fetchFn,
      }),
      false,
    );
    assert.equal(fetches.length, 1);

    const poisonedCacheStorage = {
      async open() {
        return {
          async match(): Promise<Response | undefined> {
            return new Response("upstream proxy error", {
              status: 200,
              headers: { "Content-Type": "text/plain; charset=utf-8" },
            });
          },
        };
      },
    };
    let poisonedFetches = 0;
    const poisonedFetchFn = (async () => {
      poisonedFetches += 1;
      return validWasmResponse();
    }) as typeof fetch;
    assert.equal(
      await warmHashedRuntimeAsset(url, {
        container,
        cacheStorage: poisonedCacheStorage,
        fetchFn: poisonedFetchFn,
      }),
      true,
    );
    assert.equal(
      poisonedFetches,
      1,
      "a poisoned cached WASM entry must be treated as a miss and refetched",
    );

    const invalidFetchFn = (async () =>
      new Response("upstream proxy error", {
        status: 200,
        headers: { "Content-Type": "application/octet-stream" },
      })) as typeof fetch;
    assert.equal(
      await warmHashedRuntimeAsset(url, {
        container,
        cacheStorage: {
          async open() {
            return { async match(): Promise<Response | undefined> { return undefined; } };
          },
        },
        fetchFn: invalidFetchFn,
      }),
      false,
      "invalid MIME/magic WASM payloads must not be reported as warmed",
    );

    const rawWasmUrl = "/assets/ygo_psct_wasm_bg-bbb.wasm";
    const rawWasmBytes = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 1, 0, 0, 0]);
    const rawWasmFetchFn = (async () =>
      new Response(rawWasmBytes, {
        status: 200,
        headers: { "Content-Type": "application/wasm" },
      })) as typeof fetch;
    assert.equal(
      await warmHashedRuntimeAsset(rawWasmUrl, {
        container,
        cacheStorage: {
          async open() {
            return { async match(): Promise<Response | undefined> { return undefined; } };
          },
        },
        fetchFn: rawWasmFetchFn,
      }),
      true,
    );
  });

  it("does not cache a false ensureReady result and retries once the controller arrives", async () => {
    const active = makeReleaseWorker("release-active");
    active.state = "activated";
    const registration = new FakeRegistration();
    registration.active = active;
    const container = new FakeContainer(registration);
    const timers = new Map<number, () => void>();
    let nextTimerId = 1;
    const client = new ServiceWorkerClient({
      container,
      isDev: false,
      reload: () => {},
      setTimeoutFn: ((fn: () => void) => {
        const id = nextTimerId;
        nextTimerId += 1;
        timers.set(id, fn);
        return id as unknown as ReturnType<typeof setTimeout>;
      }) as unknown as typeof setTimeout,
      clearTimeoutFn: ((id: ReturnType<typeof setTimeout>) => {
        timers.delete(id as unknown as number);
      }) as typeof clearTimeout,
    });

    const first = client.ensureReady();
    await new Promise((resolve) => setTimeout(resolve, 0));
    assert.equal(timers.size, 1, "controller wait timer must be pending");
    for (const callback of [...timers.values()]) {
      callback();
    }
    timers.clear();
    assert.equal(await first, false);

    container.controller = active;
    assert.equal(
      await client.ensureReady(),
      true,
      "a failed readiness check must not be cached forever",
    );
  });

  it("retries the runtime asset warm path after a failed attempt when controllerchange arrives", async () => {
    let controllerPresent = false;
    let warmCalls = 0;
    let readyCalls = 0;
    const controller = { listener: null as (() => void) | null };
    const schedule = createRuntimeAssetWarmScheduler({
      warm: async () => {
        warmCalls += 1;
        return controllerPresent;
      },
      ensureReady: async () => {
        readyCalls += 1;
        return controllerPresent;
      },
      subscribeControllerChange: (listener) => {
        controller.listener = listener;
      },
    });
    const controllerListener = controller.listener;
    assert.ok(controllerListener);
    schedule();
    schedule();
    await new Promise((resolve) => setTimeout(resolve, 0));
    assert.equal(warmCalls, 1);
    assert.equal(readyCalls, 1);

    controllerPresent = true;
    controllerListener();
    await new Promise((resolve) => setTimeout(resolve, 0));
    assert.equal(warmCalls, 2);
    assert.equal(readyCalls, 1);

    schedule();
    await new Promise((resolve) => setTimeout(resolve, 0));
    assert.equal(warmCalls, 2, "successful warm results remain cached");
  });

  it("gates hashed WASM and runtime asset scheduler warming under offline, Save-Data, 2G, and low-quota pressure", async () => {
    const active = makeReleaseWorker("release-active");
    active.state = "activated";
    const registration = new FakeRegistration();
    registration.active = active;
    const container = new FakeContainer(registration);
    container.controller = active;
    const wasmBytes = new Uint8Array([0x28, 0xb5, 0x2f, 0xfd, 1, 2, 3]);
    const url = "/assets/ygo_psct_wasm_bg.wasm-ccc.zst";
    let fetchCalls = 0;
    const fetchFn = (async () => {
      fetchCalls += 1;
      return new Response(wasmBytes, {
        status: 200,
        headers: { "Content-Type": "application/zstd" },
      });
    }) as typeof fetch;
    const emptyCache = {
      async open() {
        return {
          async match(): Promise<Response | undefined> {
            return undefined;
          },
        };
      },
    };
    const pressureCases: Array<{
      label: string;
      online: boolean;
      connection: { saveData: boolean; effectiveType: string };
      estimate: { quota: number; usage: number };
    }> = [
      {
        label: "offline",
        online: false,
        connection: { saveData: false, effectiveType: "4g" },
        estimate: { quota: 100_000_000, usage: 1_000_000 },
      },
      {
        label: "save-data",
        online: true,
        connection: { saveData: true, effectiveType: "4g" },
        estimate: { quota: 100_000_000, usage: 1_000_000 },
      },
      {
        label: "2g",
        online: true,
        connection: { saveData: false, effectiveType: "2g" },
        estimate: { quota: 100_000_000, usage: 1_000_000 },
      },
      {
        label: "slow-2g",
        online: true,
        connection: { saveData: false, effectiveType: "slow-2g" },
        estimate: { quota: 100_000_000, usage: 1_000_000 },
      },
      {
        label: "low-quota",
        online: true,
        connection: { saveData: false, effectiveType: "4g" },
        estimate: { quota: 1000, usage: 999 },
      },
    ];
    for (const scenario of pressureCases) {
      fetchCalls = 0;
      const warmed = await warmHashedRuntimeAsset(url, {
        container,
        cacheStorage: emptyCache,
        fetchFn,
        online: scenario.online,
        connection: scenario.connection,
        estimate: scenario.estimate,
      });
      assert.equal(
        warmed,
        false,
        `${scenario.label}: hashed WASM speculative warm must be gated`,
      );
      assert.equal(
        fetchCalls,
        0,
        `${scenario.label}: hashed WASM must not fetch when gated`,
      );
      let warmCalls = 0;
      let readyCalls = 0;
      const schedule = createRuntimeAssetWarmScheduler({
        warm: async () => {
          warmCalls += 1;
          return true;
        },
        ensureReady: async () => {
          readyCalls += 1;
          return true;
        },
        online: scenario.online,
        connection: scenario.connection,
        estimate: scenario.estimate,
      });
      schedule();
      await new Promise((resolve) => setTimeout(resolve, 0));
      assert.equal(
        warmCalls,
        0,
        `${scenario.label}: scheduler must not invoke warm when gated`,
      );
      assert.equal(
        readyCalls,
        0,
        `${scenario.label}: scheduler must not wait for readiness when gated`,
      );
    }
    fetchCalls = 0;
    const healthyWarmed = await warmHashedRuntimeAsset(url, {
      container,
      cacheStorage: emptyCache,
      fetchFn,
      online: true,
      connection: { saveData: false, effectiveType: "4g" },
      estimate: { quota: 100_000_000, usage: 1_000_000 },
    });
    assert.equal(healthyWarmed, true);
    assert.equal(fetchCalls, 1);
    let cachedFetches = 0;
    const cachedWarmed = await warmHashedRuntimeAsset(url, {
      container,
      cacheStorage: {
        async open() {
          return {
            async match(): Promise<Response | undefined> {
              return new Response(wasmBytes, {
                status: 200,
                headers: { "Content-Type": "application/zstd" },
              });
            },
          };
        },
      },
      fetchFn: (async () => {
        cachedFetches += 1;
        return new Response(wasmBytes, {
          status: 200,
          headers: { "Content-Type": "application/zstd" },
        });
      }) as typeof fetch,
      online: false,
      connection: { saveData: true },
      estimate: { quota: 1000, usage: 999 },
    });
    assert.equal(
      cachedWarmed,
      true,
      "already-cached runtime asset must be recognized offline without network access",
    );
    assert.equal(cachedFetches, 0);
  });

  it("gates production-default client warming by the raw storage estimate without scanning obsolete artwork caches", async () => {
    const active = makeReleaseWorker("release-active");
    active.state = "activated";
    const registration = new FakeRegistration();
    registration.active = active;
    const container = new FakeContainer(registration);
    container.controller = active;

    const wasmBytes = new Uint8Array([0x28, 0xb5, 0x2f, 0xfd, 1, 2, 3]);
    const wasmUrl = "/assets/ygo_psct_wasm_bg.wasm-ccc.zst";
    const makeOpaqueArtwork = () => {
      const response = new Response(new Uint8Array([0xff, 0xd8, 0xff, 0xe0]), {
        status: 200,
        headers: { "Content-Type": "image/jpeg" },
      });
      Object.defineProperty(response, "type", {
        configurable: true,
        value: "opaque",
      });
      return response;
    };
    const artworkEntries = new Map<string, Response>([
      [
        "https://images.ygoprodeck.com/images/cards_cropped/70000001.jpg",
        makeOpaqueArtwork(),
      ],
      [
        "https://images.ygoprodeck.com/images/cards_cropped/70000002.jpg",
        makeOpaqueArtwork(),
      ],
    ]);
    const originalArtworkEntries = Array.from(artworkEntries.keys()).sort();
    let artworkOpenCalls = 0;
    let wasmCacheEntry: Response | undefined;
    const wasmCache = {
      async match(): Promise<Response | undefined> {
        return wasmCacheEntry;
      },
    };
    const cacheStorage = {
      async open(name: string) {
        if (name === PWA_ART_CACHE_NAME) {
          artworkOpenCalls += 1;
          return {
            async match(input: string): Promise<Response | undefined> {
              return artworkEntries.get(String(input));
            },
            async keys(): Promise<string[]> {
              return Array.from(artworkEntries.keys());
            },
          };
        }
        return wasmCache;
      },
    };

    const originalNavigator = Object.getOwnPropertyDescriptor(
      globalThis,
      "navigator",
    );
    const storageEstimate = {
      quota: 8_000_000,
      usage: 500_000,
    };
    Object.defineProperty(globalThis, "navigator", {
      configurable: true,
      value: {
        onLine: true,
        connection: { saveData: false, effectiveType: "4g" },
        storage: {
          async estimate() {
            return { ...storageEstimate };
          },
        },
      },
    });
    try {
      let fetchCalls = 0;
      const fetchFn = (async () => {
        fetchCalls += 1;
        return new Response(wasmBytes, {
          status: 200,
          headers: { "Content-Type": "application/zstd" },
        });
      }) as typeof fetch;

      assert.equal(
        await warmHashedRuntimeAsset(wasmUrl, {
          container,
          cacheStorage,
          fetchFn,
        }),
        true,
        "healthy raw storage estimate must allow production-default WASM warming",
      );
      assert.equal(fetchCalls, 1);

      let warmCalls = 0;
      let readyCalls = 0;
      const schedule = createRuntimeAssetWarmScheduler({
        warm: async () => {
          warmCalls += 1;
          return true;
        },
        ensureReady: async () => {
          readyCalls += 1;
          return true;
        },
        cacheStorage,
      });
      schedule();
      for (let i = 0; i < 20; i += 1) {
        await new Promise((resolve) => setTimeout(resolve, 0));
      }
      assert.equal(warmCalls, 1, "scheduler must warm while reported storage stays healthy");
      assert.equal(readyCalls, 0, "a successful warm does not need readiness retry");
      assert.equal(fetchCalls, 1);

      // Genuine low remaining quota (usage near quota) gates speculative warming.
      storageEstimate.quota = 8_000_000;
      storageEstimate.usage = 7_500_000;
      fetchCalls = 0;
      assert.equal(
        await warmHashedRuntimeAsset(wasmUrl, {
          container,
          cacheStorage,
          fetchFn,
        }),
        false,
        "genuinely low remaining raw quota must gate production-default WASM warming",
      );
      assert.equal(fetchCalls, 0);
      warmCalls = 0;
      readyCalls = 0;
      const lowQuotaSchedule = createRuntimeAssetWarmScheduler({
        warm: async () => {
          warmCalls += 1;
          return true;
        },
        ensureReady: async () => {
          readyCalls += 1;
          return true;
        },
        cacheStorage,
      });
      lowQuotaSchedule();
      for (let i = 0; i < 20; i += 1) {
        await new Promise((resolve) => setTimeout(resolve, 0));
      }
      assert.equal(warmCalls, 0, "scheduler must not warm under genuine quota pressure");
      assert.equal(readyCalls, 0);
      assert.equal(fetchCalls, 0);

      wasmCacheEntry = new Response(wasmBytes, {
        status: 200,
        headers: { "Content-Type": "application/zstd" },
      });
      assert.equal(
        await warmHashedRuntimeAsset(wasmUrl, {
          container,
          cacheStorage,
          fetchFn,
        }),
        true,
        "already-cached runtime assets must remain recognized under storage pressure",
      );
      assert.equal(fetchCalls, 0);
      assert.deepEqual(
        Array.from(artworkEntries.keys()).sort(),
        originalArtworkEntries,
        "gating must never delete existing valid opaque artwork entries",
      );
      assert.equal(
        artworkOpenCalls,
        0,
        "client warm gating must not open the obsolete artwork cache",
      );
    } finally {
      if (originalNavigator) {
        Object.defineProperty(globalThis, "navigator", originalNavigator);
      } else {
        delete (globalThis as { navigator?: unknown }).navigator;
      }
    }
  });

  it("never scans obsolete cached artwork during speculative warm gating or artwork warm requests", async () => {
    let openCalls = 0;
    let keysCalls = 0;
    let matchCalls = 0;
    const cachedKeys = Array.from(
      { length: 400 },
      (_, index) =>
        `https://images.ygoprodeck.com/images/cards_cropped/${70000000 + index}.jpg`,
    );
    const makeOpaqueResponse = () => {
      const response = new Response(new Uint8Array([0xff, 0xd8, 0xff, 0xe0]), {
        status: 200,
        headers: { "Content-Type": "image/jpeg" },
      });
      Object.defineProperty(response, "type", {
        configurable: true,
        value: "opaque",
      });
      return response;
    };
    const cacheStorage = {
      async open(_name: string) {
        openCalls += 1;
        return {
          async match(_key: string): Promise<Response | undefined> {
            matchCalls += 1;
            await new Promise((resolve) => setTimeout(resolve, 1));
            return makeOpaqueResponse();
          },
          async keys(): Promise<string[]> {
            keysCalls += 1;
            return [...cachedKeys];
          },
        };
      },
    };
    const estimate = { quota: 1_000_000_000, usage: 1_000_000 };
    const healthyConnection = { saveData: false, effectiveType: "4g" };

    let warmCalls = 0;
    const scheduleHealthy = createRuntimeAssetWarmScheduler({
      warm: async () => {
        warmCalls += 1;
        return true;
      },
      ensureReady: async () => true,
      online: true,
      connection: healthyConnection,
      estimate,
      cacheStorage,
    });
    scheduleHealthy();
    for (let i = 0; i < 10; i += 1) {
      await new Promise((resolve) => setTimeout(resolve, 0));
    }
    assert.equal(warmCalls, 1);
    assert.equal(
      matchCalls,
      0,
      "speculative warm gating must not scan cached artwork",
    );
    assert.equal(openCalls, 0);
    assert.equal(keysCalls, 0);

    const home = await warmHomeAssetCacheUrls(
      ["/images/home/dragoon/effect-breakdown.webp"],
      {
        online: true,
        connection: healthyConnection,
        estimate,
        cacheStorage,
        client: {
          warmHomeAssets: async (urls: readonly string[]) => ({
            releaseId: "release-test",
            requested: urls.length,
            total: urls.length,
            cached: 0,
            fetched: urls.length,
            failed: 0,
            cachedUrls: [],
            fetchedUrls: [...urls],
            failedUrls: [],
            rejectedUrls: [],
          }),
        },
      },
    );
    assert.ok(home);
    const bootcamp = await warmBootcampOfflineAssets({
      online: true,
      connection: healthyConnection,
      estimate,
      cacheStorage,
      client: {
        warmBootcamp: async () => ({
          releaseId: "release-test",
          total: 1,
          cached: 0,
          fetched: 1,
          failed: 0,
        }),
      },
    });
    assert.ok(bootcamp);
    const artwork = await warmArtworkCacheUrls(
      ["https://images.ygoprodeck.com/images/cards_cropped/89631139.jpg"],
      {
        online: true,
        connection: healthyConnection,
        estimate,
        cacheStorage,
      },
    );
    assert.deepEqual(artwork, {
      total: 1,
      cached: 0,
      fetched: 0,
      failed: 0,
      skipped: true,
    });
    assert.equal(
      matchCalls,
      0,
      "all speculative warm paths must perform zero artwork cache reads",
    );
    assert.equal(keysCalls, 0, "all speculative warm paths must not enumerate cache keys");
    assert.equal(openCalls, 0, "speculative warm gating must not open the artwork cache");
  });

  it("serves a self-unregistering no-store stub for /sw.js in dev mode and passes other URLs through", () => {
    const invoke = (devMode: boolean, url: string) => {
      let nextCalled = false;
      const headers = new Map<string, string>();
      let status = 200;
      let body = "";
      const req = {
        method: "GET",
        url,
        headers: {},
      } as unknown as IncomingMessage;
      const res = {
        get statusCode() {
          return status;
        },
        set statusCode(value: number) {
          status = value;
        },
        setHeader(name: string, value: unknown) {
          headers.set(name.toLowerCase(), String(value));
        },
        end(chunk?: unknown) {
          if (chunk != null) {
            body = Buffer.from(chunk as Uint8Array).toString("utf8");
          }
        },
      } as unknown as ServerResponse;
      handleServiceWorkerMiddleware(devMode)(req, res, () => {
        nextCalled = true;
      });
      return { nextCalled, status, headers, body };
    };

    const devSw = invoke(true, "/sw.js?x=1");
    assert.equal(devSw.nextCalled, false);
    assert.equal(devSw.status, 200);
    assert.equal(devSw.headers.get("cache-control"), "no-store");
    assert.equal(devSw.headers.get("content-type"), "application/javascript; charset=utf-8");
    assert.equal(devSw.body.includes("self.registration.unregister"), true);
    assert.equal(devSw.body.includes("RELEASE_ID"), false);

    const passthrough = invoke(false, "/assets/index.js");
    assert.equal(passthrough.nextCalled, true);
  });

  it("returns 404 for missing file-like assets instead of preview SPA HTML and keeps routes on SPA fallback", () => {
    const invoke = (url: string) => {
      let nextCalled = false;
      const headers = new Map<string, string>();
      let status = 200;
      let body = "";
      const req = {
        method: "GET",
        url,
        headers: {},
      } as unknown as IncomingMessage;
      const res = {
        get statusCode() {
          return status;
        },
        set statusCode(value: number) {
          status = value;
        },
        setHeader(name: string, value: unknown) {
          headers.set(name.toLowerCase(), String(value));
        },
        end(chunk?: unknown) {
          if (chunk != null) {
            body = Buffer.from(chunk as Uint8Array).toString("utf8");
          }
        },
      } as unknown as ServerResponse;
      handleMissingStaticAssetMiddleware(req, res, () => {
        nextCalled = true;
      });
      return { nextCalled, status, headers, body };
    };

    const missingWasm = invoke("/assets/ygo_psct_wasm_bg.wasm-deadbeef.zst");
    assert.equal(missingWasm.nextCalled, false);
    assert.equal(missingWasm.status, 404);
    assert.equal(missingWasm.headers.get("content-type"), "text/plain; charset=utf-8");
    assert.equal(missingWasm.headers.get("cache-control"), "no-store");
    assert.equal(missingWasm.body.includes("<!doctype html"), false);

    const missingJs = invoke("/assets/index-deadbeef.js");
    assert.equal(missingJs.status, 404);

    const route = invoke("/studio");
    assert.equal(route.nextCalled, true);
    const cardRoute = invoke("/card/89631139");
    assert.equal(cardRoute.nextCalled, true);
    const existingCss = invoke("/home.css");
    assert.equal(existingCss.nextCalled, true);
  });

  it("coherently exposes valid manifest icons, start_url, and root scope", () => {
    const manifestPath = fileURLToPath(
      new URL("../public/site.webmanifest", import.meta.url),
    );
    const manifest = JSON.parse(fs.readFileSync(manifestPath, "utf8")) as {
      id?: string;
      start_url: string;
      scope: string;
      display?: string;
      display_override?: string[];
      categories?: string[];
      icons: Array<{ src: string; sizes?: string; type?: string; purpose?: string }>;
      shortcuts?: Array<{
        url: string;
        icons?: Array<{ src: string; sizes?: string; type?: string }>;
      }>;
      screenshots?: Array<{
        src: string;
        sizes?: string;
        type?: string;
        form_factor?: string;
        label?: string;
      }>;
    };
    const publicPath = (src: string): string =>
      fileURLToPath(new URL(`../public${src}`, import.meta.url));
    const pngDimensions = (filePath: string): { width: number; height: number } => {
      const bytes = fs.readFileSync(filePath);
      assert.ok(bytes.length >= 24, `not a PNG: ${filePath}`);
      const signature = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
      for (let i = 0; i < signature.length; i += 1) {
        assert.equal(bytes[i], signature[i], `invalid PNG signature: ${filePath}`);
      }
      return {
        width: bytes.readUInt32BE(16),
        height: bytes.readUInt32BE(20),
      };
    };
    const webpDimensions = (filePath: string): { width: number; height: number } => {
      const bytes = fs.readFileSync(filePath);
      assert.ok(bytes.length >= 30, `not a WebP: ${filePath}`);
      assert.equal(bytes.toString("ascii", 0, 4), "RIFF", `invalid WebP RIFF header: ${filePath}`);
      assert.equal(bytes.toString("ascii", 8, 12), "WEBP", `invalid WebP signature: ${filePath}`);
      const chunk = bytes.toString("ascii", 12, 16);
      if (chunk === "VP8X") {
        return {
          width: 1 + bytes.readUIntLE(24, 3),
          height: 1 + bytes.readUIntLE(27, 3),
        };
      }
      if (chunk === "VP8 ") {
        assert.equal(bytes[23], 0x9d, `invalid VP8 start code: ${filePath}`);
        assert.equal(bytes[24], 0x01, `invalid VP8 start code: ${filePath}`);
        assert.equal(bytes[25], 0x2a, `invalid VP8 start code: ${filePath}`);
        return {
          width: bytes.readUInt16LE(26) & 0x3fff,
          height: bytes.readUInt16LE(28) & 0x3fff,
        };
      }
      if (chunk === "VP8L") {
        assert.equal(bytes[20], 0x2f, `invalid VP8L signature: ${filePath}`);
        const bits = bytes.readUInt32LE(21);
        return { width: 1 + (bits & 0x3fff), height: 1 + ((bits >> 14) & 0x3fff) };
      }
      throw new Error(`unsupported WebP chunk ${chunk}: ${filePath}`);
    };
    assert.equal(manifest.id, "/");
    assert.equal(manifest.start_url, "/");
    assert.equal(manifest.scope, "/");
    assert.equal(manifest.display, "standalone");
    assert.ok(
      Array.isArray(manifest.display_override) &&
        manifest.display_override.includes("standalone"),
      "display_override must include standalone",
    );
    assert.ok(
      Array.isArray(manifest.categories) && manifest.categories.length > 0,
      "categories must be populated",
    );
    assert.ok(manifest.icons.length >= 3);
    assert.equal(
      manifest.icons.some((icon) => icon.src === "/favicon.svg"),
      false,
      "manifest icons must not reference /favicon.svg (SVG manifest icons trigger installability failures)",
    );
    for (const icon of manifest.icons) {
      const iconPath = publicPath(icon.src);
      assert.equal(
        fs.existsSync(iconPath),
        true,
        `manifest icon missing: ${icon.src}`,
      );
      if (icon.type === "image/png" && icon.sizes && /^\d+x\d+$/.test(icon.sizes)) {
        const [expectedWidth, expectedHeight] = icon.sizes
          .split("x")
          .map((value) => Number(value));
        const dims = pngDimensions(iconPath);
        assert.equal(dims.width, expectedWidth, `icon width mismatch: ${icon.src}`);
        assert.equal(dims.height, expectedHeight, `icon height mismatch: ${icon.src}`);
      }
    }
    const maskableIcons = manifest.icons.filter((icon) =>
      (icon.purpose ?? "").split(/\s+/).includes("maskable"),
    );
    for (const size of ["192x192", "512x512"]) {
      const match = maskableIcons.find((icon) => icon.sizes === size);
      assert.ok(match, `missing maskable ${size} icon`);
      assert.equal(match.type, "image/png");
    }
    const anyIcons = manifest.icons.filter((icon) =>
      (icon.purpose ?? "any").split(/\s+/).includes("any"),
    );
    assert.ok(
      anyIcons.some((icon) => icon.sizes === "512x512" && icon.type === "image/png"),
      "missing 512x512 any-purpose icon",
    );
    assert.ok(Array.isArray(manifest.shortcuts));
    const shortcutUrls = manifest.shortcuts.map((shortcut) => shortcut.url).sort();
    assert.deepEqual(shortcutUrls, ["/bootcamp", "/browse", "/studio"]);
    for (const shortcut of manifest.shortcuts) {
      assert.ok(Array.isArray(shortcut.icons) && shortcut.icons.length > 0);
      for (const icon of shortcut.icons) {
        assert.equal(
          fs.existsSync(publicPath(icon.src)),
          true,
          `shortcut icon missing: ${icon.src}`,
        );
      }
    }
    assert.ok(
      Array.isArray(manifest.screenshots) && manifest.screenshots.length >= 2,
      "manifest must provide desktop (wide) and mobile screenshots for richer install UI",
    );
    const screenshots = manifest.screenshots ?? [];
    assert.ok(
      screenshots.some((screenshot) => screenshot.form_factor === "wide"),
      "manifest needs at least one wide/form_factor=wide screenshot for desktop install UI",
    );
    assert.ok(
      screenshots.some((screenshot) => screenshot.form_factor !== "wide"),
      "manifest needs at least one mobile screenshot whose form_factor is omitted or not wide",
    );
    for (const screenshot of screenshots) {
      const screenshotPath = publicPath(screenshot.src);
      assert.equal(
        fs.existsSync(screenshotPath),
        true,
        `manifest screenshot missing: ${screenshot.src}`,
      );
      assert.ok(
        screenshot.src.startsWith("/images/home/dragoon/"),
        `manifest screenshots must reuse existing dragoon Home artwork: ${screenshot.src}`,
      );
      assert.ok(
        screenshot.type === "image/webp" || screenshot.type === "image/png",
        `manifest screenshot type must be image/webp or image/png: ${screenshot.src}`,
      );
      assert.ok(
        typeof screenshot.sizes === "string" && /^\d+x\d+$/.test(screenshot.sizes),
        `manifest screenshot sizes must be WxH: ${screenshot.src}`,
      );
      const [expectedWidth, expectedHeight] = screenshot.sizes
        .split("x")
        .map((value) => Number(value));
      const dims =
        screenshot.type === "image/png"
          ? pngDimensions(screenshotPath)
          : webpDimensions(screenshotPath);
      assert.equal(dims.width, expectedWidth, `screenshot width mismatch: ${screenshot.src}`);
      assert.equal(dims.height, expectedHeight, `screenshot height mismatch: ${screenshot.src}`);
      assert.equal(
        isDefaultPrecacheAsset(
          classifyPwaAssetUrl(screenshot.src),
          screenshot.src,
        ),
        false,
        `manifest screenshots must never be precached: ${screenshot.src}`,
      );
    }
    const html = fs.readFileSync(
      fileURLToPath(new URL("../index.html", import.meta.url)),
      "utf8",
    );
    assert.ok(html.includes('rel="manifest" href="/site.webmanifest"'));
    const faviconLink = html.match(/<link[^>]+rel="icon"[^>]+href="([^"]+)"/);
    assert.ok(faviconLink, "index.html must declare an icon link");
    for (const match of html.matchAll(/<link[^>]+rel="(?:icon|shortcut icon|apple-touch-icon)"[^>]*>/g)) {
      const href = match[0].match(/href="([^"]+)"/)?.[1];
      if (href?.startsWith("/")) {
        assert.equal(
          fs.existsSync(publicPath(href)),
          true,
          `index.html icon link target missing: ${href}`,
        );
      }
    }
    assert.ok(html.includes('name="apple-mobile-web-app-capable" content="yes"'));
    assert.ok(
      html.includes('name="apple-mobile-web-app-status-bar-style" content="black-translucent"'),
    );
    assert.ok(html.includes('name="apple-mobile-web-app-title" content="YGO Card Compiler"'));
  });
});

describe("PWA cache retention, Bootcamp offline warming, and artwork resilience", () => {
  function staticKeyOf(entry: PwaAssetCatalogEntry): string {
    return `${ORIGIN}${entry.url}?__ygo_static_rev=${encodeURIComponent(
      entry.revision,
    )}&__ygo_static_schema=${PWA_RELEASE_SCHEMA_VERSION}`;
  }

  it("routes Bootcamp lesson deep links to the cached app shell instead of static asset handling", async () => {
    const { files, swSource } = makeCatalog();
    const shellHtml = shellHtmlOf(files);
    const harness = createSwHarness(swSource, shellHtml);
    await harness.dispatchInstall();
    for (const path of [
      "/bootcamp",
      "/bootcamp/summoning",
      "/bootcamp/summoning/link-emz-colinking",
      "/bootcamp/chains/chains-lifo?q=ash",
    ]) {
      const { response, waitUntil } = await harness.dispatchFetch({
        url: path,
        mode: "navigate",
      });
      assert.ok(response, `expected navigation response for ${path}`);
      assert.equal(response.status, 200);
      assert.equal(await response.text(), shellHtml);
      await waitUntil;
    }
  });

  it("warms every Bootcamp static dependency once and is idempotent with zero extra fetches", async () => {
    const files = [
      ...makeSourceFiles(),
      {
        url: "/bootcamp/chain-blocking.svg",
        bytes: utf8("<svg></svg>"),
      },
      {
        url: "/bootcamp/psct-formula.svg",
        bytes: utf8("<svg></svg>"),
      },
    ];
    const artifacts = buildPwaReleaseArtifacts(files);
    const swSource = renderServiceWorker(SW_TEMPLATE, artifacts.catalog, {
      indexSnapshotVersion: PWA_INDEX_SNAPSHOT_VERSION,
    });
    const harness = createSwHarness(swSource, shellHtmlOf(artifacts.files));
    await harness.dispatchInstall();
    const warmEntries = artifacts.catalog.entries.filter((entry) =>
      ["bootcamp", "s10", "font"].includes(entry.kind),
    );
    assert.ok(warmEntries.length >= 5);

    // Pre-existing valid bytes for one Bootcamp asset must be retained, not refetched.
    const retainedEntry = warmEntries.find(
      (entry) => entry.kind === "bootcamp",
    );
    assert.ok(retainedEntry);
    const retainedBytes = new Uint8Array(
      files.find((file) => file.url === retainedEntry.url)?.bytes ?? [],
    );
    await harness.seedCache(PWA_STATIC_ASSET_CACHE_NAME, {
      [staticKeyOf(retainedEntry)]: new Response(new Uint8Array(retainedBytes), {
        status: 200,
        headers: { "Content-Type": "image/svg+xml" },
      }),
    });
    harness.fetchCalls.length = 0;

    const first = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_BOOTCAMP,
    });
    await first.waitUntil;
    const firstPayload = first.portMessages[0] as {
      total: number;
      cached: number;
      fetched: number;
      failed: number;
    };
    assert.equal(firstPayload.total, warmEntries.length);
    assert.equal(firstPayload.cached, 1);
    assert.equal(firstPayload.fetched, warmEntries.length - 1);
    assert.equal(firstPayload.failed, 0);
    const staticCache = harness.caches.get(PWA_STATIC_ASSET_CACHE_NAME);
    assert.ok(staticCache);
    for (const entry of warmEntries) {
      const cached = await staticCache.match(staticKeyOf(entry));
      assert.ok(cached, `expected warmed asset ${entry.url}`);
      assert.equal(cached.status, 200);
    }
    const retainedCached = await staticCache.match(staticKeyOf(retainedEntry));
    assert.ok(retainedCached);
    assert.deepEqual(
      Array.from(new Uint8Array(await retainedCached.arrayBuffer())),
      Array.from(retainedBytes),
    );

    harness.fetchCalls.length = 0;
    const second = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_BOOTCAMP,
    });
    await second.waitUntil;
    const secondPayload = second.portMessages[0] as {
      cached: number;
      fetched: number;
      failed: number;
    };
    assert.equal(secondPayload.cached, warmEntries.length);
    assert.equal(secondPayload.fetched, 0);
    assert.equal(secondPayload.failed, 0);
    assert.equal(harness.fetchCalls.length, 0);
  });

  it("Bootcamp warming tolerates individual failures and never removes valid cached entries", async () => {
    const files = [
      ...makeSourceFiles(),
      {
        url: "/bootcamp/chain-blocking.svg",
        bytes: utf8("<svg></svg>"),
      },
      {
        url: "/bootcamp/psct-formula.svg",
        bytes: utf8("<svg></svg>"),
      },
    ];
    const artifacts = buildPwaReleaseArtifacts(files);
    const swSource = renderServiceWorker(SW_TEMPLATE, artifacts.catalog, {
      indexSnapshotVersion: PWA_INDEX_SNAPSHOT_VERSION,
    });
    const warmEntries = artifacts.catalog.entries.filter((entry) =>
      ["bootcamp", "s10", "font"].includes(entry.kind),
    );
    const failingSvg = warmEntries.find(
      (entry) => entry.kind === "bootcamp" && entry.url.endsWith("chain-blocking.svg"),
    );
    assert.ok(failingSvg);
    const retainedEntry = warmEntries.find(
      (entry) => entry.url.endsWith("psct-formula.svg"),
    );
    assert.ok(retainedEntry);
    const harness = createSwHarness(swSource, shellHtmlOf(artifacts.files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === "/bootcamp/chain-blocking.svg") {
          return new Response("<!doctype html><html><body>proxy</body></html>", {
            status: 200,
            headers: { "Content-Type": "text/html" },
          });
        }
        if (pathname === "/s10/arrow-active-top.webp") {
          throw new Error("network down");
        }
        return undefined;
      },
    });
    await harness.dispatchInstall();
    const retainedBytes = new Uint8Array(
      files.find((file) => file.url === retainedEntry.url)?.bytes ?? [],
    );
    await harness.seedCache(PWA_STATIC_ASSET_CACHE_NAME, {
      [staticKeyOf(retainedEntry)]: new Response(new Uint8Array(retainedBytes), {
        status: 200,
        headers: { "Content-Type": "image/svg+xml" },
      }),
    });
    const result = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_BOOTCAMP,
    });
    await result.waitUntil;
    const payload = result.portMessages[0] as {
      total: number;
      cached: number;
      fetched: number;
      failed: number;
    };
    assert.equal(payload.failed, 2);
    assert.equal(payload.cached, 1);
    assert.equal(payload.fetched, warmEntries.length - 3);
    const staticCache = harness.caches.get(PWA_STATIC_ASSET_CACHE_NAME);
    assert.ok(staticCache);
    const retained = await staticCache.match(staticKeyOf(retainedEntry));
    assert.ok(retained);
    assert.deepEqual(
      Array.from(new Uint8Array(await retained.arrayBuffer())),
      Array.from(retainedBytes),
    );
    assert.equal(await staticCache.match(staticKeyOf(failingSvg)), undefined);
    assert.equal(
      await staticCache.match(
        staticKeyOf(
          warmEntries.find((entry) => entry.kind === "s10") as PwaAssetCatalogEntry,
        ),
      ),
      undefined,
    );
  });

  it("migrates byte-identical legacy /s10/ entries into static cache before deleting the legacy cache", async () => {
    const s10Bytes = makeWebpBytes(0x61, 0x62, 0x63);
    const { catalog, files, swSource } = makeCatalog({ s10: s10Bytes });
    const s10Entry = catalog.entries.find(
      (entry) => entry.url === "/s10/arrow-active-top.webp",
    );
    assert.ok(s10Entry);
    const harness = createSwHarness(swSource, shellHtmlOf(files));
    await harness.seedCache(PWA_S10_CACHE_NAME, {
      [`${ORIGIN}/s10/arrow-active-top.webp`]: new Response(s10Bytes, {
        status: 200,
        headers: { "Content-Type": "image/webp" },
      }),
    });
    await harness.dispatchActivate();
    const keys = await harness.caches.keys();
    assert.equal(keys.includes(PWA_S10_CACHE_NAME), false);
    const staticCache = harness.caches.get(PWA_STATIC_ASSET_CACHE_NAME);
    assert.ok(staticCache);
    const migratedKey = staticKeyOf(s10Entry);
    const migrated = await staticCache.match(migratedKey);
    assert.ok(migrated, "valid legacy /s10/ bytes must migrate into static cache");
    assert.equal(migrated.headers.get("X-Ygo-Asset-Url"), s10Entry.url);
    assert.equal(migrated.headers.get("X-Ygo-Asset-Revision"), s10Entry.revision);
    assert.deepEqual(
      Array.from(new Uint8Array(await migrated.arrayBuffer())),
      Array.from(s10Bytes),
    );
  });

  it("replaces a current-revision static entry holding wrong-hash bytes with validated legacy /s10/ bytes", async () => {
    const s10Bytes = makeWebpBytes(0x61, 0x62, 0x63, 0x00);
    const wrongHashBytes = makeWebpBytes(0x71, 0x72, 0x73, 0xff);
    const { catalog, files, swSource } = makeCatalog({ s10: s10Bytes });
    const s10Entry = catalog.entries.find(
      (entry) => entry.url === "/s10/arrow-active-top.webp",
    );
    assert.ok(s10Entry);
    const harness = createSwHarness(swSource, shellHtmlOf(files));
    await harness.seedCache(PWA_STATIC_ASSET_CACHE_NAME, {
      [staticKeyOf(s10Entry)]: new Response(wrongHashBytes, {
        status: 200,
        headers: {
          "Content-Type": "image/webp",
          "X-Ygo-Asset-Url": s10Entry.url,
          "X-Ygo-Asset-Revision": s10Entry.revision,
          "X-Ygo-Release-Schema-Version": String(PWA_RELEASE_SCHEMA_VERSION),
        },
      }),
    });
    await harness.seedCache(PWA_S10_CACHE_NAME, {
      [`${ORIGIN}/s10/arrow-active-top.webp`]: new Response(s10Bytes, {
        status: 200,
        headers: { "Content-Type": "image/webp" },
      }),
    });
    await harness.dispatchActivate();
    const keys = await harness.caches.keys();
    assert.equal(
      keys.includes(PWA_S10_CACHE_NAME),
      false,
      "legacy /s10/ cache may be removed only after valid bytes are persisted",
    );
    const staticCache = harness.caches.get(PWA_STATIC_ASSET_CACHE_NAME);
    assert.ok(staticCache);
    const migrated = await staticCache.match(staticKeyOf(s10Entry));
    assert.ok(
      migrated,
      "validated legacy bytes must replace a wrong-hash canonical entry",
    );
    assert.deepEqual(
      Array.from(new Uint8Array(await migrated.arrayBuffer())),
      Array.from(s10Bytes),
    );
    assert.equal(migrated.headers.get("X-Ygo-Asset-Url"), s10Entry.url);
    assert.equal(migrated.headers.get("X-Ygo-Asset-Revision"), s10Entry.revision);
  });

  it("replaces a wrong-hash canonical static entry from the network and prunes wrong-hash current-revision entries", async () => {
    const s10Bytes = makeWebpBytes(0x61, 0x62, 0x63, 0x00);
    const wrongHashBytes = makeWebpBytes(0x71, 0x72, 0x73, 0xff);
    const { catalog, files, swSource } = makeCatalog({ s10: s10Bytes });
    const s10Entry = catalog.entries.find(
      (entry) => entry.url === "/s10/arrow-active-top.webp",
    );
    assert.ok(s10Entry);
    const key = staticKeyOf(s10Entry);
    const metadata = {
      "Content-Type": "image/webp",
      "X-Ygo-Asset-Url": s10Entry.url,
      "X-Ygo-Asset-Revision": s10Entry.revision,
      "X-Ygo-Release-Schema-Version": String(PWA_RELEASE_SCHEMA_VERSION),
    };
    let online = true;
    const staticFetches: string[] = [];
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname !== s10Entry.url) return undefined;
        if (!online) throw new Error("Network offline");
        staticFetches.push(pathname);
        return new Response(s10Bytes, {
          status: 200,
          headers: { "Content-Type": "image/webp" },
        });
      },
    });
    await harness.seedCache(PWA_STATIC_ASSET_CACHE_NAME, {
      [key]: new Response(wrongHashBytes, { status: 200, headers: metadata }),
    });

    const healed = await harness.dispatchFetch({
      url: s10Entry.url,
      mode: "no-cors",
    });
    assert.ok(healed.response);
    assert.equal(healed.response.status, 200);
    assert.deepEqual(
      Array.from(new Uint8Array(await healed.response.arrayBuffer())),
      Array.from(s10Bytes),
      "a wrong-hash cached entry must not be served as a cache hit",
    );
    await healed.waitUntil;
    assert.deepEqual(staticFetches, [s10Entry.url]);
    const staticCache = harness.caches.get(PWA_STATIC_ASSET_CACHE_NAME);
    assert.ok(staticCache);
    const cached = await staticCache.match(key);
    assert.ok(cached);
    assert.deepEqual(
      Array.from(new Uint8Array(await cached.arrayBuffer())),
      Array.from(s10Bytes),
    );

    online = false;
    const offline = await harness.dispatchFetch({
      url: s10Entry.url,
      mode: "no-cors",
    });
    assert.ok(offline.response);
    assert.equal(offline.response.status, 200);
    assert.deepEqual(
      Array.from(new Uint8Array(await offline.response.arrayBuffer())),
      Array.from(s10Bytes),
      "offline must serve the validated replacement bytes",
    );
    await offline.waitUntil;
    assert.deepEqual(staticFetches, [s10Entry.url]);

    const pruneHarness = createSwHarness(swSource, shellHtmlOf(files));
    await pruneHarness.seedCache(PWA_STATIC_ASSET_CACHE_NAME, {
      [key]: new Response(wrongHashBytes, { status: 200, headers: metadata }),
    });
    await pruneHarness.dispatchActivate();
    const pruneCache = pruneHarness.caches.get(PWA_STATIC_ASSET_CACHE_NAME);
    assert.ok(pruneCache);
    assert.equal(
      await pruneCache.match(key),
      undefined,
      "activation prune must not treat wrong-hash current-revision entries as valid",
    );
  });

  it("retains legacy caches when a transient caches.keys() failure aborts migration enumeration", async () => {
    const s10Bytes = makeWebpBytes(0x61, 0x62, 0x63);
    const { files, swSource } = makeCatalog({ s10: s10Bytes });
    class TransientKeysMemoryCaches extends MemoryCaches {
      keyCalls = 0;
      override async keys(): Promise<string[]> {
        this.keyCalls += 1;
        if (this.keyCalls === 1) {
          throw new Error("transient caches.keys failure");
        }
        return super.keys();
      }
    }
    const sharedCaches = new TransientKeysMemoryCaches();
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      caches: sharedCaches,
    });
    const legacyKey = `${ORIGIN}/s10/arrow-active-top.webp`;
    await harness.seedCache(PWA_S10_CACHE_NAME, {
      [legacyKey]: new Response(s10Bytes, {
        status: 200,
        headers: { "Content-Type": "image/webp" },
      }),
    });

    await harness.dispatchActivate();
    assert.ok(
      sharedCaches.keyCalls >= 2,
      "activation must continue after a transient names enumeration failure",
    );
    const keys = await harness.caches.keys();
    assert.ok(
      keys.includes(PWA_S10_CACHE_NAME),
      "legacy /s10/ cache must be retained when migration enumeration fails",
    );
    const legacyCache = harness.caches.get(PWA_S10_CACHE_NAME);
    assert.ok(legacyCache);
    const retained = await legacyCache.match(legacyKey);
    assert.ok(retained);
    assert.deepEqual(
      Array.from(new Uint8Array(await retained.arrayBuffer())),
      Array.from(s10Bytes),
    );
    const staticCache = harness.caches.get(PWA_STATIC_ASSET_CACHE_NAME);
    const staticKeys = (await staticCache?.keys()) ?? [];
    assert.equal(
      staticKeys.some((entry) => String(entry).includes("/s10/")),
      false,
      "unvalidated legacy bytes must not be copied into canonical storage",
    );
  });

  it("retains the legacy /s10/ cache on revision mismatch, unknown entries, and invalid payloads", async () => {
    const s10Bytes = makeWebpBytes(0x61, 0x62, 0x63);
    const { files, swSource } = makeCatalog({ s10: s10Bytes });
    const cases: Array<[
      string,
      Record<string, Response>,
    ]> = [
      [
        "hash mismatch",
        {
          [`${ORIGIN}/s10/arrow-active-top.webp`]: new Response(
            makeWebpBytes(0xde, 0xad),
            { status: 200, headers: { "Content-Type": "image/webp" } },
          ),
        },
      ],
      [
        "unknown catalog entry",
        {
          [`${ORIGIN}/s10/unknown-frame.webp`]: new Response(
            makeWebpBytes(0x6f),
            { status: 200, headers: { "Content-Type": "image/webp" } },
          ),
        },
      ],
      [
        "content-type validation failure",
        {
          [`${ORIGIN}/s10/arrow-active-top.webp`]: new Response(
            "<!doctype html><html><body>proxy</body></html>",
            { status: 200, headers: { "Content-Type": "text/html" } },
          ),
        },
      ],
    ];
    for (const [label, entries] of cases) {
      const harness = createSwHarness(swSource, shellHtmlOf(files));
      await harness.seedCache(PWA_S10_CACHE_NAME, entries);
      await harness.dispatchActivate();
      const keys = await harness.caches.keys();
      assert.ok(
        keys.includes(PWA_S10_CACHE_NAME),
        `legacy /s10/ cache must be retained on ${label}`,
      );
      const staticCache = harness.caches.get(PWA_STATIC_ASSET_CACHE_NAME);
      assert.ok(staticCache);
      const staticKeys = await staticCache.keys();
      assert.equal(
        staticKeys.some((key) => String(key).includes("/s10/unknown-frame.webp")),
        false,
      );
    }
  });

  it("retains a legacy frames cache whose catalog-mapped bytes fail the catalog revision hash", async () => {
    const s10Bytes = makeWebpBytes(0x61, 0x62, 0x63, 0x00);
    const mutatedBytes = makeWebpBytes(0x61, 0x62, 0x63, 0xff);
    const { catalog, files, swSource } = makeCatalog({ s10: s10Bytes });
    const s10Entry = catalog.entries.find(
      (entry) => entry.url === "/s10/arrow-active-top.webp",
    );
    assert.ok(s10Entry);
    const harness = createSwHarness(swSource, shellHtmlOf(files));
    await harness.seedCache("ygo-frames-v0", {
      [`${ORIGIN}/s10/arrow-active-top.webp`]: new Response(mutatedBytes, {
        status: 200,
        headers: { "Content-Type": "image/webp" },
      }),
    });
    await harness.dispatchActivate();
    const keys = await harness.caches.keys();
    assert.ok(
      keys.includes("ygo-frames-v0"),
      "legacy frames cache must be retained when catalog revision validation fails",
    );
    const staticCache = harness.caches.get(PWA_STATIC_ASSET_CACHE_NAME);
    assert.ok(staticCache);
    const staticKey = staticKeyOf(s10Entry);
    assert.equal(
      await staticCache.match(staticKey),
      undefined,
      "wrong-revision legacy frame bytes must not poison the current-revision static key",
    );
    const legacyCache = harness.caches.get("ygo-frames-v0");
    assert.ok(legacyCache);
    const retained = await legacyCache.match(
      `${ORIGIN}/s10/arrow-active-top.webp`,
    );
    assert.ok(retained, "retained legacy frame bytes must remain readable");
    assert.deepEqual(
      Array.from(new Uint8Array(await retained.arrayBuffer())),
      Array.from(mutatedBytes),
    );
  });

  it("removes obsolete legacy artwork caches while migrating valid legacy frame caches without discarding them on failure", async () => {
    const { files, swSource } = makeCatalog();
    const artUrl =
      "https://images.ygoprodeck.com/images/cards_cropped/89631139.jpg";
    const frameUrl = `${ORIGIN}/frames/legacy-frame.svg`;
    const frameBytes = new Uint8Array(
      utf8('<svg xmlns="http://www.w3.org/2000/svg"></svg>'),
    );
    const makeLegacyArtwork = () =>
      new Response(new Uint8Array([0xff, 0xd8, 0xff, 0xe0]), {
        status: 200,
        headers: { "Content-Type": "image/jpeg" },
      });
    const harness = createSwHarness(swSource, shellHtmlOf(files));
    await harness.seedCache("ygo-art-legacy", { [artUrl]: makeLegacyArtwork() });
    await harness.seedCache(PWA_ART_CACHE_NAME, {
      [artUrl]: makeLegacyArtwork(),
    });
    await harness.seedCache("ygo-frames-v0", {
      [frameUrl]: new Response(frameBytes, {
        status: 200,
        headers: { "Content-Type": "image/svg+xml" },
      }),
    });
    await harness.dispatchActivate();
    const keys = await harness.caches.keys();
    assert.equal(
      keys.includes("ygo-art-legacy"),
      false,
      "obsolete legacy artwork cache must be removed",
    );
    assert.equal(
      keys.includes(PWA_ART_CACHE_NAME),
      false,
      "obsolete opaque YGOPro artwork cache must be removed",
    );
    assert.equal(keys.includes("ygo-frames-v0"), false);
    const staticCache = harness.caches.get(PWA_STATIC_ASSET_CACHE_NAME);
    assert.ok(staticCache);
    const migratedFrame = await staticCache.match(frameUrl);
    assert.ok(migratedFrame);
    assert.deepEqual(
      Array.from(new Uint8Array(await migratedFrame.arrayBuffer())),
      Array.from(frameBytes),
    );

    const failing = createSwHarness(swSource, shellHtmlOf(files), {
      cacheFailures: { put: (name) => name === PWA_STATIC_ASSET_CACHE_NAME },
    });
    await failing.seedCache("ygo-art-legacy", { [artUrl]: makeLegacyArtwork() });
    await failing.seedCache(PWA_ART_CACHE_NAME, {
      [artUrl]: makeLegacyArtwork(),
    });
    await failing.seedCache("ygo-frames-v0", {
      [frameUrl]: new Response(frameBytes, {
        status: 200,
        headers: { "Content-Type": "image/svg+xml" },
      }),
    });
    await failing.dispatchActivate();
    const failingKeys = await failing.caches.keys();
    assert.ok(
      failingKeys.includes("ygo-frames-v0"),
      "legacy frame cache must be retained when canonical write fails",
    );
    assert.equal(
      failingKeys.includes("ygo-art-legacy"),
      false,
      "obsolete artwork caches are removed regardless of frame migration failures",
    );
    assert.equal(failingKeys.includes(PWA_ART_CACHE_NAME), false);
  });

  it("retains the legacy /s10/ cache when migration cannot write to static cache", async () => {
    const s10Bytes = makeWebpBytes(0x71, 0x72, 0x73);
    const { catalog, files, swSource } = makeCatalog({ s10: s10Bytes });
    const s10Entry = catalog.entries.find(
      (entry) => entry.url === "/s10/arrow-active-top.webp",
    );
    assert.ok(s10Entry);
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      cacheFailures: {
        put: (name) => name === PWA_STATIC_ASSET_CACHE_NAME,
      },
    });
    await harness.seedCache(PWA_S10_CACHE_NAME, {
      [`${ORIGIN}/s10/arrow-active-top.webp`]: new Response(s10Bytes, {
        status: 200,
        headers: { "Content-Type": "image/webp" },
      }),
    });
    await harness.dispatchActivate();
    const keys = await harness.caches.keys();
    assert.ok(
      keys.includes(PWA_S10_CACHE_NAME),
      "legacy bytes must remain when static cache migration write fails",
    );
  });

  it("deletes obsolete artwork caches during activation and leaves cross-origin artwork to the browser HTTP cache", async () => {
    const { files, swSource } = makeCatalog();
    const harness = createSwHarness(swSource, shellHtmlOf(files));
    const cachedUrl =
      "https://images.ygoprodeck.com/images/cards_cropped/89631139.jpg";
    const uncachedUrl =
      "https://images.ygoprodeck.com/images/cards_cropped/12345678.jpg";
    await harness.seedCache(PWA_ART_CACHE_NAME, {
      [cachedUrl]: new Response(new Uint8Array([0xff, 0xd8, 0xff, 0xe0]), {
        status: 200,
        headers: { "Content-Type": "image/jpeg" },
      }),
      [uncachedUrl]: new Response("not an image", {
        status: 200,
        headers: { "Content-Type": "text/plain" },
      }),
    });
    await harness.dispatchActivate();
    assert.equal(
      harness.caches.get(PWA_ART_CACHE_NAME),
      undefined,
      "obsolete opaque artwork cache must be removed on activation",
    );
    harness.fetchCalls.length = 0;
    for (const url of [cachedUrl, uncachedUrl]) {
      const { response, waitUntil } = await harness.dispatchFetch({
        url,
        mode: "no-cors",
      });
      assert.equal(
        response,
        null,
        "the service worker must not intercept YGOPro artwork requests",
      );
      await waitUntil;
    }
    assert.equal(
      harness.fetchCalls.length,
      0,
      "the service worker must not fetch YGOPro artwork into Cache Storage",
    );
    assert.equal(harness.caches.get(PWA_ART_CACHE_NAME), undefined);
  });

  it("treats WARM_ARTWORK as a skipped no-op without touching Cache Storage or the network", async () => {
    const { files, swSource } = makeCatalog();
    const artworkUrl =
      "https://images.ygoprodeck.com/images/cards_cropped/89631139.jpg";
    const harness = createSwHarness(swSource, shellHtmlOf(files));
    await harness.dispatchInstall();
    harness.fetchCalls.length = 0;
    const first = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_ARTWORK,
      urls: [
        artworkUrl,
        artworkUrl,
        "https://evil.example/images/cards/1.jpg",
        "http://images.ygoprodeck.com/images/cards/1.jpg",
      ],
    });
    await first.waitUntil;
    const payload = first.portMessages[0] as {
      total: number;
      cached: number;
      fetched: number;
      failed: number;
      skipped?: boolean;
    };
    assert.equal(payload.total, 1);
    assert.equal(payload.cached, 0);
    assert.equal(payload.fetched, 0);
    assert.equal(payload.failed, 0);
    assert.equal(payload.skipped, true);
    assert.equal(harness.fetchCalls.length, 0);
    assert.equal(harness.caches.get(PWA_ART_CACHE_NAME), undefined);

    const second = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_ARTWORK,
      urls: [artworkUrl],
    });
    await second.waitUntil;
    assert.deepEqual(
      { ...(second.portMessages[0] as Record<string, unknown>) },
      {
        total: 1,
        cached: 0,
        fetched: 0,
        failed: 0,
        skipped: true,
      },
    );
    assert.equal(harness.fetchCalls.length, 0);
    assert.equal(harness.caches.get(PWA_ART_CACHE_NAME), undefined);

    const offline = await harness.dispatchFetch({
      url: artworkUrl,
      mode: "no-cors",
    });
    assert.equal(offline.response, null);
    await offline.waitUntil;
    assert.equal(harness.fetchCalls.length, 0);
  });

  it("warms selected Home theme image URLs into the static cache idempotently", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const dragoonEntry = catalog.entries.find(
      (entry) => entry.url === "/images/home/dragoon/effect-breakdown.webp",
    );
    const rayeEntry = catalog.entries.find(
      (entry) =>
        entry.url === "/images/home/sky-striker-raye/effect-breakdown.webp",
    );
    assert.ok(dragoonEntry);
    assert.ok(rayeEntry);
    const harness = createSwHarness(swSource, shellHtmlOf(files));
    await harness.dispatchInstall();
    harness.fetchCalls.length = 0;
    const first = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_HOME_ASSETS,
      urls: [
        dragoonEntry.url,
        `${ORIGIN}${dragoonEntry.url}`,
        "/images/home/unknown-theme/effect-breakdown.webp",
        "https://evil.example/images/home/x.webp",
        PWA_DATA_INDEX_ZST_URL,
      ],
    });
    await first.waitUntil;
    const payload = first.portMessages[0] as {
      releaseId: string;
      requested: number;
      total: number;
      cached: number;
      fetched: number;
      failed: number;
      cachedUrls: string[];
      fetchedUrls: string[];
      failedUrls: string[];
      rejectedUrls: string[];
    };
    assert.equal(payload.releaseId, catalog.releaseId);
    assert.equal(payload.requested, 5);
    assert.equal(payload.total, 4);
    assert.equal(payload.fetched, 1);
    assert.equal(payload.failed, 3);
    assert.deepEqual(Array.from(payload.fetchedUrls), [dragoonEntry.url]);
    assert.deepEqual(Array.from(payload.cachedUrls), []);
    assert.deepEqual(Array.from(payload.rejectedUrls), [
      "/images/home/unknown-theme/effect-breakdown.webp",
      "https://evil.example/images/home/x.webp",
      PWA_DATA_INDEX_ZST_URL,
    ]);
    assert.deepEqual(Array.from(payload.failedUrls), [
      "/images/home/unknown-theme/effect-breakdown.webp",
      "https://evil.example/images/home/x.webp",
      PWA_DATA_INDEX_ZST_URL,
    ]);
    const staticCache = harness.caches.get(PWA_STATIC_ASSET_CACHE_NAME);
    assert.ok(staticCache);
    const key = staticKeyOf(dragoonEntry);
    const warmed = await staticCache.match(key);
    assert.ok(warmed);
    assert.equal(warmed.headers.get("X-Ygo-Asset-Url"), dragoonEntry.url);
    assert.equal(warmed.headers.get("X-Ygo-Asset-Revision"), dragoonEntry.revision);
    assert.deepEqual(
      Array.from(new Uint8Array(await warmed.arrayBuffer())),
      Array.from(makeWebpBytes(7, 8, 9)),
    );

    harness.fetchCalls.length = 0;
    const second = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_HOME_ASSETS,
      urls: [dragoonEntry.url],
    });
    await second.waitUntil;
    const secondPayload = second.portMessages[0] as {
      requested: number;
      cached: number;
      fetched: number;
      failed: number;
      cachedUrls: string[];
    };
    assert.equal(secondPayload.requested, 1);
    assert.equal(secondPayload.cached, 1);
    assert.equal(secondPayload.fetched, 0);
    assert.equal(secondPayload.failed, 0);
    assert.deepEqual(Array.from(secondPayload.cachedUrls), [
      dragoonEntry.url,
    ]);
    assert.equal(harness.fetchCalls.length, 0);

    const wrongHarness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        if (new URL(url).pathname !== rayeEntry.url) return undefined;
        return new Response(makeWebpBytes(0xde, 0xad), {
          status: 200,
          headers: { "Content-Type": "image/webp" },
        });
      },
    });
    await wrongHarness.dispatchInstall();
    const wrong = await wrongHarness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_HOME_ASSETS,
      urls: [rayeEntry.url],
    });
    await wrong.waitUntil;
    const wrongPayload = wrong.portMessages[0] as {
      fetched: number;
      failed: number;
      failedUrls: string[];
      rejectedUrls: string[];
    };
    assert.equal(wrongPayload.fetched, 0);
    assert.equal(wrongPayload.failed, 1);
    assert.deepEqual(Array.from(wrongPayload.failedUrls), [rayeEntry.url]);
    assert.deepEqual(Array.from(wrongPayload.rejectedUrls), []);
    const wrongCache = wrongHarness.caches.get(PWA_STATIC_ASSET_CACHE_NAME);
    assert.equal(await wrongCache?.match(staticKeyOf(rayeEntry)), undefined);
  });

  it("warms every catalogued responsive Home variant for requested stems and reports rejected URLs as failures", async () => {
    const rayeBase = "/images/home/sky-striker-raye/effect-breakdown";
    const sharedBase = "/images/home/custom-studio";
    const variantFiles: PwaSourceFile[] = [
      { url: `${rayeBase}-800w.webp`, bytes: makeWebpBytes(1, 2, 4) },
      { url: `${rayeBase}.avif`, bytes: makeAvifBytes(1, 2, 5) },
      { url: `${rayeBase}-800w.avif`, bytes: makeAvifBytes(1, 2, 6) },
      { url: `${rayeBase}-3200w.webp`, bytes: makeWebpBytes(1, 2, 7) },
      { url: `${rayeBase}-3200w.avif`, bytes: makeAvifBytes(1, 2, 8) },
      { url: `${sharedBase}.webp`, bytes: makeWebpBytes(3, 2, 3) },
      { url: `${sharedBase}-800w.webp`, bytes: makeWebpBytes(3, 2, 4) },
      { url: `${sharedBase}.avif`, bytes: makeAvifBytes(3, 2, 5) },
      { url: `${sharedBase}-800w.avif`, bytes: makeAvifBytes(3, 2, 6) },
    ];
    const files = [...makeSourceFiles(), ...variantFiles];
    const artifacts = buildPwaReleaseArtifacts(files);
    const swSource = renderServiceWorker(SW_TEMPLATE, artifacts.catalog, {
      indexSnapshotVersion: PWA_INDEX_SNAPSHOT_VERSION,
    });
    const variantUrls = [`${rayeBase}.webp`, ...variantFiles.map((file) => file.url)];
    const variantByUrl = new Map([
      [`${rayeBase}.webp`, makeWebpBytes(9, 8, 7)],
      ...variantFiles.map((file) => [file.url, file.bytes] as const),
    ]);
    const harness = createSwHarness(swSource, shellHtmlOf(artifacts.files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        const bytes = variantByUrl.get(pathname);
        if (!bytes) return undefined;
        return new Response(toArrayBufferBytes(bytes), {
          status: 200,
          headers: {
            "Content-Type": pathname.endsWith(".avif")
              ? "image/avif"
              : "image/webp",
          },
        });
      },
    });
    await harness.dispatchInstall();
    harness.fetchCalls.length = 0;
    const warm = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_HOME_ASSETS,
      urls: [`${rayeBase}.webp`, `${sharedBase}.webp`],
    });
    await warm.waitUntil;
    const payload = warm.portMessages[0] as {
      requested: number;
      total: number;
      cached: number;
      fetched: number;
      failed: number;
      fetchedUrls: string[];
      rejectedUrls: string[];
    };
    const expectedVariants = variantUrls.sort();
    assert.equal(payload.requested, 2);
    assert.equal(payload.total, expectedVariants.length);
    assert.equal(payload.fetched, expectedVariants.length);
    assert.equal(payload.cached, 0);
    assert.equal(payload.failed, 0);
    assert.deepEqual(Array.from(payload.fetchedUrls).sort(), expectedVariants);
    const staticCache = harness.caches.get(PWA_STATIC_ASSET_CACHE_NAME);
    assert.ok(staticCache);
    for (const url of expectedVariants) {
      const entry = artifacts.catalog.entries.find(
        (candidate) => candidate.url === url,
      );
      assert.ok(entry, `missing catalog entry for ${url}`);
      const cached = await staticCache.match(staticKeyOf(entry));
      assert.ok(cached, `${url} must be cached for offline responsive rendering`);
    }

    const rejected = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_HOME_ASSETS,
      urls: [
        "/images/home/not-a-real-theme/effect-breakdown.webp",
        "https://evil.example/images/home/x.webp",
      ],
    });
    await rejected.waitUntil;
    const rejectedPayload = rejected.portMessages[0] as {
      requested: number;
      total: number;
      cached: number;
      fetched: number;
      failed: number;
      cachedUrls: string[];
      fetchedUrls: string[];
      rejectedUrls: string[];
    };
    assert.equal(rejectedPayload.requested, 2);
    assert.equal(rejectedPayload.total, 2);
    assert.equal(rejectedPayload.cached, 0);
    assert.equal(rejectedPayload.fetched, 0);
    assert.equal(rejectedPayload.failed, 2);
    assert.deepEqual(Array.from(rejectedPayload.cachedUrls), []);
    assert.deepEqual(Array.from(rejectedPayload.fetchedUrls), []);
    assert.deepEqual(Array.from(rejectedPayload.rejectedUrls), [
      "/images/home/not-a-real-theme/effect-breakdown.webp",
      "https://evil.example/images/home/x.webp",
    ]);
  });

  it("retains a valid current-revision static entry when hash validation read fails transiently", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const s10Entry = catalog.entries.find(
      (entry) => entry.url === "/s10/arrow-active-top.webp",
    );
    assert.ok(s10Entry);
    const key = staticKeyOf(s10Entry);
    const headers = {
      "Content-Type": "image/webp",
      "X-Ygo-Asset-Url": s10Entry.url,
      "X-Ygo-Asset-Revision": s10Entry.revision,
      "X-Ygo-Release-Schema-Version": String(PWA_RELEASE_SCHEMA_VERSION),
    };
    const sharedCaches = new MemoryCaches(() => new FlakyMatchMemoryCache());
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      caches: sharedCaches,
    });
    await harness.seedCache(PWA_STATIC_ASSET_CACHE_NAME, {
      [key]: new Response(makeWebpBytes(4, 5, 6), {
        status: 200,
        headers,
      }),
    });
    const staticCache = (await sharedCaches.open(
      PWA_STATIC_ASSET_CACHE_NAME,
    )) as FlakyMatchMemoryCache;
    staticCache.setMatchOverride(
      key,
      makeTransientHashReadResponseFactory(makeWebpBytes(4, 5, 6), headers),
    );

    await harness.dispatchActivate();
    assert.equal(
      staticCache.deleteCalls,
      0,
      "activation prune must retain cached bytes when hash validation read fails transiently",
    );
    assert.equal((await staticCache.keys()).includes(key), true);

    harness.fetchCalls.length = 0;
    const fetchResult = await harness.dispatchFetch({
      url: s10Entry.url,
      mode: "no-cors",
    });
    assert.ok(fetchResult.response);
    assert.equal(fetchResult.response.status, 200);
    await fetchResult.waitUntil;
    assert.equal(
      harness.fetchCalls.length,
      0,
      "transient validation read failures must not be treated as wrong-hash cache misses",
    );
    assert.equal(staticCache.deleteCalls, 0);
  });

  it("retains a cached hashed WASM entry when leading-byte validation read fails transiently", async () => {
    const { files, swSource } = makeCatalog();
    const wasmPath = "/assets/ygo_psct_wasm_bg.wasm-ccc.zst";
    const wasmKey = new URL(wasmPath, ORIGIN).href;
    const sharedCaches = new MemoryCaches(() => new FlakyMatchMemoryCache());
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      caches: sharedCaches,
      fetchOverride: (url) => {
        if (new URL(url).pathname === wasmPath) {
          throw new Error("Network offline");
        }
        return undefined;
      },
    });
    await harness.dispatchInstall();
    await harness.seedCache(PWA_WASM_ASSET_CACHE_NAME, {
      [wasmKey]: new Response(makeZstdPayload(1, 2, 3), {
        status: 200,
        headers: { "Content-Type": "application/zstd" },
      }),
    });
    const wasmCache = (await sharedCaches.open(
      PWA_WASM_ASSET_CACHE_NAME,
    )) as FlakyMatchMemoryCache;
    wasmCache.setMatchOverride(wasmKey, makeUnreadableWasmResponse);

    const result = await harness.dispatchFetch({ url: wasmPath, mode: "cors" });
    assert.ok(result.response);
    assert.equal(result.response.status, 503);
    assert.equal(await result.response.text(), "Hashed WASM asset unavailable");
    await result.waitUntil;
    assert.equal(
      wasmCache.deleteCalls,
      0,
      "transient WASM cache body read errors must not evict cached bytes",
    );
    assert.equal((await wasmCache.keys()).includes(wasmKey), true);
  });

  it("retains unreadable cached data entries and serves them best-effort online and offline", async () => {
    for (const [dataUrl, payload] of [
      [PWA_DATA_INDEX_ZST_URL, makeZstdPayload(31, 32, 33)],
      [PWA_DATA_POPULARITY_URL, makePopularitySidecarBytes()],
    ] as const) {
      for (const offline of [false, true]) {
        const { catalog, files, swSource } = makeCatalog();
        const revision = catalogDataRevisions(catalog)[dataUrl];
        const key = `${ORIGIN}${dataUrl}?__ygo_data_rev=${encodeURIComponent(
          revision,
        )}&__ygo_data_schema=${PWA_DATA_SCHEMA_VERSION}`;
        const headers = {
          "Content-Type":
            dataUrl === PWA_DATA_INDEX_ZST_URL
              ? "application/zstd"
              : "application/octet-stream",
          "X-Ygo-Data-Url": dataUrl,
          "X-Ygo-Data-Revision": revision,
          "X-Ygo-Data-Release-Id": catalog.releaseId,
          "X-Ygo-Data-Schema": String(PWA_DATA_SCHEMA_VERSION),
          "X-Ygo-Index-Snapshot-Version": String(PWA_INDEX_SNAPSHOT_VERSION),
          "X-Ygo-Data-Fetched-At": "1000",
          "X-Ygo-Data-Source": "cache",
        };
        const sharedCaches = new MemoryCaches(() => new FlakyMatchMemoryCache());
        const dataFetches: string[] = [];
        const harness = createSwHarness(swSource, shellHtmlOf(files), {
          caches: sharedCaches,
          fetchOverride: (url) => {
            const pathname = new URL(url).pathname;
            if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
              if (offline) throw new Error("Network offline");
              return descriptorResponse(catalog);
            }
            if (pathname === dataUrl) {
              dataFetches.push(pathname);
              if (offline) throw new Error("Network offline");
              return new Response(payload, {
                status: 200,
                headers: {
                  "Content-Type":
                    dataUrl === PWA_DATA_INDEX_ZST_URL
                      ? "application/zstd"
                      : "application/octet-stream",
                },
              });
            }
            return undefined;
          },
        });
        await harness.seedCache("ygo-data-v1", {
          [key]: new Response(payload, { status: 200, headers }),
        });
        const dataCache = (await sharedCaches.open(
          "ygo-data-v1",
        )) as FlakyMatchMemoryCache;
        dataCache.setMatchOverride(key, () =>
          makeUnreadableCacheResponse(headers),
        );

        const result = await harness.dispatchFetch({
          url: dataUrl,
          mode: "cors",
        });
        assert.ok(result.response);
        assert.equal(
          result.response.status,
          200,
          `${dataUrl} (${offline ? "offline" : "online"}) must serve the retained cached entry instead of failing`,
        );
        assert.equal(
          result.response.headers.get("x-ygo-data-source"),
          "cache",
          `${dataUrl} (${offline ? "offline" : "online"}) must be served from cache best-effort`,
        );
        await result.waitUntil;
        assert.equal(
          dataCache.deleteCalls,
          0,
          `${dataUrl} (${offline ? "offline" : "online"}) must never delete a cached entry on transient body read failure`,
        );
        assert.equal(
          (await dataCache.keys()).includes(key),
          true,
          `${dataUrl} (${offline ? "offline" : "online"}) cached bytes must be retained`,
        );
        assert.equal(
          dataFetches.includes(dataUrl),
          false,
          `${dataUrl} (${offline ? "offline" : "online"}) must not refetch while the cached entry is unreadable`,
        );
      }
    }
  });

  it("retains unreadable stale data entries in the bypass fallback path", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const dataUrl = PWA_DATA_INDEX_ZST_URL;
    const revision = catalogDataRevisions(catalog)[dataUrl];
    const staleRevision = "previous-revision";
    const key = `${ORIGIN}${dataUrl}?__ygo_data_rev=${encodeURIComponent(
      staleRevision,
    )}&__ygo_data_schema=${PWA_DATA_SCHEMA_VERSION}`;
    const headers = {
      "Content-Type": "application/zstd",
      "X-Ygo-Data-Url": dataUrl,
      "X-Ygo-Data-Revision": staleRevision,
      "X-Ygo-Data-Release-Id": catalog.releaseId,
      "X-Ygo-Data-Schema": String(PWA_DATA_SCHEMA_VERSION),
      "X-Ygo-Index-Snapshot-Version": String(PWA_INDEX_SNAPSHOT_VERSION),
      "X-Ygo-Data-Fetched-At": "1000",
      "X-Ygo-Data-Source": "cache",
    };
    const sharedCaches = new MemoryCaches(() => new FlakyMatchMemoryCache());
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      caches: sharedCaches,
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
          return descriptorResponse(catalog);
        }
        if (pathname === dataUrl) {
          throw new Error("Network offline");
        }
        return undefined;
      },
    });
    await harness.seedCache("ygo-data-v1", {
      [key]: new Response(makeZstdPayload(41, 42), {
        status: 200,
        headers,
      }),
    });
    const dataCache = (await sharedCaches.open(
      "ygo-data-v1",
    )) as FlakyMatchMemoryCache;
    dataCache.setMatchOverride(key, () => makeUnreadableCacheResponse(headers));

    const result = await harness.dispatchFetch({
      url: dataUrl,
      mode: "cors",
      headers: { "X-Ygo-Data-Bypass": "1" },
    });
    assert.ok(result.response);
    assert.equal(
      result.response.status,
      200,
      "unreadable stale data must remain a best-effort offline fallback",
    );
    assert.equal(result.response.headers.get("x-ygo-data-source"), "stale");
    await result.waitUntil;
    assert.equal(dataCache.deleteCalls, 0);
    assert.equal((await dataCache.keys()).includes(key), true);
    assert.equal(revision.length > 0, true);
  });

  it("warms runtime data URLs after descriptor validation and is idempotent", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const zstEntry = catalog.entries.find(
      (entry) => entry.url === PWA_DATA_INDEX_ZST_URL,
    );
    assert.ok(zstEntry);
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
          return descriptorResponse(catalog);
        }
        if (pathname === PWA_DATA_INDEX_ZST_URL) {
          return new Response(makeZstdPayload(21, 22, 23), {
            status: 200,
            headers: { "Content-Type": "application/zstd" },
          });
        }
        return undefined;
      },
    });
    await harness.dispatchInstall();
    harness.fetchCalls.length = 0;
    const first = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_RUNTIME_DATA,
      urls: [PWA_DATA_INDEX_ZST_URL, "/data/not-a-runtime-url"],
    });
    await first.waitUntil;
    const firstPayload = first.portMessages[0] as {
      warmed: string[];
      cached: string[];
      failed: string[];
    };
    assert.deepEqual(Array.from(firstPayload.warmed), [PWA_DATA_INDEX_ZST_URL]);
    assert.deepEqual(Array.from(firstPayload.cached), []);
    assert.deepEqual(Array.from(firstPayload.failed), []);
    const dataCache = harness.caches.get("ygo-data-v1");
    assert.ok(dataCache);
    const key = `${ORIGIN}${PWA_DATA_INDEX_ZST_URL}?__ygo_data_rev=${encodeURIComponent(
      zstEntry.revision,
    )}&__ygo_data_schema=${PWA_DATA_SCHEMA_VERSION}`;
    const cached = await dataCache.match(key);
    assert.ok(cached);
    assert.equal(cached.headers.get("X-Ygo-Data-Revision"), zstEntry.revision);
    const zstFetches = harness.fetchCalls.filter(
      (call) => new URL(call.url).pathname === PWA_DATA_INDEX_ZST_URL,
    ).length;
    assert.equal(zstFetches, 1);

    harness.fetchCalls.length = 0;
    const second = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_RUNTIME_DATA,
      urls: [PWA_DATA_INDEX_ZST_URL],
    });
    await second.waitUntil;
    const secondPayload = second.portMessages[0] as {
      warmed: string[];
      cached: string[];
      failed: string[];
    };
    assert.deepEqual(Array.from(secondPayload.warmed), []);
    assert.deepEqual(Array.from(secondPayload.cached), [PWA_DATA_INDEX_ZST_URL]);
    assert.equal(
      harness.fetchCalls.some(
        (call) => new URL(call.url).pathname === PWA_DATA_INDEX_ZST_URL,
      ),
      false,
    );
    assert.equal(
      harness.fetchCalls.length,
      0,
      "already-cached runtime data must skip descriptor revalidation and network fetches",
    );
  });

  it("skips WARM_RUNTIME_DATA revalidation and fetches under offline, Save-Data, 2G, and low-quota pressure", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const zstEntry = catalog.entries.find(
      (entry) => entry.url === PWA_DATA_INDEX_ZST_URL,
    );
    assert.ok(zstEntry);
    const estimate = { quota: 100_000_000, usage: 1_000_000 };
    const nav: {
      onLine: boolean;
      connection: { saveData: boolean; effectiveType: string };
      storage: {
        estimate: () => Promise<{ quota: number; usage: number }>;
        persisted: () => Promise<boolean>;
      };
    } = {
      onLine: true,
      connection: { saveData: false, effectiveType: "4g" },
      storage: {
        estimate: async () => estimate,
        persisted: async () => true,
      },
    };
    const resetHealthy = () => {
      nav.onLine = true;
      nav.connection.saveData = false;
      nav.connection.effectiveType = "4g";
      estimate.quota = 100_000_000;
      estimate.usage = 1_000_000;
    };
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      navigator: nav,
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
          return descriptorResponse(catalog);
        }
        if (pathname === PWA_DATA_INDEX_ZST_URL) {
          return new Response(makeZstdPayload(31, 32, 33), {
            status: 200,
            headers: { "Content-Type": "application/zstd" },
          });
        }
        return undefined;
      },
    });
    await harness.dispatchInstall();
    await harness.dispatchActivate();
    const scenarios: Array<{ label: string; apply: () => void }> = [
      {
        label: "offline",
        apply: () => {
          nav.onLine = false;
        },
      },
      {
        label: "save-data",
        apply: () => {
          nav.connection.saveData = true;
        },
      },
      {
        label: "2g",
        apply: () => {
          nav.connection.effectiveType = "2g";
        },
      },
      {
        label: "slow-2g",
        apply: () => {
          nav.connection.effectiveType = "slow-2g";
        },
      },
      {
        label: "low-quota",
        apply: () => {
          estimate.quota = 100_000;
          estimate.usage = 99_500;
        },
      },
    ];
    for (const scenario of scenarios) {
      resetHealthy();
      scenario.apply();
      harness.fetchCalls.length = 0;
      const reply = await harness.dispatchMessage({
        type: SW_MESSAGE_TYPES.WARM_RUNTIME_DATA,
        urls: [PWA_DATA_INDEX_ZST_URL],
      });
      await reply.waitUntil;
      const payload = reply.portMessages[0] as {
        skipped?: boolean;
        warmed: string[];
        cached: string[];
        failed: string[];
      };
      assert.equal(
        payload.skipped,
        true,
        `${scenario.label}: runtime data warming must report skipped`,
      );
      assert.deepEqual(Array.from(payload.warmed), []);
      assert.deepEqual(Array.from(payload.cached), []);
      assert.deepEqual(Array.from(payload.failed), []);
      assert.equal(
        harness.fetchCalls.length,
        0,
        `${scenario.label}: gated runtime data warming must issue no network requests (including release.json)`,
      );
    }
    resetHealthy();
    harness.fetchCalls.length = 0;
    const warmed = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_RUNTIME_DATA,
      urls: [PWA_DATA_INDEX_ZST_URL],
    });
    await warmed.waitUntil;
    const warmedPayload = warmed.portMessages[0] as {
      skipped?: boolean;
      warmed: string[];
    };
    assert.notEqual(warmedPayload.skipped, true);
    assert.deepEqual(Array.from(warmedPayload.warmed), [PWA_DATA_INDEX_ZST_URL]);
    assert.equal(
      harness.fetchCalls.some(
        (call) => new URL(call.url).pathname === PWA_DATA_INDEX_ZST_URL,
      ),
      true,
    );
  });

  it("gates Home variant warming on online, Save-Data, 2G, and remaining quota pressure", async () => {
    const rayeBase = "/images/home/sky-striker-raye/effect-breakdown";
    const variantFiles: PwaSourceFile[] = [
      { url: `${rayeBase}-800w.webp`, bytes: makeWebpBytes(1, 2, 4) },
      { url: `${rayeBase}.avif`, bytes: makeAvifBytes(1, 2, 5) },
      { url: `${rayeBase}-800w.avif`, bytes: makeAvifBytes(1, 2, 6) },
      { url: `${rayeBase}-3200w.webp`, bytes: makeWebpBytes(1, 2, 7) },
      { url: `${rayeBase}-3200w.avif`, bytes: makeAvifBytes(1, 2, 8) },
    ];
    const files = [...makeSourceFiles(), ...variantFiles];
    const artifacts = buildPwaReleaseArtifacts(files);
    const swSource = renderServiceWorker(SW_TEMPLATE, artifacts.catalog, {
      indexSnapshotVersion: PWA_INDEX_SNAPSHOT_VERSION,
    });
    const variantByUrl = new Map([
      [`${rayeBase}.webp`, makeWebpBytes(9, 8, 7)],
      ...variantFiles.map((file) => [file.url, file.bytes] as const),
    ]);
    const pressureCases: Array<{
      label: string;
      navigator: unknown;
    }> = [
      {
        label: "save-data + 2g + low quota",
        navigator: {
          onLine: true,
          connection: { saveData: true, effectiveType: "2g" },
          storage: { estimate: async () => ({ quota: 100000, usage: 99500 }) },
        },
      },
      {
        label: "slow-2g",
        navigator: {
          onLine: true,
          connection: { saveData: false, effectiveType: "slow-2g" },
          storage: { estimate: async () => ({ quota: 100000000, usage: 1 }) },
        },
      },
      {
        label: "low quota",
        navigator: {
          onLine: true,
          connection: { saveData: false, effectiveType: "4g" },
          storage: { estimate: async () => ({ quota: 100000, usage: 99500 }) },
        },
      },
      {
        label: "offline",
        navigator: {
          onLine: false,
          connection: { saveData: false, effectiveType: "4g" },
        },
      },
    ];
    for (const pressure of pressureCases) {
      const harness = createSwHarness(swSource, shellHtmlOf(artifacts.files), {
        navigator: pressure.navigator,
        fetchOverride: (url) => {
          const pathname = new URL(url).pathname;
          const bytes = variantByUrl.get(pathname);
          if (!bytes) return undefined;
          return new Response(toArrayBufferBytes(bytes), {
            status: 200,
            headers: {
              "Content-Type": pathname.endsWith(".avif")
                ? "image/avif"
                : "image/webp",
            },
          });
        },
      });
      await harness.dispatchInstall();
      const cachedEntry = artifacts.catalog.entries.find(
        (entry) => entry.url === `${rayeBase}.webp`,
      );
      assert.ok(cachedEntry);
      await harness.seedCache(PWA_STATIC_ASSET_CACHE_NAME, {
        [staticKeyOfEntry(cachedEntry)]: new Response(makeWebpBytes(9, 8, 7), {
          status: 200,
          headers: {
            "Content-Type": "image/webp",
            "X-Ygo-Asset-Url": cachedEntry.url,
            "X-Ygo-Asset-Revision": cachedEntry.revision,
            "X-Ygo-Release-Schema-Version": String(PWA_RELEASE_SCHEMA_VERSION),
          },
        }),
      });
      harness.fetchCalls.length = 0;
      const warm = await harness.dispatchMessage({
        type: SW_MESSAGE_TYPES.WARM_HOME_ASSETS,
        urls: [`${rayeBase}.webp`],
      });
      await warm.waitUntil;
      const payload = warm.portMessages[0] as {
        skipped?: boolean;
        fetched: number;
        cached: number;
        failed: number;
      };
      assert.equal(payload.skipped, true, `${pressure.label} must skip speculative warming`);
      assert.equal(payload.fetched, 0, `${pressure.label} must not fetch variants`);
      assert.equal(harness.fetchCalls.length, 0, `${pressure.label} must issue zero network fetches`);
      const staticCache = harness.caches.get(PWA_STATIC_ASSET_CACHE_NAME);
      assert.ok(staticCache);
      assert.ok(
        await staticCache.match(staticKeyOfEntry(cachedEntry)),
        `${pressure.label} must retain existing valid cached bytes`,
      );
    }

    const healthy = createSwHarness(swSource, shellHtmlOf(artifacts.files), {
      navigator: {
        onLine: true,
        connection: { saveData: false, effectiveType: "4g" },
        storage: { estimate: async () => ({ quota: 100000000, usage: 1 }) },
      },
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        const bytes = variantByUrl.get(pathname);
        if (!bytes) return undefined;
        return new Response(toArrayBufferBytes(bytes), {
          status: 200,
          headers: {
            "Content-Type": pathname.endsWith(".avif")
              ? "image/avif"
              : "image/webp",
          },
        });
      },
    });
    await healthy.dispatchInstall();
    healthy.fetchCalls.length = 0;
    const warmed = await healthy.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_HOME_ASSETS,
      urls: [`${rayeBase}.webp`],
    });
    await warmed.waitUntil;
    const healthyPayload = warmed.portMessages[0] as {
      skipped?: boolean;
      fetched: number;
      failed: number;
    };
    assert.equal(healthyPayload.skipped, false);
    assert.equal(healthyPayload.fetched, variantByUrl.size);
    assert.equal(healthyPayload.failed, 0);
  });

  it("gates client Home warming on offline, Save-Data, slow networks, and storage quota", async () => {
    assert.equal(shouldWarmHomeAssets({ online: false }), false);
    assert.equal(
      shouldWarmHomeAssets({ online: true, connection: { saveData: true } }),
      false,
    );
    assert.equal(
      shouldWarmHomeAssets({ online: true, connection: { effectiveType: "2g" } }),
      false,
    );
    assert.equal(
      shouldWarmHomeAssets({ online: true, connection: { effectiveType: "slow-2g" } }),
      false,
    );
    assert.equal(
      shouldWarmHomeAssets({ online: true, estimate: { quota: 100000, usage: 99500 } }),
      false,
    );
    assert.equal(
      shouldWarmHomeAssets({ online: true, estimate: { quota: 10000000, usage: 1000 } }),
      true,
    );

    const called: string[][] = [];
    const makeClient = () => ({
      warmHomeAssets: async (urls: string[]) => {
        called.push(urls);
        return {
          releaseId: "release-test",
          requested: urls.length,
          total: urls.length,
          cached: 0,
          fetched: urls.length,
          failed: 0,
          cachedUrls: [],
          fetchedUrls: [...urls],
          failedUrls: [],
          rejectedUrls: [],
        };
      },
    });
    const urls = ["/images/home/dragoon/effect-breakdown.webp"];
    for (const deps of [
      { online: false, connection: null, estimate: null },
      { online: true, connection: { saveData: true }, estimate: null },
      { online: true, connection: { effectiveType: "2g" }, estimate: null },
      { online: true, connection: { effectiveType: "slow-2g" }, estimate: null },
      { online: true, connection: null, estimate: { quota: 100000, usage: 99500 } },
    ]) {
      const result = await warmHomeAssetCacheUrls(urls, {
        client: makeClient(),
        ...deps,
      });
      assert.equal(result, null);
    }
    assert.equal(called.length, 0, "pressure signals must skip the SW warm message");

    const allowed = await warmHomeAssetCacheUrls(urls, {
      client: makeClient(),
      online: true,
      connection: { effectiveType: "4g" },
      storageManager: {
        estimate: async () => ({ quota: 100000000, usage: 1 }),
      },
    });
    assert.ok(allowed);
    assert.equal(called.length, 1);
    assert.deepEqual(called[0], urls);
  });

  it("warms Home assets through the controlling SW client and filters empty lists", async () => {
    const received: string[][] = [];
    const result = await warmHomeAssetCacheUrls(
      ["/images/home/dragoon/effect-breakdown.webp"],
      {
        client: {
          warmHomeAssets: async (urls: string[]) => {
            received.push(urls);
            return {
              releaseId: "release-test",
              requested: urls.length,
              total: urls.length,
              cached: 0,
              fetched: urls.length,
              failed: 0,
              cachedUrls: [],
              fetchedUrls: [...urls],
              failedUrls: [],
              rejectedUrls: [],
            };
          },
        },
      },
    );
    assert.ok(result);
    assert.equal(result.fetched, 1);
    assert.deepEqual(received, [
      ["/images/home/dragoon/effect-breakdown.webp"],
    ]);
    assert.equal(await warmHomeAssetCacheUrls([]), null);
  });

  it("reports YGOPro artwork warming as a skipped no-op and filters empty lists", async () => {
    const result = await warmArtworkCacheUrls([
      "https://images.ygoprodeck.com/images/cards_cropped/89631139.jpg",
    ]);
    assert.deepEqual(result, {
      total: 1,
      cached: 0,
      fetched: 0,
      failed: 0,
      skipped: true,
    });
    assert.equal(await warmArtworkCacheUrls([]), null);
  });

  it("serves retained stale-revision and stale-schema static bytes offline instead of 503 and degrades with network-error semantics", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const homePath = "/images/home/dragoon/effect-breakdown.webp";
    const entry = catalog.entries.find(
      (candidate) => candidate.url === homePath,
    );
    assert.ok(entry);
    const currentBytes = makeWebpBytes(7, 8, 9);
    const staleBytes = makeWebpBytes(0xaa, 0xbb, 0xcc);
    const staleRevision = staticRevisionOfBytes(staleBytes);
    const retainedCases: Array<{
      label: string;
      key: string;
      bytes: Uint8Array;
      schema: number;
      revision: string;
    }> = [
      {
        label: "stale-revision-only",
        key: `${ORIGIN}${homePath}?__ygo_static_rev=${encodeURIComponent(
          staleRevision,
        )}&__ygo_static_schema=${PWA_RELEASE_SCHEMA_VERSION}`,
        bytes: staleBytes,
        schema: PWA_RELEASE_SCHEMA_VERSION,
        revision: staleRevision,
      },
      {
        label: "stale-schema-only",
        key: `${ORIGIN}${homePath}?__ygo_static_rev=${encodeURIComponent(
          entry.revision,
        )}&__ygo_static_schema=${PWA_RELEASE_SCHEMA_VERSION - 1}`,
        bytes: currentBytes,
        schema: PWA_RELEASE_SCHEMA_VERSION - 1,
        revision: entry.revision,
      },
    ];
    for (const retained of retainedCases) {
      const harness = createSwHarness(swSource, shellHtmlOf(files), {
        fetchOverride: () => {
          throw new Error("network offline");
        },
      });
      await harness.seedCache(PWA_STATIC_ASSET_CACHE_NAME, {
        [retained.key]: new Response(toArrayBufferBytes(retained.bytes), {
          status: 200,
          headers: {
            "Content-Type": "image/webp",
            "X-Ygo-Asset-Url": homePath,
            "X-Ygo-Asset-Revision": retained.revision,
            "X-Ygo-Release-Schema-Version": String(retained.schema),
          },
        }),
      });
      const result = await harness.dispatchFetch({
        url: homePath,
        mode: "no-cors",
      });
      assert.ok(result.response, `${retained.label}: expected a response`);
      assert.equal(
        result.response.status,
        200,
        `${retained.label}: valid retained bytes must serve offline instead of 503`,
      );
      assert.equal(
        result.response.headers.get("content-type"),
        "image/webp",
      );
      assert.deepEqual(
        Array.from(new Uint8Array(await result.response.arrayBuffer())),
        Array.from(retained.bytes),
        `${retained.label}: retained bytes must be served intact`,
      );
      await result.waitUntil;
    }

    const corruptKey = `${ORIGIN}${homePath}?__ygo_static_rev=${encodeURIComponent(
      staleRevision,
    )}&__ygo_static_schema=${PWA_RELEASE_SCHEMA_VERSION}`;
    const corruptHarness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: () => {
        throw new Error("network offline");
      },
    });
    await corruptHarness.seedCache(PWA_STATIC_ASSET_CACHE_NAME, {
      [corruptKey]: new Response(
        toArrayBufferBytes(makeWebpBytes(0xde, 0xad, 0xbe, 0xef)),
        {
          status: 200,
          headers: {
            "Content-Type": "image/webp",
            "X-Ygo-Asset-Url": homePath,
            "X-Ygo-Asset-Revision": staleRevision,
          },
        },
      ),
    });
    const corrupt = await corruptHarness.dispatchFetch({
      url: homePath,
      mode: "no-cors",
    });
    assert.ok(corrupt.response);
    assert.equal(
      corrupt.response.status,
      0,
      "hash-mismatched retained bytes must not be served",
    );
    assert.equal(corrupt.response.type, "error");
    await corrupt.waitUntil;

    const emptyHarness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: () => {
        throw new Error("network offline");
      },
    });
    const empty = await emptyHarness.dispatchFetch({
      url: homePath,
      mode: "no-cors",
    });
    assert.ok(empty.response);
    assert.notEqual(empty.response.status, 503);
    assert.equal(empty.response.type, "error");
    await empty.waitUntil;
  });

  it("ignores resolved invalid static network responses and serves verified retained stale-revision/stale-schema bytes or network-error semantics", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const homePath = "/images/home/dragoon/effect-breakdown.webp";
    const entry = catalog.entries.find(
      (candidate) => candidate.url === homePath,
    );
    assert.ok(entry);
    const currentBytes = makeWebpBytes(7, 8, 9);
    const staleBytes = makeWebpBytes(0x91, 0x92, 0x93);
    const staleRevision = staticRevisionOfBytes(staleBytes);
    const retainedCases: Array<{
      label: string;
      key: string;
      bytes: Uint8Array;
      schema: number;
      revision: string;
    }> = [
      {
        label: "stale-revision-only",
        key: `${ORIGIN}${homePath}?__ygo_static_rev=${encodeURIComponent(
          staleRevision,
        )}&__ygo_static_schema=${PWA_RELEASE_SCHEMA_VERSION}`,
        bytes: staleBytes,
        schema: PWA_RELEASE_SCHEMA_VERSION,
        revision: staleRevision,
      },
      {
        label: "stale-schema-only",
        key: `${ORIGIN}${homePath}?__ygo_static_rev=${encodeURIComponent(
          entry.revision,
        )}&__ygo_static_schema=${PWA_RELEASE_SCHEMA_VERSION - 1}`,
        bytes: currentBytes,
        schema: PWA_RELEASE_SCHEMA_VERSION - 1,
        revision: entry.revision,
      },
    ];
    const invalidNetworks = [
      {
        label: "503 text/plain",
        make: () =>
          new Response("Static asset unavailable", {
            status: 503,
            headers: { "Content-Type": "text/plain; charset=utf-8" },
          }),
      },
      {
        label: "200 text/html",
        make: () =>
          new Response("<!doctype html><html><body>spa fallback</body></html>", {
            status: 200,
            headers: { "Content-Type": "text/html; charset=utf-8" },
          }),
      },
    ];
    for (const retained of retainedCases) {
      for (const network of invalidNetworks) {
        const harness = createSwHarness(swSource, shellHtmlOf(files), {
          fetchOverride: () => network.make(),
        });
        await harness.seedCache(PWA_STATIC_ASSET_CACHE_NAME, {
          [retained.key]: new Response(toArrayBufferBytes(retained.bytes), {
            status: 200,
            headers: {
              "Content-Type": "image/webp",
              "X-Ygo-Asset-Url": homePath,
              "X-Ygo-Asset-Revision": retained.revision,
              "X-Ygo-Release-Schema-Version": String(retained.schema),
            },
          }),
        });
        const result = await harness.dispatchFetch({
          url: homePath,
          mode: "no-cors",
        });
        assert.ok(result.response);
        assert.equal(
          result.response.status,
          200,
          `${retained.label}/${network.label}: verified retained bytes must win over a resolved invalid network response`,
        );
        assert.equal(
          result.response.headers.get("content-type"),
          "image/webp",
        );
        assert.deepEqual(
          Array.from(new Uint8Array(await result.response.arrayBuffer())),
          Array.from(retained.bytes),
          `${retained.label}/${network.label}: retained bytes must be served intact`,
        );
        await result.waitUntil;
        const cache = harness.caches.get(PWA_STATIC_ASSET_CACHE_NAME);
        assert.ok(cache);
        assert.ok(
          await cache.match(retained.key),
          `${retained.label}/${network.label}: retained entry must stay cached`,
        );
      }
    }
    for (const network of invalidNetworks) {
      const harness = createSwHarness(swSource, shellHtmlOf(files), {
        fetchOverride: () => network.make(),
      });
      const result = await harness.dispatchFetch({
        url: homePath,
        mode: "no-cors",
      });
      assert.ok(result.response);
      assert.equal(
        result.response.status,
        0,
        `${network.label}: invalid network responses without retained bytes must use network-error semantics`,
      );
      assert.equal(result.response.type, "error");
      await result.waitUntil;
    }
  });

  it("prunes only definitively invalid retained static entries and keeps valid stale-revision/schema bytes servable offline", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const homePath = "/images/home/dragoon/effect-breakdown.webp";
    const entry = catalog.entries.find(
      (candidate) => candidate.url === homePath,
    );
    assert.ok(entry);
    const staleBytes = makeWebpBytes(0x11, 0x22, 0x33);
    const staleRevision = staticRevisionOfBytes(staleBytes);
    const validStaleKey = `${ORIGIN}${homePath}?__ygo_static_rev=${encodeURIComponent(
      staleRevision,
    )}&__ygo_static_schema=${PWA_RELEASE_SCHEMA_VERSION}`;
    const validStaleSchemaKey = `${ORIGIN}${homePath}?__ygo_static_rev=${encodeURIComponent(
      entry.revision,
    )}&__ygo_static_schema=${PWA_RELEASE_SCHEMA_VERSION - 1}`;
    const invalidStaleKey = `${ORIGIN}${homePath}?__ygo_static_rev=deadbeefdeadbeef&__ygo_static_schema=${PWA_RELEASE_SCHEMA_VERSION - 1}`;
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: () => {
        throw new Error("network offline");
      },
    });
    await harness.seedCache(PWA_STATIC_ASSET_CACHE_NAME, {
      [validStaleKey]: new Response(toArrayBufferBytes(staleBytes), {
        status: 200,
        headers: {
          "Content-Type": "image/webp",
          "X-Ygo-Asset-Url": homePath,
          "X-Ygo-Asset-Revision": staleRevision,
        },
      }),
      [validStaleSchemaKey]: new Response(
        toArrayBufferBytes(makeWebpBytes(7, 8, 9)),
        {
          status: 200,
          headers: {
            "Content-Type": "image/webp",
            "X-Ygo-Asset-Url": homePath,
            "X-Ygo-Asset-Revision": entry.revision,
            "X-Ygo-Release-Schema-Version": String(
              PWA_RELEASE_SCHEMA_VERSION - 1,
            ),
          },
        },
      ),
      [invalidStaleKey]: new Response(
        "<!doctype html><html><body>poison</body></html>",
        {
          status: 200,
          headers: { "Content-Type": "text/html; charset=utf-8" },
        },
      ),
    });
    await harness.dispatchActivate();
    const staticCache = harness.caches.get(PWA_STATIC_ASSET_CACHE_NAME);
    assert.ok(staticCache);
    const keys = await staticCache.keys();
    assert.equal(
      keys.includes(validStaleKey),
      true,
      "activation prune must retain valid stale-revision bytes the fetch handler can serve",
    );
    assert.equal(
      keys.includes(validStaleSchemaKey),
      true,
      "activation prune must retain valid stale-schema bytes the fetch handler can serve",
    );
    assert.equal(
      keys.includes(invalidStaleKey),
      false,
      "activation prune must evict definitively invalid retained entries",
    );

    const offline = await harness.dispatchFetch({
      url: homePath,
      mode: "no-cors",
    });
    assert.ok(offline.response);
    assert.equal(offline.response.status, 200);
    assert.equal(offline.response.headers.get("content-type"), "image/webp");
    await offline.response.arrayBuffer();
    await offline.waitUntil;
  });
});

describe("Bootcamp warming client gating", () => {
  it("skips warming when offline, Save-Data, 2G, or below quota budget", () => {
    assert.equal(shouldWarmBootcampAssets({ online: false }), false);
    assert.equal(
      shouldWarmBootcampAssets({ online: true, connection: { saveData: true } }),
      false,
    );
    assert.equal(
      shouldWarmBootcampAssets({ online: true, connection: { effectiveType: "2g" } }),
      false,
    );
    assert.equal(
      shouldWarmBootcampAssets({
        online: true,
        connection: { effectiveType: "slow-2g" },
      }),
      false,
    );
    assert.equal(
      shouldWarmBootcampAssets({ online: true, estimate: { quota: 1000, usage: 900 } }),
      false,
    );
    assert.equal(
      shouldWarmBootcampAssets({ online: true, estimate: { quota: 10_000_000, usage: 1_000_000 } }),
      true,
    );
  });

  it("calls the SW warm message once when allowed and retries after ensureReady when worker was unavailable", async () => {
    let calls = 0;
    const okResult = {
      releaseId: "release-1",
      total: 3,
      cached: 0,
      fetched: 3,
      failed: 0,
    };
    const client = {
      warmBootcamp: async () => {
        calls += 1;
        return okResult;
      },
    };
    const result = await warmBootcampOfflineAssets({
      client,
      online: true,
      connection: null,
      estimate: null,
      ensureReady: async () => false,
    });
    assert.deepEqual(result, okResult);
    assert.equal(calls, 1);

    calls = 0;
    const skipped = await warmBootcampOfflineAssets({
      client,
      online: false,
      connection: null,
      estimate: null,
      ensureReady: async () => true,
    });
    assert.equal(skipped, null);
    assert.equal(calls, 0);

    let attempts = 0;
    const retryingClient = {
      warmBootcamp: async () => {
        attempts += 1;
        return attempts === 1 ? null : okResult;
      },
    };
    const retried = await warmBootcampOfflineAssets({
      client: retryingClient,
      online: true,
      connection: null,
      estimate: null,
      ensureReady: async () => true,
    });
    assert.deepEqual(retried, okResult);
    assert.equal(attempts, 2);
  });

  it("gates requestRuntimeDataCacheWarm under offline, Save-Data, 2G, and low-quota pressure", async () => {
    const scenarios: Array<{
      label: string;
      online: boolean;
      connection: { saveData: boolean; effectiveType: string };
      estimate: { quota: number; usage: number };
    }> = [
      {
        label: "offline",
        online: false,
        connection: { saveData: false, effectiveType: "4g" },
        estimate: { quota: 100_000_000, usage: 1_000_000 },
      },
      {
        label: "save-data",
        online: true,
        connection: { saveData: true, effectiveType: "4g" },
        estimate: { quota: 100_000_000, usage: 1_000_000 },
      },
      {
        label: "2g",
        online: true,
        connection: { saveData: false, effectiveType: "2g" },
        estimate: { quota: 100_000_000, usage: 1_000_000 },
      },
      {
        label: "low-quota",
        online: true,
        connection: { saveData: false, effectiveType: "4g" },
        estimate: { quota: 1000, usage: 999 },
      },
    ];
    for (const scenario of scenarios) {
      const batches: string[][] = [];
      const client = {
        warmRuntimeData: async (urls: string[]) => {
          batches.push([...urls]);
          return {
            releaseId: "release-1",
            warmed: [...urls],
            cached: [],
            failed: [],
          };
        },
      };
      requestRuntimeDataCacheWarm(PWA_DATA_INDEX_ZST_URL, {
        client,
        online: scenario.online,
        connection: scenario.connection,
        estimate: scenario.estimate,
      });
      await new Promise((resolve) => setTimeout(resolve, 0));
      assert.equal(
        batches.length,
        0,
        `${scenario.label}: gated runtime data warm must not message the SW`,
      );
    }

    const healthyBatches: string[][] = [];
    const healthyClient = {
      warmRuntimeData: async (urls: string[]) => {
        healthyBatches.push([...urls]);
        return {
          releaseId: "release-1",
          warmed: [...urls],
          cached: [],
          failed: [],
        };
      },
    };
    requestRuntimeDataCacheWarm(PWA_DATA_INDEX_ZST_URL, {
      client: healthyClient,
      online: true,
      connection: { saveData: false, effectiveType: "4g" },
      estimate: { quota: 100_000_000, usage: 1_000_000 },
    });
    await new Promise((resolve) => setTimeout(resolve, 0));
    assert.equal(
      healthyBatches.length,
      1,
      "healthy runtime data warming must message the SW once",
    );
    assert.equal(
      healthyBatches[0].includes(PWA_DATA_INDEX_ZST_URL),
      true,
      "healthy runtime data warm batch must include the requested URL",
    );
  });
});

class QuotaThrowMemoryCache extends MemoryCache {
  failPut = false;
  putAttempts = 0;

  override async put(input: unknown, response: Response): Promise<void> {
    this.putAttempts += 1;
    if (this.failPut) {
      const error = new Error("quota exceeded") as Error & { name: string };
      error.name = "QuotaExceededError";
      throw error;
    }
    await super.put(input, response);
  }
}

class OpaqueTestResponse extends Response {
  private readonly payloadBytes: Uint8Array<ArrayBuffer>;

  constructor(payloadBytes: Uint8Array<ArrayBuffer>) {
    super(payloadBytes, {
      status: 200,
      headers: { "Content-Type": "image/jpeg" },
    });
    this.payloadBytes = payloadBytes;
  }

  override get type(): ResponseType {
    return "opaque";
  }

  override clone(): Response {
    return new OpaqueTestResponse(this.payloadBytes);
  }
}

describe("PWA storage governance, full Bootcamp warming, and telemetry", () => {
  function bootcampSvgFiles(): PwaSourceFile[] {
    const baseFiles = makeSourceFiles();
    const baseUrls = new Set(baseFiles.map((file) => file.url));
    const bootcampDir = fileURLToPath(
      new URL("../public/bootcamp", import.meta.url),
    );
    const names = fs
      .readdirSync(bootcampDir)
      .filter((name) => name.toLowerCase().endsWith(".svg"))
      .sort();
    assert.equal(names.length, 33, "repo Bootcamp must contain 33 SVG illustrations");
    const extraFiles = names
      .filter((name) => !baseUrls.has(`/bootcamp/${name}`))
      .map((name) => ({
        url: `/bootcamp/${name}`,
        bytes: utf8(
          `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><title>${name}</title></svg>`,
        ),
      }));
    return [...baseFiles, ...extraFiles];
  }

  it("warms all 33 Bootcamp SVGs plus s10/font dependencies idempotently and serves offline/deep-link/missing-asset states gracefully", async () => {
    const files = bootcampSvgFiles();
    const artifacts = buildPwaReleaseArtifacts(files);
    const swSource = renderServiceWorker(SW_TEMPLATE, artifacts.catalog, {
      indexSnapshotVersion: PWA_INDEX_SNAPSHOT_VERSION,
    });
    const bytesByUrl = new Map(
      files.map((file) => [file.url, file.bytes] as const),
    );
    const harness = createSwHarness(swSource, shellHtmlOf(artifacts.files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (!pathname.startsWith("/bootcamp/")) return undefined;
        const bytes = bytesByUrl.get(pathname);
        if (!bytes) return undefined;
        return new Response(toArrayBufferBytes(bytes), {
          status: 200,
          headers: { "Content-Type": "image/svg+xml" },
        });
      },
    });
    await harness.dispatchInstall();
    const warmEntries = artifacts.catalog.entries.filter((entry) =>
      ["bootcamp", "s10", "font"].includes(entry.kind),
    );
    const bootcampEntries = warmEntries.filter(
      (entry) => entry.kind === "bootcamp",
    );
    assert.equal(bootcampEntries.length, 33);
    harness.fetchCalls.length = 0;

    const first = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_BOOTCAMP,
    });
    await first.waitUntil;
    const firstPayload = first.portMessages[0] as {
      total: number;
      cached: number;
      fetched: number;
      failed: number;
      skipped?: boolean;
    };
    assert.equal(firstPayload.total, warmEntries.length);
    assert.equal(firstPayload.cached, 0);
    assert.equal(firstPayload.fetched, warmEntries.length);
    assert.equal(firstPayload.failed, 0);
    assert.notEqual(firstPayload.skipped, true);
    const staticCache = harness.caches.get(PWA_STATIC_ASSET_CACHE_NAME);
    assert.ok(staticCache);
    for (const entry of warmEntries) {
      assert.ok(
        await staticCache.match(staticKeyOfEntry(entry)),
        `expected warmed Bootcamp dependency ${entry.url}`,
      );
    }

    harness.fetchCalls.length = 0;
    const second = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_BOOTCAMP,
    });
    await second.waitUntil;
    const secondPayload = second.portMessages[0] as {
      cached: number;
      fetched: number;
      failed: number;
      skipped?: boolean;
    };
    assert.equal(secondPayload.cached, warmEntries.length);
    assert.equal(secondPayload.fetched, 0);
    assert.equal(secondPayload.failed, 0);
    assert.notEqual(secondPayload.skipped, true);
    assert.equal(harness.fetchCalls.length, 0);

    await harness.dispatchActivate();
    for (const route of [
      "/bootcamp",
      "/bootcamp/summoning",
      "/bootcamp/summoning/link-emz-colinking",
      "/bootcamp/chains/chains-lifo?q=ash",
    ]) {
      const navigation = await harness.dispatchFetch({
        url: route,
        mode: "navigate",
      });
      assert.ok(navigation.response, `expected shell for ${route}`);
      assert.equal(navigation.response.status, 200);
      assert.equal(await navigation.response.text(), shellHtmlOf(artifacts.files));
      await navigation.waitUntil;
    }

    let offline = false;
    const offlineHarness = createSwHarness(swSource, shellHtmlOf(artifacts.files), {
      fetchOverride: () => {
        if (offline) throw new Error("network unreachable");
        return undefined;
      },
    });
    await offlineHarness.dispatchActivate();
    offline = true;
    const coldNavigation = await offlineHarness.dispatchFetch({
      url: "/bootcamp/summoning/link-emz-colinking",
      mode: "navigate",
    });
    const coldResponse = coldNavigation.response;
    assert.ok(coldResponse);
    assert.equal(coldResponse.status, 503);
    assert.equal(
      coldResponse.headers.get("Content-Type"),
      "text/html; charset=utf-8",
    );
    const offlineBody = await coldResponse.text();
    assert.ok(offlineBody.includes("You are offline"));
    await coldNavigation.waitUntil;

    const missingUncatalogued = await offlineHarness.dispatchFetch({
      url: "/s10/not-in-catalog.webp",
    });
    const missingUncataloguedResponse = missingUncatalogued.response;
    assert.ok(missingUncataloguedResponse);
    assert.equal(missingUncataloguedResponse.status, 404);
    assert.ok(
      (await missingUncataloguedResponse.text()).includes(
        "Static asset unavailable",
      ),
    );
    const missingCached = await offlineHarness.dispatchFetch({
      url: "/images/home/dragoon/effect-breakdown.webp",
    });
    const missingCachedResponse = missingCached.response;
    assert.ok(missingCachedResponse);
    assert.notEqual(
      missingCachedResponse.status,
      503,
      "cold offline Home images must degrade via network-error semantics, not text/plain 503",
    );
    assert.equal(missingCachedResponse.type, "error");
    assert.equal(missingCachedResponse.status, 0);
    await missingCached.waitUntil;
  });

  it("retains valid shell, data, static, and WASM entries across activations with no TTL/LRU/count/size eviction while removing obsolete artwork caches", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const zstEntry = catalog.entries.find(
      (entry) => entry.url === PWA_DATA_INDEX_ZST_URL,
    );
    const wasmEntry = catalog.entries.find(
      (entry) => entry.kind === "wasm" && entry.url.endsWith(".zst"),
    );
    assert.ok(zstEntry);
    assert.ok(wasmEntry);
    const zstFile = files.find((file) => file.url === PWA_DATA_INDEX_ZST_URL);
    const wasmFile = files.find((file) => file.url === wasmEntry.url);
    assert.ok(zstFile);
    assert.ok(wasmFile);
    const zstBytes = zstFile.bytes;
    const wasmBytes = wasmFile.bytes;
    const popBytes = makePopularitySidecarBytes();
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
          return descriptorResponse(catalog);
        }
        if (pathname === PWA_DATA_INDEX_ZST_URL) {
          return new Response(toArrayBufferBytes(zstBytes), {
            status: 200,
            headers: { "Content-Type": "application/zstd" },
          });
        }
        if (pathname === PWA_DATA_POPULARITY_URL) {
          return new Response(toArrayBufferBytes(popBytes), {
            status: 200,
            headers: {
              "Content-Type": "application/octet-stream",
              "Content-Length": String(popBytes.byteLength),
            },
          });
        }
        if (pathname === wasmEntry.url) {
          return new Response(toArrayBufferBytes(wasmBytes), {
            status: 200,
            headers: { "Content-Type": "application/zstd" },
          });
        }
        if (new URL(url).hostname === "images.ygoprodeck.com") {
          return new Response(new Uint8Array([0xff, 0xd8, 0xff, 0xe0]), {
            status: 200,
            headers: { "Content-Type": "image/jpeg", "Content-Length": "4" },
          });
        }
        return undefined;
      },
    });
    await harness.dispatchInstall();
    const artworkEntries: Record<string, Response> = {};
    for (let index = 0; index < 40; index += 1) {
      artworkEntries[
        `https://images.ygoprodeck.com/images/cards_cropped/${10000000 + index}.jpg`
      ] = new Response(new Uint8Array([0xff, 0xd8, 0xff, 0xe0]), {
        status: 200,
        headers: { "Content-Type": "image/jpeg", "Content-Length": "4" },
      });
    }
    await harness.seedCache(PWA_ART_CACHE_NAME, artworkEntries);
    await harness.dispatchActivate();

    const bootcampWarm = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_BOOTCAMP,
    });
    await bootcampWarm.waitUntil;
    assert.equal((bootcampWarm.portMessages[0] as { failed: number }).failed, 0);

    const dataFetch = await harness.dispatchFetch({
      url: PWA_DATA_INDEX_ZST_URL,
      mode: "cors",
    });
    assert.equal(dataFetch.response?.status, 200);
    await dataFetch.waitUntil;
    const wasmFetch = await harness.dispatchFetch({
      url: wasmEntry.url,
      mode: "cors",
    });
    assert.equal(wasmFetch.response?.status, 200);
    await wasmFetch.waitUntil;

    const shellName = `ygo-shell-v1-${catalog.releaseId}`;
    const dataCacheKey = `${ORIGIN}${PWA_DATA_INDEX_ZST_URL}?__ygo_data_rev=${encodeURIComponent(zstEntry.revision)}&__ygo_data_schema=${PWA_DATA_SCHEMA_VERSION}`;
    const snapshotCounts = async () => {
      const staticCache = harness.caches.get(PWA_STATIC_ASSET_CACHE_NAME);
      const dataCache = harness.caches.get("ygo-data-v1");
      const wasmCache = harness.caches.get(PWA_WASM_ASSET_CACHE_NAME);
      const shellCache = harness.caches.get(shellName);
      assert.ok(staticCache && dataCache && wasmCache && shellCache);
      return {
        obsoleteArtworkCachePresent:
          harness.caches.get(PWA_ART_CACHE_NAME) !== undefined,
        static: (await staticCache.keys()).length,
        data: (await dataCache.keys()).length,
        wasm: (await wasmCache.keys()).length,
        shell: (await shellCache.keys()).length,
        dataMatch: Boolean(await dataCache.match(dataCacheKey)),
        wasmMatch: Boolean(await wasmCache.match(new URL(wasmEntry.url, ORIGIN).href)),
        shellMatch: Boolean(await shellCache.match(`${ORIGIN}/index.html`)),
      };
    };
    const initial = await snapshotCounts();
    assert.equal(
      initial.obsoleteArtworkCachePresent,
      false,
      "obsolete opaque artwork cache must be removed on activation",
    );
    assert.ok(initial.static >= 4);
    assert.ok(initial.data >= 1);
    assert.ok(initial.wasm >= 1);
    assert.ok(initial.shell >= 1);
    assert.deepEqual(
      {
        dataMatch: initial.dataMatch,
        wasmMatch: initial.wasmMatch,
        shellMatch: initial.shellMatch,
      },
      { dataMatch: true, wasmMatch: true, shellMatch: true },
    );

    for (let round = 0; round < 3; round += 1) {
      await harness.dispatchActivate();
      const telemetryReply = await harness.dispatchMessage({
        type: SW_MESSAGE_TYPES.GET_SW_TELEMETRY,
      });
      await telemetryReply.waitUntil;
    }
    const after = await snapshotCounts();
    assert.deepEqual(after, initial);
    const telemetryReply = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.GET_SW_TELEMETRY,
    });
    await telemetryReply.waitUntil;
    const telemetry = telemetryReply.portMessages[0] as {
      classes: {
        artwork: {
          entries: number;
          bytes: number;
          opaqueEntries: number;
          opaqueQuotaPaddingBytes: number;
        };
      };
    };
    assert.equal(telemetry.classes.artwork.entries, 0);
    assert.equal(telemetry.classes.artwork.bytes, 0);
    assert.equal(telemetry.classes.artwork.opaqueEntries, 0);
    assert.equal(telemetry.classes.artwork.opaqueQuotaPaddingBytes, 0);
  });

  it("stops speculative caching on QuotaExceededError without evicting valid entries and broadcasts storage pressure", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const caches = new MemoryCaches(() => new QuotaThrowMemoryCache());
    const broadcasts: unknown[] = [];
    const windowClient = {
      url: `${ORIGIN}/`,
      navigate: async () => {
        throw new Error("quota pressure must not navigate");
      },
      postMessage: (message: unknown) => {
        broadcasts.push(message);
      },
    };
    const zstEntry = catalog.entries.find(
      (entry) => entry.url === PWA_DATA_INDEX_ZST_URL,
    );
    assert.ok(zstEntry);
    const zstFile = files.find((file) => file.url === PWA_DATA_INDEX_ZST_URL);
    assert.ok(zstFile);
    const zstBytes = zstFile.bytes;
    const popBytes = makePopularitySidecarBytes();
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      caches,
      windowClients: [windowClient],
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
          return descriptorResponse(catalog);
        }
        if (pathname === PWA_DATA_INDEX_ZST_URL) {
          return new Response(toArrayBufferBytes(zstBytes), {
            status: 200,
            headers: { "Content-Type": "application/zstd" },
          });
        }
        if (pathname === PWA_DATA_POPULARITY_URL) {
          return new Response(toArrayBufferBytes(popBytes), {
            status: 200,
            headers: {
              "Content-Type": "application/octet-stream",
              "Content-Length": String(popBytes.byteLength),
            },
          });
        }
        return undefined;
      },
    });
    await harness.dispatchInstall();
    await harness.seedCache(PWA_ART_CACHE_NAME, {
      "https://images.ygoprodeck.com/images/cards_cropped/11111111.jpg":
        new Response(new Uint8Array([0xff, 0xd8, 0xff, 0xe0]), {
          status: 200,
          headers: { "Content-Type": "image/jpeg", "Content-Length": "4" },
        }),
    });
    await harness.dispatchActivate();
    assert.equal(
      harness.caches.get(PWA_ART_CACHE_NAME),
      undefined,
      "obsolete opaque artwork cache must be removed on activation",
    );

    const bootcampWarm = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_BOOTCAMP,
    });
    await bootcampWarm.waitUntil;
    assert.equal((bootcampWarm.portMessages[0] as { failed: number }).failed, 0);

    const dataFetch = await harness.dispatchFetch({
      url: PWA_DATA_INDEX_ZST_URL,
      mode: "cors",
    });
    assert.equal(dataFetch.response?.status, 200);
    await dataFetch.waitUntil;

    const staticCache = harness.caches.get(PWA_STATIC_ASSET_CACHE_NAME) as QuotaThrowMemoryCache;
    const dataCache = harness.caches.get("ygo-data-v1") as QuotaThrowMemoryCache;
    assert.ok(staticCache && dataCache);
    const bootcampEntry = catalog.entries.find(
      (entry) => entry.url === "/bootcamp/battle-combat-replay.svg",
    );
    assert.ok(bootcampEntry);
    const dataKey = `${ORIGIN}${PWA_DATA_INDEX_ZST_URL}?__ygo_data_rev=${encodeURIComponent(zstEntry.revision)}&__ygo_data_schema=${PWA_DATA_SCHEMA_VERSION}`;
    assert.ok(await staticCache.match(staticKeyOfEntry(bootcampEntry)));
    assert.ok(await dataCache.match(dataKey));

    staticCache.failPut = true;
    dataCache.failPut = true;
    broadcasts.length = 0;

    const homeQuotaWarm = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_HOME_ASSETS,
      urls: ["/images/home/dragoon/effect-breakdown.webp"],
    });
    await homeQuotaWarm.waitUntil;
    const homeQuotaPayload = homeQuotaWarm.portMessages[0] as {
      skipped?: boolean;
      fetched: number;
      failed: number;
      failedUrls: string[];
    };
    assert.notEqual(homeQuotaPayload.skipped, true);
    assert.equal(homeQuotaPayload.fetched, 0);
    assert.equal(homeQuotaPayload.failed, 1);
    assert.deepEqual(Array.from(homeQuotaPayload.failedUrls), [
      "/images/home/dragoon/effect-breakdown.webp",
    ]);
    assert.ok(await staticCache.match(staticKeyOfEntry(bootcampEntry)));
    assert.ok(await dataCache.match(dataKey));
    assert.ok(
      broadcasts.some(
        (message) =>
          (message as { type?: string }).type ===
            SW_MESSAGE_TYPES.SW_STORAGE_PRESSURE &&
          (message as { payload?: { pressure?: boolean } }).payload?.pressure ===
            true,
      ),
      "quota failure must broadcast SW_STORAGE_PRESSURE",
    );

    const staticQuotaRequest = await harness.dispatchFetch({
      url: "/images/home/sky-striker-raye/effect-breakdown.webp",
    });
    assert.equal(staticQuotaRequest.response?.status, 200);
    await staticQuotaRequest.waitUntil;
    assert.ok(await staticCache.match(staticKeyOfEntry(bootcampEntry)));

    const dataQuotaWarm = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_RUNTIME_DATA,
      urls: [PWA_DATA_POPULARITY_URL],
    });
    await dataQuotaWarm.waitUntil;
    const dataQuotaPayload = dataQuotaWarm.portMessages[0] as {
      skipped?: boolean;
      warmed: string[];
      cached: string[];
      failed: string[];
    };
    assert.equal(
      dataQuotaPayload.skipped,
      true,
      "speculative runtime data warming must stop after quota pressure",
    );
    assert.deepEqual(Array.from(dataQuotaPayload.warmed), []);
    assert.deepEqual(Array.from(dataQuotaPayload.cached), []);
    assert.deepEqual(Array.from(dataQuotaPayload.failed), []);
    assert.ok(await dataCache.match(dataKey));

    const bootcampAfter = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_BOOTCAMP,
    });
    await bootcampAfter.waitUntil;
    assert.equal(
      (bootcampAfter.portMessages[0] as { skipped?: boolean }).skipped,
      true,
      "speculative Bootcamp warming must stop after quota pressure",
    );
    const homeAfter = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_HOME_ASSETS,
      urls: ["/images/home/dragoon/effect-breakdown.webp"],
    });
    await homeAfter.waitUntil;
    assert.equal(
      (homeAfter.portMessages[0] as { skipped?: boolean }).skipped,
      true,
      "speculative Home warming must stop after quota pressure",
    );

    const telemetryReply = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.GET_SW_TELEMETRY,
    });
    await telemetryReply.waitUntil;
    const telemetry = telemetryReply.portMessages[0] as {
      quota: { pressure: boolean; lastQuotaErrorAt: number | null };
    };
    assert.equal(telemetry.quota.pressure, true);
    assert.equal(typeof telemetry.quota.lastQuotaErrorAt, "number");
  });

  it("gates SW Bootcamp warming under offline, Save-Data, 2G, and low-quota pressure while artwork warming stays a Cache-Storage-free no-op", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const storageEstimate: { quota: number; usage: number } = {
      quota: 100_000_000,
      usage: 1_000_000,
    };
    const nav = {
      onLine: true,
      connection: { saveData: false, effectiveType: "4g" },
      storage: {
        estimate: async () => storageEstimate,
        persisted: async () => true,
      },
    };
    const artworkUrl = (id: number) =>
      `https://images.ygoprodeck.com/images/cards_cropped/${id}.jpg`;
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      navigator: nav,
    });
    await harness.dispatchInstall();
    await harness.dispatchActivate();

    nav.onLine = false;
    harness.fetchCalls.length = 0;
    const offlineBootcamp = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_BOOTCAMP,
    });
    await offlineBootcamp.waitUntil;
    assert.equal(
      (offlineBootcamp.portMessages[0] as { skipped?: boolean }).skipped,
      true,
    );
    assert.equal(harness.fetchCalls.length, 0);

    nav.onLine = true;
    nav.connection.saveData = true;
    const saveDataBootcamp = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_BOOTCAMP,
    });
    await saveDataBootcamp.waitUntil;
    assert.equal(
      (saveDataBootcamp.portMessages[0] as { skipped?: boolean }).skipped,
      true,
    );
    assert.equal(harness.fetchCalls.length, 0);

    nav.connection.saveData = false;
    nav.connection.effectiveType = "2g";
    const slowBootcamp = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_BOOTCAMP,
    });
    await slowBootcamp.waitUntil;
    assert.equal(
      (slowBootcamp.portMessages[0] as { skipped?: boolean }).skipped,
      true,
    );
    assert.equal(harness.fetchCalls.length, 0);

    nav.connection.effectiveType = "4g";
    storageEstimate.quota = 100_000;
    storageEstimate.usage = 99_500;
    const lowQuotaBootcamp = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_BOOTCAMP,
    });
    await lowQuotaBootcamp.waitUntil;
    assert.equal(
      (lowQuotaBootcamp.portMessages[0] as { skipped?: boolean }).skipped,
      true,
    );
    assert.equal(harness.fetchCalls.length, 0);

    storageEstimate.quota = 100_000_000;
    storageEstimate.usage = 1_000_000;
    const healthyBootcamp = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_BOOTCAMP,
    });
    await healthyBootcamp.waitUntil;
    const healthyBootcampPayload = healthyBootcamp.portMessages[0] as {
      skipped?: boolean;
      fetched: number;
      failed: number;
    };
    assert.notEqual(healthyBootcampPayload.skipped, true);
    assert.equal(healthyBootcampPayload.failed, 0);
    assert.ok(healthyBootcampPayload.fetched > 0);

    harness.fetchCalls.length = 0;
    const artFirst = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_ARTWORK,
      urls: [artworkUrl(1)],
    });
    await artFirst.waitUntil;
    const artFirstPayload = artFirst.portMessages[0] as {
      total: number;
      skipped?: boolean;
      cached: number;
      fetched: number;
      failed: number;
    };
    assert.equal(artFirstPayload.total, 1);
    assert.equal(artFirstPayload.skipped, true);
    assert.equal(artFirstPayload.cached, 0);
    assert.equal(artFirstPayload.fetched, 0);
    assert.equal(artFirstPayload.failed, 0);
    assert.equal(harness.fetchCalls.length, 0);
    assert.equal(harness.caches.get(PWA_ART_CACHE_NAME), undefined);

    const telemetryReply = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.GET_SW_TELEMETRY,
    });
    await telemetryReply.waitUntil;
    const telemetry = telemetryReply.portMessages[0] as {
      classes: {
        artwork: {
          entries: number;
          bytes: number;
          opaqueEntries: number;
          opaqueQuotaPaddingBytes: number;
        };
      };
      quota: {
        accountedUsage: number;
        opaqueEntries: number;
        opaqueQuotaPaddingBytes: number;
        persistent: boolean;
        pressure: boolean;
        available: number;
        usage: number;
        quota: number;
      };
    };
    assert.equal(telemetry.classes.artwork.entries, 0);
    assert.equal(telemetry.classes.artwork.bytes, 0);
    assert.equal(telemetry.classes.artwork.opaqueEntries, 0);
    assert.equal(telemetry.classes.artwork.opaqueQuotaPaddingBytes, 0);
    assert.equal(telemetry.quota.opaqueEntries, 0);
    assert.equal(telemetry.quota.opaqueQuotaPaddingBytes, 0);
    assert.equal(telemetry.quota.accountedUsage, 1_000_000);
    assert.equal(telemetry.quota.persistent, true);
    assert.equal(telemetry.quota.usage, 1_000_000);
    assert.equal(telemetry.quota.quota, 100_000_000);
    assert.equal(telemetry.quota.available, 99_000_000);
    assert.equal(telemetry.quota.pressure, false);

    storageEstimate.quota = 2_500_000;
    storageEstimate.usage = 2_000_000;
    harness.fetchCalls.length = 0;
    const artLowQuota = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_ARTWORK,
      urls: [artworkUrl(2)],
    });
    await artLowQuota.waitUntil;
    assert.equal(
      (artLowQuota.portMessages[0] as { skipped?: boolean }).skipped,
      true,
    );
    assert.equal(
      (artLowQuota.portMessages[0] as { fetched: number }).fetched,
      0,
    );
    assert.equal(harness.fetchCalls.length, 0);

    storageEstimate.usage = 1_000_000;
    storageEstimate.quota = 100_000_000;
    harness.fetchCalls.length = 0;

    nav.connection.saveData = true;
    const savedArt = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_ARTWORK,
      urls: [artworkUrl(3)],
    });
    await savedArt.waitUntil;
    assert.equal((savedArt.portMessages[0] as { skipped?: boolean }).skipped, true);
    assert.equal(harness.fetchCalls.length, 0);
    nav.connection.saveData = false;
    nav.onLine = false;
    const offlineArt = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_ARTWORK,
      urls: [artworkUrl(4)],
    });
    await offlineArt.waitUntil;
    assert.equal((offlineArt.portMessages[0] as { skipped?: boolean }).skipped, true);
    assert.equal(harness.fetchCalls.length, 0);

    const catalogCount = catalog.entries.length;
    assert.ok(catalogCount > 0);
  });

  it("does not intercept YGOPro artwork requests so the browser HTTP cache serves or misses them directly", async () => {
    const { files, swSource } = makeCatalog();
    const cachedUrl =
      "https://images.ygoprodeck.com/images/cards_cropped/55555555.jpg";
    const uncachedUrl =
      "https://images.ygoprodeck.com/images/cards_cropped/66666666.jpg";
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      navigator: { onLine: false, connection: { effectiveType: "4g" } },
    });
    await harness.dispatchInstall();
    await harness.seedCache(PWA_ART_CACHE_NAME, {
      [cachedUrl]: new Response(new Uint8Array([0xff, 0xd8, 0xff, 0xe1]), {
        status: 200,
        headers: { "Content-Type": "image/jpeg" },
      }),
    });
    await harness.dispatchActivate();
    assert.equal(
      harness.caches.get(PWA_ART_CACHE_NAME),
      undefined,
      "obsolete opaque artwork cache must be removed on activation",
    );
    harness.fetchCalls.length = 0;

    for (const url of [cachedUrl, uncachedUrl]) {
      const dispatched = await harness.dispatchFetch({ url, mode: "no-cors" });
      assert.equal(
        dispatched.response,
        null,
        "cross-origin artwork must bypass the service worker",
      );
      await dispatched.waitUntil;
    }
    assert.equal(
      harness.fetchCalls.length,
      0,
      "the service worker must not fetch YGOPro artwork bytes",
    );
    assert.equal(
      harness.caches.get(PWA_ART_CACHE_NAME),
      undefined,
      "the service worker must not recreate the obsolete artwork cache",
    );

    const telemetryReply = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.GET_SW_TELEMETRY,
    });
    await telemetryReply.waitUntil;
    const telemetry = telemetryReply.portMessages[0] as {
      classes: {
        artwork: {
          cacheHits: number;
          networkRequests: number;
          networkBytes: number;
          entries: number;
          bytes: number;
        };
      };
    };
    assert.equal(telemetry.classes.artwork.cacheHits, 0);
    assert.equal(telemetry.classes.artwork.networkRequests, 0);
    assert.equal(telemetry.classes.artwork.networkBytes, 0);
    assert.equal(telemetry.classes.artwork.entries, 0);
    assert.equal(telemetry.classes.artwork.bytes, 0);
  });

  it("reports zero legacy artwork telemetry after a worker restart without opening obsolete artwork caches", async () => {
    const { files, swSource } = makeCatalog();
    const opaqueUrl =
      "https://images.ygoprodeck.com/images/cards_cropped/77777777.jpg";
    const sizedUrl =
      "https://images.ygoprodeck.com/images/cards_cropped/88888888.jpg";
    let artworkOpenCalls = 0;
    class ArtworkSpyCaches extends MemoryCaches {
      override async open(name: string): Promise<MemoryCache> {
        if (name === PWA_ART_CACHE_NAME) artworkOpenCalls += 1;
        return super.open(name);
      }
    }
    const caches = new ArtworkSpyCaches();
    const harness = createSwHarness(swSource, shellHtmlOf(files), { caches });
    await harness.seedCache(PWA_ART_CACHE_NAME, {
      [opaqueUrl]: new OpaqueTestResponse(
        new Uint8Array([0xff, 0xd8, 0xff, 0xe0]),
      ),
      [sizedUrl]: new Response(new Uint8Array([0xff, 0xd8, 0xff, 0xe2]), {
        status: 200,
        headers: {
          "Content-Type": "image/jpeg",
          "Content-Length": "4",
        },
      }),
    });
    artworkOpenCalls = 0;
    // No install/activate: a freshly restarted worker must report zero legacy
    // Cache Storage artwork metrics without scanning obsolete artwork caches.
    const telemetryReply = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.GET_SW_TELEMETRY,
    });
    await telemetryReply.waitUntil;
    const telemetry = telemetryReply.portMessages[0] as {
      classes: {
        artwork: {
          entries: number;
          bytes: number;
          opaqueEntries: number;
          opaqueQuotaPaddingBytes: number;
        };
      };
      quota: { opaqueEntries: number; opaqueQuotaPaddingBytes: number };
    };
    assert.equal(
      artworkOpenCalls,
      0,
      "telemetry must not open the obsolete artwork cache",
    );
    assert.equal(telemetry.classes.artwork.entries, 0);
    assert.equal(telemetry.classes.artwork.bytes, 0);
    assert.equal(telemetry.classes.artwork.opaqueEntries, 0);
    assert.equal(telemetry.classes.artwork.opaqueQuotaPaddingBytes, 0);
    assert.equal(telemetry.quota.opaqueEntries, 0);
    assert.equal(telemetry.quota.opaqueQuotaPaddingBytes, 0);
  });

  it("broadcasts SW_DATA_UPDATED only when data revisions change and never activates a waiting worker mid-session", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const broadcasts: unknown[] = [];
    const navigations: string[] = [];
    const windowClient = {
      url: `${ORIGIN}/`,
      navigate: async (url?: string) => {
        navigations.push(url ?? "");
      },
      postMessage: (message: unknown) => {
        broadcasts.push(message);
      },
    };
    const baseRevisions = catalogDataRevisions(catalog);
    let descriptorRevisions: Record<string, string> = baseRevisions;
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      windowClients: [windowClient],
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
          return descriptorResponse(catalog, {
            dataRevisions: descriptorRevisions,
          });
        }
        return undefined;
      },
    });
    await harness.dispatchInstall();
    await harness.dispatchActivate();
    broadcasts.length = 0;

    const unchanged = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.REVALIDATE_DATA,
      force: true,
    });
    await unchanged.waitUntil;
    assert.equal(
      broadcasts.filter(
        (message) =>
          (message as { type?: string }).type === SW_MESSAGE_TYPES.SW_DATA_UPDATED,
      ).length,
      0,
    );

    descriptorRevisions = {
      ...baseRevisions,
      [PWA_DATA_POPULARITY_URL]: "rev-new-1234567890",
    };
    const changed = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.REVALIDATE_DATA,
      force: true,
    });
    await changed.waitUntil;
    const updated = broadcasts.filter(
      (message) =>
        (message as { type?: string }).type === SW_MESSAGE_TYPES.SW_DATA_UPDATED,
    );
    assert.equal(updated.length, 1);
    const payload = (
      updated[0] as {
        payload: {
          releaseId: string;
          compatible: boolean;
          changedUrls: string[];
          dataRevisions: Record<string, string>;
        };
      }
    ).payload;
    assert.equal(payload.releaseId, catalog.releaseId);
    assert.equal(payload.compatible, true);
    assert.deepEqual(Array.from(payload.changedUrls), [PWA_DATA_POPULARITY_URL]);
    assert.equal(
      payload.dataRevisions[PWA_DATA_POPULARITY_URL],
      "rev-new-1234567890",
    );
    assert.equal(harness.self.skipWaitingCalls, 0);
    assert.deepEqual(navigations, []);
  });

  it("counts decoded networkBytes for compressed static responses without Content-Length", async () => {
    const { files, swSource } = makeCatalog();
    const bootcampPath = "/bootcamp/battle-combat-replay.svg";
    const homePath = "/images/home/dragoon/effect-breakdown.webp";
    const bootcampBytes = files.find((file) => file.url === bootcampPath)?.bytes;
    const homeBytes = files.find((file) => file.url === homePath)?.bytes;
    assert.ok(bootcampBytes);
    assert.ok(homeBytes);
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === bootcampPath) {
          return new Response(toArrayBufferBytes(bootcampBytes), {
            status: 200,
            headers: {
              "Content-Type": "image/svg+xml",
              "Content-Encoding": "gzip",
            },
          });
        }
        if (pathname === homePath) {
          return new Response(toArrayBufferBytes(homeBytes), {
            status: 200,
            headers: {
              "Content-Type": "image/webp",
              "Content-Encoding": "gzip",
            },
          });
        }
        return undefined;
      },
    });
    const bootcamp = await harness.dispatchFetch({
      url: bootcampPath,
      mode: "no-cors",
    });
    assert.ok(bootcamp.response);
    assert.equal(bootcamp.response.status, 200);
    await bootcamp.response.arrayBuffer();
    await bootcamp.waitUntil;
    const home = await harness.dispatchFetch({
      url: homePath,
      mode: "no-cors",
    });
    assert.ok(home.response);
    assert.equal(home.response.status, 200);
    await home.response.arrayBuffer();
    await home.waitUntil;
    const telemetryReply = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.GET_SW_TELEMETRY,
    });
    await telemetryReply.waitUntil;
    const telemetry = telemetryReply.portMessages[0] as {
      classes: {
        bootcamp: { networkRequests: number; networkBytes: number };
        homeAssets: { networkRequests: number; networkBytes: number };
      };
    };
    assert.equal(telemetry.classes.bootcamp.networkRequests, 1);
    assert.equal(
      telemetry.classes.bootcamp.networkBytes,
      bootcampBytes.byteLength,
      "compressed bootcamp responses without Content-Length must report body bytes",
    );
    assert.equal(telemetry.classes.homeAssets.networkRequests, 1);
    assert.equal(
      telemetry.classes.homeAssets.networkBytes,
      homeBytes.byteLength,
      "compressed static responses without Content-Length must report body bytes",
    );
  });

  it("resolves streamed hashed WASM responses before slow bodies finish and counts networkBytes once", async () => {
    const { files, swSource } = makeCatalog();
    const wasmPath = "/assets/ygo_psct_wasm_bg.wasm-ccc.zst";
    const wasmBytes = new Uint8Array([0x28, 0xb5, 0x2f, 0xfd, 9, 8, 7, 6]);
    let bodyCompleted = false;
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        if (new URL(url).pathname !== wasmPath) return undefined;
        let sent = 4;
        const stream = new ReadableStream<Uint8Array>({
          start(controller) {
            controller.enqueue(wasmBytes.slice(0, 4));
            const timer = setInterval(() => {
              if (sent < wasmBytes.length) {
                controller.enqueue(wasmBytes.slice(sent, sent + 1));
                sent += 1;
                return;
              }
              clearInterval(timer);
              bodyCompleted = true;
              controller.close();
            }, 25);
          },
        });
        // Deliberately omit Content-Length (matching gzip/HTTP2 responses).
        return new Response(stream, {
          status: 200,
          headers: { "Content-Type": "application/zstd" },
        });
      },
    });
    await harness.dispatchInstall();
    await harness.dispatchActivate();

    const dispatched = await withTestTimeout(
      harness.dispatchFetch({ url: wasmPath, mode: "cors" }),
      "streamed hashed WASM response must resolve before its body finishes",
      300,
    );
    assert.ok(dispatched.response);
    assert.equal(dispatched.response.status, 200);
    assert.equal(
      bodyCompleted,
      false,
      "response must resolve while the slow body is still streaming",
    );
    const reader = dispatched.response.body?.getReader();
    assert.ok(reader);
    const chunks: number[] = [];
    while (true) {
      const { value, done } = await reader.read();
      if (done) break;
      if (value) chunks.push(...Array.from(value));
    }
    assert.deepEqual(chunks, Array.from(wasmBytes));
    assert.equal(bodyCompleted, true);
    await dispatched.waitUntil;

    const telemetryReply = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.GET_SW_TELEMETRY,
    });
    await telemetryReply.waitUntil;
    const telemetry = telemetryReply.portMessages[0] as {
      classes: {
        assets: { networkRequests: number; networkBytes: number };
      };
    };
    assert.equal(telemetry.classes.assets.networkRequests, 1);
    assert.equal(
      telemetry.classes.assets.networkBytes,
      wasmBytes.byteLength,
      "streaming telemetry must eventually report each body byte exactly once",
    );
  });

  it("resolves streamed data responses before slow bodies finish and counts networkBytes asynchronously", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const dataBytes = new Uint8Array([0x28, 0xb5, 0x2f, 0xfd, 5, 6, 7, 8]);
    let bodyCompleted = false;
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
          return descriptorResponse(catalog);
        }
        if (pathname !== PWA_DATA_INDEX_ZST_URL) return undefined;
        let sent = 4;
        const stream = new ReadableStream<Uint8Array>({
          start(controller) {
            controller.enqueue(dataBytes.slice(0, 4));
            const timer = setInterval(() => {
              if (sent < dataBytes.length) {
                controller.enqueue(dataBytes.slice(sent, sent + 1));
                sent += 1;
                return;
              }
              clearInterval(timer);
              bodyCompleted = true;
              controller.close();
            }, 25);
          },
        });
        return new Response(stream, {
          status: 200,
          headers: { "Content-Type": "application/zstd" },
        });
      },
    });
    await harness.dispatchInstall();
    await harness.dispatchActivate();

    const dispatched = await withTestTimeout(
      harness.dispatchFetch({
        url: PWA_DATA_INDEX_ZST_URL,
        mode: "cors",
        headers: {
          "X-Ygo-Expected-Data-Schema": String(PWA_DATA_SCHEMA_VERSION),
          "X-Ygo-Expected-Index-Snapshot": String(PWA_INDEX_SNAPSHOT_VERSION),
        },
      }),
      "streamed data response must resolve before its body finishes",
      300,
    );
    assert.ok(dispatched.response);
    assert.equal(dispatched.response.status, 200);
    assert.equal(
      bodyCompleted,
      false,
      "data response must resolve while the slow body is still streaming",
    );
    const reader = dispatched.response.body?.getReader();
    assert.ok(reader);
    const chunks: number[] = [];
    while (true) {
      const { value, done } = await reader.read();
      if (done) break;
      if (value) chunks.push(...Array.from(value));
    }
    assert.deepEqual(chunks, Array.from(dataBytes));
    assert.equal(bodyCompleted, true);
    await dispatched.waitUntil;

    const telemetryReply = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.GET_SW_TELEMETRY,
    });
    await telemetryReply.waitUntil;
    const telemetry = telemetryReply.portMessages[0] as {
      classes: {
        data: { networkRequests: number; networkBytes: number };
      };
    };
    assert.equal(telemetry.classes.data.networkRequests, 1);
    assert.equal(
      telemetry.classes.data.networkBytes,
      dataBytes.byteLength,
      "streaming data telemetry must count body bytes once after completion",
    );
  });

  it("reports healthy 3 MB / 147 MB storage with zero legacy artwork padding telemetry, no false pressure, and active warming", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const MB = 1024 * 1024;
    const storageEstimate = {
      quota: 147 * MB,
      usage: 3 * MB,
    };
    const nav = {
      onLine: true,
      connection: { saveData: false, effectiveType: "4g" },
      storage: {
        estimate: async () => storageEstimate,
        persisted: async () => true,
      },
    };
    const makeOpaqueArtwork = () =>
      new OpaqueTestResponse(
        new Uint8Array([0xff, 0xd8, 0xff, 0xe0]),
      );
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      navigator: nav,
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
          return descriptorResponse(catalog);
        }
        if (new URL(url).hostname === "images.ygoprodeck.com") {
          return makeOpaqueArtwork();
        }
        return undefined;
      },
    });
    const artworkEntries: Record<string, Response> = {};
    for (let index = 0; index < 22; index += 1) {
      artworkEntries[
        `https://images.ygoprodeck.com/images/cards_cropped/${90000000 + index}.jpg`
      ] = makeOpaqueArtwork();
    }
    await harness.dispatchInstall();
    await harness.seedCache(PWA_ART_CACHE_NAME, artworkEntries);
    await harness.dispatchActivate();
    assert.equal(
      harness.caches.get(PWA_ART_CACHE_NAME),
      undefined,
      "legacy opaque artwork cache must be removed from Cache Storage",
    );

    const telemetryReply = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.GET_SW_TELEMETRY,
    });
    await telemetryReply.waitUntil;
    const telemetry = telemetryReply.portMessages[0] as {
      classes: {
        artwork: {
          entries: number;
          bytes: number;
          opaqueEntries: number;
          opaqueQuotaPaddingBytes: number;
        };
      };
      quota: {
        usage: number;
        quota: number;
        accountedUsage: number;
        available: number;
        opaqueEntries: number;
        opaqueQuotaPaddingBytes: number;
        pressure: boolean;
      };
    };
    assert.equal(telemetry.classes.artwork.entries, 0);
    assert.equal(telemetry.classes.artwork.bytes, 0);
    assert.equal(telemetry.classes.artwork.opaqueEntries, 0);
    assert.equal(telemetry.classes.artwork.opaqueQuotaPaddingBytes, 0);
    assert.equal(telemetry.quota.opaqueEntries, 0);
    assert.equal(telemetry.quota.opaqueQuotaPaddingBytes, 0);
    assert.equal(telemetry.quota.usage, 3 * MB);
    assert.equal(telemetry.quota.quota, 147 * MB);
    assert.equal(telemetry.quota.accountedUsage, 3 * MB);
    assert.equal(telemetry.quota.available, 144 * MB);
    assert.equal(
      telemetry.quota.pressure,
      false,
      "healthy reported storage usage must not be flagged as pressure",
    );

    harness.fetchCalls.length = 0;
    const bootcampWarm = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_BOOTCAMP,
    });
    await bootcampWarm.waitUntil;
    const payload = bootcampWarm.portMessages[0] as {
      skipped?: boolean;
      fetched: number;
      failed: number;
    };
    assert.notEqual(payload.skipped, true);
    assert.equal(payload.failed, 0);
    assert.ok(payload.fetched > 0);
  });

  it("ignores false pressure from write errors on healthy storage and surfaces/clears genuine low-quota pressure", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const MB = 1024 * 1024;
    const caches = new MemoryCaches(() => new QuotaThrowMemoryCache());
    const broadcasts: unknown[] = [];
    const windowClient = {
      url: `${ORIGIN}/`,
      postMessage: (message: unknown) => {
        broadcasts.push(message);
      },
    };
    const storageEstimate = {
      quota: 147 * MB,
      usage: 3 * MB,
    };
    const nav = {
      onLine: true,
      connection: { saveData: false, effectiveType: "4g" },
      storage: {
        estimate: async () => storageEstimate,
        persisted: async () => true,
      },
    };
    const existingArt =
      "https://images.ygoprodeck.com/images/cards_cropped/44444444.jpg";
    const homeUrl = "/images/home/dragoon/effect-breakdown.webp";
    const makeOpaqueArtwork = () =>
      new OpaqueTestResponse(new Uint8Array([0xff, 0xd8, 0xff, 0xe0]));
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      caches,
      navigator: nav,
      windowClients: [windowClient],
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
          return descriptorResponse(catalog);
        }
        if (new URL(url).hostname === "images.ygoprodeck.com") {
          return makeOpaqueArtwork();
        }
        return undefined;
      },
    });
    await harness.dispatchInstall();
    await harness.seedCache(PWA_ART_CACHE_NAME, {
      [existingArt]: makeOpaqueArtwork(),
    });
    await harness.dispatchActivate();
    assert.equal(
      harness.caches.get(PWA_ART_CACHE_NAME),
      undefined,
      "obsolete opaque artwork cache must be removed on activation",
    );

    broadcasts.length = 0;
    const healthyBootcamp = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_BOOTCAMP,
    });
    await healthyBootcamp.waitUntil;
    const healthyPayload = healthyBootcamp.portMessages[0] as {
      skipped?: boolean;
      failed: number;
    };
    assert.notEqual(healthyPayload.skipped, true);
    assert.equal(healthyPayload.failed, 0);
    assert.equal(
      broadcasts.filter(
        (message) =>
          (message as { type?: string }).type ===
            SW_MESSAGE_TYPES.SW_STORAGE_PRESSURE &&
          (message as { payload?: { pressure?: boolean } }).payload?.pressure ===
            true,
      ).length,
      0,
      "healthy 3 MB / 147 MB storage must warm without a pressure notice",
    );

    const staticCache = harness.caches.get(
      PWA_STATIC_ASSET_CACHE_NAME,
    ) as QuotaThrowMemoryCache;
    assert.ok(staticCache);
    const bootcampEntry = catalog.entries.find(
      (entry) => entry.url === "/bootcamp/battle-combat-replay.svg",
    );
    const homeEntry = catalog.entries.find((entry) => entry.url === homeUrl);
    assert.ok(bootcampEntry && homeEntry);
    assert.ok(await staticCache.match(staticKeyOfEntry(bootcampEntry)));

    // A cache write error while the browser still reports healthy storage must stop the
    // current speculative write without latching/displaying a false "storage full" notice.
    staticCache.failPut = true;
    broadcasts.length = 0;
    const failedHome = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_HOME_ASSETS,
      urls: [homeUrl],
    });
    await failedHome.waitUntil;
    const failedHomePayload = failedHome.portMessages[0] as {
      skipped?: boolean;
      fetched: number;
      failed: number;
    };
    assert.notEqual(failedHomePayload.skipped, true);
    assert.equal(failedHomePayload.fetched, 0);
    assert.equal(failedHomePayload.failed, 1);
    assert.equal(
      broadcasts.filter(
        (message) =>
          (message as { type?: string }).type ===
            SW_MESSAGE_TYPES.SW_STORAGE_PRESSURE &&
          (message as { payload?: { pressure?: boolean } }).payload?.pressure ===
            true,
      ).length,
      0,
      "healthy 3 MB / 147 MB estimate must suppress false pressure from a write error",
    );
    assert.ok(await staticCache.match(staticKeyOfEntry(bootcampEntry)));

    // Genuine low remaining quota (usage near quota) surfaces pressure and gates warming.
    staticCache.failPut = false;
    storageEstimate.quota = 147 * MB;
    storageEstimate.usage = 146.5 * MB;
    broadcasts.length = 0;
    const lowQuotaHome = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_HOME_ASSETS,
      urls: [homeUrl],
    });
    await lowQuotaHome.waitUntil;
    const lowQuotaPayload = lowQuotaHome.portMessages[0] as {
      skipped?: boolean;
      fetched: number;
    };
    assert.equal(
      lowQuotaPayload.skipped,
      true,
      "genuinely low remaining quota must gate speculative Home warming",
    );
    assert.equal(lowQuotaPayload.fetched, 0);
    assert.ok(
      broadcasts.some(
        (message) =>
          (message as { type?: string }).type ===
            SW_MESSAGE_TYPES.SW_STORAGE_PRESSURE &&
          (message as { payload?: { pressure?: boolean } }).payload?.pressure ===
            true,
      ),
      "genuine low quota pressure must surface SW_STORAGE_PRESSURE true",
    );
    assert.ok(await staticCache.match(staticKeyOfEntry(bootcampEntry)));
    assert.equal(
      await staticCache.match(staticKeyOfEntry(homeEntry)),
      undefined,
      "gated warming must not add the Home image while low on quota",
    );

    // Recovery broadcasts pressure false and resumes background warming.
    storageEstimate.usage = 3 * MB;
    broadcasts.length = 0;
    const recoveredHome = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_HOME_ASSETS,
      urls: [homeUrl],
    });
    await recoveredHome.waitUntil;
    const recoveredPayload = recoveredHome.portMessages[0] as {
      skipped?: boolean;
      fetched: number;
      failed: number;
    };
    assert.notEqual(
      recoveredPayload.skipped,
      true,
      "healthy fresh storage estimates must clear a stale quota latch so background warming resumes",
    );
    assert.equal(recoveredPayload.fetched, 1);
    assert.equal(recoveredPayload.failed, 0);
    assert.ok(await staticCache.match(staticKeyOfEntry(homeEntry)));
    assert.ok(
      broadcasts.some(
        (message) =>
          (message as { type?: string }).type ===
            SW_MESSAGE_TYPES.SW_STORAGE_PRESSURE &&
          (message as { payload?: { pressure?: boolean } }).payload?.pressure ===
            false,
      ),
      "recovery must broadcast SW_STORAGE_PRESSURE false to clear the UI notice",
    );

    const telemetryReply = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.GET_SW_TELEMETRY,
    });
    await telemetryReply.waitUntil;
    const telemetry = telemetryReply.portMessages[0] as {
      quota: { pressure: boolean; usage: number; quota: number };
    };
    assert.equal(telemetry.quota.pressure, false);
    assert.equal(telemetry.quota.usage, 3 * MB);
    assert.equal(telemetry.quota.quota, 147 * MB);
  });

  it("does not emit client storage pressure for healthy storage or non-quota gates while artwork warming is a no-op", async () => {
    const active = makeReleaseWorker("release-active");
    active.state = "activated";
    const registration = new FakeRegistration();
    registration.active = active;
    const container = new FakeContainer(registration);
    container.controller = active;
    const MB = 1024 * 1024;
    const wasmBytes = new Uint8Array([0x28, 0xb5, 0x2f, 0xfd, 1, 2, 3]);
    const wasmUrl = "/assets/ygo_psct_wasm_bg.wasm-ccc.zst";
    const makeOpaqueArtwork = () => {
      const response = new Response(new Uint8Array([0xff, 0xd8, 0xff, 0xe0]), {
        status: 200,
        headers: { "Content-Type": "image/jpeg" },
      });
      Object.defineProperty(response, "type", {
        configurable: true,
        value: "opaque",
      });
      return response;
    };
    const artworkEntries = new Map<string, Response>();
    for (let index = 0; index < 22; index += 1) {
      artworkEntries.set(
        `https://images.ygoprodeck.com/images/cards_cropped/${91000000 + index}.jpg`,
        makeOpaqueArtwork(),
      );
    }
    let wasmCacheEntry: Response | undefined;
    const wasmCache = {
      async match(): Promise<Response | undefined> {
        return wasmCacheEntry;
      },
    };
    const cacheStorage = {
      async open(name: string) {
        if (name === PWA_ART_CACHE_NAME) {
          return {
            async match(input: string): Promise<Response | undefined> {
              return artworkEntries.get(String(input));
            },
            async keys(): Promise<string[]> {
              return Array.from(artworkEntries.keys());
            },
          };
        }
        return wasmCache;
      },
    };
    const healthyEstimate = { quota: 147 * MB, usage: 3 * MB };
    let online = true;
    let saveData = false;
    let effectiveType = "4g";
    const originalNavigator = Object.getOwnPropertyDescriptor(
      globalThis,
      "navigator",
    );
    const originalWindow = Object.getOwnPropertyDescriptor(globalThis, "window");
    const events: Array<{ type?: string; detail?: { pressure?: unknown } }> = [];
    Object.defineProperty(globalThis, "navigator", {
      configurable: true,
      value: {
        get onLine() {
          return online;
        },
        get connection() {
          return { saveData, effectiveType };
        },
        storage: {
          async estimate() {
            return healthyEstimate;
          },
        },
      },
    });
    Object.defineProperty(globalThis, "window", {
      configurable: true,
      value: {
        dispatchEvent(event: { type?: string; detail?: unknown }) {
          events.push(event as { type?: string; detail?: { pressure?: unknown } });
          return true;
        },
      },
    });
    try {
      let fetchCalls = 0;
      const fetchFn = (async () => {
        fetchCalls += 1;
        return new Response(wasmBytes, {
          status: 200,
          headers: { "Content-Type": "application/zstd" },
        });
      }) as typeof fetch;
      assert.equal(
        await warmHashedRuntimeAsset(wasmUrl, {
          container,
          cacheStorage,
          fetchFn,
        }),
        true,
        "healthy 3 MB / 147 MB storage with 22 opaque artwork entries must allow warming",
      );
      assert.equal(fetchCalls, 1);
      assert.equal(
        events.filter((event) => event.detail?.pressure === true).length,
        0,
        "healthy warming must not dispatch a storage-full notice",
      );

      const artUrl =
        "https://images.ygoprodeck.com/images/cards_cropped/99999999.jpg";
      for (const scenario of [
        {
          label: "offline",
          apply: () => {
            online = false;
            saveData = false;
            effectiveType = "4g";
          },
        },
        {
          label: "save-data",
          apply: () => {
            online = true;
            saveData = true;
            effectiveType = "4g";
          },
        },
        {
          label: "2g",
          apply: () => {
            online = true;
            saveData = false;
            effectiveType = "2g";
          },
        },
      ]) {
        scenario.apply();
        events.length = 0;
        let clientCalls = 0;
        const gate = {
          online,
          connection: { saveData, effectiveType },
          estimate: healthyEstimate,
        };
        const bootcamp = await warmBootcampOfflineAssets({
          ...gate,
          client: {
            warmBootcamp: async () => {
              clientCalls += 1;
              return {
                releaseId: "release-test",
                total: 0,
                cached: 0,
                fetched: 0,
                failed: 0,
              };
            },
          },
        });
        const home = await warmHomeAssetCacheUrls(
          ["/images/home/dragoon/effect-breakdown.webp"],
          {
            ...gate,
            client: {
              warmHomeAssets: async (urls: readonly string[]) => {
                clientCalls += 1;
                return {
                  releaseId: "release-test",
                  requested: urls.length,
                  total: urls.length,
                  cached: 0,
                  fetched: urls.length,
                  failed: 0,
                  cachedUrls: [],
                  fetchedUrls: [...urls],
                  failedUrls: [],
                  rejectedUrls: [],
                };
              },
            },
          },
        );
        const artwork = await warmArtworkCacheUrls([artUrl], gate);
        assert.equal(bootcamp, null, `${scenario.label} bootcamp gate`);
        assert.equal(home, null, `${scenario.label} home gate`);
        assert.deepEqual(
          artwork,
          {
            total: 1,
            cached: 0,
            fetched: 0,
            failed: 0,
            skipped: true,
          },
          `${scenario.label} artwork warm must stay a skipped no-op`,
        );
        assert.equal(clientCalls, 0, `${scenario.label} must not call client warm`);
        assert.equal(
          events.filter((event) => event.detail?.pressure === true).length,
          0,
          `${scenario.label} gating must not claim storage is full when the quota is healthy`,
        );
      }
      assert.equal(
        Array.from(artworkEntries.keys()).length,
        22,
        "gating must never delete existing opaque artwork entries",
      );
    } finally {
      if (originalNavigator) {
        Object.defineProperty(globalThis, "navigator", originalNavigator);
      } else {
        delete (globalThis as { navigator?: unknown }).navigator;
      }
      if (originalWindow) {
        Object.defineProperty(globalThis, "window", originalWindow);
      } else {
        delete (globalThis as { window?: unknown }).window;
      }
    }
  });

  it("never scans obsolete artwork caches during speculative warm gating or telemetry queries after migration", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const MB = 1024 * 1024;
    const storageEstimate = {
      quota: 147 * MB,
      usage: 3 * MB,
    };
    const nav = {
      onLine: true,
      connection: { saveData: false, effectiveType: "4g" },
      storage: {
        estimate: async () => storageEstimate,
        persisted: async () => true,
      },
    };
    const artworkCounters = { open: 0, keys: 0, match: 0 };
    const makeOpaque = () =>
      new OpaqueTestResponse(new Uint8Array([0xff, 0xd8, 0xff, 0xe0]));
    class SpyArtworkCache extends MemoryCache {
      override async match(
        input: unknown,
        options?: { ignoreVary?: boolean },
      ): Promise<Response | undefined> {
        artworkCounters.match += 1;
        return super.match(input, options);
      }
      override async keys(): Promise<string[]> {
        artworkCounters.keys += 1;
        return super.keys();
      }
    }
    class SpyCaches extends MemoryCaches {
      override async open(name: string): Promise<MemoryCache> {
        if (name !== PWA_ART_CACHE_NAME) {
          return super.open(name);
        }
        artworkCounters.open += 1;
        let cache = this.stores.get(name);
        if (!cache) {
          cache = new SpyArtworkCache();
          this.stores.set(name, cache);
        }
        return cache;
      }
    }
    const caches = new SpyCaches();
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      caches,
      navigator: nav,
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
          return descriptorResponse(catalog);
        }
        if (new URL(url).hostname === "images.ygoprodeck.com") {
          return makeOpaque();
        }
        return undefined;
      },
    });
    await harness.dispatchInstall();
    const artworkEntries: Record<string, Response> = {};
    for (let index = 0; index < 300; index += 1) {
      artworkEntries[
        `https://images.ygoprodeck.com/images/cards_cropped/${70000000 + index}.jpg`
      ] = makeOpaque();
    }
    await harness.seedCache(PWA_ART_CACHE_NAME, artworkEntries);
    artworkCounters.open = 0;
    artworkCounters.keys = 0;
    artworkCounters.match = 0;

    // Activation runs the one-time obsolete artwork migration without scanning
    // individual opaque artwork entries and removes the legacy cache entirely.
    await harness.dispatchActivate();
    assert.equal(
      harness.caches.get(PWA_ART_CACHE_NAME),
      undefined,
      "activation must remove the obsolete opaque artwork cache",
    );
    const resetArtworkCounters = () => {
      artworkCounters.open = 0;
      artworkCounters.keys = 0;
      artworkCounters.match = 0;
    };
    const assertNoArtworkCacheAccess = (label: string) => {
      assert.deepEqual(
        artworkCounters,
        { open: 0, keys: 0, match: 0 },
        `${label} must not open/enumerate/match obsolete artwork caches`,
      );
    };
    assertNoArtworkCacheAccess("activation obsolete artwork migration");
    const persistedIndexCache = caches.get(PWA_RELEASE_META_CACHE_NAME);
    assert.ok(persistedIndexCache);
    assert.equal(
      await persistedIndexCache.match(PWA_ARTWORK_TELEMETRY_INDEX_KEY),
      undefined,
      "activation must not persist a legacy artwork telemetry index",
    );
    const migrationMarker = await persistedIndexCache.match(
      PWA_OBSOLETE_ARTWORK_MIGRATION_META_KEY,
    );
    assert.ok(migrationMarker, "activation must document the obsolete migration");
    resetArtworkCounters();

    // Speculative warm gating never touches obsolete artwork caches.
    assert.equal(
      await harness.evaluate<Promise<boolean>>(
        `quotaAllowsSpeculativeWarm(${2 * MB})`,
      ),
      true,
    );
    assertNoArtworkCacheAccess("quota gating");
    assert.equal(
      await harness.evaluate<Promise<boolean>>("shouldWarmHomeAssetsNow()"),
      true,
    );
    assertNoArtworkCacheAccess("home gate");

    // Bootcamp and Home warming use the static cache and never touch artwork caches.
    const bootcamp = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_BOOTCAMP,
    });
    await bootcamp.waitUntil;
    assert.notEqual(
      (bootcamp.portMessages[0] as { skipped?: boolean }).skipped,
      true,
    );
    assertNoArtworkCacheAccess("bootcamp warm gating");

    const home = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_HOME_ASSETS,
      urls: ["/images/home/dragoon/effect-breakdown.webp"],
    });
    await home.waitUntil;
    assert.notEqual(
      (home.portMessages[0] as { skipped?: boolean }).skipped,
      true,
    );
    assertNoArtworkCacheAccess("home warm gating");

    resetArtworkCounters();
    const artworkWarm = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.WARM_ARTWORK,
      urls: [
        "https://images.ygoprodeck.com/images/cards_cropped/70000000.jpg",
      ],
    });
    await artworkWarm.waitUntil;
    assert.deepEqual(
      { ...(artworkWarm.portMessages[0] as Record<string, unknown>) },
      {
        total: 1,
        cached: 0,
        fetched: 0,
        failed: 0,
        skipped: true,
      },
    );
    assertNoArtworkCacheAccess("artwork warm no-op");

    // Gating denials (genuine low quota) skip speculative warming without touching
    // artwork caches or disturbing retained static assets.
    const staticCache = caches.get(PWA_STATIC_ASSET_CACHE_NAME);
    assert.ok(staticCache);
    const bootcampEntry = catalog.entries.find(
      (entry) => entry.url === "/bootcamp/battle-combat-replay.svg",
    );
    assert.ok(bootcampEntry);
    assert.ok(await staticCache.match(staticKeyOfEntry(bootcampEntry)));
    storageEstimate.usage = 146.5 * MB;
    resetArtworkCounters();
    assert.equal(
      await harness.evaluate<Promise<boolean>>(
        `quotaAllowsSpeculativeWarm(${2 * MB})`,
      ),
      false,
    );
    assertNoArtworkCacheAccess("low-quota gating");
    assert.ok(await staticCache.match(staticKeyOfEntry(bootcampEntry)));
    storageEstimate.usage = 3 * MB;
    assert.equal(
      await harness.evaluate<Promise<boolean>>(
        `quotaAllowsSpeculativeWarm(${2 * MB})`,
      ),
      true,
    );

    interface TelemetrySnapshot {
      classes: {
        artwork: {
          entries: number;
          bytes: number;
          opaqueEntries: number;
          opaqueQuotaPaddingBytes: number;
        };
      };
      quota: {
        usage: number;
        accountedUsage: number;
        available: number;
        opaqueEntries: number;
        opaqueQuotaPaddingBytes: number;
        pressure: boolean;
      };
    }
    const assertAccurateTelemetry = (telemetry: TelemetrySnapshot) => {
      assert.equal(telemetry.classes.artwork.entries, 0);
      assert.equal(telemetry.classes.artwork.bytes, 0);
      assert.equal(telemetry.classes.artwork.opaqueEntries, 0);
      assert.equal(telemetry.classes.artwork.opaqueQuotaPaddingBytes, 0);
      assert.equal(telemetry.quota.opaqueEntries, 0);
      assert.equal(telemetry.quota.opaqueQuotaPaddingBytes, 0);
      assert.equal(telemetry.quota.usage, 3 * MB);
      assert.equal(telemetry.quota.accountedUsage, 3 * MB);
      assert.equal(telemetry.quota.available, 144 * MB);
      assert.equal(
        telemetry.quota.pressure,
        false,
        "healthy raw usage must not report pressure",
      );
    };

    // The first telemetry query after activation is accurate with zero artwork cache access.
    resetArtworkCounters();
    const firstReply = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.GET_SW_TELEMETRY,
    });
    await firstReply.waitUntil;
    const telemetry = firstReply.portMessages[0] as TelemetrySnapshot;
    assertNoArtworkCacheAccess("first telemetry query after activation");
    assertAccurateTelemetry(telemetry);

    // Simulate an SW restart (fresh worker instance, same retained Cache Storage): the
    // first GET_SW_TELEMETRY stays accurate with zero obsolete artwork cache access.
    resetArtworkCounters();
    const restarted = createSwHarness(swSource, shellHtmlOf(files), {
      caches,
      navigator: nav,
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
          return descriptorResponse(catalog);
        }
        if (new URL(url).hostname === "images.ygoprodeck.com") {
          return makeOpaque();
        }
        return undefined;
      },
    });
    const restartReply = await restarted.dispatchMessage({
      type: SW_MESSAGE_TYPES.GET_SW_TELEMETRY,
    });
    await restartReply.waitUntil;
    const restartTelemetry = restartReply.portMessages[0] as TelemetrySnapshot;
    assertNoArtworkCacheAccess("first telemetry query after SW restart");
    assertAccurateTelemetry(restartTelemetry);
  });

  it("migrates obsolete artwork caches and legacy telemetry indexes while preserving valid cache state across restarts", async () => {
    const { catalog, files, swSource } = makeCatalog();
    const MB = 1024 * 1024;
    const storageEstimate = { quota: 147 * MB, usage: 3 * MB };
    const nav = {
      onLine: true,
      connection: { saveData: false, effectiveType: "4g" },
      storage: {
        estimate: async () => storageEstimate,
        persisted: async () => true,
      },
    };
    const makeOpaque = () =>
      new OpaqueTestResponse(new Uint8Array([0xff, 0xd8, 0xff, 0xe0]));
    const artUrl = (id: number) =>
      `https://images.ygoprodeck.com/images/cards_cropped/${id}.jpg`;
    const homeUrl = "/images/home/dragoon/effect-breakdown.webp";
    const homeEntry = catalog.entries.find(
      (entry) => entry.url === homeUrl,
    );
    const homeFile = files.find((file) => file.url === homeUrl);
    assert.ok(homeEntry && homeFile);
    const retainedStaticKey = staticKeyOfEntry(homeEntry);
    const retainedStaticBytes = homeFile.bytes;

    const sharedCaches = new MemoryCaches();
    const harness = createSwHarness(swSource, shellHtmlOf(files), {
      caches: sharedCaches,
      navigator: nav,
      fetchOverride: (url) => {
        const pathname = new URL(url).pathname;
        if (pathname === PWA_RELEASE_DESCRIPTOR_URL) {
          return descriptorResponse(catalog);
        }
        if (new URL(url).hostname === "images.ygoprodeck.com") {
          return makeOpaque();
        }
        return undefined;
      },
    });
    await harness.dispatchInstall();
    await harness.seedCache(PWA_STATIC_ASSET_CACHE_NAME, {
      [retainedStaticKey]: new Response(
        toArrayBufferBytes(retainedStaticBytes),
        { status: 200, headers: { "Content-Type": "image/webp" } },
      ),
    });
    await harness.seedCache("ygo-art-legacy", {
      [artUrl(81000001)]: makeOpaque(),
    });
    await harness.seedCache(PWA_ART_CACHE_NAME, {
      [artUrl(82000001)]: makeOpaque(),
      [artUrl(82000002)]: makeOpaque(),
      [artUrl(82000003)]: makeOpaque(),
    });
    const metaCache = await sharedCaches.open(PWA_RELEASE_META_CACHE_NAME);
    await metaCache.put(
      PWA_ARTWORK_TELEMETRY_INDEX_KEY,
      new Response(
        JSON.stringify({
          version: 1,
          cacheName: PWA_ART_CACHE_NAME,
          entries: {
            [artUrl(82000001)]: { bytes: 0, opaque: true },
          },
        }),
        { status: 200, headers: { "Content-Type": "application/json" } },
      ),
    );

    await harness.dispatchActivate();
    assert.equal(
      sharedCaches.get(PWA_ART_CACHE_NAME),
      undefined,
      "obsolete opaque artwork cache must be deleted",
    );
    assert.equal(
      sharedCaches.get("ygo-art-legacy"),
      undefined,
      "obsolete legacy artwork cache must be deleted",
    );
    const migrationMarker = await metaCache.match(
      PWA_OBSOLETE_ARTWORK_MIGRATION_META_KEY,
    );
    assert.ok(migrationMarker);
    const marker = (await migrationMarker.json()) as {
      version: number;
      policy: string;
      removedCaches: string[];
      removedTelemetryIndex: boolean;
      completedAt: number;
    };
    assert.equal(marker.version, PWA_OBSOLETE_ARTWORK_MIGRATION_VERSION);
    assert.equal(
      marker.policy,
      "obsolete-opaque-ygopro-artwork-cache-storage",
    );
    assert.ok(marker.removedCaches.includes(PWA_ART_CACHE_NAME));
    assert.ok(marker.removedCaches.includes("ygo-art-legacy"));
    assert.equal(marker.removedTelemetryIndex, true);
    assert.equal(typeof marker.completedAt, "number");
    assert.equal(
      await metaCache.match(PWA_ARTWORK_TELEMETRY_INDEX_KEY),
      undefined,
      "legacy artwork telemetry index must be removed",
    );

    const staticCache = sharedCaches.get(PWA_STATIC_ASSET_CACHE_NAME);
    assert.ok(staticCache);
    const retainedStatic = await staticCache.match(retainedStaticKey);
    assert.ok(retainedStatic, "valid static entries must remain after artwork migration");
    assert.deepEqual(
      Array.from(new Uint8Array(await retainedStatic.arrayBuffer())),
      Array.from(retainedStaticBytes),
    );

    const telemetryReply = await harness.dispatchMessage({
      type: SW_MESSAGE_TYPES.GET_SW_TELEMETRY,
    });
    await telemetryReply.waitUntil;
    const telemetry = telemetryReply.portMessages[0] as {
      classes: {
        artwork: {
          entries: number;
          bytes: number;
          opaqueEntries: number;
          opaqueQuotaPaddingBytes: number;
        };
      };
    };
    assert.equal(telemetry.classes.artwork.entries, 0);
    assert.equal(telemetry.classes.artwork.bytes, 0);
    assert.equal(telemetry.classes.artwork.opaqueEntries, 0);
    assert.equal(telemetry.classes.artwork.opaqueQuotaPaddingBytes, 0);

    // A restarted worker continues reporting zeros and never recreates obsolete caches
    // or telemetry indexes when cross-origin artwork is requested.
    const restarted = createSwHarness(swSource, shellHtmlOf(files), {
      caches: sharedCaches,
      navigator: nav,
    });
    for (const url of [artUrl(83000001), artUrl(83000002)]) {
      const dispatched = await restarted.dispatchFetch({ url, mode: "no-cors" });
      assert.equal(dispatched.response, null);
      await dispatched.waitUntil;
    }
    const restartReply = await restarted.dispatchMessage({
      type: SW_MESSAGE_TYPES.GET_SW_TELEMETRY,
    });
    await restartReply.waitUntil;
    const restartTelemetry = restartReply.portMessages[0] as {
      classes: { artwork: { entries: number; bytes: number } };
    };
    assert.equal(restartTelemetry.classes.artwork.entries, 0);
    assert.equal(restartTelemetry.classes.artwork.bytes, 0);
    assert.equal(sharedCaches.get(PWA_ART_CACHE_NAME), undefined);
    assert.equal(await metaCache.match(PWA_ARTWORK_TELEMETRY_INDEX_KEY), undefined);
    assert.ok(await metaCache.match(PWA_OBSOLETE_ARTWORK_MIGRATION_META_KEY));
  });
});
