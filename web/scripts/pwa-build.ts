import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import type { Plugin } from "vite";
import {
  PWA_SHELL_URL,
  PWA_RELEASE_MARKER_NAME,
  PWA_RELEASE_SCHEMA_VERSION,
  PWA_DATA_SCHEMA_VERSION,
  PWA_SW_PROTOCOL_VERSION,
  PWA_INDEX_SNAPSHOT_VERSION,
  PWA_RELEASE_DESCRIPTOR_URL,
  PWA_RUNTIME_DATA_URLS,
} from "../src/sw/protocol";

export type PwaAssetKind =
  | "shell"
  | "shell-asset"
  | "js"
  | "css"
  | "wasm"
  | "font"
  | "s10"
  | "bootcamp"
  | "home-image"
  | "data";

export interface PwaSourceFile {
  url: string;
  bytes: Uint8Array;
}

export interface PwaAssetCatalogEntry {
  url: string;
  kind: PwaAssetKind;
  revision: string;
  bytes: number;
  precache: boolean;
}

export interface PwaAssetCatalog {
  releaseId: string;
  entries: PwaAssetCatalogEntry[];
}

export interface PwaReleaseArtifacts {
  releaseId: string;
  catalog: PwaAssetCatalog;
  files: PwaSourceFile[];
}

export interface PwaPrecacheSummary {
  precacheCount: number;
  precacheBytes: number;
}

export interface PwaReleaseDescriptor {
  releaseId: string;
  releaseSchemaVersion: number;
  dataSchemaVersion: number;
  indexSnapshotVersion: number;
  dataRevisions: Record<string, string>;
  assetCount: number;
}

export interface PwaServiceWorkerBuildResult extends PwaPrecacheSummary {
  releaseId: string;
  assetCount: number;
  swBytes: number;
  releaseDescriptorBytes: number;
  indexSnapshotVersion: number;
}

export const PRECACHE_BUDGET_BYTES = 1_500_000;
const EXCLUDED_DIST_RUNTIME_URLS: ReadonlySet<string> = new Set([
  "/sw.js",
  PWA_RELEASE_DESCRIPTOR_URL,
  "/data/manifest.json",
]);

export const FORBIDDEN_PRECACHE_KINDS: ReadonlySet<PwaAssetKind> = new Set([
  "home-image",
  "wasm",
  "data",
  "font",
  "s10",
  "bootcamp",
]);

const ALLOWED_PRECACHE_KINDS: ReadonlySet<PwaAssetKind> = new Set([
  "shell",
  "shell-asset",
  "js",
  "css",
]);

const FORBIDDEN_PRECACHE_URL_PREFIXES: ReadonlyArray<string> = [
  "/images/",
  "/data/",
  "/fonts/",
  "/s10/",
  "/bootcamp/",
];

const RELEASE_ID_LENGTH = 16;
const REVISION_LENGTH = 16;

const SHELL_HTML_URLS: ReadonlySet<string> = new Set([
  PWA_SHELL_URL,
  "/404.html",
]);

const SHELL_STATIC_ASSET_EXTENSIONS: ReadonlySet<string> = new Set([
  ".svg",
  ".png",
  ".ico",
  ".jpg",
  ".jpeg",
  ".webp",
  ".avif",
  ".gif",
  ".webmanifest",
]);

function sortedUrls(urls: Iterable<string>): string[] {
  return [...urls].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
}

function normalizeAssetUrl(rawUrl: string): string {
  let url = rawUrl.replace(/\\/g, "/");
  if (url.startsWith("//") || /^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(url)) {
    throw new Error(`Remote or scheme asset URL is not allowed: ${rawUrl}`);
  }
  if (!url.startsWith("/")) {
    url = `/${url}`;
  }
  if (url.includes("/../") || url.endsWith("/..") || url.includes("/./")) {
    throw new Error(`Invalid asset URL with path traversal: ${rawUrl}`);
  }
  return url;
}

