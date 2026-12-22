export const PWA_SW_URL = "/sw.js";
export const PWA_SW_SCOPE = "/";
export const PWA_SHELL_URL = "/index.html";
export const PWA_SHELL_CACHE_PREFIX = "ygo-shell-v1-";
// Obsolete opaque YGOPro artwork Cache Storage policy. Artwork now lives in the
// browser HTTP cache (YGOPro sends 31-day fresh cache-control headers), so this
// cache name is retained only for one-time cleanup/migration of old profiles.
export const PWA_ART_CACHE_NAME = "ygo-ygoprodeck-artwork-v1";
export const PWA_OBSOLETE_ARTWORK_MIGRATION_META_KEY =
  "/__ygo_pwa_obsolete_artwork_migration__";
export const PWA_OBSOLETE_ARTWORK_MIGRATION_VERSION = 1;
export const PWA_DATA_CACHE_NAME = "ygo-data-v1";
export const PWA_STATIC_ASSET_CACHE_NAME = "ygo-static-assets-v1";
export const PWA_WASM_ASSET_CACHE_NAME = "ygo-wasm-assets-v1";
export const PWA_S10_CACHE_NAME = "ygo-s10-assets-v1";
export const PWA_RELEASE_META_CACHE_NAME = "ygo-pwa-meta-v1";
export const PWA_RELEASE_META_KEY = "/__ygo_pwa_release_meta__";
export const PWA_SW_PROTOCOL_META_KEY = "/__ygo_pwa_sw_protocol__";
// Legacy artwork telemetry index removed during the obsolete artwork migration.
export const PWA_ARTWORK_TELEMETRY_INDEX_KEY =
  "/__ygo_pwa_artwork_telemetry_index__";
export const PWA_RELEASE_MARKER_NAME = "ygo-pwa-release";
export const PWA_RELEASE_DESCRIPTOR_URL = "/release.json";
export const PWA_RELEASE_SCHEMA_VERSION = 1;
export const PWA_DATA_SCHEMA_VERSION = 1;
export const PWA_INDEX_SNAPSHOT_VERSION = 3;
/**
 * Service-worker message/update protocol version. Workers that predate this
 * field (or use an older protocol generation, such as v2/v3/v4/v5 whose opaque
 * artwork Cache Storage policy and padding-based pressure accounting were
 * obsolete) cannot safely stay active, so a new worker that probes an older
 * active worker takes over once it is installed and runs the obsolete artwork
 * cache migration.
 */
export const PWA_SW_PROTOCOL_VERSION = 6;

export const PWA_SPECULATIVE_WARM_HEADROOM_BYTES = 2 * 1024 * 1024;

export const PWA_DATA_INDEX_RAW_URL = "/data/cards-index.bin";
export const PWA_DATA_INDEX_ZST_URL = "/data/cards-index.bin.zst";
export const PWA_DATA_POPULARITY_URL = "/data/popularity.bin";
export const PWA_RUNTIME_DATA_URLS = [
  PWA_DATA_INDEX_RAW_URL,
  PWA_DATA_INDEX_ZST_URL,
  PWA_DATA_POPULARITY_URL,
] as const;

export const SW_MESSAGE_TYPES = {
  GET_SW_TELEMETRY: "GET_SW_TELEMETRY",
  GET_RELEASE_INFO: "GET_RELEASE_INFO",
  GET_CACHED_DATA: "GET_CACHED_DATA",
  REVALIDATE_DATA: "REVALIDATE_DATA",
  WARM_BOOTCAMP: "WARM_BOOTCAMP",
  WARM_HOME_ASSETS: "WARM_HOME_ASSETS",
  WARM_ARTWORK: "WARM_ARTWORK",
  WARM_RUNTIME_DATA: "WARM_RUNTIME_DATA",
  SKIP_WAITING: "SKIP_WAITING",
  SW_TELEMETRY: "SW_TELEMETRY",
  SW_RELEASE_INFO: "SW_RELEASE_INFO",
  SW_CACHED_DATA: "SW_CACHED_DATA",
  SW_DATA_REVALIDATED: "SW_DATA_REVALIDATED",
  SW_BOOTCAMP_WARMED: "SW_BOOTCAMP_WARMED",
  SW_HOME_ASSETS_WARMED: "SW_HOME_ASSETS_WARMED",
  SW_ARTWORK_WARMED: "SW_ARTWORK_WARMED",
  SW_RUNTIME_DATA_WARMED: "SW_RUNTIME_DATA_WARMED",
  SW_DATA_UPDATED: "SW_DATA_UPDATED",
  SW_STORAGE_PRESSURE: "SW_STORAGE_PRESSURE",
  SW_CONNECTION_STATUS: "SW_CONNECTION_STATUS",
} as const;

