import { Decompress, decompress } from "fzstd";

export type FetchPriority = "high" | "low" | "auto";

/** Approximate uncompressed byte size of `ygo_psct_wasm_bg.wasm` used when headers omit raw size. */
export const FALLBACK_WASM_RAW_BYTES = 4_760_000;

/** Approximate uncompressed byte size of `cards-index.bin` used when headers omit raw size. */
export const FALLBACK_INDEX_RAW_BYTES = 5_600_000;

const ZSTD_MAGIC = [0x28, 0xb5, 0x2f, 0xfd] as const;
const MAX_ZSTD_FRAME_HEADER_BYTES = 18;

export type StreamProgressSource = "idb-hit" | "cache-hit" | "network";

export interface StreamProgress {
  loadedBytes: number;
  totalBytes: number;
  ratio: number;
  source: StreamProgressSource;
  isEstimated: boolean;
}

export interface ExpectedStreamTotal {
  totalBytes: number;
  isEstimated: boolean;
}

export interface StreamProgressSlice {
  loadedBytes: number;
  totalBytes: number;
  done: boolean;
}

export interface FetchRequestInitWithPriority extends RequestInit {
  priority?: FetchPriority;
}

export function fetchInitWithPriority(
  init: RequestInit = {},
  priority?: FetchPriority,
): FetchRequestInitWithPriority {
  if (!priority) {
    return init;
  }
  return { ...init, priority };
}

function parsePositiveHeaderInt(raw: string | null): number | null {
  if (!raw) {
    return null;
  }
  const parsed = Number.parseInt(raw.trim(), 10);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : null;
}

/**
 * Resolves the expected uncompressed byte length for a `ReadableStream` response body.
 *
 * Prefers `X-Raw-Content-Length` (exact uncompressed length even when `Content-Encoding: br`
 * or `gzip` is active). When absent on static hosts, falls back safely using `Content-Encoding`
 * expansion ratios or `fallbackRawBytes` so chunk counting never overshoots 100%.
 */
export function resolveExpectedStreamTotalBytes(
  headers: Pick<Headers, "get">,
  fallbackRawBytes: number,
): ExpectedStreamTotal {
  const rawHeader = parsePositiveHeaderInt(headers.get("X-Raw-Content-Length"));
  if (rawHeader !== null) {
    return { totalBytes: rawHeader, isEstimated: false };
  }

  const contentLength = parsePositiveHeaderInt(headers.get("Content-Length"));
  const encoding = (headers.get("Content-Encoding") ?? "").toLowerCase();

  if (contentLength !== null) {
    if (/\bbr\b/.test(encoding)) {
      return {
        totalBytes: Math.max(Math.round(contentLength * 3.6), contentLength),
        isEstimated: true,
      };
    }
    if (/\b(gzip|deflate)\b/.test(encoding)) {
      return {
        totalBytes: Math.max(Math.round(contentLength * 3.0), contentLength),
        isEstimated: true,
      };
    }
    if (fallbackRawBytes > 0 && contentLength < fallbackRawBytes * 0.7) {
      // Static hosts/CDNs sometimes strip or hide Content-Encoding while still serving
      // compressed Content-Length; fall back to the known uncompressed size estimate.
      return {
        totalBytes: fallbackRawBytes,
        isEstimated: true,
      };
    }
    return { totalBytes: contentLength, isEstimated: false };
  }

  return {
    totalBytes: Math.max(1, fallbackRawBytes),
    isEstimated: true,
  };
}

/**
 * Computes a monotonically bounded 0..1 progress ratio for a single stream.
 * Caps at `0.99` until `done` is true so heuristic totals never overshoot 100%.
 */
export function computeStreamRatio(
  loadedBytes: number,
  totalBytes: number,
  done: boolean,
): number {
  if (done) {
    return 1;
  }
  if (loadedBytes <= 0 || totalBytes <= 0) {
    return 0;
  }
  return Math.min(0.99, loadedBytes / totalBytes);
}

/**
 * Computes combined 0..100 integer progress across concurrent WASM + index downloads.
 */
export function computeCombinedBootProgress(
  wasm: StreamProgressSlice,
  index: StreamProgressSlice,
): number {
  if (wasm.done && index.done) {
    return 100;
  }
  const wasmTotal = Math.max(1, wasm.totalBytes);
  const indexTotal = Math.max(1, index.totalBytes);
  const wasmLoaded = wasm.done
    ? wasmTotal
    : Math.min(wasmTotal * 0.99, Math.max(0, wasm.loadedBytes));
  const indexLoaded = index.done
    ? indexTotal
    : Math.min(indexTotal * 0.99, Math.max(0, index.loadedBytes));
  const combinedRatio = (wasmLoaded + indexLoaded) / (wasmTotal + indexTotal);
  return Math.max(0, Math.min(99, Math.round(combinedRatio * 100)));
}

