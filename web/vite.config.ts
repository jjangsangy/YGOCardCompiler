import fs from "node:fs";
import type { IncomingMessage, ServerResponse } from "node:http";
import path from "node:path";
import zlib from "node:zlib";
import type { OutputBundle } from "rollup";
import { defineConfig, type Plugin } from "vite";
import { createPwaServiceWorkerPlugin } from "./scripts/pwa-build";

const CANONICAL_DATA_DIR = path.resolve(__dirname, "public/data");
const PUBLIC_DIR = path.resolve(__dirname, "public");
const PKG_WASM_PATH = path.resolve(__dirname, "src/pkg/ygo_psct_wasm_bg.wasm");
const DIST_DIR = path.resolve(__dirname, "dist");
const fileBufferCache = new Map<string, { mtimeMs: number; buf: Buffer }>();
const zstdBufferCache = new Map<string, { mtimeMs: number; buf: Buffer }>();
const gzipBufferCache = new Map<string, { mtimeMs: number; buf: Buffer }>();

function compressZstdLevel19(raw: Buffer): Buffer {
  return zlib.zstdCompressSync(raw, {
    params: {
      [zlib.constants.ZSTD_c_compressionLevel]: 19,
      [zlib.constants.ZSTD_c_windowLog]: 23,
    },
  });
}

function getCachedZstdBuffer(filePath: string, persistSidecar = false): Buffer {
  const stat = fs.statSync(filePath);
  const cached = zstdBufferCache.get(filePath);
  if (cached && cached.mtimeMs === stat.mtimeMs) {
    return cached.buf;
  }
  const candidateZstPaths: Array<{ zstPath: string; siblingRawPath?: string }> =
    [{ zstPath: `${filePath}.zst` }];
  if (filePath.startsWith(CANONICAL_DATA_DIR + path.sep)) {
    const rel = path.relative(CANONICAL_DATA_DIR, filePath);
    const distRawPath = path.resolve(DIST_DIR, "data", rel);
    candidateZstPaths.push({
      zstPath: `${distRawPath}.zst`,
      siblingRawPath: distRawPath,
    });
  }
  for (const { zstPath, siblingRawPath } of candidateZstPaths) {
    if (fs.existsSync(zstPath)) {
      const zstStat = fs.statSync(zstPath);
      if (zstStat.mtimeMs >= stat.mtimeMs && zstStat.size > 0) {
        if (siblingRawPath) {
          if (!fs.existsSync(siblingRawPath)) {
            continue;
          }
          const siblingStat = fs.statSync(siblingRawPath);
          if (zstStat.mtimeMs < siblingStat.mtimeMs) {
            continue;
          }
          if (siblingStat.size !== stat.size) {
            continue;
          }
          const raw = getCachedFileBuffer(filePath);
          const siblingBuf = fs.readFileSync(siblingRawPath);
          if (Buffer.compare(raw, siblingBuf) !== 0) {
            continue;
          }
        }
        const zstBuf = fs.readFileSync(zstPath);
        zstdBufferCache.set(filePath, { mtimeMs: stat.mtimeMs, buf: zstBuf });
        return zstBuf;
      }
    }
  }
  const raw = getCachedFileBuffer(filePath);
  const zstBuf = compressZstdLevel19(raw);
  if (persistSidecar) {
    fs.writeFileSync(`${filePath}.zst`, zstBuf);
  }
  zstdBufferCache.set(filePath, { mtimeMs: stat.mtimeMs, buf: zstBuf });
  return zstBuf;
}

function ensureZstdSidecar(filePath: string): Buffer {
  return getCachedZstdBuffer(filePath, true);
}

function getCachedGzipBuffer(filePath: string): Buffer {
  const stat = fs.statSync(filePath);
  const cached = gzipBufferCache.get(filePath);
  if (cached && cached.mtimeMs === stat.mtimeMs) {
    return cached.buf;
  }
  const raw = getCachedFileBuffer(filePath);
  const gzBuf = zlib.gzipSync(raw, { level: 9 });
  gzipBufferCache.set(filePath, { mtimeMs: stat.mtimeMs, buf: gzBuf });
  return gzBuf;
}

