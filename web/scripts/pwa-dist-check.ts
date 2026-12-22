import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import {
  PRECACHE_BUDGET_BYTES,
  computeReleaseId,
  computeServiceWorkerIdentitySeed,
  hashPwaBytes,
  isDefaultPrecacheAsset,
  validatePrecacheEntries,
  type PwaAssetCatalogEntry,
  type PwaAssetKind,
} from "./pwa-build";
import {
  PWA_DATA_INDEX_RAW_URL,
  PWA_DATA_INDEX_ZST_URL,
  PWA_DATA_POPULARITY_URL,
  PWA_DATA_SCHEMA_VERSION,
  PWA_INDEX_SNAPSHOT_VERSION,
  PWA_RELEASE_DESCRIPTOR_URL,
  PWA_RELEASE_MARKER_NAME,
  PWA_RELEASE_SCHEMA_VERSION,
  PWA_RUNTIME_DATA_URLS,
  PWA_SHELL_URL,
  PWA_SW_PROTOCOL_VERSION,
} from "../src/sw/protocol";

export interface PwaDistCheckOptions {
  budgetBytes?: number;
  requireNoRawWasm?: boolean;
  templatePath?: string;
}

export interface PwaDistCheckResult {
  releaseId: string;
  assetCount: number;
  precacheCount: number;
  precacheBytes: number;
}

interface ReleaseDescriptor {
  releaseId: string;
  releaseSchemaVersion: number;
  dataSchemaVersion: number;
  indexSnapshotVersion: number;
  dataRevisions: Record<string, string>;
  assetCount: number;
}

interface ManifestIcon {
  src?: string;
  sizes?: string;
  type?: string;
  purpose?: string;
}

interface ManifestShortcut {
  url?: string;
  icons?: ManifestIcon[];
}

interface SiteManifest {
  id?: string;
  start_url?: string;
  scope?: string;
  display?: string;
  display_override?: string[];
  icons?: ManifestIcon[];
  screenshots?: ManifestIcon[];
  shortcuts?: ManifestShortcut[];
}

const EXPECTED_SHELL_ASSETS = [
  "/site.webmanifest",
  "/logo.svg",
  "/favicon.ico",
  "/favicon.svg",
  "/favicon-16x16.png",
  "/favicon-32x32.png",
  "/apple-touch-icon.png",
  "/icon-192.png",
  "/icon-512.png",
  "/maskable-192.png",
  "/maskable-512.png",
] as const;


const ZSTD_MAGIC = [0x28, 0xb5, 0x2f, 0xfd] as const;
const PNG_SIGNATURE = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a] as const;
const REVISION_HEX_LENGTH = 16;
const HEX_REVISION_RE = /^[0-9a-f]{16}$/;
const SHELL_HTML_URLS = new Set([PWA_SHELL_URL, "/404.html"]);
const DEFAULT_SW_TEMPLATE_PATH = fileURLToPath(
  new URL("../src/sw/service-worker.template.js", import.meta.url),
);

function assert(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(`PWA dist check failed: ${message}`);
  }
}

function resolveDistFile(distDir: string, url: string): string {
  assert(url.startsWith("/") && !url.startsWith("//"), `catalog URL must be root-relative: ${url}`);
  assert(!url.includes(".."), `catalog URL must not contain path traversal: ${url}`);
  const abs = path.resolve(distDir, url.slice(1));
  const root = path.resolve(distDir);
  assert(
    abs === root || abs.startsWith(root + path.sep),
    `catalog URL resolves outside dist: ${url}`,
  );
  return abs;
}

function parseNumericConstant(source: string, name: string): number {
  const match = new RegExp(`^const ${name} = (\\d+);$`, "m").exec(source);
  assert(match, `sw.js must declare const ${name}`);
  const value = Number(match[1]);
  assert(Number.isSafeInteger(value), `sw.js const ${name} must be an integer`);
  return value;
}

