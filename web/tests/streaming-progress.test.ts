import assert from "node:assert/strict";
import { describe, it } from "node:test";
import zlib from "node:zlib";
import {
  compileWasmWithFallback,
  computeCombinedBootProgress,
  computeStreamRatio,
  createProgressReadableStream,
  createZstdAwareProgressStream,
  FALLBACK_INDEX_RAW_BYTES,
  FALLBACK_WASM_RAW_BYTES,
  hasValidWasmMagicHeader,
  hasValidZstdMagicHeader,
  maybeDecompressZstd,
  parseZstdFrameContentSize,
  readResponseBytesWithProgress,
  resolveExpectedStreamTotalBytes,
  type StreamProgress,
} from "../src/streaming-progress.ts";
import { shouldBypassStaticWasmMiddleware } from "../vite.config.ts";

describe("resolveExpectedStreamTotalBytes", () => {
  it("prefers exact X-Raw-Content-Length even when Content-Encoding: br compresses Content-Length", () => {
    const headers = new Headers({
      "Content-Encoding": "br",
      "Content-Length": "668344",
      "X-Raw-Content-Length": "2448567",
    });
    const res = resolveExpectedStreamTotalBytes(
      headers,
      FALLBACK_WASM_RAW_BYTES,
    );
    assert.equal(res.totalBytes, 2448567);
    assert.equal(res.isEstimated, false);
  });

  it("estimates raw size from Brotli Content-Length when X-Raw-Content-Length is absent", () => {
    const headers = new Headers({
      "Content-Encoding": "br",
      "Content-Length": "1500000",
    });
    const res = resolveExpectedStreamTotalBytes(
      headers,
      FALLBACK_INDEX_RAW_BYTES,
    );
    assert.equal(res.totalBytes, Math.round(1500000 * 3.6));
    assert.equal(res.isEstimated, true);
  });

  it("estimates raw size from Gzip Content-Length when X-Raw-Content-Length is absent", () => {
    const headers = new Headers({
      "Content-Encoding": "gzip",
      "Content-Length": "1800000",
    });
    const res = resolveExpectedStreamTotalBytes(
      headers,
      FALLBACK_INDEX_RAW_BYTES,
    );
    assert.equal(res.totalBytes, Math.round(1800000 * 3.0));
    assert.equal(res.isEstimated, true);
  });

  it("falls back to known uncompressed size when Content-Encoding is hidden and Content-Length is small", () => {
    const headers = new Headers({
      "Content-Length": "1450000",
    });
    const res = resolveExpectedStreamTotalBytes(
      headers,
      FALLBACK_INDEX_RAW_BYTES,
    );
    assert.equal(res.totalBytes, FALLBACK_INDEX_RAW_BYTES);
    assert.equal(res.isEstimated, true);
  });

  it("uses exact Content-Length when uncompressed and close to expected raw size", () => {
    const headers = new Headers({
      "Content-Length": "5562553",
    });
    const res = resolveExpectedStreamTotalBytes(
      headers,
      FALLBACK_INDEX_RAW_BYTES,
    );
    assert.equal(res.totalBytes, 5562553);
    assert.equal(res.isEstimated, false);
  });

  it("uses fallbackRawBytes when no size headers are present", () => {
    const res = resolveExpectedStreamTotalBytes(
      new Headers(),
      FALLBACK_WASM_RAW_BYTES,
    );
    assert.equal(res.totalBytes, FALLBACK_WASM_RAW_BYTES);
    assert.equal(res.isEstimated, true);
  });
});

describe("computeStreamRatio and computeCombinedBootProgress", () => {
  it("never overshoots 0.99 before done even when loadedBytes exceeds estimated total", () => {
    assert.equal(computeStreamRatio(0, 1000, false), 0);
    assert.equal(computeStreamRatio(500, 1000, false), 0.5);
    assert.equal(computeStreamRatio(1200, 1000, false), 0.99);
    assert.equal(computeStreamRatio(1200, 1000, true), 1);
  });

  it("computes combined 0..100 progress across concurrent WASM and index streams", () => {
    assert.equal(
      computeCombinedBootProgress(
        { loadedBytes: 0, totalBytes: 2_000_000, done: false },
        { loadedBytes: 0, totalBytes: 6_000_000, done: false },
      ),
      0,
    );

    // Index already satisfied from IDB while WASM is halfway done
    const idbHitMidWasm = computeCombinedBootProgress(
      { loadedBytes: 1_000_000, totalBytes: 2_000_000, done: false },
      { loadedBytes: 6_000_000, totalBytes: 6_000_000, done: true },
    );
    assert.equal(idbHitMidWasm, 88);

    // Even if loadedBytes exceeds heuristic totals, combined stays <= 99 until both are done
    assert.equal(
      computeCombinedBootProgress(
        { loadedBytes: 3_000_000, totalBytes: 2_000_000, done: false },
        { loadedBytes: 6_000_000, totalBytes: 6_000_000, done: true },
      ),
      99,
    );

    assert.equal(
      computeCombinedBootProgress(
        { loadedBytes: 2_000_000, totalBytes: 2_000_000, done: true },
        { loadedBytes: 6_000_000, totalBytes: 6_000_000, done: true },
      ),
      100,
    );
  });
});