/**
 * Streams a `Response` body via `resp.body.getReader()` while transparently
 * decompressing Zstandard payloads (`0x28 0xB5 0x2F 0xFD`) and reporting
 * accurate uncompressed progress without overshooting 100%.
 */
export async function readResponseBytesWithProgress(
  resp: Response,
  fallbackRawBytes: number,
  onProgress?: (progress: StreamProgress) => void,
  source: StreamProgressSource = "network",
): Promise<ArrayBuffer> {
  const { totalBytes, isEstimated } = resolveExpectedStreamTotalBytes(
    resp.headers,
    fallbackRawBytes,
  );

  if (!resp.body || typeof resp.body.getReader !== "function") {
    const buf = maybeDecompressZstd(await resp.arrayBuffer());
    onProgress?.({
      loadedBytes: buf.byteLength,
      totalBytes: Math.max(buf.byteLength, 1),
      ratio: 1,
      source,
      isEstimated: false,
    });
    return buf;
  }

  const decodedStream = createZstdAwareProgressStream(
    resp.body,
    totalBytes,
    isEstimated,
    onProgress,
    source,
  );
  const reader = decodedStream.getReader();
  const chunks: Uint8Array[] = [];
  let loadedBytes = 0;

  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) {
        break;
      }
      if (value && value.byteLength > 0) {
        chunks.push(value);
        loadedBytes += value.byteLength;
      }
    }
  } finally {
    reader.releaseLock();
  }

  const out = new Uint8Array(loadedBytes);
  let offset = 0;
  for (const chunk of chunks) {
    out.set(chunk, offset);
    offset += chunk.byteLength;
  }

  return out.buffer;
}