export function classifyPwaAssetUrl(rawUrl: string): PwaAssetKind {
  const url = normalizeAssetUrl(rawUrl);
  if (url.startsWith("/images/home/")) {
    return "home-image";
  }
  if (url.startsWith("/data/")) {
    return "data";
  }
  if (url.startsWith("/fonts/")) {
    return "font";
  }
  if (url.startsWith("/s10/")) {
    return "s10";
  }
  if (url.startsWith("/bootcamp/")) {
    return "bootcamp";
  }
  if (url.startsWith("/assets/")) {
    const lower = url.toLowerCase();
    if (lower.endsWith(".css")) {
      return "css";
    }
    if (
      /\.wasm(?:-[^/]+)?\.zst$/i.test(lower) ||
      lower.endsWith(".wasm")
    ) {
      return "wasm";
    }
    if (lower.endsWith(".js") || lower.endsWith(".mjs")) {
      return "js";
    }
    throw new Error(`Unclassified hashed asset extension: ${url}`);
  }
  const rootFile = url.slice(1);
  if (!rootFile.includes("/")) {
    const dot = rootFile.lastIndexOf(".");
    if (dot > 0) {
      const ext = rootFile.slice(dot).toLowerCase();
      if (SHELL_STATIC_ASSET_EXTENSIONS.has(ext)) {
        return "shell-asset";
      }
    }
  }
  return "shell";
}

export function isDefaultPrecacheAsset(
  kind: PwaAssetKind,
  rawUrl: string,
): boolean {
  const url = normalizeAssetUrl(rawUrl);
  if (url === PWA_SHELL_URL || kind === "shell-asset") {
    return true;
  }
  return url.startsWith("/assets/") && (kind === "js" || kind === "css");
}

export function resolveIndexSnapshotVersion(
  files: ReadonlyArray<PwaSourceFile>,
): number {
  const raw = files.find((file) => file.url === "/data/cards-index.bin");
  if (raw && raw.bytes.byteLength >= 4) {
    const view = new DataView(
      raw.bytes.buffer,
      raw.bytes.byteOffset,
      raw.bytes.byteLength,
    );
    const version = view.getUint32(0, true);
    if (version > 0) {
      return version;
    }
  }
  return PWA_INDEX_SNAPSHOT_VERSION;
}

export function buildPwaReleaseDescriptor(
  catalog: PwaAssetCatalog,
  options?: { indexSnapshotVersion?: number },
): PwaReleaseDescriptor {
  const dataRevisions: Record<string, string> = {};
  const runtimeData = new Set<string>(PWA_RUNTIME_DATA_URLS);
  for (const entry of catalog.entries) {
    if (entry.kind === "data" && runtimeData.has(entry.url)) {
      dataRevisions[entry.url] = entry.revision;
    }
  }
  return {
    releaseId: catalog.releaseId,
    releaseSchemaVersion: PWA_RELEASE_SCHEMA_VERSION,
    dataSchemaVersion: PWA_DATA_SCHEMA_VERSION,
    indexSnapshotVersion:
      options?.indexSnapshotVersion ?? PWA_INDEX_SNAPSHOT_VERSION,
    dataRevisions,
    assetCount: catalog.entries.length,
  };
}

export function hashPwaBytes(bytes: Uint8Array): string {
  return crypto.createHash("sha256").update(bytes).digest("hex");
}

export function computeServiceWorkerIdentitySeed(options: {
  template: string;
  swProtocolVersion?: number;
  releaseSchemaVersion?: number;
  dataSchemaVersion?: number;
  indexSnapshotVersion?: number;
}): string {
  const hash = crypto.createHash("sha256");
  hash.update("service-worker-template\0");
  hash.update(options.template);
  hash.update("\0sw-protocol:");
  hash.update(String(options.swProtocolVersion ?? PWA_SW_PROTOCOL_VERSION));
  hash.update("\0release-schema:");
  hash.update(
    String(options.releaseSchemaVersion ?? PWA_RELEASE_SCHEMA_VERSION),
  );
  hash.update("\0data-schema:");
  hash.update(String(options.dataSchemaVersion ?? PWA_DATA_SCHEMA_VERSION));
  hash.update("\0index-snapshot:");
  hash.update(String(options.indexSnapshotVersion ?? PWA_INDEX_SNAPSHOT_VERSION));
  return hash.digest("hex");
}

export function computeReleaseId(
  entries: ReadonlyArray<{ url: string; hash: string }>,
  releaseSeed: string = "",
): string {
  const sorted = [...entries].sort((a, b) =>
    a.url < b.url ? -1 : a.url > b.url ? 1 : 0,
  );
  const hash = crypto.createHash("sha256");
  hash.update("release-seed\0");
  hash.update(releaseSeed);
  hash.update("\n");
  for (const entry of sorted) {
    hash.update(entry.url);
    hash.update("\0");
    hash.update(entry.hash);
    hash.update("\n");
  }
  return hash.digest("hex").slice(0, RELEASE_ID_LENGTH);
}