export interface SwReleaseInfo {
  releaseId: string;
  swProtocolVersion: number;
  releaseSchemaVersion: number;
  dataSchemaVersion: number;
  indexSnapshotVersion: number;
  shellCacheName: string;
  shellUrl: string;
  assetCount: number;
  precacheCount: number;
  precacheBytes: number;
  precacheUrls: string[];
  dataReleaseId: string;
  dataRevisions: Record<string, string>;
  dataCacheName: string;
  staticAssetCacheName: string;
  homeImageRevisions?: Record<string, string>;
}

export interface SwClassTelemetry {
  cacheHits: number;
  networkRequests: number;
  networkBytes: number;
  revalidations: number;
}

export interface SwDataTelemetry extends SwClassTelemetry {
  staleFallbacks: number;
  bypassRequests: number;
  revisionSwaps: number;
}

export interface SwArtworkTelemetry extends SwClassTelemetry {
  entries: number;
  bytes: number;
  opaqueEntries: number;
  opaqueQuotaPaddingBytes: number;
  coalescedRequests: number;
}

export interface SwQuotaTelemetry {
  usage: number | null;
  quota: number | null;
  available: number | null;
  accountedUsage: number | null;
  opaqueEntries: number;
  opaqueQuotaPaddingBytes: number;
  persistent: boolean | null;
  pressure: boolean;
  lastQuotaErrorAt: number | null;
}

export interface SwTelemetryClasses {
  shell: SwClassTelemetry;
  assets: SwClassTelemetry;
  staticAssets: SwClassTelemetry;
  s10: SwClassTelemetry;
  bootcamp: SwClassTelemetry;
  homeAssets: SwClassTelemetry;
  data: SwDataTelemetry;
  artwork: SwArtworkTelemetry;
}

export interface SwArtTelemetry {
  releaseId: string;
  activeRelease: string;
  waitingRelease: string | null;
  shellCacheName: string;
  navigationRequests: number;
  classes: SwTelemetryClasses;
  quota: SwQuotaTelemetry;
}

export interface SwCachedDataStatus {
  releaseId: string;
  dataReleaseId: string;
  dataSchemaVersion: number;
  indexSnapshotVersion: number;
  dataRevisions: Record<string, string>;
  cachedUrls: string[];
}

export interface SwDataRevalidationRequest {
  force?: boolean;
  dataSchemaVersion?: number;
  indexSnapshotVersion?: number;
}

export interface SwDataRevalidationResult extends SwCachedDataStatus {
  changedUrls: string[];
  compatible: boolean;
  fetched: boolean;
}

export interface SwBootcampWarmResult {
  releaseId: string;
  total: number;
  cached: number;
  fetched: number;
  failed: number;
  skipped?: boolean;
}

export interface SwArtworkWarmResult {
  total: number;
  cached: number;
  fetched: number;
  failed: number;
  skipped?: boolean;
}

export interface SwHomeAssetWarmResult {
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
  skipped?: boolean;
}

export interface SwRuntimeDataWarmResult {
  releaseId: string;
  warmed: string[];
  cached: string[];
  failed: string[];
  skipped?: boolean;
}

export interface SwUpdateState {
  supported: boolean;
  registered: boolean;
  hasController: boolean;
  updateAvailable: boolean;
  waiting: boolean;
  installing: boolean;
  waitingReleaseId: string | null;
  activeReleaseId: string | null;
  waitingReleaseSchemaVersion: number | null;
  activeReleaseSchemaVersion: number | null;
}