function concatChunks(chunks: Uint8Array[], totalLength: number): Uint8Array {
  if (chunks.length === 1) {
    return chunks[0];
  }
  const merged = new Uint8Array(totalLength);
  let offset = 0;
  for (const chunk of chunks) {
    merged.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return merged;
}

function matchesZstdMagicPrefix(chunks: Uint8Array[]): boolean {
  let checked = 0;
  for (const chunk of chunks) {
    for (let i = 0; i < chunk.byteLength && checked < 4; i += 1) {
      if (chunk[i] !== ZSTD_MAGIC[checked]) {
        return false;
      }
      checked += 1;
    }
    if (checked >= 4) {
      return true;
    }
  }
  return true;
}

export function hasValidZstdMagicHeader(
  bytes: Uint8Array | ArrayBuffer,
): boolean {
  const view = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
  return (
    view.byteLength >= 4 &&
    view[0] === ZSTD_MAGIC[0] &&
    view[1] === ZSTD_MAGIC[1] &&
    view[2] === ZSTD_MAGIC[2] &&
    view[3] === ZSTD_MAGIC[3]
  );
}

/**
 * Reads the uncompressed frame content size from a Zstandard frame header
 * (RFC 8878 §3.1.1.1), returning `null` if not encoded or incomplete.
 */
export function parseZstdFrameContentSize(bytes: Uint8Array): number | null {
  if (!hasValidZstdMagicHeader(bytes) || bytes.byteLength < 5) {
    return null;
  }
  const fhd = bytes[4];
  if ((fhd & 0x08) !== 0) {
    return null;
  }
  const fcf = (fhd >> 6) & 0x03;
  const singleSegment = (fhd >> 5) & 0x01;
  const dictFlag = fhd & 0x03;
  const dictBytes = dictFlag === 3 ? 4 : dictFlag;
  const fcsBytes = fcf === 0 ? singleSegment : 1 << fcf;
  if (fcsBytes === 0) {
    return null;
  }
  const offset = 5 + (singleSegment ? 0 : 1) + dictBytes;
  if (bytes.byteLength < offset + fcsBytes) {
    return null;
  }
  if (fcsBytes === 1) {
    const val = bytes[offset];
    return val > 0 ? val : null;
  }
  if (fcsBytes === 2) {
    return (bytes[offset] | (bytes[offset + 1] << 8)) + 256;
  }
  if (fcsBytes === 4) {
    const val =
      (bytes[offset] |
        (bytes[offset + 1] << 8) |
        (bytes[offset + 2] << 16) |
        (bytes[offset + 3] << 24)) >>>
      0;
    return val > 0 ? val : null;
  }
  const lo =
    (bytes[offset] |
      (bytes[offset + 1] << 8) |
      (bytes[offset + 2] << 16) |
      (bytes[offset + 3] << 24)) >>>
    0;
  const hi =
    (bytes[offset + 4] |
      (bytes[offset + 5] << 8) |
      (bytes[offset + 6] << 16) |
      (bytes[offset + 7] << 24)) >>>
    0;
  const total = lo + hi * 4_294_967_296;
  return Number.isSafeInteger(total) && total > 0 ? total : null;
}

/**
 * Transparently decompresses a Zstandard-encoded `ArrayBuffer` via `fzstd`,
 * returning non-Zstd buffers untouched.
 */
export function maybeDecompressZstd(bytes: ArrayBuffer): ArrayBuffer {
  if (!hasValidZstdMagicHeader(bytes)) {
    return bytes;
  }
  const out = decompress(new Uint8Array(bytes));
  return out.byteOffset === 0 && out.byteLength === out.buffer.byteLength
    ? (out.buffer as ArrayBuffer)
    : out.slice().buffer;
}

/**
 * Wraps a `ReadableStream<Uint8Array>` with monotonic byte progress reporting
 * and transparent streaming Zstandard decompression when the stream begins
 * with Zstd magic bytes (`0x28 0xB5 0x2F 0xFD`). Skips 0-byte chunks inside
 * `pull()` so downstream consumers like `WebAssembly.compileStreaming` never stall.
 */
export function createZstdAwareProgressStream(
  body: ReadableStream<Uint8Array>,
  expectedTotalBytes: number,
  isEstimated: boolean,
  onProgress?: (progress: StreamProgress) => void,
  source: StreamProgressSource = "network",
): ReadableStream<Uint8Array> {
  const reader = body.getReader();
  let mode: "detecting" | "zstd" | "passthrough" = "detecting";
  const headerChunks: Uint8Array[] = [];
  let headerLen = 0;
  let decompressor: Decompress | null = null;
  const pendingOut: Uint8Array[] = [];
  let pendingHead = 0;
  let upstreamDone = false;
  let loadedBytes = 0;
  let totalBytes = expectedTotalBytes;
  let estimated = isEstimated;

  const enqueueChunk = (chunk: Uint8Array): void => {
    if (chunk.byteLength > 0) {
      pendingOut.push(chunk);
    }
  };

  const drainOne = (
    controller: ReadableStreamDefaultController<Uint8Array>,
  ): boolean => {
    if (pendingHead >= pendingOut.length) {
      return false;
    }
    const chunk = pendingOut[pendingHead];
    pendingHead += 1;
    if (pendingHead === pendingOut.length) {
      pendingOut.length = 0;
      pendingHead = 0;
    }
    loadedBytes += chunk.byteLength;
    const effectiveTotal = Math.max(totalBytes, loadedBytes);
    onProgress?.({
      loadedBytes,
      totalBytes: effectiveTotal,
      ratio: computeStreamRatio(loadedBytes, effectiveTotal, false),
      source,
      isEstimated: estimated,
    });
    controller.enqueue(chunk);
    return true;
  };

  return new ReadableStream<Uint8Array>({
    async pull(controller) {
      try {
        if (drainOne(controller)) {
          return;
        }
        while (!upstreamDone) {
          const { done, value } = await reader.read();
          if (done) {
            upstreamDone = true;
            if (mode === "detecting") {
              if (headerLen > 0) {
                const buf = concatChunks(headerChunks, headerLen);
                headerChunks.length = 0;
                headerLen = 0;
                if (hasValidZstdMagicHeader(buf)) {
                  const fcs = parseZstdFrameContentSize(buf);
                  if (fcs !== null && fcs > 0) {
                    totalBytes = fcs;
                    estimated = false;
                  }
                  mode = "zstd";
                  decompressor = new Decompress((outChunk) =>
                    enqueueChunk(outChunk),
                  );
                  decompressor.push(buf, true);
                } else {
                  mode = "passthrough";
                  enqueueChunk(buf);
                }
              } else {
                mode = "passthrough";
              }
            } else if (mode === "zstd" && decompressor) {
              decompressor.push(new Uint8Array(0), true);
            }
            if (drainOne(controller)) {
              return;
            }
            break;
          }
          if (!value || value.byteLength === 0) {
            continue;
          }
          if (mode === "detecting") {
            headerChunks.push(value);
            headerLen += value.byteLength;
            if (!matchesZstdMagicPrefix(headerChunks)) {
              mode = "passthrough";
              for (const hc of headerChunks) {
                enqueueChunk(hc);
              }
              headerChunks.length = 0;
              headerLen = 0;
              if (drainOne(controller)) {
                return;
              }
            } else if (headerLen >= MAX_ZSTD_FRAME_HEADER_BYTES) {
              const buf = concatChunks(headerChunks, headerLen);
              headerChunks.length = 0;
              headerLen = 0;
              const fcs = parseZstdFrameContentSize(buf);
              if (fcs !== null && fcs > 0) {
                totalBytes = fcs;
                estimated = false;
              }
              mode = "zstd";
              decompressor = new Decompress((outChunk) =>
                enqueueChunk(outChunk),
              );
              decompressor.push(buf, false);
              if (drainOne(controller)) {
                return;
              }
            }
          } else if (mode === "zstd" && decompressor) {
            decompressor.push(value, false);
            if (drainOne(controller)) {
              return;
            }
          } else {
            enqueueChunk(value);
            if (drainOne(controller)) {
              return;
            }
          }
        }
        onProgress?.({
          loadedBytes,
          totalBytes: Math.max(loadedBytes, 1),
          ratio: 1,
          source,
          isEstimated: false,
        });
        controller.close();
      } catch (err) {
        controller.error(err);
      }
    },
    cancel(reason) {
      return reader.cancel(reason);
    },
  });
}

/**
 * Wraps a `ReadableStream<Uint8Array>` with monotonic byte progress reporting.
 * Loops inside `pull()` over any 0-byte chunks so downstream consumers such as
 * `WebAssembly.compileStreaming` never stall waiting for an enqueued chunk.
 */
export function createProgressReadableStream(
  body: ReadableStream<Uint8Array>,
  expectedTotalBytes: number,
  isEstimated: boolean,
  onProgress?: (progress: StreamProgress) => void,
  source: StreamProgressSource = "network",
): ReadableStream<Uint8Array> {
  return createZstdAwareProgressStream(
    body,
    expectedTotalBytes,
    isEstimated,
    onProgress,
    source,
  );
}

export function hasValidWasmMagicHeader(bytes: ArrayBuffer): boolean {
  if (bytes.byteLength < 8) {
    return false;
  }
  const view = new Uint8Array(bytes, 0, 4);
  return (
    view[0] === 0x00 &&
    view[1] === 0x61 &&
    view[2] === 0x73 &&
    view[3] === 0x6d
  );
}

export interface WasmCompilerApi {
  compileStreaming?: (
    source: Response | PromiseLike<Response>,
  ) => Promise<WebAssembly.Module>;
  compile: (bytes: BufferSource) => Promise<WebAssembly.Module>;
}

/**
 * Compiles a fetched WASM binary using `WebAssembly.compileStreaming` when available,
 * and falls back cleanly to `readResponseBytesWithProgress` + `WebAssembly.compile`
 * if streaming compilation is unsupported or rejects for any MIME/stream reason.
 */
function isHtmlPayloadResponse(response: Response): boolean {
  const contentType = (response.headers.get("content-type") || "").toLowerCase();
  return (
    contentType.startsWith("text/html") ||
    contentType.startsWith("application/xhtml+xml")
  );
}

export async function compileWasmWithFallback(
  fetchWasm: () => Promise<Response>,
  onProgress?: (progress: StreamProgress) => void,
  wasmApi: WasmCompilerApi = WebAssembly,
): Promise<WebAssembly.Module> {
  const resp = await fetchWasm();
  if (!resp.ok) {
    throw new Error(`Failed to fetch WASM analyzer (HTTP ${resp.status})`);
  }
  if (isHtmlPayloadResponse(resp)) {
    throw new Error("Received invalid WASM binary payload");
  }

  const { totalBytes, isEstimated } = resolveExpectedStreamTotalBytes(
    resp.headers,
    FALLBACK_WASM_RAW_BYTES,
  );

  if (
    typeof wasmApi.compileStreaming === "function" &&
    resp.body &&
    typeof resp.body.getReader === "function"
  ) {
    const progressStream = createProgressReadableStream(
      resp.body,
      totalBytes,
      isEstimated,
      onProgress,
    );
    const streamingResponse = new Response(progressStream, {
      status: 200,
      headers: { "Content-Type": "application/wasm" },
    });
    try {
      return await wasmApi.compileStreaming(streamingResponse);
    } catch (streamingErr) {
      console.warn(
        "[YGOCardCompiler] WebAssembly.compileStreaming failed; falling back to ArrayBuffer compilation:",
        streamingErr,
      );
      const fallbackResp = await fetchWasm();
      if (!fallbackResp.ok) {
        throw new Error(
          `Failed to fetch WASM analyzer (HTTP ${fallbackResp.status})`,
        );
      }
      if (isHtmlPayloadResponse(fallbackResp)) {
        throw new Error("Received invalid WASM binary payload");
      }
      const fallbackBytes = await readResponseBytesWithProgress(
        fallbackResp,
        FALLBACK_WASM_RAW_BYTES,
        onProgress,
      );
      if (!hasValidWasmMagicHeader(fallbackBytes)) {
        throw new Error("Received invalid WASM binary payload");
      }
      return await wasmApi.compile(fallbackBytes);
    }
  }

  const wasmBytes = await readResponseBytesWithProgress(
    resp,
    FALLBACK_WASM_RAW_BYTES,
    onProgress,
  );
  if (!hasValidWasmMagicHeader(wasmBytes)) {
    throw new Error("Received invalid WASM binary payload");
  }
  return await wasmApi.compile(wasmBytes);
}
