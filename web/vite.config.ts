import fs from "node:fs";
import path from "node:path";
import type { IncomingMessage, ServerResponse } from "node:http";
import { defineConfig, type Plugin } from "vite";

const CANONICAL_DATA_DIR = path.resolve(__dirname, "public/data");
const fileBufferCache = new Map<string, { mtimeMs: number; buf: Buffer }>();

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

  const fileBuf = getCachedFileBuffer(filePath);
  const totalLength = fileBuf.byteLength;
  const contentType = filePath.endsWith(".json")
    ? "application/json; charset=utf-8"
    : "application/octet-stream";

  res.setHeader("Accept-Ranges", "bytes");
  res.setHeader("Access-Control-Allow-Origin", "*");

  res.statusCode = 200;
  res.setHeader("Content-Type", contentType);
  res.setHeader("Content-Length", String(totalLength));
  res.end(fileBuf);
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
  const queryPart = req.url && req.url.includes("?") ? req.url.slice(req.url.indexOf("?")) : "";
  req.url = `/index.html${queryPart}`;
  next();
}

function ygoStaticDataPlugin(): Plugin {
  return {
    name: "ygo-static-data-plugin",
    configureServer(server) {
      server.middlewares.use(handleDataMiddleware);
      server.middlewares.use(handleSpaFallbackMiddleware);
    },
    configurePreviewServer(server) {
      server.middlewares.use(handleDataMiddleware);
      server.middlewares.use(handleSpaFallbackMiddleware);
    },
  };
}

export default defineConfig({
  appType: "spa",
  base: "/",
  publicDir: "public",
  plugins: [ygoStaticDataPlugin()],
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