function createCatalogEntries(
  files: ReadonlyArray<PwaSourceFile>,
  hashes: ReadonlyMap<string, string>,
): PwaAssetCatalogEntry[] {
  const urls = sortedUrls(
    new Set(files.map((file) => normalizeAssetUrl(file.url))),
  );
  const byUrl = new Map<string, PwaSourceFile>();
  for (const file of files) {
    const url = normalizeAssetUrl(file.url);
    if (byUrl.has(url)) {
      throw new Error(`Duplicate asset URL in catalog: ${url}`);
    }
    byUrl.set(url, file);
  }
  return urls.map((url) => {
    const file = byUrl.get(url);
    if (!file) {
      throw new Error(`Missing asset file for URL: ${url}`);
    }
    const kind = classifyPwaAssetUrl(url);
    return {
      url,
      kind,
      revision: (hashes.get(url) ?? hashPwaBytes(file.bytes)).slice(
        0,
        REVISION_LENGTH,
      ),
      bytes: file.bytes.byteLength,
      precache: isDefaultPrecacheAsset(kind, url),
    };
  });
}

function hashAllFiles(
  files: ReadonlyArray<PwaSourceFile>,
): Map<string, string> {
  const hashes = new Map<string, string>();
  for (const file of files) {
    const url = normalizeAssetUrl(file.url);
    if (hashes.has(url)) {
      throw new Error(`Duplicate asset URL: ${url}`);
    }
    hashes.set(url, hashPwaBytes(file.bytes));
  }
  return hashes;
}

export function buildPwaCatalog(
  files: ReadonlyArray<PwaSourceFile>,
): PwaAssetCatalog {
  const hashes = hashAllFiles(files);
  const releaseId = computeReleaseId(
    [...hashes.entries()].map(([url, hash]) => ({ url, hash })),
  );
  return {
    releaseId,
    entries: createCatalogEntries(files, hashes),
  };
}