function isWasmZstUrl(rawUrl: string): boolean {
  return /\.wasm(?:-[A-Za-z0-9_-]+)?\.zst$/.test(rawUrl);
}

function resolveWasmAssetPath(rawUrl: string): string | null {
  if (
    (!rawUrl.endsWith(".wasm") && !isWasmZstUrl(rawUrl)) ||
    rawUrl.includes("..")
  ) {
    return null;
  }
  const rel = rawUrl.replace(/^\/+/, "");
  for (const rootDir of [__dirname, DIST_DIR]) {
    const candidate = path.resolve(rootDir, rel);
    if (
      (candidate.startsWith(__dirname + path.sep) ||
        candidate.startsWith(DIST_DIR + path.sep)) &&
      fs.existsSync(candidate) &&
      fs.statSync(candidate).isFile()
    ) {
      return candidate;
    }
  }
  return null;
}

const VITE_MODULE_TRANSFORM_QUERY_KEYS = [
  "url",
  "import",
  "raw",
  "inline",
  "init",
  "worker",
  "sharedworker",
  "direct",
  "html-proxy",
] as const;

export function shouldBypassStaticWasmMiddleware(
  reqUrl: string | undefined,
  secFetchDest?: string | string[],
): boolean {
  if (!reqUrl) {
    return true;
  }
  const dest = Array.isArray(secFetchDest) ? secFetchDest[0] : secFetchDest;
  if (dest === "script") {
    return true;
  }
  const qIdx = reqUrl.indexOf("?");
  if (qIdx === -1) {
    return false;
  }
  const params = new URLSearchParams(reqUrl.slice(qIdx + 1));
  return VITE_MODULE_TRANSFORM_QUERY_KEYS.some((key) => params.has(key));
}

function handleStaticWasmMiddleware(
  req: IncomingMessage,
  res: ServerResponse,
  next: () => void,
): void {
  const method = req.method || "GET";
  if (method !== "GET" && method !== "HEAD") {
    next();
    return;
  }
  if (shouldBypassStaticWasmMiddleware(req.url, req.headers["sec-fetch-dest"])) {
    next();
    return;
  }
  const rawUrl = req.url ? req.url.split("?")[0] : "";
  const isZst = isWasmZstUrl(rawUrl);
  const isWasm = rawUrl.endsWith(".wasm");
  if (!isZst && !isWasm) {
    next();
    return;
  }

  if (isZst) {
    const rawWasmUrl = rawUrl.endsWith(".wasm.zst")
      ? rawUrl.slice(0, -".zst".length)
      : null;
    const rawWasmPath = rawWasmUrl ? resolveWasmAssetPath(rawWasmUrl) : null;
    const zstPath = resolveWasmAssetPath(rawUrl);
    let zstBuf: Buffer;
    let rawByteLength: number | null = null;
    if (rawWasmPath) {
      rawByteLength = fs.statSync(rawWasmPath).size;
      zstBuf = ensureZstdSidecar(rawWasmPath);
    } else if (zstPath) {
      zstBuf = getCachedFileBuffer(zstPath);
    } else {
      next();
      return;
    }

    res.statusCode = 200;
    res.setHeader("Content-Type", "application/zstd");
    res.setHeader("Access-Control-Allow-Origin", "*");
    if (rawByteLength !== null) {
      res.setHeader("Access-Control-Expose-Headers", "X-Raw-Content-Length");
      res.setHeader("X-Raw-Content-Length", String(rawByteLength));
    }
    res.setHeader("Content-Length", String(zstBuf.byteLength));
    if (method === "HEAD") {
      res.end();
    } else {
      res.end(zstBuf);
    }
    return;
  }

  const wasmPath = resolveWasmAssetPath(rawUrl);
  if (!wasmPath) {
    next();
    return;
  }

  const rawBuf = getCachedFileBuffer(wasmPath);
  res.statusCode = 200;
  res.setHeader("Content-Type", "application/wasm");
  res.setHeader("Access-Control-Allow-Origin", "*");
  res.setHeader("Access-Control-Expose-Headers", "X-Raw-Content-Length");
  res.setHeader("X-Raw-Content-Length", String(rawBuf.byteLength));
  res.setHeader("Content-Length", String(rawBuf.byteLength));
  if (method === "HEAD") {
    res.end();
  } else {
    res.end(rawBuf);
  }
}

