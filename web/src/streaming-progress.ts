export type FetchPriority = "high" | "low" | "auto";

/** Approximate uncompressed byte size of `ygo_psct_wasm_bg.wasm` used when headers omit raw size. */
export const FALLBACK_WASM_RAW_BYTES = 2_450_000;

/** Approximate uncompressed byte size of `cards-index.bin` used when headers omit raw size. */
export const FALLBACK_INDEX_RAW_BYTES = 5_600_000;

export interface StreamProgress {
  loadedBytes: number;
  totalBytes: number;
  ratio: number;
  source: "idb-hit" | "network";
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
 * Streams a `Response` body via `resp.body.getReader()` while reporting accurate
 * uncompressed progress without overshooting 100%.
 */
export async function readResponseBytesWithProgress(
  resp: Response,
  fallbackRawBytes: number,
  onProgress?: (progress: StreamProgress) => void,
): Promise<ArrayBuffer> {
  const { totalBytes, isEstimated } = resolveExpectedStreamTotalBytes(
    resp.headers,
    fallbackRawBytes,
  );

  if (!resp.body || typeof resp.body.getReader !== "function") {
    const buf = await resp.arrayBuffer();
    onProgress?.({
      loadedBytes: buf.byteLength,
      totalBytes: Math.max(buf.byteLength, 1),
      ratio: 1,
      source: "network",
      isEstimated: false,
    });
    return buf;
  }

  const reader = resp.body.getReader();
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
        const effectiveTotal = Math.max(totalBytes, loadedBytes);
        onProgress?.({
          loadedBytes,
          totalBytes: effectiveTotal,
          ratio: computeStreamRatio(loadedBytes, effectiveTotal, false),
          source: "network",
          isEstimated,
        });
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

  onProgress?.({
    loadedBytes,
    totalBytes: Math.max(loadedBytes, 1),
    ratio: 1,
    source: "network",
    isEstimated: false,
  });

  return out.buffer;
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
): ReadableStream<Uint8Array> {
  const reader = body.getReader();
  let loadedBytes = 0;
  return new ReadableStream<Uint8Array>({
    async pull(controller) {
      try {
        for (;;) {
          const { done, value } = await reader.read();
          if (done) {
            onProgress?.({
              loadedBytes,
              totalBytes: Math.max(loadedBytes, 1),
              ratio: 1,
              source: "network",
              isEstimated: false,
            });
            controller.close();
            return;
          }
          if (value && value.byteLength > 0) {
            loadedBytes += value.byteLength;
            const effectiveTotal = Math.max(expectedTotalBytes, loadedBytes);
            onProgress?.({
              loadedBytes,
              totalBytes: effectiveTotal,
              ratio: computeStreamRatio(loadedBytes, effectiveTotal, false),
              source: "network",
              isEstimated,
            });
            controller.enqueue(value);
            return;
          }
        }
      } catch (err) {
        controller.error(err);
      }
    },
    cancel(reason) {
      return reader.cancel(reason);
    },
  });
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
export async function compileWasmWithFallback(
  fetchWasm: () => Promise<Response>,
  onProgress?: (progress: StreamProgress) => void,
  wasmApi: WasmCompilerApi = WebAssembly,
): Promise<WebAssembly.Module> {
  const resp = await fetchWasm();
  if (!resp.ok) {
    throw new Error(`Failed to fetch WASM analyzer (HTTP ${resp.status})`);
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