describe("readResponseBytesWithProgress", () => {
  it("streams chunks with X-Raw-Content-Length, reports monotonic progress, and reconstructs exact bytes", async () => {
    const chunkA = new Uint8Array([1, 2, 3, 4]);
    const chunkB = new Uint8Array([5, 6, 7, 8, 9, 10]);
    const stream = new ReadableStream<Uint8Array>({
      start(controller) {
        controller.enqueue(chunkA);
        controller.enqueue(chunkB);
        controller.close();
      },
    });
    const resp = new Response(stream, {
      status: 200,
      headers: {
        "Content-Encoding": "br",
        "Content-Length": "4",
        "X-Raw-Content-Length": "10",
      },
    });

    const events: StreamProgress[] = [];
    const buf = await readResponseBytesWithProgress(resp, 100, (p) =>
      events.push(p),
    );
    const out = new Uint8Array(buf);
    assert.deepEqual(Array.from(out), [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);

    assert.equal(events.length, 3);
    assert.equal(events[0].loadedBytes, 4);
    assert.equal(events[0].totalBytes, 10);
    assert.equal(events[0].ratio, 0.4);
    assert.equal(events[0].isEstimated, false);

    assert.equal(events[1].loadedBytes, 10);
    assert.equal(events[1].ratio, 0.99);

    assert.equal(events[2].loadedBytes, 10);
    assert.equal(events[2].ratio, 1);
  });

  it("streams cached SW zstd responses with cache-hit source labels, exact totals, and monotonic progress", async () => {
    const raw = new Uint8Array(120_000);
    for (let i = 0; i < raw.length; i += 1) {
      raw[i] = (i * 17) & 0xff;
    }
    const zstBuf = zlib.zstdCompressSync(raw, {
      params: {
        [zlib.constants.ZSTD_c_compressionLevel]: 19,
        [zlib.constants.ZSTD_c_windowLog]: 23,
      },
    });
    const cachedResponse = new Response(new Uint8Array(zstBuf), {
      status: 200,
      headers: {
        "Content-Type": "application/zstd",
        "Content-Length": String(zstBuf.byteLength),
        "X-Raw-Content-Length": String(raw.byteLength),
        "X-Ygo-Data-Source": "cache",
      },
    });

    const events: StreamProgress[] = [];
    const buf = await readResponseBytesWithProgress(
      cachedResponse,
      FALLBACK_INDEX_RAW_BYTES,
      (progress) => events.push(progress),
      "cache-hit",
    );
    const out = new Uint8Array(buf);
    assert.equal(out.byteLength, raw.byteLength);
    assert.equal(Buffer.compare(Buffer.from(out), Buffer.from(raw)), 0);
    assert.ok(events.length >= 2);
    assert.equal(
      events.every((event) => event.source === "cache-hit"),
      true,
    );
    assert.equal(events[0].totalBytes, raw.byteLength);
    assert.equal(events[0].isEstimated, false);
    assert.equal(events.at(-1)?.ratio, 1);
    assert.equal(events.at(-1)?.loadedBytes, raw.byteLength);
    for (let i = 1; i < events.length; i += 1) {
      assert.ok(events[i].loadedBytes >= events[i - 1].loadedBytes);
      assert.ok(events[i].ratio >= events[i - 1].ratio);
    }
  });

  it("caps progress cleanly when heuristic underestimates uncompressed stream size", async () => {
    const chunkA = new Uint8Array(100);
    const chunkB = new Uint8Array(100);
    const stream = new ReadableStream<Uint8Array>({
      start(controller) {
        controller.enqueue(chunkA);
        controller.enqueue(chunkB);
        controller.close();
      },
    });
    const resp = new Response(stream, {
      status: 200,
      headers: {
        "Content-Encoding": "br",
        "Content-Length": "20", // Heuristic estimates 72 bytes, actual is 200 bytes
      },
    });

    const events: StreamProgress[] = [];
    const buf = await readResponseBytesWithProgress(resp, 50, (p) =>
      events.push(p),
    );
    assert.equal(buf.byteLength, 200);
    for (const ev of events.slice(0, -1)) {
      assert.ok(ev.ratio <= 0.99, `expected ratio <= 0.99, got ${ev.ratio}`);
    }
    assert.equal(events.at(-1)?.ratio, 1);
  });
});

describe("createProgressReadableStream", () => {
  it("skips 0-byte chunks inside pull() without stalling and emits exact bytes", async () => {
    const upstream = new ReadableStream<Uint8Array>({
      start(controller) {
        controller.enqueue(new Uint8Array(0));
        controller.enqueue(new Uint8Array([0x00, 0x61]));
        controller.enqueue(new Uint8Array(0));
        controller.enqueue(new Uint8Array(0));
        controller.enqueue(new Uint8Array([0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]));
        controller.enqueue(new Uint8Array(0));
        controller.close();
      },
    });

    const events: StreamProgress[] = [];
    const wrapped = createProgressReadableStream(upstream, 8, false, (p) =>
      events.push(p),
    );
    const out = new Uint8Array(await new Response(wrapped).arrayBuffer());
    assert.deepEqual(
      Array.from(out),
      [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00],
    );
    assert.equal(events.length, 3);
    assert.equal(events[0].loadedBytes, 2);
    assert.equal(events[1].loadedBytes, 8);
    assert.equal(events[2].ratio, 1);
  });
});

describe("compileWasmWithFallback", () => {
  const MINIMAL_WASM = new Uint8Array([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  ]);

  it("validates WASM magic header", () => {
    assert.equal(hasValidWasmMagicHeader(MINIMAL_WASM.buffer), true);
    assert.equal(
      hasValidWasmMagicHeader(new TextEncoder().encode("<!DOCTYPE html>").buffer),
      false,
    );
  });

  it("falls back to WebAssembly.compile(ArrayBuffer) when compileStreaming rejects", async () => {
    let fetchCalls = 0;
    const fetchWasm = async () => {
      fetchCalls += 1;
      const stream = new ReadableStream<Uint8Array>({
        start(controller) {
          controller.enqueue(new Uint8Array(0));
          controller.enqueue(MINIMAL_WASM);
          controller.close();
        },
      });
      return new Response(stream, {
        status: 200,
        headers: {
          "Content-Type": "application/wasm",
          "X-Raw-Content-Length": String(MINIMAL_WASM.byteLength),
        },
      });
    };

    const fakeModule = { __compiled: true } as unknown as WebAssembly.Module;
    let compileCalledWithBytes = 0;
    const mod = await compileWasmWithFallback(fetchWasm, undefined, {
      async compileStreaming() {
        throw new TypeError("Simulated streaming MIME failure");
      },
      async compile(bytes) {
        compileCalledWithBytes = bytes.byteLength;
        return fakeModule;
      },
    });

    assert.equal(mod, fakeModule);
    assert.equal(fetchCalls, 2);
    assert.equal(compileCalledWithBytes, MINIMAL_WASM.byteLength);
  });

  it("rejects with a clear error when fallback response is not a valid WASM binary", async () => {
    const fetchHtml = async () =>
      new Response("<!DOCTYPE html><html></html>", {
        status: 200,
        headers: { "Content-Type": "text/html" },
      });

    await assert.rejects(
      () =>
        compileWasmWithFallback(fetchHtml, undefined, {
          compile: WebAssembly.compile,
        }),
      /invalid WASM binary/i,
    );
  });
});

describe("shouldBypassStaticWasmMiddleware", () => {
  it("bypasses Vite module-transform queries and script destinations in vite dev", () => {
    assert.equal(
      shouldBypassStaticWasmMiddleware("/src/pkg/ygo_psct_wasm_bg.wasm?url"),
      true,
    );
    assert.equal(
      shouldBypassStaticWasmMiddleware(
        "/src/pkg/ygo_psct_wasm_bg.wasm?import&url",
      ),
      true,
    );
    assert.equal(
      shouldBypassStaticWasmMiddleware("/src/pkg/ygo_psct_wasm_bg.wasm?raw"),
      true,
    );
    assert.equal(
      shouldBypassStaticWasmMiddleware(
        "/src/pkg/ygo_psct_wasm_bg.wasm",
        "script",
      ),
      true,
    );
  });

  it("serves direct binary WASM fetches (including cache-busting params)", () => {
    assert.equal(
      shouldBypassStaticWasmMiddleware("/src/pkg/ygo_psct_wasm_bg.wasm"),
      false,
    );
    assert.equal(
      shouldBypassStaticWasmMiddleware("/src/pkg/ygo_psct_wasm_bg.wasm.zst"),
      false,
    );
    assert.equal(
      shouldBypassStaticWasmMiddleware("/assets/ygo_psct_wasm_bg-abc123.wasm"),
      false,
    );
    assert.equal(
      shouldBypassStaticWasmMiddleware(
        "/assets/ygo_psct_wasm_bg.wasm-abc123.zst?v=3",
        "empty",
      ),
      false,
    );
  });
});

describe("Zstandard streaming decompression and WASM loading", () => {
  const MINIMAL_WASM = new Uint8Array([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  ]);

  function compressZstd(raw: Uint8Array): Uint8Array<ArrayBuffer> {
    const buf = zlib.zstdCompressSync(raw, {
      params: {
        [zlib.constants.ZSTD_c_compressionLevel]: 19,
        [zlib.constants.ZSTD_c_windowLog]: 23,
      },
    });
    const out = new Uint8Array(buf.byteLength);
    out.set(buf);
    return out;
  }

  it("detects Zstd magic bytes and parses exact frame content size from header", () => {
    const raw = new Uint8Array(200_000);
    for (let i = 0; i < raw.length; i += 1) {
      raw[i] = (i * 31) & 0xff;
    }
    const zst = compressZstd(raw);

    assert.equal(hasValidZstdMagicHeader(zst), true);
    assert.equal(hasValidZstdMagicHeader(MINIMAL_WASM), false);
    assert.equal(parseZstdFrameContentSize(zst), raw.byteLength);
    assert.equal(parseZstdFrameContentSize(MINIMAL_WASM), null);

    const decoded = new Uint8Array(maybeDecompressZstd(zst.slice().buffer));
    assert.equal(decoded.byteLength, raw.byteLength);
    assert.equal(Buffer.compare(Buffer.from(decoded), Buffer.from(raw)), 0);
  });

  it("streams Zstd payloads split across tiny and odd chunk boundaries with exact progress", async () => {
    const raw = new Uint8Array(300_000);
    for (let i = 0; i < raw.length; i += 1) {
      raw[i] = (i ^ (i >> 7)) & 0xff;
    }
    const zst = compressZstd(raw);

    const splitSizes = [1, 2, 1, 3, 5, 7, 13, 1024, 4096];
    const upstream = new ReadableStream<Uint8Array>({
      start(controller) {
        let offset = 0;
        let idx = 0;
        while (offset < zst.byteLength) {
          controller.enqueue(new Uint8Array(0));
          const step = splitSizes[idx % splitSizes.length];
          const end = Math.min(offset + step, zst.byteLength);
          controller.enqueue(zst.subarray(offset, end));
          offset = end;
          idx += 1;
        }
        controller.close();
      },
    });

    const events: StreamProgress[] = [];
    const decodedStream = createZstdAwareProgressStream(
      upstream,
      999_999, // intentionally wrong fallback; Zstd header provides exact size
      true,
      (p) => events.push(p),
    );
    const out = new Uint8Array(await new Response(decodedStream).arrayBuffer());

    assert.equal(out.byteLength, raw.byteLength);
    assert.equal(Buffer.compare(Buffer.from(out), Buffer.from(raw)), 0);
    assert.ok(events.length >= 2);
    assert.equal(events[0].totalBytes, raw.byteLength);
    assert.equal(events[0].isEstimated, false);
    assert.equal(events.at(-1)?.ratio, 1);
    assert.equal(events.at(-1)?.loadedBytes, raw.byteLength);
  });

  it("streams Zstd-compressed WASM into WebAssembly.compileStreaming and handles fallback compile", async () => {
    const zstWasm = compressZstd(MINIMAL_WASM);
    const fakeModule = { __zstdCompiled: true } as unknown as WebAssembly.Module;

    let streamedBytes: Uint8Array | null = null;
    const modStreamed = await compileWasmWithFallback(
      async () =>
        new Response(zstWasm, {
          status: 200,
          headers: {
            "Content-Type": "application/zstd",
            "Content-Length": String(zstWasm.byteLength),
          },
        }),
      undefined,
      {
        async compileStreaming(source) {
          const resp = await source;
          assert.equal(resp.headers.get("Content-Type"), "application/wasm");
          streamedBytes = new Uint8Array(await resp.arrayBuffer());
          return fakeModule;
        },
        async compile() {
          throw new Error("Should not fall back when compileStreaming succeeds");
        },
      },
    );

    assert.equal(modStreamed, fakeModule);
    assert.deepEqual(Array.from(streamedBytes ?? []), Array.from(MINIMAL_WASM));

    let compiledBytes: Uint8Array | null = null;
    const modFallback = await compileWasmWithFallback(
      async () =>
        new Response(zstWasm, {
          status: 200,
          headers: { "Content-Type": "application/zstd" },
        }),
      undefined,
      {
        async compileStreaming() {
          throw new TypeError("Simulated compileStreaming failure");
        },
        async compile(bytes) {
          compiledBytes = new Uint8Array(
            bytes instanceof ArrayBuffer ? bytes : bytes.buffer,
          );
          return fakeModule;
        },
      },
    );

    assert.equal(modFallback, fakeModule);
    assert.deepEqual(Array.from(compiledBytes ?? []), Array.from(MINIMAL_WASM));
  });
});