function precompressDistZstdAssets(): void {
  const distIndexPath = path.resolve(DIST_DIR, "data", "cards-index.bin");
  if (fs.existsSync(distIndexPath) && fs.statSync(distIndexPath).isFile()) {
    ensureZstdSidecar(distIndexPath);
  }
}

const DIST_JUNK_NAMES: ReadonlySet<string> = new Set([
  ".DS_Store",
  "Thumbs.db",
]);

export function removeDistJunkFiles(dir: string): void {
  if (!fs.existsSync(dir)) {
    return;
  }
  for (const name of fs.readdirSync(dir)) {
    const abs = path.join(dir, name);
    const stat = fs.statSync(abs);
    if (stat.isDirectory()) {
      removeDistJunkFiles(abs);
      continue;
    }
    if (DIST_JUNK_NAMES.has(name) || name.startsWith("._")) {
      fs.rmSync(abs, { force: true });
    }
  }
}

/**
 * The WASM glue contains a legacy default `new URL('ygo_psct_wasm_bg.wasm',
 * import.meta.url)` branch that Vite emits as raw `assets/ygo_psct_wasm_bg-*.wasm`.
 * The app always initializes WASM from the hashed `.wasm.zst` sidecar
 * (`initWasm({ module_or_path: wasmModule })`), so the raw binary is dead
 * payload. Drop it from the bundle while keeping the `.zst` sidecar.
 */
export function stripRedundantRawWasmAssets(bundle: OutputBundle): void {
  for (const key of Object.keys(bundle)) {
    const output = bundle[key];
    if (output?.type !== "asset") {
      continue;
    }
    if (/\.wasm$/i.test(output.fileName) && !/\.wasm\.zst$/i.test(output.fileName)) {
      delete bundle[key];
    }
  }
}

export function isServableDataAssetRelPath(relPath: string): boolean {
  if (!relPath || relPath.includes("..")) {
    return false;
  }
  // Build/CI metadata and host junk files must never be served from the runtime
  // /data/* path; production dist excludes them and dev/preview match prod.
  if (relPath === "manifest.json" || relPath === "manifest.json.zst") {
    return false;
  }
  const segments = relPath.split("/");
  if (segments.some((segment) => !segment || segment.startsWith("."))) {
    return false;
  }
  return true;
}

function resolveDataFilePath(relPath: string): string | null {
  if (!isServableDataAssetRelPath(relPath)) {
    return null;
  }
  const candidate = path.resolve(CANONICAL_DATA_DIR, relPath);
  if (fs.existsSync(candidate) && fs.statSync(candidate).isFile()) {
    return candidate;
  }
  return null;
}

function getCachedFileBuffer(filePath: string): Buffer {
  const stat = fs.statSync(filePath);
  const existing = fileBufferCache.get(filePath);
  if (existing && existing.mtimeMs === stat.mtimeMs) {
    return existing.buf;
  }
  const buf = fs.readFileSync(filePath);
  fileBufferCache.set(filePath, { mtimeMs: stat.mtimeMs, buf });
  return buf;
}

function sendDataNotFound(res: ServerResponse, method: string): void {
  res.setHeader("Cache-Control", "no-store");
  res.setHeader("Content-Type", "text/plain; charset=utf-8");
  res.statusCode = 404;
  if (method === "HEAD") {
    res.end();
  } else {
    res.end("Not found");
  }
}