export function parseGeneratedServiceWorkerCatalog(source: string): {
  releaseId: string;
  entries: PwaAssetCatalogEntry[];
  swProtocolVersion: number;
  releaseSchemaVersion: number;
  dataSchemaVersion: number;
  indexSnapshotVersion: number;
} {
  assert(
    !source.includes("__PWA_"),
    "generated sw.js contains unresolved template placeholder tokens",
  );
  const releaseMatch = /^const RELEASE_ID = (".*");$/m.exec(source);
  assert(releaseMatch, "sw.js must declare const RELEASE_ID");
  const catalogMatch = /^const ASSET_CATALOG = (\[.*\]);$/m.exec(source);
  assert(catalogMatch, "sw.js must declare const ASSET_CATALOG");
  let releaseId: unknown;
  let entries: unknown;
  try {
    releaseId = JSON.parse(releaseMatch[1]);
    entries = JSON.parse(catalogMatch[1]);
  } catch (err) {
    throw new Error(
      `PWA dist check failed: sw.js release catalog is not valid JSON (${String(err)})`,
    );
  }
  assert(typeof releaseId === "string" && releaseId.length > 0, "sw.js releaseId must be a non-empty string");
  assert(Array.isArray(entries), "sw.js ASSET_CATALOG must be an array");
  for (const entry of entries) {
    assert(
      entry &&
        typeof entry === "object" &&
        typeof (entry as PwaAssetCatalogEntry).url === "string" &&
        typeof (entry as PwaAssetCatalogEntry).kind === "string" &&
        typeof (entry as PwaAssetCatalogEntry).revision === "string" &&
        typeof (entry as PwaAssetCatalogEntry).bytes === "number" &&
        typeof (entry as PwaAssetCatalogEntry).precache === "boolean",
      "sw.js catalog entries must use the expected schema",
    );
  }
  return {
    releaseId,
    entries: entries as PwaAssetCatalogEntry[],
    swProtocolVersion: parseNumericConstant(source, "SW_PROTOCOL_VERSION"),
    releaseSchemaVersion: parseNumericConstant(source, "RELEASE_SCHEMA_VERSION"),
    dataSchemaVersion: parseNumericConstant(source, "DATA_SCHEMA_VERSION"),
    indexSnapshotVersion: parseNumericConstant(source, "INDEX_SNAPSHOT_VERSION"),
  };
}

function stripGeneratedReleaseMarker(html: string): string {
  const pattern = new RegExp(
    `[ \\t]*<meta\\s+name=["']${PWA_RELEASE_MARKER_NAME}["'][^>]*>[ \\t]*(?:\\r?\\n)?`,
    "gi",
  );
  return html.replace(pattern, "");
}

function readPngDimensions(bytes: Buffer): { width: number; height: number } {
  assert(bytes.length >= 24, "PNG icon is truncated");
  for (let index = 0; index < PNG_SIGNATURE.length; index += 1) {
    assert(bytes[index] === PNG_SIGNATURE[index], "icon is not a valid PNG");
  }
  return {
    width: bytes.readUInt32BE(16),
    height: bytes.readUInt32BE(20),
  };
}

function parseDeclaredSize(sizes: string): Array<{ width: number; height: number }> {
  const parsed: Array<{ width: number; height: number }> = [];
  for (const token of sizes.trim().split(/\s+/)) {
    const match = /^(\d+)x(\d+)$/.exec(token);
    if (match) {
      parsed.push({ width: Number(match[1]), height: Number(match[2]) });
    }
  }
  return parsed;
}