const MODULE_SCRIPT_ELEMENT_RE =
  /<script\b(?=[^>]*\btype\s*=\s*["']module["'])(?=[^>]*\bsrc\s*=)[^>]*>\s*<\/script>/gi;
const MODULE_ERROR_HOOK_ATTR =
  'onerror="window.__YGO_BOOT_MODULE_ERROR__ && window.__YGO_BOOT_MODULE_ERROR__()"';

function attachModuleErrorHook(tag: string): string {
  const openEnd = tag.indexOf(">");
  const openTag = tag.slice(0, openEnd + 1);
  if (/\bonerror\s*=/i.test(openTag)) {
    return tag;
  }
  return `${tag.slice(0, openEnd)} ${MODULE_ERROR_HOOK_ATTR}>${tag.slice(openEnd + 1)}`;
}

export function ensureModuleLoadErrorHook(html: string): string {
  const hookedTags: string[] = [];
  const withoutTags = html.replace(MODULE_SCRIPT_ELEMENT_RE, (tag) => {
    hookedTags.push(attachModuleErrorHook(tag));
    return "";
  });
  if (hookedTags.length === 0) {
    return html;
  }
  // The inline recovery controller lives at the end of the body. Keep the
  // module tag after it so a fast missing-chunk error cannot fire before
  // window.__YGO_BOOT_MODULE_ERROR__ is defined.
  const bodyCloseIndex = withoutTags.lastIndexOf("</body>");
  if (bodyCloseIndex === -1) {
    return html.replace(MODULE_SCRIPT_ELEMENT_RE, (tag) =>
      attachModuleErrorHook(tag),
    );
  }
  const moved = `  ${hookedTags.join("\n  ")}\n`;
  return (
    withoutTags.slice(0, bodyCloseIndex) +
    moved +
    withoutTags.slice(bodyCloseIndex)
  );
}

export function injectPwaReleaseMarker(
  html: string,
  releaseId: string,
): string {
  const existing = new RegExp(
    `[ \\t]*<meta\\s+name=["']${PWA_RELEASE_MARKER_NAME}["'][^>]*>[ \\t]*(?:\\r?\\n)?`,
    "gi",
  );
  const cleaned = html.replace(existing, "");
  const marker = `<meta name="${PWA_RELEASE_MARKER_NAME}" content="${releaseId}" />\n`;
  const headOpen = /<head(?:\s[^>]*)?>/i.exec(cleaned);
  if (!headOpen) {
    throw new Error("Cannot inject PWA release marker: missing <head>");
  }
  const insertAt = headOpen.index + headOpen[0].length;
  // Place the marker immediately after <head> so the synchronous inline
  // Home theme selector can verify cache coverage against the current release.
  return (
    cleaned.slice(0, insertAt) +
    marker +
    cleaned.slice(insertAt)
  );
}

export function buildPwaReleaseArtifacts(
  files: ReadonlyArray<PwaSourceFile>,
  options?: { releaseSeed?: string },
): PwaReleaseArtifacts {
  const normalizedFiles = files.map((file) => ({
    url: normalizeAssetUrl(file.url),
    bytes: file.bytes,
  }));
  const preMarkerHashes = hashAllFiles(normalizedFiles);
  const releaseId = computeReleaseId(
    [...preMarkerHashes.entries()].map(([url, hash]) => ({ url, hash })),
    options?.releaseSeed ?? "",
  );
  const finalFiles = normalizedFiles.map((file) => {
    if (!SHELL_HTML_URLS.has(file.url)) {
      return file;
    }
    const html = Buffer.from(file.bytes).toString("utf8");
    const markedHtml = injectPwaReleaseMarker(html, releaseId);
    return {
      url: file.url,
      bytes: Buffer.from(markedHtml, "utf8"),
    };
  });
  const finalHashes = hashAllFiles(finalFiles);
  const catalog: PwaAssetCatalog = {
    releaseId,
    entries: createCatalogEntries(finalFiles, finalHashes),
  };
  return { releaseId, catalog, files: finalFiles };
}

export function validatePrecacheEntries(
  entries: ReadonlyArray<PwaAssetCatalogEntry>,
  budgetBytes: number = PRECACHE_BUDGET_BYTES,
): PwaPrecacheSummary {
  const seen = new Set<string>();
  let precacheBytes = 0;
  for (const entry of entries) {
    if (!entry.precache) {
      continue;
    }
    const url = normalizeAssetUrl(entry.url);
    if (seen.has(url)) {
      throw new Error(`Duplicate precache URL: ${url}`);
    }
    seen.add(url);
    if (url.startsWith("/images/home/")) {
      throw new Error(
        `Forbidden precache class home-image (/images/home/*): ${url}`,
      );
    }
    if (
      FORBIDDEN_PRECACHE_KINDS.has(entry.kind) ||
      !ALLOWED_PRECACHE_KINDS.has(entry.kind)
    ) {
      throw new Error(`Forbidden precache class ${entry.kind}: ${url}`);
    }
    if (
      FORBIDDEN_PRECACHE_URL_PREFIXES.some((prefix) => url.startsWith(prefix))
    ) {
      throw new Error(`Forbidden precache class path ${url}`);
    }
    if (/\.wasm(?:\.zst)?$/i.test(url)) {
      throw new Error(`Forbidden precache class wasm: ${url}`);
    }
    if (!Number.isFinite(entry.bytes) || entry.bytes < 0) {
      throw new Error(`Invalid byte size for precache URL ${url}`);
    }
    precacheBytes += entry.bytes;
  }
  if (precacheBytes > budgetBytes) {
    throw new Error(
      `Precache budget exceeded: ${precacheBytes} > ${budgetBytes} bytes`,
    );
  }
  return { precacheCount: seen.size, precacheBytes };
}

export function renderServiceWorker(
  template: string,
  catalog: PwaAssetCatalog,
  options?: { indexSnapshotVersion?: number },
): string {
  const replacements: Array<[string, string]> = [
    ["__PWA_RELEASE_ID_JSON__", JSON.stringify(catalog.releaseId)],
    ["__PWA_ASSET_CATALOG_JSON__", JSON.stringify(catalog.entries)],
    ["__PWA_SW_PROTOCOL_VERSION__", String(PWA_SW_PROTOCOL_VERSION)],
    ["__PWA_RELEASE_SCHEMA_VERSION__", String(PWA_RELEASE_SCHEMA_VERSION)],
    ["__PWA_DATA_SCHEMA_VERSION__", String(PWA_DATA_SCHEMA_VERSION)],
    [
      "__PWA_INDEX_SNAPSHOT_VERSION__",
      String(options?.indexSnapshotVersion ?? PWA_INDEX_SNAPSHOT_VERSION),
    ],
  ];
  let rendered = template;
  for (const [token, value] of replacements) {
    if (!rendered.includes(token)) {
      throw new Error(`Service worker template is missing ${token}`);
    }
    rendered = rendered.split(token).join(value);
  }
  return rendered;
}

function listDistFiles(distDir: string): PwaSourceFile[] {
  const files: PwaSourceFile[] = [];
  const walk = (dir: string, relBase: string): void => {
    const names = fs
      .readdirSync(dir)
      .filter(
        (name) =>
          !name.startsWith(".") && name !== "Thumbs.db",
      )
      .sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
    for (const name of names) {
      const absPath = path.join(dir, name);
      const relPath = relBase ? `${relBase}/${name}` : name;
      const stat = fs.statSync(absPath);
      if (stat.isDirectory()) {
        walk(absPath, relPath);
        continue;
      }
      if (!stat.isFile()) {
        continue;
      }
      const url = `/${relPath}`;
      if (EXCLUDED_DIST_RUNTIME_URLS.has(url)) {
        continue;
      }
      files.push({ url, bytes: fs.readFileSync(absPath) });
    }
  };
  walk(distDir, "");
  return files;
}

export function generatePwaServiceWorker(options: {
  distDir: string;
  templatePath: string;
  budgetBytes?: number;
}): PwaServiceWorkerBuildResult {
  const distDir = path.resolve(options.distDir);
  const rawSourceFiles = listDistFiles(distDir);
  if (rawSourceFiles.length === 0) {
    throw new Error(`No files found in ${distDir} for PWA catalog`);
  }
  const sourceFiles = rawSourceFiles.map((file) => {
    if (!SHELL_HTML_URLS.has(file.url)) {
      return file;
    }
    const html = Buffer.from(file.bytes).toString("utf8");
    const hooked = ensureModuleLoadErrorHook(html);
    if (hooked === html) {
      return file;
    }
    return { url: file.url, bytes: Buffer.from(hooked, "utf8") };
  });
  const template = fs.readFileSync(
    path.resolve(options.templatePath),
    "utf8",
  );
  const indexSnapshotVersion = resolveIndexSnapshotVersion(sourceFiles);
  const releaseSeed = computeServiceWorkerIdentitySeed({
    template,
    swProtocolVersion: PWA_SW_PROTOCOL_VERSION,
    releaseSchemaVersion: PWA_RELEASE_SCHEMA_VERSION,
    dataSchemaVersion: PWA_DATA_SCHEMA_VERSION,
    indexSnapshotVersion,
  });
  const { catalog, files } = buildPwaReleaseArtifacts(sourceFiles, {
    releaseSeed,
  });
  const summary = validatePrecacheEntries(
    catalog.entries,
    options.budgetBytes ?? PRECACHE_BUDGET_BYTES,
  );
  if (
    !catalog.entries.some(
      (entry) => entry.url === PWA_SHELL_URL && entry.precache,
    )
  ) {
    throw new Error(`PWA shell ${PWA_SHELL_URL} must be precached`);
  }

  const descriptor = buildPwaReleaseDescriptor(catalog, {
    indexSnapshotVersion,
  });
  const descriptorSource = JSON.stringify(descriptor);

  for (const file of files) {
    if (SHELL_HTML_URLS.has(file.url)) {
      const target = path.resolve(distDir, file.url.slice(1));
      fs.writeFileSync(target, file.bytes);
    }
  }
  const runtimeManifestPath = path.resolve(distDir, "data", "manifest.json");
  if (fs.existsSync(runtimeManifestPath)) {
    fs.rmSync(runtimeManifestPath, { force: true });
  }
  fs.writeFileSync(
    path.resolve(distDir, PWA_RELEASE_DESCRIPTOR_URL.slice(1)),
    descriptorSource,
    "utf8",
  );

  const swSource = renderServiceWorker(template, catalog, {
    indexSnapshotVersion,
  });
  const swPath = path.resolve(distDir, "sw.js");
  fs.writeFileSync(swPath, swSource, "utf8");
  return {
    releaseId: catalog.releaseId,
    assetCount: catalog.entries.length,
    swBytes: Buffer.byteLength(swSource, "utf8"),
    releaseDescriptorBytes: Buffer.byteLength(descriptorSource, "utf8"),
    indexSnapshotVersion,
    ...summary,
  };
}

export function createPwaServiceWorkerPlugin(options?: {
  distDir?: string;
  templatePath?: string;
  budgetBytes?: number;
}): Plugin {
  let rootDir = process.cwd();
  return {
    name: "ygo-pwa-service-worker",
    apply: "build",
    enforce: "post",
    configResolved(config) {
      rootDir = config.root;
    },
    transformIndexHtml: {
      order: "post",
      handler(html: string) {
        return ensureModuleLoadErrorHook(html);
      },
    },
    writeBundle() {
      const distDir = options?.distDir ?? path.resolve(rootDir, "dist");
      const templatePath =
        options?.templatePath ??
        path.resolve(rootDir, "src/sw/service-worker.template.js");
      generatePwaServiceWorker({
        distDir,
        templatePath,
        budgetBytes: options?.budgetBytes,
      });
    },
  };
}