function handleDataMiddleware(
  req: IncomingMessage,
  res: ServerResponse,
  next: () => void,
): void {
  const method = req.method || "GET";
  if (method !== "GET" && method !== "HEAD") {
    next();
    return;
  }
  const rawUrl = req.url ? req.url.split("?")[0] : "";
  if (!rawUrl.startsWith("/data/")) {
    next();
    return;
  }

  const relPath = rawUrl.slice("/data/".length);
  if (relPath.endsWith(".zst")) {
    const baseRelPath = relPath.slice(0, -".zst".length);
    if (!isServableDataAssetRelPath(baseRelPath)) {
      sendDataNotFound(res, method);
      return;
    }
    const baseFilePath = resolveDataFilePath(baseRelPath);
    if (!baseFilePath) {
      next();
      return;
    }
    const stat = fs.statSync(baseFilePath);
    const zstBuf = getCachedZstdBuffer(baseFilePath, false);
    const etag = `W/"${Math.trunc(stat.mtimeMs).toString(16)}-${zstBuf.byteLength.toString(16)}"`;
    const lastModified = stat.mtime.toUTCString();

    res.setHeader("Access-Control-Allow-Origin", "*");
    res.setHeader("Access-Control-Expose-Headers", "X-Raw-Content-Length");
    res.setHeader("Content-Type", "application/zstd");
    res.setHeader("X-Raw-Content-Length", String(stat.size));
    res.setHeader("ETag", etag);
    res.setHeader("Last-Modified", lastModified);

    if (req.headers["if-none-match"] === etag) {
      res.statusCode = 304;
      res.end();
      return;
    }

    res.statusCode = 200;
    res.setHeader("Content-Length", String(zstBuf.byteLength));
    if (method === "HEAD") {
      res.end();
    } else {
      res.end(zstBuf);
    }
    return;
  }

  if (!isServableDataAssetRelPath(relPath)) {
    sendDataNotFound(res, method);
    return;
  }
  const filePath = resolveDataFilePath(relPath);
  if (!filePath) {
    next();
    return;
  }

  const contentType = filePath.endsWith(".json")
    ? "application/json; charset=utf-8"
    : "application/octet-stream";
  const rawByteLength = fs.statSync(filePath).size;

  res.setHeader("Accept-Ranges", "bytes");
  res.setHeader("Access-Control-Allow-Origin", "*");
  res.setHeader("Access-Control-Expose-Headers", "X-Raw-Content-Length");
  res.setHeader("Content-Type", contentType);
  if (!req.headers.range) {
    res.setHeader("X-Raw-Content-Length", String(rawByteLength));
  }

  const isCompressible = /\.(bin|json)$/i.test(filePath) && !req.headers.range;
  if (isCompressible) {
    const acceptEncoding = String(req.headers["accept-encoding"] || "");
    res.setHeader("Vary", "Accept-Encoding");
    if (/\bgzip\b/i.test(acceptEncoding)) {
      const gzBuf = getCachedGzipBuffer(filePath);
      res.statusCode = 200;
      res.setHeader("Content-Encoding", "gzip");
      res.setHeader("Content-Length", String(gzBuf.byteLength));
      if (method === "HEAD") {
        res.end();
      } else {
        res.end(gzBuf);
      }
      return;
    }
  }

  const fileBuf = getCachedFileBuffer(filePath);
  res.statusCode = 200;
  res.setHeader("Content-Length", String(fileBuf.byteLength));
  if (method === "HEAD") {
    res.end();
  } else {
    res.end(fileBuf);
  }
}

function resolveExistingStaticFile(rawUrl: string): string | null {
  let pathname = rawUrl;
  try {
    pathname = decodeURIComponent(rawUrl);
  } catch {
    return null;
  }
  if (!pathname || pathname.includes("\0") || pathname.includes("..")) {
    return null;
  }
  const rel = pathname.replace(/^\/+/, "");
  for (const rootDir of [DIST_DIR, PUBLIC_DIR, __dirname]) {
    const candidate = path.resolve(rootDir, rel);
    if (
      candidate !== rootDir &&
      !candidate.startsWith(rootDir + path.sep)
    ) {
      continue;
    }
    try {
      if (fs.statSync(candidate).isFile()) {
        return candidate;
      }
    } catch {
      // Keep looking in the remaining static roots.
    }
  }
  return null;
}