function validateManifestPaths(
  distDir: string,
  manifest: SiteManifest,
  catalogByUrl: Map<string, PwaAssetCatalogEntry>,
): void {
  assert(manifest.id === "/", `manifest id must be "/" (got ${String(manifest.id)})`);
  assert(manifest.start_url === "/", `manifest start_url must be "/" (got ${String(manifest.start_url)})`);
  assert(manifest.scope === "/", `manifest scope must be "/" (got ${String(manifest.scope)})`);
  assert(manifest.display === "standalone", `manifest display must be standalone (got ${String(manifest.display)})`);
  assert(
    Array.isArray(manifest.display_override) &&
      manifest.display_override.includes("standalone"),
    "manifest display_override must include standalone",
  );
  const icons = Array.isArray(manifest.icons) ? manifest.icons : [];
  assert(icons.length >= 4, "manifest must declare at least four icons");
  const anySizes = new Set<number>();
  const maskableSizes = new Set<number>();
  for (const icon of icons) {
    assert(
      typeof icon.src === "string" && icon.src.startsWith("/"),
      `manifest icon src must be root-relative: ${String(icon.src)}`,
    );
    assert(typeof icon.sizes === "string", `manifest icon missing sizes: ${icon.src}`);
    const paths = icon.src.split("/").filter(Boolean);
    const files = paths[paths.length - 1]?.split(".") ?? [];
    const ext = files.length > 1 ? files[files.length - 1].toLowerCase() : "";
    if (ext === "png") {
      const filePath = resolveDistFile(distDir, icon.src);
      assert(fs.existsSync(filePath), `manifest icon file missing from dist: ${icon.src}`);
      const actual = readPngDimensions(fs.readFileSync(filePath));
      const declared = parseDeclaredSize(icon.sizes);
      assert(
        declared.some(
          (size) => size.width === actual.width && size.height === actual.height,
        ),
        `manifest icon ${icon.src} dimensions ${actual.width}x${actual.height} do not match sizes="${icon.sizes}"`,
      );
      const purposes = String(icon.purpose ?? "any").split(/\s+/);
      if (purposes.includes("any")) anySizes.add(actual.width);
      if (purposes.includes("maskable")) maskableSizes.add(actual.width);
    }
    assert(
      catalogByUrl.has(icon.src),
      `manifest icon ${icon.src} must be present in the SW asset catalog`,
    );
  }
  assert(anySizes.has(192) && anySizes.has(512), "manifest must declare 192 and 512 any icons");
  assert(
    maskableSizes.has(192) && maskableSizes.has(512),
    "manifest must declare 192 and 512 maskable icons",
  );

  const screenshots = Array.isArray(manifest.screenshots)
    ? manifest.screenshots
    : [];
  for (const screenshot of screenshots) {
    assert(
      typeof screenshot.src === "string" && screenshot.src.startsWith("/"),
      `manifest screenshot src must be root-relative: ${String(screenshot.src)}`,
    );
    assert(
      fs.existsSync(resolveDistFile(distDir, screenshot.src)),
      `manifest screenshot missing from dist: ${screenshot.src}`,
    );
    assert(
      catalogByUrl.has(screenshot.src),
      `manifest screenshot ${screenshot.src} must be present in the SW asset catalog`,
    );
  }

  const shortcuts = Array.isArray(manifest.shortcuts) ? manifest.shortcuts : [];
  assert(shortcuts.length > 0, "manifest must declare at least one shortcut");
  for (const shortcut of shortcuts) {
    assert(
      typeof shortcut.url === "string" &&
        shortcut.url.startsWith("/") &&
        !shortcut.url.startsWith("//"),
      `manifest shortcut url must be root-relative: ${String(shortcut.url)}`,
    );
    for (const icon of Array.isArray(shortcut.icons) ? shortcut.icons : []) {
      assert(
        typeof icon.src === "string" && icon.src.startsWith("/"),
        `manifest shortcut icon src must be root-relative: ${String(icon.src)}`,
      );
      assert(
        fs.existsSync(resolveDistFile(distDir, icon.src)),
        `manifest shortcut icon missing from dist: ${icon.src}`,
      );
      assert(
        catalogByUrl.has(icon.src),
        `manifest shortcut icon ${icon.src} must be present in the SW asset catalog`,
      );
    }
  }
}

function validateNoJunkFiles(distDir: string): void {
  const walk = (dir: string): void => {
    for (const name of fs.readdirSync(dir)) {
      const abs = path.join(dir, name);
      const stat = fs.statSync(abs);
      if (stat.isDirectory()) {
        walk(abs);
        continue;
      }
      const rel = path.relative(distDir, abs);
      assert(
        !name.startsWith(".") && name !== "Thumbs.db",
        `dist must not contain host junk file: ${rel}`,
      );
    }
  };
  walk(distDir);
}

