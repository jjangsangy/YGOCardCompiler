import fs from "node:fs";
import type { IncomingMessage, ServerResponse } from "node:http";
import path from "node:path";
import zlib from "node:zlib";
import { defineConfig, type Plugin } from "vite";

const CANONICAL_DATA_DIR = path.resolve(__dirname, "public/data");
const PKG_WASM_PATH = path.resolve(__dirname, "src/pkg/ygo_psct_wasm_bg.wasm");
const DIST_DIR = path.resolve(__dirname, "dist");
const fileBufferCache = new Map<string, { mtimeMs: number; buf: Buffer }>();
const brotliBufferCache = new Map<string, { mtimeMs: number; buf: Buffer }>();
const gzipBufferCache = new Map<string, { mtimeMs: number; buf: Buffer }>();

function compressBrotliQuality11(raw: Buffer): Buffer {
  return zlib.brotliCompressSync(raw, {
    params: {
      [zlib.constants.BROTLI_PARAM_QUALITY]: 11,
      [zlib.constants.BROTLI_PARAM_SIZE_HINT]: raw.byteLength,
    },
  });
}

function getCachedBrotliBuffer(
  filePath: string,
  persistSidecar = false,
): Buffer {
  const stat = fs.statSync(filePath);
  const cached = brotliBufferCache.get(filePath);
  if (cached && cached.mtimeMs === stat.mtimeMs) {
    return cached.buf;
  }
  const candidateBrPaths: Array<{ brPath: string; siblingRawPath?: string }> = [
    { brPath: `${filePath}.br` },
  ];
  if (filePath.startsWith(CANONICAL_DATA_DIR + path.sep)) {
    const rel = path.relative(CANONICAL_DATA_DIR, filePath);
    const distRawPath = path.resolve(DIST_DIR, "data", rel);
    candidateBrPaths.push({
      brPath: `${distRawPath}.br`,
      siblingRawPath: distRawPath,
    });
  }
  for (const { brPath, siblingRawPath } of candidateBrPaths) {
    if (fs.existsSync(brPath)) {
      const brStat = fs.statSync(brPath);
      if (brStat.mtimeMs >= stat.mtimeMs && brStat.size > 0) {
        if (siblingRawPath) {
          if (!fs.existsSync(siblingRawPath)) {
            continue;
          }
          const siblingStat = fs.statSync(siblingRawPath);
          if (brStat.mtimeMs < siblingStat.mtimeMs) {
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
        const brBuf = fs.readFileSync(brPath);
        brotliBufferCache.set(filePath, { mtimeMs: stat.mtimeMs, buf: brBuf });
        return brBuf;
      }
    }
  }
  const raw = getCachedFileBuffer(filePath);
  const brBuf = compressBrotliQuality11(raw);
  if (persistSidecar) {
    fs.writeFileSync(`${filePath}.br`, brBuf);
  }
  brotliBufferCache.set(filePath, { mtimeMs: stat.mtimeMs, buf: brBuf });
  return brBuf;
}

function ensureBrotliSidecar(filePath: string): Buffer {
  return getCachedBrotliBuffer(filePath, true);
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

function resolveWasmFilePath(rawUrl: string): string | null {
  if (!rawUrl.endsWith(".wasm") || rawUrl.includes("..")) {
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

function handleBrotliWasmMiddleware(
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
  if (!rawUrl.endsWith(".wasm")) {
    next();
    return;
  }
  const wasmPath = resolveWasmFilePath(rawUrl);
  if (!wasmPath) {
    next();
    return;
  }

  const acceptEncoding = String(req.headers["accept-encoding"] || "");
  const supportsBrotli = /\bbr\b/i.test(acceptEncoding);
  const rawByteLength = fs.statSync(wasmPath).size;

  res.setHeader("Content-Type", "application/wasm");
  res.setHeader("Vary", "Accept-Encoding");
  res.setHeader("Access-Control-Allow-Origin", "*");
  res.setHeader("Access-Control-Expose-Headers", "X-Raw-Content-Length");
  res.setHeader("X-Raw-Content-Length", String(rawByteLength));

  if (supportsBrotli) {
    const brBuf = ensureBrotliSidecar(wasmPath);
    res.statusCode = 200;
    res.setHeader("Content-Encoding", "br");
    res.setHeader("Content-Length", String(brBuf.byteLength));
    if (method === "HEAD") {
      res.end();
    } else {
      res.end(brBuf);
    }
    return;
  }

  const rawBuf = getCachedFileBuffer(wasmPath);
  res.statusCode = 200;
  res.setHeader("Content-Length", String(rawBuf.byteLength));
  if (method === "HEAD") {
    res.end();
  } else {
    res.end(rawBuf);
  }
}

function precompressDirectoryBrotli(dirPath: string): void {
  if (!fs.existsSync(dirPath)) {
    return;
  }
  for (const entry of fs.readdirSync(dirPath, { withFileTypes: true })) {
    const fullPath = path.join(dirPath, entry.name);
    if (entry.isDirectory()) {
      precompressDirectoryBrotli(fullPath);
    } else if (
      entry.isFile() &&
      /\.(wasm|js|css|bin|json)$/i.test(entry.name) &&
      !entry.name.endsWith(".br")
    ) {
      ensureBrotliSidecar(fullPath);
    }
  }
}

function resolveDataFilePath(relPath: string): string | null {
  if (!relPath || relPath.includes("..")) {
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
    if (/\bbr\b/i.test(acceptEncoding)) {
      const brBuf = getCachedBrotliBuffer(filePath, false);
      res.statusCode = 200;
      res.setHeader("Content-Encoding", "br");
      res.setHeader("Content-Length", String(brBuf.byteLength));
      if (method === "HEAD") {
        res.end();
      } else {
        res.end(brBuf);
      }
      return;
    }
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

function ygoStaticDataPlugin(): Plugin {
  return {
    name: "ygo-static-data-plugin",
    buildStart() {
      if (fs.existsSync(PKG_WASM_PATH)) {
        ensureBrotliSidecar(PKG_WASM_PATH);
      }
    },
    writeBundle() {
      if (fs.existsSync(PKG_WASM_PATH)) {
        ensureBrotliSidecar(PKG_WASM_PATH);
      }
      precompressDirectoryBrotli(DIST_DIR);
    },
    configureServer(server) {
      server.middlewares.use(handleBrotliWasmMiddleware);
      server.middlewares.use(handleDataMiddleware);
      server.middlewares.use(handleSpaFallbackMiddleware);
    },
    configurePreviewServer(server) {
      server.middlewares.use(handleBrotliWasmMiddleware);
      server.middlewares.use(handleDataMiddleware);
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
  plugins: [ygoStaticDataPlugin(), inlineCriticalHomeCssPlugin()],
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