export function isStaticAssetLikePath(rawUrl: string): boolean {
  const pathname = rawUrl.split("?")[0];
  if (!pathname.startsWith("/")) {
    return false;
  }
  if (
    pathname.startsWith("/@") ||
    pathname.startsWith("/node_modules/") ||
    pathname.startsWith("/src/") ||
    pathname.startsWith("/__")
  ) {
    return false;
  }
  return pathname.startsWith("/assets/") || /\.[a-zA-Z0-9]+$/.test(pathname);
}

/**
 * Vite's preview SPA fallback returns index.html with HTTP 200 for missing
 * hashed assets. A stale shell then treats HTML as WASM/JS and fails with a
 * confusing payload error. Return a real 404 for missing file-like assets so
 * SPA navigation routes fall back to the shell while missing assets stay 404.
 */
export function handleMissingStaticAssetMiddleware(
  req: IncomingMessage,
  res: ServerResponse,
  next: () => void,
): void {
  const method = req.method || "GET";
  if (method !== "GET" && method !== "HEAD") {
    next();
    return;
  }
  const rawUrl = req.url ? req.url.split("?")[0] : "";
  if (!isStaticAssetLikePath(rawUrl)) {
    next();
    return;
  }
  if (rawUrl === "/sw.js" || resolveExistingStaticFile(rawUrl)) {
    next();
    return;
  }
  res.setHeader("Cache-Control", "no-store");
  res.setHeader("Content-Type", "text/plain; charset=utf-8");
  res.statusCode = 404;
  if (method === "HEAD") {
    res.end();
  } else {
    res.end("Not found");
  }
}

function handleSpaFallbackMiddleware(
  req: IncomingMessage,
  _res: ServerResponse,
  next: () => void,
): void {
  const method = req.method || "GET";
  if (method !== "GET" && method !== "HEAD") {
    next();
    return;
  }
  const rawUrl = req.url ? req.url.split("?")[0] : "/";
  if (
    rawUrl === "/" ||
    rawUrl === "/index.html" ||
    rawUrl.startsWith("/data/") ||
    rawUrl.startsWith("/s10/") ||
    rawUrl.startsWith("/fonts/") ||
    rawUrl.startsWith("/src/") ||
    rawUrl.startsWith("/assets/") ||
    rawUrl.startsWith("/@") ||
    rawUrl.startsWith("/node_modules/") ||
    /\.[a-zA-Z0-9]+$/.test(rawUrl)
  ) {
    next();
    return;
  }
  const queryPart = req.url?.includes("?")
    ? req.url.slice(req.url.indexOf("?"))
    : "";
  req.url = `/index.html${queryPart}`;
  next();
}

const DEV_SERVICE_WORKER_STUB = `// Service worker is disabled in Vite dev mode.
self.addEventListener("install", () => {
  self.skipWaiting();
});
self.addEventListener("activate", (event) => {
  event.waitUntil(self.registration.unregister());
});
`;

export function handleServiceWorkerMiddleware(
  devMode: boolean,
): (req: IncomingMessage, res: ServerResponse, next: () => void) => void {
  return (req, res, next) => {
    const method = req.method || "GET";
    if (method !== "GET" && method !== "HEAD") {
      next();
      return;
    }
    const rawUrl = req.url ? req.url.split("?")[0] : "";
    if (rawUrl !== "/sw.js") {
      next();
      return;
    }
    res.setHeader("Cache-Control", "no-store");
    res.setHeader("Content-Type", "application/javascript; charset=utf-8");
    if (devMode) {
      const buf = Buffer.from(DEV_SERVICE_WORKER_STUB, "utf8");
      res.statusCode = 200;
      res.setHeader("Content-Length", String(buf.byteLength));
      if (method === "HEAD") {
        res.end();
      } else {
        res.end(buf);
      }
      return;
    }
    const swPath = path.resolve(DIST_DIR, "sw.js");
    if (!fs.existsSync(swPath) || !fs.statSync(swPath).isFile()) {
      res.statusCode = 404;
      res.end("// Service worker has not been generated yet.");
      return;
    }
    const buf = getCachedFileBuffer(swPath);
    res.statusCode = 200;
    res.setHeader("Service-Worker-Allowed", "/");
    res.setHeader("Content-Length", String(buf.byteLength));
    if (method === "HEAD") {
      res.end();
    } else {
      res.end(buf);
    }
  };
}