export function validatePwaDist(
  distDirInput: string,
  options: PwaDistCheckOptions = {},
): PwaDistCheckResult {
  const distDir = path.resolve(distDirInput);
  assert(fs.existsSync(distDir), `dist directory does not exist: ${distDir}`);
  const budgetBytes = options.budgetBytes ?? PRECACHE_BUDGET_BYTES;
  const requireNoRawWasm = options.requireNoRawWasm ?? true;

  const swPath = path.join(distDir, "sw.js");
  assert(fs.existsSync(swPath), "dist/sw.js is missing");
  const swSource = fs.readFileSync(swPath, "utf8");
  const {
    releaseId,
    entries,
    swProtocolVersion,
    releaseSchemaVersion,
    dataSchemaVersion,
    indexSnapshotVersion,
  } = parseGeneratedServiceWorkerCatalog(swSource);
  assert(
    swProtocolVersion === PWA_SW_PROTOCOL_VERSION,
    `sw.js SW_PROTOCOL_VERSION mismatch: sw.js=${swProtocolVersion}, protocol=${PWA_SW_PROTOCOL_VERSION}`,
  );
  assert(
    releaseSchemaVersion === PWA_RELEASE_SCHEMA_VERSION,
    "sw.js RELEASE_SCHEMA_VERSION mismatch",
  );
  assert(
    dataSchemaVersion === PWA_DATA_SCHEMA_VERSION,
    "sw.js DATA_SCHEMA_VERSION mismatch",
  );
  assert(
    indexSnapshotVersion === PWA_INDEX_SNAPSHOT_VERSION,
    "sw.js INDEX_SNAPSHOT_VERSION mismatch",
  );

  const summary = validatePrecacheEntries(entries, budgetBytes);

  const catalogByUrl = new Map<string, PwaAssetCatalogEntry>();
  const diskBytesByUrl = new Map<string, Buffer>();
  for (const entry of entries) {
    assert(!catalogByUrl.has(entry.url), `duplicate SW catalog URL: ${entry.url}`);
    catalogByUrl.set(entry.url, entry);
    assert(
      entry.revision.length > 0 && entry.revision !== "unversioned",
      `catalog entry must have a content revision: ${entry.url}`,
    );
    assert(
      HEX_REVISION_RE.test(entry.revision),
      `catalog entry revision must be 16 lowercase hex chars: ${entry.url} (got ${entry.revision})`,
    );
    assert(
      entry.precache === isDefaultPrecacheAsset(entry.kind as PwaAssetKind, entry.url),
      `precache flag mismatch for ${entry.url}`,
    );
    const filePath = resolveDistFile(distDir, entry.url);
    assert(fs.existsSync(filePath), `catalog entry missing from dist: ${entry.url}`);
    const fileBytes = fs.readFileSync(filePath);
    assert(
      entry.bytes === fileBytes.length,
      `catalog byte size mismatch for ${entry.url}: catalog=${entry.bytes}, disk=${fileBytes.length}`,
    );
    const digest = hashPwaBytes(fileBytes);
    assert(
      digest.slice(0, REVISION_HEX_LENGTH) === entry.revision,
      `catalog revision mismatch for ${entry.url}: catalog=${entry.revision}, disk=${digest.slice(0, REVISION_HEX_LENGTH)}`,
    );
    diskBytesByUrl.set(entry.url, fileBytes);
  }

  for (const excluded of [
    "/sw.js",
    PWA_RELEASE_DESCRIPTOR_URL,
    "/data/manifest.json",
  ]) {
    assert(
      !catalogByUrl.has(excluded),
      `runtime-only or build-only URL must not be in SW catalog: ${excluded}`,
    );
  }

  const shellEntries = entries.filter((entry) => entry.precache);
  const precacheUrls = new Set(shellEntries.map((entry) => entry.url));
  assert(precacheUrls.has(PWA_SHELL_URL), `${PWA_SHELL_URL} must be precached`);
  for (const expected of EXPECTED_SHELL_ASSETS) {
    const entry = catalogByUrl.get(expected);
    assert(entry, `expected shell asset missing from catalog: ${expected}`);
    assert(entry.kind === "shell-asset", `expected shell-asset kind for ${expected}`);
    assert(entry.precache, `expected shell asset to be precached: ${expected}`);
  }
  assert(
    entries.some((entry) => entry.url === "/404.html" && entry.kind === "shell"),
    "expected /404.html shell entry in catalog",
  );
  const jsEntries = entries.filter((entry) => entry.kind === "js");
  const cssEntries = entries.filter((entry) => entry.kind === "css");
  assert(jsEntries.length > 0, "expected at least one hashed JS asset in catalog");
  assert(cssEntries.length > 0, "expected at least one hashed CSS asset in catalog");
  for (const entry of [...jsEntries, ...cssEntries]) {
    assert(entry.precache, `hashed JS/CSS must be precached: ${entry.url}`);
  }
  for (const forbiddenKind of ["wasm", "home-image", "data", "font", "s10", "bootcamp"]) {
    for (const entry of shellEntries) {
      assert(
        entry.kind !== forbiddenKind,
        `forbidden precache class ${forbiddenKind} in catalog: ${entry.url}`,
      );
    }
  }
  for (const entry of shellEntries) {
    assert(
      !/^(?:\/images\/|\/data\/|\/fonts\/|\/s10\/|\/bootcamp\/)/.test(entry.url) &&
        !/\.wasm(?:\.zst)?$/i.test(entry.url),
      `forbidden precache URL in catalog: ${entry.url}`,
    );
  }

  const descriptorPath = path.join(
    distDir,
    PWA_RELEASE_DESCRIPTOR_URL.slice(1),
  );
  assert(fs.existsSync(descriptorPath), "dist/release.json is missing");
  let descriptor: ReleaseDescriptor;
  try {
    descriptor = JSON.parse(fs.readFileSync(descriptorPath, "utf8")) as ReleaseDescriptor;
  } catch (err) {
    throw new Error(`PWA dist check failed: release.json is invalid JSON (${String(err)})`);
  }
  assert(descriptor.releaseId === releaseId, "release.json releaseId does not match sw.js");
  assert(
    descriptor.releaseSchemaVersion === PWA_RELEASE_SCHEMA_VERSION,
    "release.json releaseSchemaVersion mismatch",
  );
  assert(
    descriptor.dataSchemaVersion === PWA_DATA_SCHEMA_VERSION,
    "release.json dataSchemaVersion mismatch",
  );
  assert(
    descriptor.indexSnapshotVersion === PWA_INDEX_SNAPSHOT_VERSION,
    "release.json indexSnapshotVersion mismatch",
  );
  assert(
    descriptor.assetCount === entries.length,
    `release.json assetCount mismatch: ${descriptor.assetCount} vs ${entries.length}`,
  );
  assert(
    Object.keys(descriptor.dataRevisions ?? {}).sort().join("\n") ===
      [...PWA_RUNTIME_DATA_URLS].sort().join("\n"),
    "release.json dataRevisions must cover exactly the runtime data URLs",
  );
  for (const url of PWA_RUNTIME_DATA_URLS) {
    const entry = catalogByUrl.get(url);
    assert(entry, `runtime data URL missing from catalog: ${url}`);
    assert(entry.kind === "data", `runtime data URL must be classified as data: ${url}`);
    assert(!entry.precache, `runtime data URL must not be precached: ${url}`);
    assert(
      descriptor.dataRevisions[url] === entry.revision,
      `release.json data revision mismatch for ${url}`,
    );
  }

  const indexPath = path.join(distDir, "index.html");
  const notFoundPath = path.join(distDir, "404.html");
  assert(fs.existsSync(indexPath), "dist/index.html is missing");
  assert(fs.existsSync(notFoundPath), "dist/404.html is missing");
  const indexBytes = fs.readFileSync(indexPath);
  const notFoundBytes = fs.readFileSync(notFoundPath);
  assert(
    Buffer.compare(indexBytes, notFoundBytes) === 0,
    "dist/index.html and dist/404.html must remain byte-identical",
  );
  const indexHtml = indexBytes.toString("utf8");
  const releaseMetaPattern = new RegExp(
    `<meta\\s+name=["']${PWA_RELEASE_MARKER_NAME}["'][^>]*content=["']${releaseId}["'][^>]*>`,
    "i",
  );
  assert(
    releaseMetaPattern.test(indexHtml),
    "index.html/404.html must carry the current release marker meta tag",
  );
  assert(
    /<link\b[^>]*\brel=["']manifest["'][^>]*\bhref=["']\/site\.webmanifest["']/i.test(
      indexHtml,
    ) ||
      /<link\b[^>]*\bhref=["']\/site\.webmanifest["'][^>]*\brel=["']manifest["']/i.test(
        indexHtml,
      ),
    "index.html must link /site.webmanifest",
  );

  const templatePath = options.templatePath ?? DEFAULT_SW_TEMPLATE_PATH;
  assert(
    fs.existsSync(templatePath),
    `service worker template is missing: ${templatePath}`,
  );
  const templateSource = fs.readFileSync(templatePath, "utf8");
  const preMarkerHashes = entries.map((entry) => {
    const bytes = diskBytesByUrl.get(entry.url);
    assert(bytes, `missing dist bytes for catalog entry: ${entry.url}`);
    const hashSource = SHELL_HTML_URLS.has(entry.url)
      ? Buffer.from(stripGeneratedReleaseMarker(bytes.toString("utf8")), "utf8")
      : bytes;
    return { url: entry.url, hash: hashPwaBytes(hashSource) };
  });
  const releaseSeed = computeServiceWorkerIdentitySeed({
    template: templateSource,
    swProtocolVersion,
    releaseSchemaVersion,
    dataSchemaVersion,
    indexSnapshotVersion,
  });
  const recomputedReleaseId = computeReleaseId(preMarkerHashes, releaseSeed);
  assert(
    releaseId === recomputedReleaseId,
    `sw.js RELEASE_ID does not match dist content/template: sw.js=${releaseId}, recomputed=${recomputedReleaseId}`,
  );

  assert(
    !fs.existsSync(path.join(distDir, "data", "manifest.json")),
    "build/CI manifest.json must not be shipped in dist/data",
  );
  validateNoJunkFiles(distDir);

  const manifestPath = path.join(distDir, "site.webmanifest");
  assert(fs.existsSync(manifestPath), "dist/site.webmanifest is missing");
  let manifest: SiteManifest;
  try {
    manifest = JSON.parse(fs.readFileSync(manifestPath, "utf8")) as SiteManifest;
  } catch (err) {
    throw new Error(`PWA dist check failed: site.webmanifest is invalid JSON (${String(err)})`);
  }
  validateManifestPaths(distDir, manifest, catalogByUrl);

  const runtimeDataFiles: Record<string, string> = {
    [PWA_DATA_INDEX_RAW_URL]: "cards-index.bin",
    [PWA_DATA_INDEX_ZST_URL]: "cards-index.bin.zst",
    [PWA_DATA_POPULARITY_URL]: "popularity.bin",
  };
  for (const [url, relName] of Object.entries(runtimeDataFiles)) {
    const filePath = path.join(distDir, "data", relName);
    assert(fs.existsSync(filePath), `dist/data/${relName} is missing`);
    const bytes = fs.readFileSync(filePath);
    assert(bytes.length > 0, `dist/data/${relName} is empty`);
    if (url === PWA_DATA_INDEX_ZST_URL) {
      assert(
        ZSTD_MAGIC.every((value, index) => bytes[index] === value),
        "dist/data/cards-index.bin.zst must start with Zstandard magic bytes",
      );
    }
    if (url === PWA_DATA_POPULARITY_URL) {
      assert(
        bytes.subarray(0, 4).toString("ascii") === "YPOP",
        "dist/data/popularity.bin must start with YPOP magic bytes",
      );
    }
    if (url === PWA_DATA_INDEX_RAW_URL) {
      assert(
        bytes.length >= 4 && bytes.readUInt32LE(0) === PWA_INDEX_SNAPSHOT_VERSION,
        `dist/data/cards-index.bin must carry snapshot header v${PWA_INDEX_SNAPSHOT_VERSION}`,
      );
    }
  }

  const assetsDir = path.join(distDir, "assets");
  assert(fs.existsSync(assetsDir), "dist/assets is missing");
  const assetNames = fs.readdirSync(assetsDir);
  const wasmZstNames = assetNames.filter((name) =>
    /^ygo_psct_wasm_bg\.wasm-[^/]+\.zst$/.test(name),
  );
  assert(
    wasmZstNames.length > 0,
    "dist/assets must contain the hashed ygo_psct_wasm_bg.wasm-*.zst sidecar",
  );
  for (const name of wasmZstNames) {
    const bytes = fs.readFileSync(path.join(assetsDir, name));
    assert(
      ZSTD_MAGIC.every((value, index) => bytes[index] === value),
      `hashed WASM sidecar ${name} must start with Zstandard magic bytes`,
    );
  }
  if (requireNoRawWasm) {
    const rawWasmNames = assetNames.filter(
      (name) => /\.wasm$/i.test(name) && !/\.wasm\.zst$/i.test(name),
    );
    assert(
      rawWasmNames.length === 0,
      `dist/assets must not emit unreferenced raw WASM binaries: ${rawWasmNames.join(", ")}`,
    );
  }

  return {
    releaseId,
    assetCount: entries.length,
    precacheCount: summary.precacheCount,
    precacheBytes: summary.precacheBytes,
  };
}

export function runPwaDistCheckCli(argv: string[] = process.argv.slice(2)): number {
  const distDir = argv[0] ?? "dist";
  try {
    const result = validatePwaDist(distDir);
    console.log(
      `PWA dist check passed: releaseId=${result.releaseId} assets=${result.assetCount} precache=${result.precacheCount} (${result.precacheBytes} bytes)`,
    );
    return 0;
  } catch (err) {
    console.error(err instanceof Error ? err.message : String(err));
    return 1;
  }
}

if (
  typeof process !== "undefined" &&
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  process.exitCode = runPwaDistCheckCli();
}