function ygoStaticDataPlugin(): Plugin {
  return {
    name: "ygo-static-data-plugin",
    buildStart() {
      if (fs.existsSync(PKG_WASM_PATH)) {
        ensureZstdSidecar(PKG_WASM_PATH);
      }
    },
    writeBundle() {
      if (fs.existsSync(PKG_WASM_PATH)) {
        ensureZstdSidecar(PKG_WASM_PATH);
      }
      precompressDistZstdAssets();
      removeDistJunkFiles(DIST_DIR);
    },
    configureServer(server) {
      server.middlewares.use(handleServiceWorkerMiddleware(true));
      server.middlewares.use(handleStaticWasmMiddleware);
      server.middlewares.use(handleDataMiddleware);
      server.middlewares.use(handleMissingStaticAssetMiddleware);
      server.middlewares.use(handleSpaFallbackMiddleware);
    },
    configurePreviewServer(server) {
      server.middlewares.use(handleServiceWorkerMiddleware(false));
      server.middlewares.use(handleStaticWasmMiddleware);
      server.middlewares.use(handleDataMiddleware);
      server.middlewares.use(handleMissingStaticAssetMiddleware);
      server.middlewares.use(handleSpaFallbackMiddleware);
    },
  };
}

function inlineCriticalHomeCssPlugin(): Plugin {
  return {
    name: "ygo-inline-critical-home-css",
    apply: "build",
    enforce: "post",
    generateBundle(_options, bundle) {
      stripRedundantRawWasmAssets(bundle);
      const htmlAsset = bundle["index.html"];
      if (htmlAsset?.type !== "asset") {
        return;
      }
      let html =
        typeof htmlAsset.source === "string"
          ? htmlAsset.source
          : Buffer.from(htmlAsset.source).toString("utf8");

      const linkRe =
        /<link\s+rel="stylesheet"[^>]*href="(\/assets\/[^"]+\.css)"[^>]*>/gi;
      const inlinedAssetKeys: string[] = [];

      html = html.replace(linkRe, (fullTag, href: string) => {
        const assetKey = href.replace(/^\/+/, "");
        const cssAsset = bundle[assetKey];
        if (cssAsset?.type !== "asset") {
          return fullTag;
        }
        const cssText =
          typeof cssAsset.source === "string"
            ? cssAsset.source
            : Buffer.from(cssAsset.source).toString("utf8");
        inlinedAssetKeys.push(assetKey);
        return `<style data-inlined-home-css="true">${cssText}</style>`;
      });

      htmlAsset.source = html;
      for (const assetKey of inlinedAssetKeys) {
        delete bundle[assetKey];
      }
      this.emitFile({
        type: "asset",
        fileName: "404.html",
        source: html,
      });
    },
  };
}

export default defineConfig({
  appType: "spa",
  base: "/",
  publicDir: "public",
  assetsInclude: ["**/*.zst"],
  plugins: [
    ygoStaticDataPlugin(),
    inlineCriticalHomeCssPlugin(),
    createPwaServiceWorkerPlugin(),
  ],
  server: {
    port: 8080,
    strictPort: false,
  },
  preview: {
    port: 8080,
    strictPort: false,
  },
  build: {
    target: "es2022",
    outDir: "dist",
    emptyOutDir: true,
  },
});
