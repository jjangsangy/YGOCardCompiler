import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import vm from "node:vm";
import {
  ANIMATED_SCREENSHOT_BUDGETS,
  applyScrollAndSelection,
  buildAnimatedAvifArgs,
  buildAnimatedWebpArgs,
  buildFrameTimestamps,
  buildSvgNormalizeSmilExpression,
  buildSvgScrubExpression,
  buildTargetUrl,
  buildThemeScreenshotSpecs,
  DEFAULT_BASE_URL,
  DEFAULT_SESSION_NAME,
  formatSummaryTable,
  getCaptureDprForShot,
  getExpectedAnimatedFrameDurations,
  getExpectedOutputFiles,
  getVariantsForShot,
  HOME_SCREENSHOT_MANIFEST,
  HOME_THEME_CAPTURE_CONFIGS,
  parseCliArgs,
  parseImageDimensionsFromFfprobe,
  REQUIRED_BINARIES,
  SCREENSHOT_BUDGETS,
  selectShots,
  selectShotsForThemes,
  WIDE_HIDPI_STEMS,
} from "../scripts/generate-home-screenshots.ts";
import {
  buildBrowseSearchUrl,
  extractInternalSpaHref,
  fallbackPictureAvifToWebp,
  isAvifUrl,
  isHomePath,
  isWebpUrl,
  type PictureImgLike,
  type PictureSourceLike,
  resolveBootMode,
  resolveInitialBrowseQuery,
  resolveLoaderKeyAction,
  shouldDismissLoaderOnBackdropClick,
  shouldInterceptLinkClick,
} from "../src/home-bridge.ts";
import {
  applyHomeThemeToDocument,
  buildHomePictureAttrs,
  buildHomeThemeRequiredPaths,
  collectLoadedHomeImageUrls,
  DEFAULT_HOME_THEME_SLUG,
  findCachedHomeTheme,
  findHomeThemeBySlug,
  formatCachedHomeThemeSlugs,
  getDefaultHomeTheme,
  HOME_SHARED_STEMS,
  HOME_THEME_CACHE_RELEASE_STORAGE_KEY,
  HOME_THEMED_STEMS,
  HOME_THEMES,
  isHomeThemeCached,
  parseCachedHomeThemeSlugs,
  parseHomeCachedAssetKey,
  pickRandomHomeTheme,
} from "../src/home-themes.ts";

const WEB_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const INDEX_HTML_PATH = path.join(WEB_DIR, "index.html");
const HOME_CSS_PATH = path.join(WEB_DIR, "home.css");
const STYLES_CSS_PATH = path.join(WEB_DIR, "styles.css");
const MAIN_TS_PATH = path.join(WEB_DIR, "src", "main.ts");
const HOME_IMAGES_DIR = path.join(WEB_DIR, "public", "images", "home");
const DIST_DIR = path.join(WEB_DIR, "dist");
const DIST_HOME_IMAGES_DIR = path.join(DIST_DIR, "images", "home");
const EXPECTED_WIDTH = 1600;
const EXPECTED_HEIGHT = 900;
const EXPECTED_HIDPI_WIDTH = 3200;
const EXPECTED_HIDPI_HEIGHT = 1800;
const EXPECTED_MOBILE_WIDTH = 800;
const EXPECTED_MOBILE_HEIGHT = 450;

const EXPECTED_SCREENSHOT_STEMS = [
  "effect-breakdown",
  "card-matches",
  "board-playthrough",
  "archetype-explorer",
  "card-browser",
  "custom-studio",
  "duelist-bootcamp",
  "duelist-bootcamp-lesson",
] as const;

const WIDE_HIDPI_SCREENSHOT_STEMS = new Set<string>(["effect-breakdown"]);
const ANIMATED_SCREENSHOT_STEMS = new Set<string>(["board-playthrough"]);

const MAX_AVIF_BYTES = 220 * 1024;
const MAX_WEBP_BYTES = 280 * 1024;
const MAX_3200W_AVIF_BYTES = 420 * 1024;
const MAX_3200W_WEBP_BYTES = 560 * 1024;
const MAX_800W_AVIF_BYTES = 85 * 1024;
const MAX_800W_WEBP_BYTES = 115 * 1024;
const MAX_ANIMATED_800W_AVIF_BYTES = 120 * 1024;
const MAX_ANIMATED_800W_WEBP_BYTES = 180 * 1024;
const MAX_ANIMATED_1600W_AVIF_BYTES = 240 * 1024;
const MAX_ANIMATED_1600W_WEBP_BYTES = 380 * 1024;
const EXPECTED_ANIMATED_FRAME_COUNT = 69;
const EXPECTED_ANIMATED_AVIF_TIMESCALE = 60;
const EXPECTED_ANIMATED_WEBP_FRAME_DURATION_MS = 17;
const MIN_ANIMATED_FRAME_DURATION_MS = 16;
const MAX_ANIMATED_FRAME_DURATION_MS = 17;

const SERIES10_FONT_FAMILIES = [
  "YGOCardTitle",
  "YGOCardStats",
  "Spectral",
  "Spectral SC",
  "Noto Serif",
] as const;

const SERIES10_FONT_FACE_BLOCKS = 20 as const;

function stripHtmlTags(markup: string): string {
  return markup
    .replace(/<script[\s\S]*?<\/script>/gi, " ")
    .replace(/<style[\s\S]*?<\/style>/gi, " ")
    .replace(/<[^>]+>/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

function parseHtmlAttributes(tag: string): Map<string, string> {
  const attrs = new Map<string, string>();
  const attrRe =
    /\s([a-zA-Z_:][-a-zA-Z0-9_:.]*)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+)))?/g;
  const body = tag.replace(/^<\s*[a-zA-Z0-9-]+/, "").replace(/\/?\s*>$/, "");
  for (const match of body.matchAll(attrRe)) {
    const name = match[1].toLowerCase();
    const value = match[2] ?? match[3] ?? match[4] ?? "";
    attrs.set(name, value);
  }
  return attrs;
}

interface ParsedTag {
  raw: string;
  index: number;
  attrs: Map<string, string>;
}

interface ParsedPictureBlock {
  raw: string;
  sources: ParsedTag[];
  imgs: ParsedTag[];
}

function parsePictureBlock(block: string): ParsedPictureBlock {
  const sources: ParsedTag[] = Array.from(
    block.matchAll(/<source\b[^>]*>/gi),
  ).map((m) => ({
    raw: m[0],
    index: m.index ?? -1,
    attrs: parseHtmlAttributes(m[0]),
  }));
  const imgs: ParsedTag[] = Array.from(block.matchAll(/<img\b[^>]*>/gi)).map(
    (m) => ({
      raw: m[0],
      index: m.index ?? -1,
      attrs: parseHtmlAttributes(m[0]),
    }),
  );
  return { raw: block, sources, imgs };
}

/**
 * Simulates native HTML `<picture>` candidate selection (HTML Living Standard):
 * inspects `<source>` children in DOM order, picking the first one whose `type`
 * is supported by the browser (and whose `media`, if any, matches); otherwise
 * falls back to `<img src>`.
 */
function selectPictureCandidateSrc(
  picture: ParsedPictureBlock,
  supportedMimeTypes: ReadonlySet<string>,
): string {
  const img = picture.imgs[0];
  assert.ok(img, "picture must contain a fallback <img>");
  for (const source of picture.sources) {
    if (source.index >= img.index) {
      // HTML ignores `<source>` elements placed after `<img>`.
      continue;
    }
    const media = source.attrs.get("media")?.trim();
    if (media && media !== "all") {
      continue;
    }
    const type = source.attrs.get("type")?.trim().toLowerCase();
    if (type && !supportedMimeTypes.has(type)) {
      continue;
    }
    const srcset = source.attrs.get("srcset")?.trim();
    if (srcset) {
      return srcset.split(/\s+/)[0];
    }
  }
  return img.attrs.get("src")?.trim() ?? "";
}

interface DecodedImageHeader {
  format: string;
  width: number;
  height: number;
  isAnimated: boolean;
  frameCount: number;
  loopCount?: number;
  timescale?: number;
  sampleDeltas?: number[];
  frameDurationsMs: number[];
}

/**
 * Parses a WebP container (`RIFF` + `WEBP` + `VP8 ` / `VP8L` / `VP8X`)
 * directly from raw bytes and extracts exact pixel dimensions and animation metadata.
 */
function parseWebpHeaderAndDimensions(buf: Buffer): DecodedImageHeader {
  assert.ok(buf.byteLength >= 30, `WebP buffer too small: ${buf.byteLength}`);
  assert.equal(buf.subarray(0, 4).toString("ascii"), "RIFF");
  const riffPayloadSize = buf.readUInt32LE(4);
  assert.equal(
    riffPayloadSize + 8,
    buf.byteLength,
    `WebP RIFF chunk size mismatch (${riffPayloadSize + 8} !== ${buf.byteLength})`,
  );
  assert.equal(buf.subarray(8, 12).toString("ascii"), "WEBP");

  const chunkFourCc = buf.subarray(12, 16).toString("ascii");
  if (chunkFourCc === "VP8 ") {
    // Lossy VP8 bitstream: 3-byte frame tag (bit 0 === 0 for keyframe),
    // 3-byte start code 0x9d 0x01 0x2a, then 16-bit LE width & height (14-bit values).
    assert.equal(
      buf[20] & 0x01,
      0,
      "VP8 first frame must be a keyframe to carry dimensions",
    );
    assert.equal(buf[23], 0x9d, "VP8 sync byte 0 mismatch");
    assert.equal(buf[24], 0x01, "VP8 sync byte 1 mismatch");
    assert.equal(buf[25], 0x2a, "VP8 sync byte 2 mismatch");
    const width = buf.readUInt16LE(26) & 0x3fff;
    const height = buf.readUInt16LE(28) & 0x3fff;
    return {
      format: "VP8 ",
      width,
      height,
      isAnimated: false,
      frameCount: 1,
      frameDurationsMs: [],
    };
  }

  if (chunkFourCc === "VP8L") {
    // Lossless VP8L bitstream: 0x2f signature byte followed by 28-bit packed (w-1, h-1).
    assert.equal(buf[20], 0x2f, "VP8L signature byte 0x2f mismatch");
    const bits = buf.readUInt32LE(21);
    const width = (bits & 0x3fff) + 1;
    const height = ((bits >>> 14) & 0x3fff) + 1;
    return {
      format: "VP8L",
      width,
      height,
      isAnimated: false,
      frameCount: 1,
      frameDurationsMs: [],
    };
  }

  if (chunkFourCc === "VP8X") {
    // Extended VP8X header: flags at byte 20 (bit 0x02 = Animation),
    // 24-bit LE canvas width-1 at bytes 24..27, height-1 at 27..30.
    const vp8xFlags = buf[20];
    const hasAnimationBit = (vp8xFlags & 0x02) !== 0;
    const width = (buf[24] | (buf[25] << 8) | (buf[26] << 16)) + 1;
    const height = (buf[27] | (buf[28] << 8) | (buf[29] << 16)) + 1;

    let loopCount: number | undefined;
    const anmfDurationsMs: number[] = [];
    let offset = 12;
    while (offset + 8 <= buf.byteLength) {
      const id = buf.subarray(offset, offset + 4).toString("ascii");
      const size = buf.readUInt32LE(offset + 4);
      const payloadStart = offset + 8;
      assert.ok(
        payloadStart + size <= buf.byteLength,
        `Truncated WebP chunk "${id}" at offset ${offset}`,
      );
      if (id === "ANIM") {
        assert.ok(size >= 6, `WebP ANIM chunk too small: ${size}`);
        loopCount = buf.readUInt16LE(payloadStart + 4);
      } else if (id === "ANMF") {
        assert.ok(size >= 16, `WebP ANMF chunk too small: ${size}`);
        // ANMF payload bytes 12..14 store 24-bit LE frame duration in ms
        const durationMs =
          buf[payloadStart + 12] |
          (buf[payloadStart + 13] << 8) |
          (buf[payloadStart + 14] << 16);
        anmfDurationsMs.push(durationMs);
      }
      offset = payloadStart + size + (size % 2);
    }

    const isAnimated = hasAnimationBit && anmfDurationsMs.length >= 2;
    return {
      format: "VP8X",
      width,
      height,
      isAnimated,
      frameCount: isAnimated ? anmfDurationsMs.length : 1,
      loopCount,
      frameDurationsMs: isAnimated ? anmfDurationsMs : [],
    };
  }

  assert.fail(`Unsupported or invalid WebP chunk FourCC: "${chunkFourCc}"`);
}

interface IsoBox {
  type: string;
  dataStart: number;
  end: number;
}

function readIsoBoxes(buf: Buffer, start: number, end: number): IsoBox[] {
  const boxes: IsoBox[] = [];
  let offset = start;
  while (offset + 8 <= end) {
    const size32 = buf.readUInt32BE(offset);
    const type = buf.subarray(offset + 4, offset + 8).toString("ascii");
    let headerSize = 8;
    let boxSize = size32;
    if (size32 === 1) {
      assert.ok(offset + 16 <= end, `Truncated 64-bit ISO box "${type}"`);
      boxSize = Number(buf.readBigUInt64BE(offset + 8));
      headerSize = 16;
    } else if (size32 === 0) {
      boxSize = end - offset;
    }
    assert.ok(
      boxSize >= headerSize && offset + boxSize <= end,
      `Invalid ISO box "${type}" size=${boxSize} at offset=${offset}`,
    );
    boxes.push({
      type,
      dataStart: offset + headerSize,
      end: offset + boxSize,
    });
    offset += boxSize;
  }
  return boxes;
}

/**
 * Parses an ISO BMFF AVIF container (`ftyp` + `avif` brand + `meta`/`iprp`/`ipco`/`ispe`)
 * directly from raw bytes and extracts exact pixel dimensions.
 */
function parseAvifHeaderAndDimensions(buf: Buffer): DecodedImageHeader {
  assert.ok(buf.byteLength >= 32, `AVIF buffer too small: ${buf.byteLength}`);
  const topBoxes = readIsoBoxes(buf, 0, buf.byteLength);
  assert.ok(topBoxes.length >= 2, "AVIF must have top-level ftyp and meta boxes");

  const ftyp = topBoxes[0];
  assert.equal(ftyp.type, "ftyp", "AVIF must begin with an ftyp box");
  assert.ok(ftyp.end - ftyp.dataStart >= 8, "AVIF ftyp box too small");
  const majorBrand = buf
    .subarray(ftyp.dataStart, ftyp.dataStart + 4)
    .toString("ascii");
  const compatibleBrands: string[] = [];
  for (let pos = ftyp.dataStart + 8; pos + 4 <= ftyp.end; pos += 4) {
    compatibleBrands.push(buf.subarray(pos, pos + 4).toString("ascii"));
  }
  assert.ok(
    majorBrand === "avif" || compatibleBrands.includes("avif"),
    `AVIF ftyp box must declare "avif" brand (major=${majorBrand}, compat=${compatibleBrands.join(",")})`,
  );

  const meta = topBoxes.find((b) => b.type === "meta");
  assert.ok(meta, "AVIF must contain a top-level meta box");
  // `meta` is a FullBox (4-byte version + flags prefix before child boxes).
  const metaChildren = readIsoBoxes(buf, meta.dataStart + 4, meta.end);
  const iprp = metaChildren.find((b) => b.type === "iprp");
  assert.ok(iprp, "AVIF meta box must contain an iprp box");
  const iprpChildren = readIsoBoxes(buf, iprp.dataStart, iprp.end);
  const ipco = iprpChildren.find((b) => b.type === "ipco");
  assert.ok(ipco, "AVIF iprp box must contain an ipco box");
  const ipcoChildren = readIsoBoxes(buf, ipco.dataStart, ipco.end);
  const ispe = ipcoChildren.find((b) => b.type === "ispe");
  assert.ok(ispe, "AVIF ipco box must contain an ispe spatial extents box");
  assert.ok(
    ispe.end - ispe.dataStart >= 12,
    "AVIF ispe FullBox payload must be at least 12 bytes",
  );
  // `ispe` FullBox: 4 bytes version/flags, 4 bytes BE width, 4 bytes BE height.
  const width = buf.readUInt32BE(ispe.dataStart + 4);
  const height = buf.readUInt32BE(ispe.dataStart + 8);

  const hasAvisBrand =
    majorBrand === "avis" || compatibleBrands.includes("avis");
  let frameCount = 1;
  let loopCount: number | undefined;
  let avifTimescale: number | undefined;
  let avifSampleDeltas: number[] = [];
  let frameDurationsMs: number[] = [];
  const moov = topBoxes.find((b) => b.type === "moov");
  if (moov) {
    const moovChildren = readIsoBoxes(buf, moov.dataStart, moov.end);
    for (const trak of moovChildren.filter((b) => b.type === "trak")) {
      const trakChildren = readIsoBoxes(buf, trak.dataStart, trak.end);
      const edts = trakChildren.find((b) => b.type === "edts");
      if (edts) {
        const edtsChildren = readIsoBoxes(buf, edts.dataStart, edts.end);
        const elst = edtsChildren.find((b) => b.type === "elst");
        if (elst && elst.end - elst.dataStart >= 4) {
          const flags = buf.readUInt32BE(elst.dataStart) & 0x00ff_ffff;
          // MIAF / AVIF image sequences set elst flags bit 0 (0x01) for infinite repetition
          if ((flags & 0x01) === 1) {
            loopCount = 0;
          }
        }
      }
      const mdia = trakChildren.find((b) => b.type === "mdia");
      if (!mdia) continue;
      const mdiaChildren = readIsoBoxes(buf, mdia.dataStart, mdia.end);
      let timescale = 0;
      const mdhd = mdiaChildren.find((b) => b.type === "mdhd");
      if (mdhd && mdhd.end - mdhd.dataStart >= 4) {
        const version = buf[mdhd.dataStart];
        if (version === 0) {
          assert.ok(
            mdhd.end - mdhd.dataStart >= 20,
            "AVIF mdhd v0 box must be at least 20 bytes",
          );
          timescale = buf.readUInt32BE(mdhd.dataStart + 12);
        } else if (version === 1) {
          assert.ok(
            mdhd.end - mdhd.dataStart >= 32,
            "AVIF mdhd v1 box must be at least 32 bytes",
          );
          timescale = buf.readUInt32BE(mdhd.dataStart + 20);
        }
      }

      const minf = mdiaChildren.find((b) => b.type === "minf");
      if (!minf) continue;
      const minfChildren = readIsoBoxes(buf, minf.dataStart, minf.end);
      const stbl = minfChildren.find((b) => b.type === "stbl");
      if (!stbl) continue;
      const stblChildren = readIsoBoxes(buf, stbl.dataStart, stbl.end);

      const trackDurationsMs: number[] = [];
      const trackSampleDeltas: number[] = [];
      const stts = stblChildren.find((b) => b.type === "stts");
      if (stts && timescale > 0 && stts.end - stts.dataStart >= 8) {
        // `stts` FullBox: 4 bytes version/flags, 4 bytes entry_count,
        // then entry_count * (4 bytes sample_count + 4 bytes sample_delta)
        const entryCount = buf.readUInt32BE(stts.dataStart + 4);
        assert.ok(
          stts.dataStart + 8 + entryCount * 8 <= stts.end,
          `AVIF stts box truncated for ${entryCount} entries`,
        );
        for (let i = 0; i < entryCount; i++) {
          const entryOffset = stts.dataStart + 8 + i * 8;
          const runCount = buf.readUInt32BE(entryOffset);
          const sampleDelta = buf.readUInt32BE(entryOffset + 4);
          const durationMs = Math.round((sampleDelta * 1000) / timescale);
          for (let j = 0; j < runCount; j++) {
            trackSampleDeltas.push(sampleDelta);
            trackDurationsMs.push(durationMs);
          }
        }
      }

      const stsz = stblChildren.find((b) => b.type === "stsz");
      if (stsz && stsz.end - stsz.dataStart >= 12) {
        // `stsz` FullBox: 4 bytes version/flags, 4 bytes sample_size, 4 bytes BE sample_count
        const sampleCount = buf.readUInt32BE(stsz.dataStart + 8);
        if (sampleCount > frameCount) {
          frameCount = sampleCount;
          avifTimescale = timescale;
          avifSampleDeltas = trackSampleDeltas;
          frameDurationsMs = trackDurationsMs;
        }
      }
    }
  }

  const isAnimated = hasAvisBrand && frameCount >= 2;
  return {
    format: `ftyp:${majorBrand}`,
    width,
    height,
    isAnimated,
    frameCount: isAnimated ? frameCount : 1,
    loopCount,
    timescale: isAnimated ? avifTimescale : undefined,
    sampleDeltas: isAnimated ? avifSampleDeltas : undefined,
    frameDurationsMs: isAnimated ? frameDurationsMs : [],
  };
}

describe("home-bridge routing helpers", () => {
  it("recognizes home paths vs deep app routes", () => {
    assert.equal(isHomePath("/"), true);
    assert.equal(isHomePath(""), true);
    assert.equal(isHomePath("///"), true);
    assert.equal(isHomePath("/index.html"), true);

    assert.equal(isHomePath("/browse"), false);
    assert.equal(isHomePath("/card/37818794"), false);
    assert.equal(isHomePath("/card/37818794/board"), false);
    assert.equal(isHomePath("/studio"), false);
    assert.equal(isHomePath("/bootcamp"), false);
    assert.equal(isHomePath("/bootcamp/glossary"), false);

    assert.equal(resolveBootMode("/"), "home");
    assert.equal(resolveBootMode("/", ""), "home");
    assert.equal(resolveBootMode("/", "?q="), "home");
    assert.equal(resolveBootMode("/", "?q=dragoon"), "app");
    assert.equal(resolveBootMode("/index.html"), "home");
    assert.equal(resolveBootMode("/card/37818794"), "app");
    assert.equal(resolveBootMode("/browse"), "app");
    assert.equal(resolveBootMode("/studio"), "app");
    assert.equal(resolveBootMode("/bootcamp"), "app");
    assert.equal(resolveBootMode("/bootcamp/glossary"), "app");
  });

  it("resolves the initial Card Browser overlay query from Home and legacy /browse URLs", () => {
    assert.equal(resolveInitialBrowseQuery("/", ""), null);
    assert.equal(resolveInitialBrowseQuery("/", "?q="), null);
    assert.equal(resolveInitialBrowseQuery("/", "?q=dragoon"), "dragoon");
    assert.equal(resolveInitialBrowseQuery("/browse", ""), "");
    assert.equal(
      resolveInitialBrowseQuery("/browse", "?q=labrynth"),
      "labrynth",
    );
    assert.equal(resolveInitialBrowseQuery("/card/37818794", "?q=x"), null);
  });

  it("builds clean Home search URLs from topbar search queries", () => {
    assert.equal(buildBrowseSearchUrl(""), "/");
    assert.equal(buildBrowseSearchUrl("   "), "/");
    assert.equal(buildBrowseSearchUrl("dragoon"), "/?q=dragoon");
    assert.equal(
      buildBrowseSearchUrl("  Red-Eyes Dark Dragoon  "),
      "/?q=Red-Eyes%20Dark%20Dragoon",
    );
  });

  it("allows clicking outside or pressing Escape to dismiss #app-loader back to Home", () => {
    assert.equal(
      resolveLoaderKeyAction({ key: "Escape" }, "loading"),
      "dismiss-loader",
    );
    assert.equal(
      resolveLoaderKeyAction({ key: "Escape" }, "error"),
      "dismiss-loader",
    );
    assert.equal(
      resolveLoaderKeyAction({ key: "Escape", ctrlKey: true }, "loading"),
      "block-shortcuts",
    );
    assert.equal(
      resolveLoaderKeyAction({ key: "/" }, "loading"),
      "block-shortcuts",
    );
    assert.equal(
      resolveLoaderKeyAction({ key: "Escape" }, "hidden"),
      "passthrough",
    );
    assert.equal(
      resolveLoaderKeyAction({ key: "/" }, undefined),
      "passthrough",
    );

    assert.equal(shouldDismissLoaderOnBackdropClick(true, "loading"), true);
    assert.equal(shouldDismissLoaderOnBackdropClick(false, "loading"), false);
    assert.equal(shouldDismissLoaderOnBackdropClick(true, "error"), false);
    assert.equal(shouldDismissLoaderOnBackdropClick(true, "hidden"), false);
  });

  it("only intercepts unmodified primary left clicks", () => {
    const base = {
      defaultPrevented: false,
      button: 0,
      metaKey: false,
      ctrlKey: false,
      shiftKey: false,
      altKey: false,
    };
    assert.equal(shouldInterceptLinkClick(base), true);
    assert.equal(
      shouldInterceptLinkClick({ ...base, defaultPrevented: true }),
      false,
    );
    assert.equal(shouldInterceptLinkClick({ ...base, button: 1 }), false);
    assert.equal(shouldInterceptLinkClick({ ...base, metaKey: true }), false);
    assert.equal(shouldInterceptLinkClick({ ...base, ctrlKey: true }), false);
    assert.equal(shouldInterceptLinkClick({ ...base, shiftKey: true }), false);
    assert.equal(shouldInterceptLinkClick({ ...base, altKey: true }), false);
  });

  it("extracts only same-origin internal SPA hrefs", () => {
    const mkAnchor = (
      attrs: Record<string, string | null>,
      target?: string,
    ) => ({
      target,
      getAttribute: (name: string) => attrs[name] ?? null,
      hasAttribute: (name: string) => attrs[name] !== undefined,
    });

    assert.equal(extractInternalSpaHref(mkAnchor({ href: "/browse" })), "/browse");
    assert.equal(
      extractInternalSpaHref(mkAnchor({ href: "/studio" })),
      "/studio",
    );
    assert.equal(
      extractInternalSpaHref(mkAnchor({ href: "/browse?q=dragoon" })),
      "/browse?q=dragoon",
    );
    assert.equal(
      extractInternalSpaHref(mkAnchor({ href: "https://example.com" })),
      null,
    );
    assert.equal(
      extractInternalSpaHref(mkAnchor({ href: "//example.com/browse" })),
      null,
    );
    assert.equal(
      extractInternalSpaHref(mkAnchor({ href: "#features" })),
      null,
    );
    assert.equal(
      extractInternalSpaHref(mkAnchor({ href: "/browse" }, "_blank")),
      null,
    );
    assert.equal(
      extractInternalSpaHref(mkAnchor({ href: "/browse", download: "" })),
      null,
    );
  });

  it("identifies AVIF and WebP URLs regardless of query strings or hashes", () => {
    assert.equal(isAvifUrl("/images/home/effect-breakdown.avif"), true);
    assert.equal(
      isAvifUrl("https://cdn.example.com/images/home/card-matches.AVIF?v=2#top"),
      true,
    );
    assert.equal(isAvifUrl("/images/home/effect-breakdown.webp"), false);
    assert.equal(isAvifUrl(""), false);

    assert.equal(isWebpUrl("/images/home/effect-breakdown.webp"), true);
    assert.equal(
      isWebpUrl("https://cdn.example.com/images/home/card-matches.WEBP?v=2"),
      true,
    );
    assert.equal(isWebpUrl("/images/home/effect-breakdown.avif"), false);
    assert.equal(isWebpUrl(""), false);
  });

  it("recovers failed AVIF <picture> loads to WebP once and never loops", () => {
    const createMockPicture = (opts: {
      currentSrc: string;
      imgSrc: string;
      imgSrcset?: string;
      sources: Array<{ type?: string; srcset?: string }>;
      parentTag?: string | null;
      initialDataset?: Record<string, string | undefined>;
    }) => {
      const removedSources: number[] = [];
      const sourceMocks: PictureSourceLike[] = opts.sources.map((s, idx) => ({
        getAttribute: (name: string) => {
          if (name === "type") return s.type ?? null;
          if (name === "srcset") return s.srcset ?? null;
          return null;
        },
        remove: () => {
          removedSources.push(idx);
        },
      }));
      const setAttrCalls: Array<[string, string]> = [];
      let currentImgSrc = opts.imgSrc;
      let currentImgSrcset = opts.imgSrcset ?? null;

      const img: PictureImgLike = {
        currentSrc: opts.currentSrc,
        dataset: { ...(opts.initialDataset ?? {}) },
        parentElement:
          opts.parentTag === null
            ? null
            : {
                tagName: opts.parentTag ?? "PICTURE",
                querySelectorAll: (selector: string) =>
                  selector === "source" ? sourceMocks : [],
              },
        getAttribute: (name: string) => {
          if (name === "src") return currentImgSrc;
          if (name === "srcset") return currentImgSrcset;
          return null;
        },
        setAttribute: (name: string, value: string) => {
          setAttrCalls.push([name, value]);
          if (name === "src") {
            currentImgSrc = value;
          } else if (name === "srcset") {
            currentImgSrcset = value;
          }
        },
      };
      return { img, removedSources, setAttrCalls };
    };

    // 1. Standard AVIF failure -> removes AVIF <source>, marks guard, reloads WebP src
    const standard = createMockPicture({
      currentSrc: "http://127.0.0.1:18766/images/home/effect-breakdown.avif",
      imgSrc: "/images/home/effect-breakdown.webp",
      sources: [
        {
          type: "image/avif",
          srcset: "/images/home/effect-breakdown.avif",
        },
      ],
    });
    assert.equal(fallbackPictureAvifToWebp(standard.img), true);
    assert.deepEqual(standard.removedSources, [0]);
    assert.equal(standard.img.dataset.webpFallbackTried, "true");
    assert.deepEqual(standard.setAttrCalls, [
      ["src", "/images/home/effect-breakdown.webp"],
    ]);

    // 2. Second failure on the same <img> is blocked by dataset.webpFallbackTried (zero loops)
    assert.equal(
      fallbackPictureAvifToWebp(standard.img, { allowEmptyCurrentSrc: true }),
      false,
    );
    assert.equal(standard.setAttrCalls.length, 1);

    // 3. Only removes AVIF <source> siblings, leaving unrelated sources untouched
    const multiSource = createMockPicture({
      currentSrc: "https://example.com/images/home/card-browser.avif?cache=1",
      imgSrc: "/images/home/card-browser.webp",
      sources: [
        { type: "image/avif", srcset: "/images/home/card-browser.avif" },
        { type: "image/jxl", srcset: "/images/home/card-browser.jxl" },
      ],
    });
    assert.equal(fallbackPictureAvifToWebp(multiSource.img), true);
    assert.deepEqual(multiSource.removedSources, [0]);

    // 4. Never triggers when WebP itself failed
    const webpFailed = createMockPicture({
      currentSrc: "http://127.0.0.1:18766/images/home/card-matches.webp",
      imgSrc: "/images/home/card-matches.webp",
      sources: [
        { type: "image/avif", srcset: "/images/home/card-matches.avif" },
      ],
    });
    assert.equal(
      fallbackPictureAvifToWebp(webpFailed.img, { allowEmptyCurrentSrc: true }),
      false,
    );
    assert.deepEqual(webpFailed.removedSources, []);
    assert.equal(webpFailed.img.dataset.webpFallbackTried, undefined);

    // 5. Empty currentSrc: skipped during boot scan (safe for deferred lazy images),
    //    recovered during an active `error` event (`allowEmptyCurrentSrc: true`).
    const emptyCurrentSrc = createMockPicture({
      currentSrc: "",
      imgSrc: "/images/home/board-playthrough.webp",
      sources: [
        {
          type: "image/avif",
          srcset: "/images/home/board-playthrough.avif",
        },
      ],
    });
    assert.equal(fallbackPictureAvifToWebp(emptyCurrentSrc.img), false);
    assert.equal(
      fallbackPictureAvifToWebp(emptyCurrentSrc.img, {
        allowEmptyCurrentSrc: true,
      }),
      true,
    );
    assert.deepEqual(emptyCurrentSrc.removedSources, [0]);

    // 6. Safely ignores non-<picture> parents, missing AVIF <source>, or non-WebP <img>
    const nonPicture = createMockPicture({
      currentSrc: "http://127.0.0.1:18766/images/home/custom-studio.avif",
      imgSrc: "/images/home/custom-studio.webp",
      sources: [{ type: "image/avif", srcset: "/images/home/custom-studio.avif" }],
      parentTag: "DIV",
    });
    assert.equal(fallbackPictureAvifToWebp(nonPicture.img), false);

    const noParent = createMockPicture({
      currentSrc: "http://127.0.0.1:18766/images/home/custom-studio.avif",
      imgSrc: "/images/home/custom-studio.webp",
      sources: [],
      parentTag: null,
    });
    assert.equal(fallbackPictureAvifToWebp(noParent.img), false);

    const nonWebpFallback = createMockPicture({
      currentSrc: "http://127.0.0.1:18766/images/home/custom-studio.avif",
      imgSrc: "/images/home/custom-studio.png",
      sources: [{ type: "image/avif", srcset: "/images/home/custom-studio.avif" }],
    });
    assert.equal(fallbackPictureAvifToWebp(nonWebpFallback.img), false);

    const noAvifSource = createMockPicture({
      currentSrc: "http://127.0.0.1:18766/images/home/custom-studio.avif",
      imgSrc: "/images/home/custom-studio.webp",
      sources: [],
    });
    assert.equal(fallbackPictureAvifToWebp(noAvifSource.img), false);

    // 7. Multi-candidate responsive 800w/1600w/3200w srcset fallback preserves WebP srcset
    const responsive = createMockPicture({
      currentSrc:
        "http://127.0.0.1:18766/images/home/effect-breakdown-3200w.avif",
      imgSrc: "/images/home/effect-breakdown.webp",
      imgSrcset:
        "/images/home/effect-breakdown-800w.webp 800w, /images/home/effect-breakdown.webp 1600w, /images/home/effect-breakdown-3200w.webp 3200w",
      sources: [
        {
          srcset:
            "/images/home/effect-breakdown-800w.avif 800w, /images/home/effect-breakdown.avif 1600w, /images/home/effect-breakdown-3200w.avif 3200w",
        },
      ],
    });
    assert.equal(fallbackPictureAvifToWebp(responsive.img), true);
    assert.deepEqual(responsive.removedSources, [0]);
    assert.deepEqual(responsive.setAttrCalls, [
      [
        "srcset",
        "/images/home/effect-breakdown-800w.webp 800w, /images/home/effect-breakdown.webp 1600w, /images/home/effect-breakdown-3200w.webp 3200w",
      ],
      ["src", "/images/home/effect-breakdown.webp"],
    ]);
  });
});

function readBundledCss(
  entryPath: string,
  seen: Set<string> = new Set(),
): string {
  const resolved = path.resolve(entryPath);
  if (seen.has(resolved)) {
    throw new Error(`Circular CSS @import detected: ${resolved}`);
  }
  seen.add(resolved);
  const raw = fs.readFileSync(resolved, "utf8");
  return raw.replace(
    /@import\s+(?:url\(\s*)?["']([^"']+)["']\s*\)?\s*;/g,
    (_match, relTarget: string) => {
      const targetPath = path.resolve(path.dirname(resolved), relTarget);
      return readBundledCss(targetPath, new Set(seen));
    },
  );
}

describe("HTML-first Home page invariants (web/index.html + assets)", () => {
  const html = fs.readFileSync(INDEX_HTML_PATH, "utf8");
  const homeEntryCss = fs.readFileSync(HOME_CSS_PATH, "utf8");
  const homeCssFile = readBundledCss(HOME_CSS_PATH);
  const css = fs.readFileSync(STYLES_CSS_PATH, "utf8");
  const mainTs = fs.readFileSync(MAIN_TS_PATH, "utf8");

  it("sets document.documentElement.dataset.boot synchronously inside <head>, links critical /home.css, and schedules background preload post-load", () => {
    const headMatch = html.match(/<head>([\s\S]*?)<\/head>/i);
    assert.ok(headMatch, "expected <head> block");
    const head = headMatch[1];
    assert.ok(
      head.includes("document.documentElement.dataset.boot"),
      "synchronous route-boot guard must run in <head>",
    );
    assert.ok(
      head.includes('href="/home.css"') && !head.includes('href="/styles.css"'),
      "<head> must link critical /home.css and defer Dioxus app /styles.css off the Home critical path",
    );
    assert.ok(
      head.includes("imagesrcset") &&
        head.includes("/effect-breakdown-800w.avif 800w") &&
        head.includes("/effect-breakdown.avif 1600w") &&
        head.includes("/effect-breakdown-3200w.avif 3200w") &&
        head.includes('preload.setAttribute("fetchpriority", "high")'),
      "<head> must conditionally preload the full responsive hero AVIF srcset (800w, 1600w, 3200w) for the selected theme with fetchpriority=high only on /",
    );
    assert.ok(
      mainTs.includes("schedulePostLoadBackgroundPreload") &&
        mainTs.includes('window.addEventListener("load"') &&
        mainTs.includes('import("../styles.css")') &&
        mainTs.includes('import("./storage-cache")') &&
        mainTs.includes('import("./pkg/ygo_psct_wasm.js")'),
      "main.ts must defer background preload until after window load + paint and dynamically load app CSS/JS chunks",
    );
  });

  it("keeps the search bar on top in #boot-topbar with unified placeholder, click-to-open Browse wiring, and post-mount removal", () => {
    const topbarMatch = html.match(
      /<header\s+id="boot-topbar"[\s\S]*?<\/header>/i,
    );
    assert.ok(topbarMatch, "expected #boot-topbar header");
    const topbar = topbarMatch[0];
    assert.ok(topbar.includes('id="boot-search-form"'));
    assert.ok(topbar.includes('id="boot-search-input"'));
    assert.ok(
      topbar.includes(
        'placeholder="Search cards by name (click to open Card Browser)..."',
      ),
      "#boot-search-input must share the exact unified placeholder with Dioxus #card-search-input",
    );
    assert.ok(
      topbar.includes('<span class="brand-title">YGO Card Compiler</span>'),
      "#boot-topbar must display the YGO Card Compiler brand title",
    );
    assert.ok(
      topbar.includes('id="boot-browse-btn"') &&
        topbar.includes('href="/"') &&
        topbar.includes("data-open-browse"),
      "#boot-browse-btn must open the Card Browser overlay from Home without a /browse route",
    );
    assert.ok(
      topbar.includes('id="boot-bootcamp-btn"') &&
        topbar.includes('href="/bootcamp"'),
      "#boot-topbar must include #boot-bootcamp-btn linking to /bootcamp",
    );
    assert.ok(topbar.includes('href="/studio"'));
    assert.ok(
      topbar.indexOf('id="boot-browse-btn"') <
        topbar.indexOf('id="boot-bootcamp-btn"') &&
        topbar.indexOf('id="boot-bootcamp-btn"') <
          topbar.indexOf('id="boot-studio-btn"') &&
        topbar.indexOf('id="boot-studio-btn"') <
          topbar.indexOf('id="boot-shortcuts-btn"'),
      "#boot-topbar action buttons must match AppShell order: browse -> bootcamp -> studio -> shortcuts",
    );
    assert.ok(
      topbar.includes('id="boot-shortcuts-btn"'),
      "#boot-topbar must include #boot-shortcuts-btn next to Custom Card for zero layout shift",
    );
    for (const btnId of [
      "boot-browse-btn",
      "boot-bootcamp-btn",
      "boot-studio-btn",
    ]) {
      const btnMatch = topbar.match(
        new RegExp(`<a[^>]*id="${btnId}"[^>]*>[\\s\\S]*?<\\/a>`, "i"),
      );
      assert.ok(btnMatch, `expected #${btnId} anchor in #boot-topbar`);
      assert.ok(
        btnMatch[0].includes('class="topbar-action-icon"') &&
          btnMatch[0].includes('aria-hidden="true"'),
        `#${btnId} must render an aria-hidden .topbar-action-icon SVG matching AppShell`,
      );
    }
    assert.ok(
      topbar.includes('class="topbar-search-hint"'),
      "#boot-topbar search input must include the muted / keycap hint",
    );

    // Verify main.ts wires mousedown + click on #boot-search-input to open the Card Browser overlay directly
    assert.ok(
      mainTs.includes("openCardBrowserFromBootSearch") &&
        mainTs.includes('searchInput.addEventListener("mousedown"') &&
        mainTs.includes('searchInput.addEventListener("click"') &&
        mainTs.includes("bootTopbar.remove()"),
      "main.ts must open the Card Browser overlay on #boot-search-input mousedown/click and remove #boot-topbar once Dioxus mounts",
    );
  });

  it("keeps loader Retry and Back to Home buttons on one shared geometry contract", () => {
    const loaderCss = fs.readFileSync(
      path.join(WEB_DIR, "styles/loader.css"),
      "utf8",
    );
    const retryTag = html.match(
      /<button[^>]*id="app-loader-retry-btn"[^>]*>/i,
    )?.[0];
    const homeTag = html.match(
      /<a[^>]*id="app-loader-home-link"[^>]*>/i,
    )?.[0];
    assert.ok(retryTag && homeTag, "expected both loader error actions");
    assert.ok(
      retryTag.includes("app-loader-error-action") &&
        homeTag.includes("app-loader-error-action"),
      "both loader error actions must share the app-loader-error-action class",
    );
    assert.equal(
      homeTag.includes("filter-chip"),
      false,
      "Back to Home must not reuse the unrelated filter-chip pill styling",
    );
    assert.ok(
      homeTag.includes("app-loader-error-secondary") &&
        retryTag.includes("primary-btn"),
      "Retry must remain primary and Back to Home must use the shared secondary action style",
    );
    for (const prop of [
      "height: 2.25rem;",
      "min-height: 2.25rem;",
      "margin: 0;",
      "padding: 0.5rem 0.95rem;",
      "border-radius: 8px;",
      "appearance: none;",
      "-webkit-appearance: none;",
      "font-family: inherit;",
      "font-size: 0.82rem;",
      "line-height: 1.25;",
    ]) {
      assert.ok(
        loaderCss.includes(prop),
        `loader.css shared error action contract missing ${prop}`,
      );
    }
  });

  it("lets users click outside #app-loader or press Escape to return to Home while loading continues in the background", () => {
    assert.ok(
      mainTs.includes("export function dismissLoaderToHome") &&
        mainTs.includes("resolveLoaderKeyAction") &&
        mainTs.includes("shouldDismissLoaderOnBackdropClick") &&
        mainTs.includes('els.root.dataset.backdrop = "home"'),
      "main.ts must wire backdrop click + Escape dismissal back to Home with translucent home backdrop",
    );
  });

  it("uses YGO Card Compiler branding consistently across HTML, loader, manifest, icons, and WASM shell with zero stale Card Explorer brand strings", () => {
    const manifest = fs.readFileSync(
      path.resolve(WEB_DIR, "public/site.webmanifest"),
      "utf8",
    );
    const faviconSvg = fs.readFileSync(
      path.resolve(WEB_DIR, "public/favicon.svg"),
      "utf8",
    );
    const logoSvg = fs.readFileSync(
      path.resolve(WEB_DIR, "public/logo.svg"),
      "utf8",
    );
    const appRs = fs.readFileSync(
      path.resolve(WEB_DIR, "../crates/ygo-psct-wasm/src/app.rs"),
      "utf8",
    );

    assert.ok(
      html.includes(
        "<title>YGO Card Compiler — Read Yu-Gi-Oh! Card Effects Clearly</title>",
      ),
      "web/index.html <title> must use YGO Card Compiler",
    );
    assert.ok(
      html.includes("Opening YGO Card Compiler…") &&
        mainTs.includes("Opening YGO Card Compiler…"),
      "boot loader status must use YGO Card Compiler",
    );
    assert.ok(
      html.includes("YGO Card Compiler · Runs locally"),
      "Home footer must use YGO Card Compiler",
    );
    assert.ok(
      manifest.includes('"short_name": "YGO Card Compiler"') &&
        manifest.includes("YGO Card Compiler —"),
      "site.webmanifest must use YGO Card Compiler",
    );
    assert.ok(
      faviconSvg.includes("<title>YGO Card Compiler</title>") &&
        logoSvg.includes("<title>YGO Card Compiler</title>"),
      "SVG emblem titles must use YGO Card Compiler",
    );
    assert.ok(
      appRs.includes('h1 { class: "brand-title", "YGO Card Compiler" }') &&
        appRs.includes('alt: "YGO Card Compiler logo"') &&
        appRs.includes(
          'placeholder: "Search cards by name (click to open Card Browser)..."',
        ),
      "Dioxus AppShell must use YGO Card Compiler branding and unified Card Browser placeholder",
    );

    for (const [label, src] of [
      ["web/index.html", html],
      ["web/src/main.ts", mainTs],
      ["web/public/site.webmanifest", manifest],
      ["web/public/favicon.svg", faviconSvg],
      ["web/public/logo.svg", logoSvg],
      ["crates/ygo-psct-wasm/src/app.rs", appRs],
    ] as const) {
      assert.equal(
        /card explorer/i.test(src),
        false,
        `Stale "Card Explorer" branding string found in ${label}`,
      );
    }
  });

  it("uses authentic first-person voice, keeps copy concise, and avoids AI clichés", () => {
    const homeMatch = html.match(
      /<main\s+id="home-landing"[\s\S]*?<\/main>/i,
    );
    assert.ok(homeMatch, "expected <main id=\"home-landing\">");
    const plainText = stripHtmlTags(homeMatch[0]);
    const lowerText = plainText.toLowerCase();

    assert.ok(
      lowerText.includes("yu-gi-oh! players don't read"),
      "Hero must embrace the 'Yu-Gi-Oh! players don't read' hook",
    );
    assert.ok(
      lowerText.includes("why i built this"),
      "Home page must include the 'Why I built this' personal note",
    );
    assert.ok(
      lowerText.includes("i'm new to modern yu-gi-oh!") &&
        lowerText.includes("overwhelmed"),
      "Origin note must use first-person voice ('I'm new to modern Yu-Gi-Oh!')",
    );
    assert.equal(
      lowerText.includes("new yu-gi-oh! player") ||
        lowerText.includes("made by a new yu-gi-oh! player"),
      false,
      "Origin note must not claim 'new Yu-Gi-Oh! player' or 3rd-person 'Made by a new Yu-Gi-Oh! player'",
    );

    const forbiddenCliches: Array<[string, RegExp]> = [
      ["unlock", /\bunlock\b/i],
      ["elevate", /\belevate\b/i],
      ["supercharge", /\bsupercharge\b/i],
      ["empower", /\bempower\b/i],
      ["effortlessly", /\beffortlessly\b/i],
      ["delve", /\bdelve\b/i],
      ["seamless", /\bseamless\b/i],
    ];
    for (const [label, pattern] of forbiddenCliches) {
      assert.equal(
        pattern.test(plainText),
        false,
        `AI cliché "${label}" found in Home page copy`,
      );
    }

    const forbiddenMarketingTacky: Array<[string, RegExp]> = [
      ["free", /\bfree\b/i],
      ["no account", /no account/i],
      ["free forever", /free forever/i],
    ];
    for (const [label, pattern] of forbiddenMarketingTacky) {
      assert.equal(
        pattern.test(plainText),
        false,
        `Tacky marketing copy "${label}" must not appear on the Home page`,
      );
    }

    // Show, don't tell: keep marketing copy lean (excluding the visual aria-hidden marquee duplicate)
    const homeWithoutHiddenMarquee = homeMatch[0].replace(
      /<div\s+class="home-marquee-group"\s+aria-hidden="true"[\s\S]*?<\/div>/gi,
      " ",
    );
    const homeWithoutSupplemental = homeWithoutHiddenMarquee
      .replace(/<section\s+id="home-how-it-works"[\s\S]*?<\/section>/i, " ")
      .replace(/<section\s+id="home-about-me"[\s\S]*?<\/section>/i, " ");
    const featureMarketingWordCount = stripHtmlTags(homeWithoutSupplemental)
      .split(/\s+/)
      .filter(Boolean).length;
    assert.ok(
      featureMarketingWordCount <= 260,
      `Expected concise hero + feature copy (<= 260 words), got ${featureMarketingWordCount} words`,
    );

    const totalHomeWordCount = stripHtmlTags(homeWithoutHiddenMarquee)
      .split(/\s+/)
      .filter(Boolean).length;
    assert.ok(
      totalHomeWordCount <= 680,
      `Expected concise total Home page copy including How It Works and About Me (<= 680 words), got ${totalHomeWordCount} words`,
    );

    // Avoid repetitive "14,000+" / "14,139" card-count mentions across web/index.html
    const allCardCountMentions = html.match(/14,000\+?|14,139/g) ?? [];
    assert.ok(
      allCardCountMentions.length <= 1,
      `Expected card count (14,000+ / 14,139) to be mentioned at most once across web/index.html, found ${allCardCountMentions.length}: ${allCardCountMentions.join(", ")}`,
    );
  });

  it("includes an honest, balanced 'How It Works & Limitations' section between Custom Card Studio and the closing CTA", () => {
    const studioIdx = html.indexOf("Custom Card Studio");
    const honestyIdx = html.indexOf('id="home-how-it-works"');
    const closingIdx = html.indexOf('class="home-closing"');
    assert.ok(
      studioIdx !== -1 &&
        honestyIdx > studioIdx &&
        closingIdx > honestyIdx,
      "#home-how-it-works must sit cleanly between Custom Card Studio and .home-closing",
    );

    const honestyMatch = html.match(
      /<section\s+id="home-how-it-works"[\s\S]*?<\/section>/i,
    );
    assert.ok(honestyMatch, "expected #home-how-it-works section");
    const honestyHtml = honestyMatch[0];
    const honestyText = stripHtmlTags(honestyHtml).toLowerCase();

    assert.ok(
      honestyText.includes("reads the actual english text printed on a card") &&
        honestyText.includes("grammar and yu-gi-oh! rules"),
      "How It Works section must clearly explain that it reads printed English text using grammar and Yu-Gi-Oh! rules",
    );
    assert.ok(
      honestyText.includes("natural english") &&
        honestyText.includes("nowhere near a solved problem") &&
        honestyText.includes("simulators") &&
        honestyText.includes("hand-write custom code"),
      "How It Works section must explain why parsing natural English is unsolved and how simulators hand-write custom code",
    );
    assert.ok(
      honestyText.includes("test harness") &&
        honestyText.includes("edopro lua card scripts") &&
        honestyText.includes("simulator engine actually does"),
      "How It Works section must explain the EDOPro Lua script test harness honestly",
    );
    assert.ok(
      honestyText.includes("errors in both the tests and this app") &&
        honestyText.includes("2011") &&
        honestyText.includes("psct era") &&
        honestyText.includes("standardized"),
      "How It Works section must candidly admit errors in both tests and app plus pre-2011 PSCT era caveats",
    );
    assert.ok(
      honestyText.includes("fairly good job for most cards") &&
        honestyText.includes("edge cases still happen") &&
        honestyText.includes("original printed card text"),
      "How It Works section must end on a grounded note about coverage, edge cases, and showing original printed text",
    );
    assert.ok(
      honestyText.includes("written in rust") &&
        honestyText.includes("webassembly") &&
        honestyText.includes("blazingly fast") &&
        honestyText.includes("right in your browser"),
      "How It Works section must highlight that the app is written in Rust and compiled to WebAssembly so it runs blazingly fast right in your browser",
    );
    assert.equal(
      html.toLowerCase().includes("zero server round-trips"),
      false,
      'Home page must not claim "zero server round-trips"',
    );
    assert.ok(
      honestyHtml.includes("1. Reads the Printed English") &&
        honestyHtml.includes("2. Checked Against EDOPro Scripts") &&
        honestyHtml.includes("3. Honest Limits &amp; Older Cards") &&
        honestyHtml.includes("4. Powered by Rust &amp; WebAssembly") &&
        honestyHtml.includes('data-tone="speed"') &&
        honestyHtml.includes('data-reveal="left"') &&
        honestyHtml.includes('data-reveal="right"'),
      "How It Works section must render the 4-pillar 2x2 visual cards (including Rust & WebAssembly) with directional data-reveal animations",
    );
    assert.ok(
      homeCssFile.includes(".home-honesty-pillars") &&
        homeCssFile.includes("repeat(2, minmax(0, 1fr))") &&
        (homeCssFile.includes('.home-honesty-card[data-tone="speed"]') ||
          homeCssFile.includes('&[data-tone="speed"]')),
      "web/home.css must lay out the 4 honesty pillars in a balanced 2x2 desktop grid with dedicated speed tone styling",
    );
    assert.equal(
      honestyText.includes("built on rules, not hand-coded card scripts") ||
        honestyText.includes("without hand-writing a separate script"),
      false,
      "How It Works section must use simple plain-English framing rather than clunky script wording",
    );
  });

  it("includes a simple, clean first-person 'About Me' section (#home-about-me) between #home-how-it-works and .home-closing with no timeline or bullet gimmicks", () => {
    const honestyIdx = html.indexOf('id="home-how-it-works"');
    const aboutIdx = html.indexOf('id="home-about-me"');
    const closingIdx = html.indexOf('class="home-closing"');
    assert.ok(
      honestyIdx !== -1 &&
        aboutIdx > honestyIdx &&
        closingIdx > aboutIdx,
      "#home-about-me must sit cleanly at the bottom of #home-landing between #home-how-it-works and .home-closing",
    );

    const aboutMatch = html.match(
      /<section\s+id="home-about-me"[\s\S]*?<\/section>/i,
    );
    assert.ok(aboutMatch, "expected #home-about-me section");
    const aboutHtml = aboutMatch[0];
    const aboutText = stripHtmlTags(aboutHtml).toLowerCase();

    // Simple, clean editorial panel: NO timeline, NO bullet/ordered lists, NO milestone cards or pill tags
    assert.equal(
      /<(?:ul|ol|li)\b/i.test(aboutHtml),
      false,
      "#home-about-me must not contain bullet or ordered lists",
    );
    assert.equal(
      /timeline|milestone|home-journey|home-about-tag/i.test(aboutHtml) ||
        /home-journey|home-about-tag/i.test(css),
      false,
      "#home-about-me must not contain timeline, milestone card, or tag-pill markup/CSS",
    );

    const paragraphMatches =
      aboutHtml.match(/<p\b[^>]*class="home-about-copy"[^>]*>[\s\S]*?<\/p>/gi) ??
      [];
    assert.ok(
      paragraphMatches.length >= 2 && paragraphMatches.length <= 3,
      `Expected 2–3 clean prose paragraphs inside #home-about-me, found ${paragraphMatches.length}`,
    );

    // Compacted origin story + authentic first-person story beats woven naturally
    assert.ok(
      aboutText.includes("about me") &&
        aboutText.includes("why i built this") &&
        aboutText.includes("anime") &&
        aboutText.includes("trading cards") &&
        aboutText.includes("playground"),
      "About Me must capture loving the Yu-Gi-Oh! anime, trading cards, playing on the playground, and 'Why I built this'",
    );
    assert.ok(
      aboutText.includes("i'm new to modern yu-gi-oh!") &&
        aboutText.includes("overwhelmed") &&
        aboutText.includes("walls of tiny") &&
        aboutText.includes("colons vs. semicolons") &&
        aboutText.includes("guessing what searches what") &&
        aboutText.includes("re-reading") &&
        aboutText.includes("built what i wished i had"),
      "About Me must compact the personal origin story ('I'm new to modern Yu-Gi-Oh!', walls of tiny card text, colons vs. semicolons, guessing what searches what, re-reading, built what I wished I had)",
    );
    assert.ok(
      aboutText.includes("gx era"),
      "About Me must mention stepping away before the GX era",
    );
    assert.ok(
      aboutText.includes("master duel") && aboutText.includes("archetypes"),
      "About Me must mention returning via Master Duel and running into modern cards and archetypes",
    );
    assert.ok(
      aboutText.includes("meta") &&
        aboutText.includes("solitaire") &&
        aboutText.includes("learn"),
      "About Me must capture frustration with the meta, opponents playing solitaire, and building something to learn cards",
    );
    assert.ok(
      aboutText.includes("ygo card compiler") &&
        aboutText.includes("less intimidating"),
      "About Me must connect building YGO Card Compiler to making the game less intimidating",
    );

    // Zero machine-learning / programming bio mentions anywhere in web/index.html
    const fullHtmlText = stripHtmlTags(html);
    for (const [label, pattern] of [
      ["programming", /\bprogramming\b/i],
      ["machine learning", /\bmachine learning\b/i],
      ["natural language processing", /\bnatural language processing\b/i],
    ] as Array<[string, RegExp]>) {
      assert.equal(
        pattern.test(fullHtmlText),
        false,
        `Bio mention "${label}" must not appear anywhere in web/index.html`,
      );
    }

    // Concise word budget for #home-about-me itself
    const aboutWordCount = aboutText.split(/\s+/).filter(Boolean).length;
    assert.ok(
      aboutWordCount >= 90 && aboutWordCount <= 185,
      `Expected concise 2–3 paragraph #home-about-me prose (90–185 words), got ${aboutWordCount} words`,
    );

    // Clean dark-glass panel styling with subtle reveal
    assert.ok(
      aboutHtml.includes('class="home-about-panel"') &&
        aboutHtml.includes('data-reveal="up"') &&
        homeCssFile.includes(".home-about-rail") &&
        homeCssFile.includes(".home-about-panel"),
      "web/home.css and web/index.html must style #home-about-me as a clean dark-glass editorial panel",
    );

    // Zero jargon or repeated card-count strings inside #home-about-me
    for (const [label, pattern] of [
      ["PSCT", /\bpsct\b/i],
      ["NER", /\bner\b/i],
      ["AST", /\bast\b/i],
      ["corpus", /\bcorpus\b/i],
      ["14,000+", /14,000\+?|14,139/],
    ] as Array<[string, RegExp]>) {
      assert.equal(
        pattern.test(aboutText),
        false,
        `Forbidden term "${label}" must not appear inside #home-about-me`,
      );
    }
  });

  it("removes #home-live-demo and standalone .home-origin* markup/CSS completely so Hero flows straight into Chapter 01", () => {
    assert.equal(
      html.includes("home-live-demo") ||
        css.includes("home-demo") ||
        mainTs.includes("initHomeLiveDemo"),
      false,
      "#home-live-demo and all its CSS/JS must be completely removed",
    );

    const originLeakRe =
      /home-origin|home-chapter-origin|home-chapter-rail-origin|home-story-heading|home-chapter-subtitle/;
    assert.equal(
      originLeakRe.test(html) ||
        originLeakRe.test(homeCssFile) ||
        originLeakRe.test(css),
      false,
      "Zero leftover .home-origin* / #home-origin / #home-story-heading / .home-chapter-subtitle markup or CSS may remain",
    );

    // Hero + Marquee flows directly into Feature Chapter 01 (`#home-ch-01`)
    const heroCloseIdx = html.indexOf("</section>", html.indexOf('class="home-hero"'));
    const nextSectionMatch = html
      .slice(heroCloseIdx + "</section>".length)
      .match(/<section\b[^>]*>[\s\S]*?<\/section>/i);
    assert.ok(nextSectionMatch, "expected Feature Chapter 01 right after Hero");
    assert.ok(
      nextSectionMatch[0].includes('id="home-ch-01"') &&
        nextSectionMatch[0].includes("01 · Instant Matches") &&
        nextSectionMatch[0].includes("/images/home/dragoon/card-matches.webp") &&
        !nextSectionMatch[0].toLowerCase().includes("why i built this"),
      "Hero section must flow straight into Feature Chapter 01 without an origin note attached",
    );
  });

  it("contains ZERO insider/technical jargon in hero, topbar, loader, feature captions, and meta copy", () => {
    const titleMatch = html.match(/<title>([\s\S]*?)<\/title>/i);
    const metaDescMatch = html.match(
      /<meta[^>]+name="description"[^>]+content="([^"]*)"/i,
    );
    const htmlWithoutHonesty = html.replace(
      /<section\s+id="home-how-it-works"[\s\S]*?<\/section>/i,
      " ",
    );
    const nonHonestyCopy = [
      titleMatch?.[1] ?? "",
      metaDescMatch?.[1] ?? "",
      stripHtmlTags(htmlWithoutHonesty),
    ].join(" ");

    const forbiddenEverywhere: Array<[string, RegExp]> = [
      ["Problem-Solving Card Text", /problem-solving card text/i],
      ["NER", /\bner\b/i],
      ["AST", /\bast\b/i],
      ["corpus", /\bcorpus\b/i],
    ];
    const fullVisibleCopy = [
      titleMatch?.[1] ?? "",
      metaDescMatch?.[1] ?? "",
      stripHtmlTags(html),
    ].join(" ");
    for (const [label, pattern] of forbiddenEverywhere) {
      assert.equal(
        pattern.test(fullVisibleCopy),
        false,
        `Forbidden jargon "${label}" found in user-facing web/index.html copy`,
      );
    }

    // PSCT is only permitted inside #home-how-it-works (plain-English pre-2011 era caveat)
    assert.equal(
      /\bpsct\b/i.test(nonHonestyCopy),
      false,
      'Jargon "PSCT" must not appear in hero, topbar, loader, meta, or feature showcase copy',
    );
  });

  it("has NO dedicated button or link to Red-Eyes Dark Dragoon (/card/37818794)", () => {
    assert.equal(
      html.includes("/card/37818794"),
      false,
      "Red-Eyes Dark Dragoon must appear only inside feature screenshots, never as a CTA button/link",
    );
  });

  it("uses strict alternating side-by-side split-rail rows across all 7 feature chapters (including Card Browser & Duelist Bootcamp) with zero spotlight classes, accurate alt texts, left-aligned chapter CTA, mobile full-width CTA, /bootcamp SPA CTA, and hero marquee entry", () => {
    const ch05Idx = html.indexOf('id="home-ch-05"');
    const ch06Idx = html.indexOf('id="home-ch-06"');
    const ch06LessonIdx = html.indexOf('id="home-ch-06-lesson"');
    const honestyIdx = html.indexOf('id="home-how-it-works"');
    assert.ok(
      ch05Idx !== -1 &&
        ch06Idx > ch05Idx &&
        ch06LessonIdx > ch06Idx &&
        honestyIdx > ch06LessonIdx,
      "#home-ch-06 (Bootcamp Overview) and #home-ch-06-lesson (Interactive Lessons) must sit on two separate chapters strictly after #home-ch-05 and strictly before #home-how-it-works",
    );

    // Cramped 2-column gallery & centered spotlight markup/CSS must be completely removed
    for (const forbidden of [
      "home-bootcamp-gallery",
      "home-bootcamp-figure",
      "home-bootcamp-caption",
      "home-chapter-spotlight",
      "home-chapter-spotlight-rail",
      "home-chapter-copy-center",
      "home-chapter-stage-wide",
    ]) {
      assert.equal(
        html.includes(forbidden) || homeCssFile.includes(forbidden),
        false,
        `Obsolete selector "${forbidden}" must not exist in web/index.html or web/styles/landing.css`,
      );
    }

    // Enforce strict alternating split-rail parity and .home-chapter-alt banding across all 7 feature rows
    const expectedFeatureRows = [
      { id: "home-ch-01", stem: "card-matches", flipped: false },
      { id: "home-ch-02", stem: "board-playthrough", flipped: true },
      { id: "home-ch-03", stem: "archetype-explorer", flipped: false },
      { id: "home-ch-04", stem: "card-browser", flipped: true },
      { id: "home-ch-05", stem: "custom-studio", flipped: false },
      { id: "home-ch-06", stem: "duelist-bootcamp", flipped: true },
      { id: "home-ch-06-lesson", stem: "duelist-bootcamp-lesson", flipped: false },
    ] as const;

    let prevSectionPos = -1;
    for (const row of expectedFeatureRows) {
      const sectionRe = new RegExp(
        `<section\\b[^>]*aria-labelledby="${row.id}"[^>]*>[\\s\\S]*?<\\/section>`,
        "i",
      );
      const match = html.match(sectionRe);
      assert.ok(match, `expected <section aria-labelledby="${row.id}">`);
      const sectionPos = match.index ?? -1;
      assert.ok(
        sectionPos > prevSectionPos,
        `feature chapter ${row.id} must appear strictly in order`,
      );
      prevSectionPos = sectionPos;

      const secHtml = match[0];
      const openSectionTag = secHtml.match(/^<section\b[^>]*>/i)?.[0] ?? "";
      const secClasses = new Set(
        (parseHtmlAttributes(openSectionTag).get("class") ?? "")
          .split(/\s+/)
          .filter(Boolean),
      );
      assert.equal(
        secClasses.has("home-chapter"),
        true,
        `${row.id} must have .home-chapter`,
      );
      assert.equal(
        secClasses.has("home-chapter-alt"),
        row.flipped,
        `${row.id} .home-chapter-alt banding must strictly alternate (expected ${row.flipped})`,
      );

      const railOpenTag =
        secHtml.match(/<div\b[^>]*class="[^"]*home-chapter-rail[^"]*"[^>]*>/i)?.[0] ??
        "";
      assert.ok(railOpenTag, `${row.id} must use .home-chapter-rail`);
      const railClasses = new Set(
        (parseHtmlAttributes(railOpenTag).get("class") ?? "")
          .split(/\s+/)
          .filter(Boolean),
      );
      assert.equal(
        railClasses.has("home-chapter-rail-flip"),
        row.flipped,
        `${row.id} .home-chapter-rail-flip must strictly alternate (expected ${row.flipped})`,
      );

      const copyTag =
        secHtml.match(/<div\b[^>]*class="[^"]*home-chapter-copy[^"]*"[^>]*>/i)?.[0] ??
        "";
      assert.ok(copyTag, `${row.id} must have .home-chapter-copy`);
      assert.equal(
        parseHtmlAttributes(copyTag).get("data-reveal"),
        row.flipped ? "right" : "left",
        `${row.id} copy data-reveal must match side-by-side rail direction`,
      );
      assert.ok(
        secHtml.includes('<div class="home-parallax-layer" data-parallax="copy">'),
        `${row.id} copy children must be wrapped in .home-parallax-layer[data-parallax="copy"]`,
      );

      const stageTag =
        secHtml.match(/<div\b[^>]*class="[^"]*home-chapter-stage[^"]*"[^>]*>/i)?.[0] ??
        "";
      assert.ok(stageTag, `${row.id} must have .home-chapter-stage`);
      assert.equal(
        parseHtmlAttributes(stageTag).get("data-reveal"),
        row.flipped ? "left" : "right",
        `${row.id} stage data-reveal must match side-by-side rail direction`,
      );

      const rowImgs = Array.from(secHtml.matchAll(/<img\b[^>]*>/gi)).map((m) =>
        parseHtmlAttributes(m[0]),
      );
      assert.equal(
        rowImgs.length,
        1,
        `${row.id} must render exactly 1 full-scale screenshot`,
      );
      const expectedRowBase = (HOME_THEMED_STEMS as readonly string[]).includes(
        row.stem,
      )
        ? "/images/home/dragoon"
        : "/images/home";
      assert.equal(
        rowImgs[0].get("src"),
        `${expectedRowBase}/${row.stem}.webp`,
        `${row.id} must render ${expectedRowBase}/${row.stem}.webp`,
      );
      assert.equal(
        rowImgs[0].get("sizes"),
        "(max-width: 720px) calc(100vw - 32px), (max-width: 1120px) 92vw, 70vw",
        `${row.id} must use the split-rail responsive sizes contract`,
      );
      assert.equal(
        secHtml.includes("3200w"),
        false,
        `${row.id} split-rail chapter must not reference unused 3200w srcset candidates`,
      );
    }

    const ch06Match = html.match(
      /<section\b[^>]*aria-labelledby="home-ch-06"[^>]*>[\s\S]*?<\/section>/i,
    );
    assert.ok(
      ch06Match,
      'expected <section aria-labelledby="home-ch-06"> for Duelist Bootcamp overview',
    );
    const ch06Html = ch06Match[0];
    assert.ok(
      ch06Html.includes("06 · Duelist Bootcamp") &&
        ch06Html.includes("/images/home/duelist-bootcamp.avif") &&
        ch06Html.includes("/images/home/duelist-bootcamp.webp") &&
        !ch06Html.includes("duelist-bootcamp-lesson"),
      "Chapter 06 row 1 must render the split-rail stage exclusively for duelist-bootcamp",
    );

    const ch06LessonMatch = html.match(
      /<section\b[^>]*aria-labelledby="home-ch-06-lesson"[^>]*>[\s\S]*?<\/section>/i,
    );
    assert.ok(
      ch06LessonMatch,
      'expected <section aria-labelledby="home-ch-06-lesson"> for Duelist Bootcamp interactive lessons row',
    );
    const ch06LessonHtml = ch06LessonMatch[0];
    assert.ok(
      ch06LessonHtml.includes("/images/home/duelist-bootcamp-lesson.avif") &&
        ch06LessonHtml.includes("/images/home/duelist-bootcamp-lesson.webp") &&
        !ch06LessonHtml.includes('"/images/home/duelist-bootcamp.webp"'),
      "Chapter 06 row 2 must render a dedicated split-rail stage exclusively for duelist-bootcamp-lesson",
    );

    const ch06Text = stripHtmlTags(ch06Html);
    assert.match(
      ch06Text,
      /one-stop shop/i,
      `Chapter 06 copy must communicate that Duelist Bootcamp is a one-stop shop to learn anything about Yu-Gi-Oh!: "${ch06Text}"`,
    );
    assert.match(
      ch06Text,
      /learn anything about Yu-Gi-Oh!/i,
      `Chapter 06 copy must state visitors can learn anything about Yu-Gi-Oh!: "${ch06Text}"`,
    );
    assert.match(
      ch06Text,
      /search for any term or concept/i,
      `Chapter 06 copy must tell visitors they can search for any term or concept to learn more: "${ch06Text}"`,
    );
    assert.ok(
      /6 modules/i.test(ch06Text) &&
        /38 visual lessons/i.test(ch06Text) &&
        /140 glossary terms/i.test(ch06Text),
      `Chapter 06 copy must preserve curriculum scope (6 modules, 38 visual lessons, 140 glossary terms): "${ch06Text}"`,
    );

    const overviewImg = parseHtmlAttributes(
      ch06Html.match(/<img\b[^>]*>/i)?.[0] ?? "",
    );
    const overviewAlt = overviewImg.get("alt") ?? "";
    assert.ok(
      /overview|home/i.test(overviewAlt) &&
        /search/i.test(overviewAlt) &&
        /curriculum modules/i.test(overviewAlt) &&
        !/all 6 curriculum modules/i.test(overviewAlt),
      `Chapter 06 overview screenshot alt must accurately describe visible content without claiming all 6 modules are fully shown: "${overviewAlt}"`,
    );

    const lessonImg = parseHtmlAttributes(
      ch06LessonHtml.match(/<img\b[^>]*>/i)?.[0] ?? "",
    );
    const lessonAlt = lessonImg.get("alt") ?? "";
    assert.ok(
      /tutorial|lesson/i.test(lessonAlt) && /chain/i.test(lessonAlt),
      `Chapter 06 tutorial screenshot alt must describe the interactive Chains tutorial lesson: "${lessonAlt}"`,
    );

    // Accurate alt texts for Ch. 02 (Dragoon Effect #4) and Ch. 04 (Card Browser with Filters + Red-Eyes Slash Dragon)
    const allHomeImgs = Array.from(html.matchAll(/<img\b[^>]*>/gi)).map((m) =>
      parseHtmlAttributes(m[0]),
    );
    const boardImg = allHomeImgs.find(
      (attrs) =>
        attrs.get("src") === "/images/home/dragoon/board-playthrough.webp",
    );
    assert.ok(boardImg, "expected board-playthrough.webp <img>");
    const boardAlt = boardImg.get("alt") ?? "";
    assert.ok(
      /negate activation/i.test(boardAlt) &&
        /1000 atk/i.test(boardAlt) &&
        !/destroy-and-burn/i.test(boardAlt) &&
        !/discard/i.test(boardAlt),
      `board-playthrough.webp alt must describe Dragoon Effect #4 resolution step (negate activation, destroy, gain 1000 ATK) without claiming it plays the discard cost: "${boardAlt}"`,
    );

    const browserImg = allHomeImgs.find(
      (attrs) => attrs.get("src") === "/images/home/dragoon/card-browser.webp",
    );
    assert.ok(browserImg, "expected card-browser.webp <img>");
    const browserAlt = browserImg.get("alt") ?? "";
    assert.ok(
      /filters/i.test(browserAlt) && /Red-Eyes Slash Dragon/i.test(browserAlt),
      `card-browser.webp alt must describe open filters and Red-Eyes Slash Dragon hover summary: "${browserAlt}"`,
    );

    // Left-aligned chapter CTA inside .home-chapter-copy + mobile (<= 680px) full-width CTA actions rule
    assert.match(
      homeCssFile,
      /\.home-chapter-copy\s+\.home-chapter-actions\s*\{\s*justify-content:\s*flex-start;\s*\}/,
      ".home-chapter-copy .home-chapter-actions must left-align CTA buttons with split-rail copy",
    );
    const mobile680Blocks = Array.from(
      homeCssFile.matchAll(/@media\s*\(max-width:\s*680px\)\s*\{[\s\S]*?\n\}/g),
    ).map((m) => m[0]);
    assert.ok(
      mobile680Blocks.length > 0,
      "expected @media (max-width: 680px) block",
    );
    assert.ok(
      mobile680Blocks.some((block) =>
        /:is\([^)]*\.home-hero-actions[^)]*\.home-chapter-actions[^)]*\.home-closing-actions[^)]*\)\s*\{\s*width:\s*100%;\s*\}/.test(
          block,
        ),
      ),
      "@media (max-width: 680px) must set width: 100% on .home-chapter-actions alongside .home-hero-actions and .home-closing-actions",
    );

    const ctaMatch = ch06Html.match(
      /<a\b[^>]*id="home-bootcamp-cta"[^>]*>[\s\S]*?<\/a>/i,
    );
    assert.ok(ctaMatch, "expected #home-bootcamp-cta link inside Chapter 06");
    const ctaAttrs = parseHtmlAttributes(ctaMatch[0]);
    assert.equal(
      extractInternalSpaHref({
        target: ctaAttrs.get("target"),
        getAttribute: (name: string) => ctaAttrs.get(name) ?? null,
        hasAttribute: (name: string) => ctaAttrs.has(name),
      }),
      "/bootcamp",
      "Chapter 06 CTA must route cleanly via SPA to /bootcamp",
    );

    // Both visible and aria-hidden hero marquee groups must list Duelist Bootcamp
    const marqueeGroups = Array.from(
      html.matchAll(
        /<div\s+class="home-marquee-group"[^>]*>[\s\S]*?<\/div>/gi,
      ),
    ).map((m) => m[0]);
    assert.equal(
      marqueeGroups.length,
      2,
      "expected 2 .home-marquee-group blocks in hero marquee",
    );
    for (const [idx, group] of marqueeGroups.entries()) {
      assert.ok(
        group.includes("Duelist Bootcamp"),
        `hero .home-marquee-group #${idx + 1} must include Duelist Bootcamp`,
      );
    }
  });

  it("ships all 8 crisp responsive 800x450 + 1600x900 (+ 3200x1800 HiDPI for wide spotlight stages) AVIF + WebP <picture> screenshots under compact file-size budgets with strict fallback contracts and runtime recovery", () => {
    const homeMatch = html.match(
      /<main\s+id="home-landing"[\s\S]*?<\/main>/i,
    );
    assert.ok(homeMatch, 'expected <main id="home-landing">');
    const homeHtml = homeMatch[0];

    const pictureBlocks = Array.from(
      homeHtml.matchAll(/<picture\b[^>]*>[\s\S]*?<\/picture>/gi),
    ).map((m) => parsePictureBlock(m[0]));
    assert.equal(
      pictureBlocks.length,
      EXPECTED_SCREENSHOT_STEMS.length,
      `expected exactly ${EXPECTED_SCREENSHOT_STEMS.length} <picture> feature screenshots inside #home-landing`,
    );

    const imgTags = Array.from(homeHtml.matchAll(/<img\b[^>]*>/gi)).map(
      (m) => m[0],
    );
    assert.equal(
      imgTags.length,
      EXPECTED_SCREENSHOT_STEMS.length,
      `expected exactly ${EXPECTED_SCREENSHOT_STEMS.length} <img> tags inside #home-landing`,
    );

    const parseSrcsetCandidates = (
      raw: string,
    ): Array<{ url: string; width: number }> =>
      raw
        .split(",")
        .map((entry) => entry.trim())
        .filter(Boolean)
        .map((entry) => {
          const m = entry.match(/^(\S+)\s+(\d+)w$/);
          assert.ok(m, `invalid srcset candidate "${entry}" in "${raw}"`);
          return { url: m[1], width: Number(m[2]) };
        });

    // 1. Verify strict HTML <picture> responsive srcset + fallback contract on EVERY <picture> block
    const seenStems = new Set<string>();
    const avifSupportedBrowser = new Set(["image/avif", "image/webp"]);
    const webpOnlyBrowser = new Set(["image/webp"]);

    for (const picture of pictureBlocks) {
      assert.equal(
        picture.sources.length,
        1,
        `expected exactly 1 <source> inside <picture>, got ${picture.sources.length}: ${picture.raw}`,
      );
      assert.equal(
        picture.imgs.length,
        1,
        `expected exactly 1 <img> inside <picture>, got ${picture.imgs.length}: ${picture.raw}`,
      );

      const source = picture.sources[0];
      const img = picture.imgs[0];

      // HTML <picture> requires <source> to appear strictly BEFORE <img>.
      assert.ok(
        source.index >= 0 && img.index > source.index,
        `<source> must appear strictly before <img> inside <picture>: ${picture.raw}`,
      );

      // No invalid `media` attribute and exact `type="image/avif"`
      assert.equal(
        source.attrs.has("media"),
        false,
        `<source> must not carry a media query that can block AVIF selection or fallback: ${source.raw}`,
      );
      assert.equal(
        source.attrs.get("type"),
        "image/avif",
        `<source> must declare exact type="image/avif": ${source.raw}`,
      );

      const avifSrcset = source.attrs.get("srcset") ?? "";
      const avifSizes = source.attrs.get("sizes") ?? "";
      const imgSrc = img.attrs.get("src") ?? "";
      const imgSrcset = img.attrs.get("srcset") ?? "";
      const imgSizes = img.attrs.get("sizes") ?? "";

      const webpStemMatch = imgSrc.match(
        /^\/images\/home\/(?:(dragoon)\/)?([a-z0-9-]+)\.webp$/,
      );
      assert.ok(
        webpStemMatch,
        `<img src> must be a clean /images/home/(dragoon/)?<stem>.webp path, got "${imgSrc}"`,
      );
      const subdir = webpStemMatch[1] ?? "";
      const stem = webpStemMatch[2];
      const isThemedStem = (HOME_THEMED_STEMS as readonly string[]).includes(
        stem,
      );
      assert.equal(
        subdir,
        isThemedStem ? "dragoon" : "",
        `static HTML path for "${stem}" must live under ${isThemedStem ? "/images/home/dragoon/" : "/images/home/"}`,
      );
      const urlBase = subdir ? `/images/home/${subdir}` : "/images/home";

      const expectedCandidates = (ext: "avif" | "webp") => {
        const list = [
          {
            url: `${urlBase}/${stem}-800w.${ext}`,
            width: EXPECTED_MOBILE_WIDTH,
          },
          { url: `${urlBase}/${stem}.${ext}`, width: EXPECTED_WIDTH },
        ];
        if (WIDE_HIDPI_SCREENSHOT_STEMS.has(stem)) {
          list.push({
            url: `${urlBase}/${stem}-3200w.${ext}`,
            width: EXPECTED_HIDPI_WIDTH,
          });
        }
        return list;
      };

      assert.deepEqual(
        parseSrcsetCandidates(avifSrcset),
        expectedCandidates("avif"),
        `<source srcset> for "${stem}" must match expected responsive AVIF candidates`,
      );
      assert.deepEqual(
        parseSrcsetCandidates(imgSrcset),
        expectedCandidates("webp"),
        `<img srcset> for "${stem}" must match expected responsive WebP candidates`,
      );
      assert.ok(
        avifSizes.includes("max-width: 720px") && avifSizes === imgSizes,
        `responsive <source sizes> and <img sizes> must match and include mobile breakpoint: source="${avifSizes}" img="${imgSizes}"`,
      );
      if (WIDE_HIDPI_SCREENSHOT_STEMS.has(stem)) {
        assert.ok(
          avifSizes.includes("min(94vw, 1600px)"),
          `wide HiDPI spotlight "${stem}" sizes must match desktop stage cap min(94vw, 1600px): "${avifSizes}"`,
        );
      }

      assert.equal(
        seenStems.has(stem),
        false,
        `duplicate screenshot stem "${stem}" found in #home-landing`,
      );
      seenStems.add(stem);

      assert.equal(
        img.attrs.get("width"),
        String(EXPECTED_WIDTH),
        `${stem}.webp must declare width="${EXPECTED_WIDTH}"`,
      );
      assert.equal(
        img.attrs.get("height"),
        String(EXPECTED_HEIGHT),
        `${stem}.webp must declare height="${EXPECTED_HEIGHT}"`,
      );
      assert.ok(
        (img.attrs.get("alt") ?? "").length >= 10,
        `${stem}.webp must have descriptive alt text`,
      );

      // Native browser <picture> selection contract:
      // - AVIF-capable browser selects /images/home/(dragoon/)?<stem>-800w.avif (or 1600w / 3200w)
      // - Non-AVIF browser skips <source type="image/avif"> and falls back to /images/home/(dragoon/)?<stem>.webp
      assert.equal(
        selectPictureCandidateSrc(picture, avifSupportedBrowser),
        `${urlBase}/${stem}-800w.avif`,
      );
      assert.equal(
        selectPictureCandidateSrc(picture, webpOnlyBrowser),
        `${urlBase}/${stem}.webp`,
      );

      // Hero <head> preload imagesrcset template must stay in exact 1-to-1 sync with the hero AVIF <source>
      if (stem === "effect-breakdown") {
        assert.match(
          html,
          /`\$\{base\}\/effect-breakdown-800w\.avif 800w, \$\{base\}\/effect-breakdown\.avif 1600w, \$\{base\}\/effect-breakdown-3200w\.avif 3200w`/,
          `<head> preload imagesrcset template must match hero 800w/1600w/3200w AVIF candidates: "${avifSrcset}"`,
        );
      }
    }

    assert.deepEqual(
      Array.from(seenStems).sort(),
      [...EXPECTED_SCREENSHOT_STEMS].sort(),
      `Home <picture> stems must match all ${EXPECTED_SCREENSHOT_STEMS.length} expected screenshots 1-to-1`,
    );

    // 2. Verify binary containers + decoded 16:9 dimensions for 800w, 1600w, and 3200w (wide HiDPI)
    const hasDistImages = fs.existsSync(DIST_HOME_IMAGES_DIR);
    for (const stem of EXPECTED_SCREENSHOT_STEMS) {
      const isAnimatedStem = ANIMATED_SCREENSHOT_STEMS.has(stem);
      const variants: Array<{
        suffix: string;
        width: number;
        height: number;
        maxAvif: number;
        maxWebp: number;
      }> = [
        {
          suffix: "",
          width: EXPECTED_WIDTH,
          height: EXPECTED_HEIGHT,
          maxAvif: isAnimatedStem
            ? MAX_ANIMATED_1600W_AVIF_BYTES
            : MAX_AVIF_BYTES,
          maxWebp: isAnimatedStem
            ? MAX_ANIMATED_1600W_WEBP_BYTES
            : MAX_WEBP_BYTES,
        },
        {
          suffix: "-800w",
          width: EXPECTED_MOBILE_WIDTH,
          height: EXPECTED_MOBILE_HEIGHT,
          maxAvif: isAnimatedStem
            ? MAX_ANIMATED_800W_AVIF_BYTES
            : MAX_800W_AVIF_BYTES,
          maxWebp: isAnimatedStem
            ? MAX_ANIMATED_800W_WEBP_BYTES
            : MAX_800W_WEBP_BYTES,
        },
      ];
      if (WIDE_HIDPI_SCREENSHOT_STEMS.has(stem)) {
        variants.push({
          suffix: "-3200w",
          width: EXPECTED_HIDPI_WIDTH,
          height: EXPECTED_HIDPI_HEIGHT,
          maxAvif: MAX_3200W_AVIF_BYTES,
          maxWebp: MAX_3200W_WEBP_BYTES,
        });
      }

      for (const variant of variants) {
        const relDir = (HOME_THEMED_STEMS as readonly string[]).includes(stem)
          ? "dragoon"
          : "";
        const avifFile = `${stem}${variant.suffix}.avif`;
        const webpFile = `${stem}${variant.suffix}.webp`;
        const avifPath = path.join(HOME_IMAGES_DIR, relDir, avifFile);
        const webpPath = path.join(HOME_IMAGES_DIR, relDir, webpFile);

        assert.ok(fs.existsSync(avifPath), `missing AVIF screenshot: ${avifPath}`);
        assert.ok(fs.existsSync(webpPath), `missing WebP fallback: ${webpPath}`);

        const avifBuf = fs.readFileSync(avifPath);
        const webpBuf = fs.readFileSync(webpPath);

        const avifMeta = parseAvifHeaderAndDimensions(avifBuf);
        assert.equal(
          avifMeta.width,
          variant.width,
          `${avifFile} AVIF ispe width must be ${variant.width}, got ${avifMeta.width}`,
        );
        assert.equal(
          avifMeta.height,
          variant.height,
          `${avifFile} AVIF ispe height must be ${variant.height}, got ${avifMeta.height}`,
        );
        assert.equal(
          avifMeta.width * 9,
          avifMeta.height * 16,
          `${avifFile} must preserve exact 16:9 aspect ratio`,
        );
        assert.ok(
          avifBuf.byteLength <= variant.maxAvif,
          `${avifFile} exceeds compact AVIF budget (${avifBuf.byteLength} > ${variant.maxAvif} bytes)`,
        );

        const webpMeta = parseWebpHeaderAndDimensions(webpBuf);
        assert.equal(
          webpMeta.width,
          variant.width,
          `${webpFile} WebP (${webpMeta.format}) width must be ${variant.width}, got ${webpMeta.width}`,
        );
        assert.equal(
          webpMeta.height,
          variant.height,
          `${webpFile} WebP (${webpMeta.format}) height must be ${variant.height}, got ${webpMeta.height}`,
        );
        assert.equal(
          webpMeta.width * 9,
          webpMeta.height * 16,
          `${webpFile} must preserve exact 16:9 aspect ratio`,
        );
        assert.ok(
          webpBuf.byteLength <= variant.maxWebp,
          `${webpFile} exceeds compact WebP budget (${webpBuf.byteLength} > ${variant.maxWebp} bytes)`,
        );

        if (isAnimatedStem) {
          const manifestSpec = HOME_SCREENSHOT_MANIFEST.find(
            (s) => s.stem === stem,
          );
          assert.ok(
            manifestSpec?.animation,
            `animated stem "${stem}" must declare animation config in manifest`,
          );
          assert.equal(
            manifestSpec.animation.stops.length,
            1,
            `animated stem "${stem}" must loop a single seamless stop without multi-stop scene cuts`,
          );
          const expectedWebpDurations = getExpectedAnimatedFrameDurations(
            manifestSpec.animation,
          );

          assert.equal(
            avifMeta.format,
            "ftyp:avis",
            `${avifFile} must be an animated AVIF sequence (ftyp:avis), got ${avifMeta.format}`,
          );
          assert.equal(
            avifMeta.isAnimated,
            true,
            `${avifFile} must declare an animated AVIF track with ${EXPECTED_ANIMATED_FRAME_COUNT} frames`,
          );
          assert.equal(
            avifMeta.frameCount,
            EXPECTED_ANIMATED_FRAME_COUNT,
            `${avifFile} must contain exactly ${EXPECTED_ANIMATED_FRAME_COUNT} 60fps animation frames over the 1.15s loop, got ${avifMeta.frameCount}`,
          );
          assert.equal(
            avifMeta.frameCount,
            expectedWebpDurations.length,
            `${avifFile} encoded frame count (${avifMeta.frameCount}) must match manifest frame count (${expectedWebpDurations.length})`,
          );
          assert.equal(
            avifMeta.timescale,
            EXPECTED_ANIMATED_AVIF_TIMESCALE,
            `${avifFile} mdhd timescale must be ${EXPECTED_ANIMATED_AVIF_TIMESCALE} for exact 60fps playback, got ${avifMeta.timescale}`,
          );
          assert.equal(
            avifMeta.sampleDeltas?.length,
            avifMeta.frameCount,
            `${avifFile} stts sample delta count must equal frameCount`,
          );
          for (const [idx, delta] of (avifMeta.sampleDeltas ?? []).entries()) {
            assert.equal(
              delta,
              manifestSpec.animation.avifDurationTicks,
              `${avifFile} frame ${idx} stts sample_delta must be ${manifestSpec.animation.avifDurationTicks} (no freeze/hold frames), got ${delta}`,
            );
          }
          assert.equal(
            avifMeta.loopCount,
            0,
            `${avifFile} must repeat infinitely (elst infinite loop flag)`,
          );

          assert.equal(
            webpMeta.format,
            "VP8X",
            `${webpFile} must be an animated VP8X WebP fallback, got ${webpMeta.format}`,
          );
          assert.equal(
            webpMeta.isAnimated,
            true,
            `${webpFile} must set VP8X animation flag and contain multiple ANMF frames`,
          );
          assert.equal(
            webpMeta.frameCount,
            avifMeta.frameCount,
            `${webpFile} frame count (${webpMeta.frameCount}) must match animated ${avifFile} (${avifMeta.frameCount})`,
          );
          assert.equal(
            webpMeta.loopCount,
            0,
            `${webpFile} ANIM chunk must specify infinite looping (loopCount === 0), got ${webpMeta.loopCount}`,
          );

          assert.equal(
            avifMeta.frameDurationsMs.length,
            avifMeta.frameCount,
            `${avifFile} stts sample duration count must equal frameCount`,
          );
          assert.deepEqual(
            webpMeta.frameDurationsMs,
            expectedWebpDurations,
            `${webpFile} encoded per-frame durations must be uniform ${EXPECTED_ANIMATED_WEBP_FRAME_DURATION_MS}ms with zero freeze frames`,
          );
          for (const [idx, dur] of avifMeta.frameDurationsMs.entries()) {
            assert.ok(
              dur >= MIN_ANIMATED_FRAME_DURATION_MS &&
                dur <= MAX_ANIMATED_FRAME_DURATION_MS,
              `${avifFile} frame ${idx} duration (${dur}ms) must stay in [${MIN_ANIMATED_FRAME_DURATION_MS}, ${MAX_ANIMATED_FRAME_DURATION_MS}]ms (60fps, zero freeze frames)`,
            );
          }
          for (const [idx, dur] of webpMeta.frameDurationsMs.entries()) {
            assert.equal(
              dur,
              EXPECTED_ANIMATED_WEBP_FRAME_DURATION_MS,
              `${webpFile} frame ${idx} duration (${dur}ms) must be uniform ${EXPECTED_ANIMATED_WEBP_FRAME_DURATION_MS}ms (no vblank drop or freeze frames)`,
            );
          }
        } else {
          assert.equal(
            avifMeta.isAnimated,
            false,
            `static screenshot ${avifFile} must not be animated`,
          );
          assert.equal(
            webpMeta.isAnimated,
            false,
            `static screenshot ${webpFile} must not be animated`,
          );
        }

        if (hasDistImages) {
          const distAvifPath = path.join(DIST_HOME_IMAGES_DIR, relDir, avifFile);
          const distWebpPath = path.join(DIST_HOME_IMAGES_DIR, relDir, webpFile);
          assert.ok(
            fs.existsSync(distAvifPath),
            `missing built dist AVIF screenshot: ${distAvifPath}`,
          );
          assert.ok(
            fs.existsSync(distWebpPath),
            `missing built dist WebP fallback: ${distWebpPath}`,
          );
          const distAvifBuf = fs.readFileSync(distAvifPath);
          const distWebpBuf = fs.readFileSync(distWebpPath);
          assert.equal(
            distAvifBuf.equals(avifBuf),
            true,
            `dist ${avifFile} must match public/images/home/${avifFile} byte-for-byte`,
          );
          assert.equal(
            distWebpBuf.equals(webpBuf),
            true,
            `dist ${webpFile} must match public/images/home/${webpFile} byte-for-byte`,
          );
        }
      }
    }

    // 3. Verify main.ts wires resilient runtime AVIF -> WebP error recovery
    assert.ok(
      mainTs.includes("initHomePictureFallbacks") &&
        mainTs.includes("fallbackPictureAvifToWebp") &&
        mainTs.includes('img.addEventListener("error"') &&
        mainTs.includes("img.complete && img.naturalWidth === 0"),
      "main.ts must wire initHomePictureFallbacks() with both error listener and eager failed-load recovery",
    );

    // 4. First screenshot prevents preload-scanner leakage on /card/* deep links (loading="lazy" in raw HTML)
    //    while synchronously upgrading to eager + fetchpriority="high" on `/` right when parsed.
    const firstImg = imgTags[0];
    assert.ok(
      firstImg.includes('id="home-hero-img"') &&
        firstImg.includes('loading="lazy"') &&
        homeHtml.includes('heroImg.removeAttribute("loading")') &&
        homeHtml.includes('heroImg.setAttribute("fetchpriority", "high")'),
      'hero screenshot must keep loading="lazy" in raw HTML (preventing /card/* leak) and synchronously upgrade to eager + fetchpriority="high" on /',
    );

    // 5. Remaining screenshots below the fold must use loading="lazy" and decoding="async"
    for (const lazyImg of imgTags.slice(1)) {
      assert.ok(
        lazyImg.includes('loading="lazy"'),
        `below-the-fold screenshot must use loading="lazy": ${lazyImg}`,
      );
      assert.ok(
        lazyImg.includes('decoding="async"'),
        `below-the-fold screenshot must use decoding="async": ${lazyImg}`,
      );
    }
  });

  it("uses smooth eased multi-stop edge-fade masks (no boxy borders), zero screenshot hover effects, real physical movement & scroll parallax, full-screen rails, no Series-10 fonts, and pauses everything off-home", () => {
    const homeCssStart = homeCssFile.indexOf("/* HOME_LANDING_CSS_START");
    const homeCssEnd = homeCssFile.indexOf("/* HOME_LANDING_CSS_END */");
    assert.ok(
      homeCssStart !== -1 && homeCssEnd > homeCssStart,
      "expected bounded HOME_LANDING_CSS block in web/home.css",
    );
    assert.equal(
      css.includes("HOME_LANDING_CSS_START"),
      false,
      "web/styles.css must not duplicate HOME_LANDING_CSS now that it lives in web/home.css",
    );
    const homeCss = homeCssFile.slice(homeCssStart, homeCssEnd);

    assert.ok(homeCss.includes('html[data-boot="app"] #boot-topbar'));
    assert.ok(homeCss.includes('html[data-boot="app"] #home-landing'));
    assert.ok(homeCss.includes('html[data-app-mounted="true"] #boot-topbar'));
    assert.ok(
      homeCss.includes('html[data-app-mounted="true"][data-route="home"]'),
    );

    // 1. Smooth eased multi-stop CSS edge-fade mask present, with bright center (no boxy glass frame)
    assert.ok(
      html.includes('class="home-shot-fade"') &&
        homeCss.includes(".home-shot-fade") &&
        homeCss.includes("mask-image:") &&
        homeCss.includes("-webkit-mask-image:") &&
        homeCss.includes("rgba(0, 0, 0, 0.84)") &&
        homeCss.includes("#000 7%") &&
        homeCss.includes("#000 88.5%"),
      "Home screenshots must use smooth eased multi-stop mask-image feathering while keeping the center 88-92% opaque",
    );
    assert.equal(
      homeCss.includes(".home-stage-frame") ||
        homeCss.includes(".home-stage-rim") ||
        homeCss.includes(".home-stage-sheen"),
      false,
      "Screenshots must fade cleanly into #070a12 without boxy frame borders or sheen overlays",
    );

    // 2. ZERO hover effects on screenshots / showcase stages
    assert.equal(
      /\.home-(?:shot|stage)[^,{]*:hover/.test(homeCss),
      false,
      "Screenshots and showcase stages must have ZERO hover transforms, glows, or effects",
    );

    // 3. Real, visible GPU-composited physical movement above the fold + stylized holographic SVG floating cards
    const floatCardSvgs =
      html.match(/<svg[^>]+class="home-float-card-svg"[\s\S]*?<\/svg>/gi) ?? [];
    assert.equal(
      floatCardSvgs.length,
      4,
      "expected 4 stylized holographic SVG floating card motifs inside the hero backdrop",
    );
    assert.ok(
      html.includes('data-card-theme="fusion"') &&
        html.includes('data-card-theme="spell"') &&
        html.includes('data-card-theme="effect"') &&
        html.includes('data-card-theme="trap"'),
      "expected distinct Yu-Gi-Oh! archetype card themes (fusion, spell, effect, trap) on floating cards",
    );
    assert.equal(
      html.includes("home-float-card-lines") ||
        homeCss.includes(".home-float-card-lines"),
      false,
      "plain wireframe .home-float-card-lines boxes must be replaced with stylized holographic card motifs",
    );

    assert.ok(
      html.includes("home-float-card") &&
        html.includes("home-hero-rail") &&
        html.includes("home-marquee-track") &&
        html.includes("home-hero-levitate") &&
        homeCss.includes("@keyframes home-float-card-a") &&
        homeCss.includes("@keyframes home-rail-glide") &&
        homeCss.includes("@keyframes home-hero-levitate") &&
        homeCss.includes("@keyframes home-marquee-scroll"),
      "Home hero must include visible continuous physical movement (levitating hero centerpiece, infinite kinetic marquee ribbon, stylized holographic cards, gliding light rails)",
    );

    // Directional sliding reveals + crisp integer-pixel rAF-throttled scroll parallax (NO blurry scale/rotateX on screenshots)
    assert.ok(
      html.includes('data-reveal="left"') &&
        html.includes('data-reveal="right"') &&
        html.includes('data-reveal="up"') &&
        html.includes("data-parallax=") &&
        homeCss.includes("transform: translate3d(0, var(--scroll-y, 0px), 0);") &&
        mainTs.includes("initHomeScrollParallax") &&
        mainTs.includes("Math.round(rawOffset") &&
        mainTs.includes("--scroll-y") &&
        mainTs.includes("removeEventListener"),
      "Home page must wire directional sliding reveals and crisp integer-pixel rAF scroll parallax that detaches off-Home",
    );
    assert.equal(
      homeCss.includes("--scroll-scale") ||
        homeCss.includes("--scroll-tilt") ||
        homeCss.includes("rotateX(") ||
        mainTs.includes("--scroll-scale") ||
        mainTs.includes("--scroll-tilt"),
      false,
      "Showcase screenshots must NOT use blurry fractional scale(...) or rotateX(...) transforms",
    );

    // 4. Full-screen widescreen rails
    assert.ok(
      homeCss.includes("min(96vw, 1920px)") &&
        homeCss.includes("min-height: calc(100svh - 60px)"),
      "Home layout must utilize full-screen viewport width rails and full-viewport hero",
    );

    // 5. Animations disabled off-Home and under prefers-reduced-motion
    assert.ok(
      homeCss.includes('html[data-boot="app"] #home-landing *') &&
        homeCss.includes('html[data-route="app"] #home-landing *') &&
        homeCss.includes("#home-landing[hidden] *"),
      "Home animations must be disabled on non-home app routes and when hidden",
    );
    assert.equal(
      homeCss.includes("#home-landing.hidden"),
      false,
      "dead #home-landing.hidden selector should be removed in favor of the active [hidden] kill-switch",
    );
    assert.ok(
      homeCss.includes("prefers-reduced-motion: reduce"),
      "Home animations and parallax must respect prefers-reduced-motion",
    );

    // 6. Zero Series-10 card @font-face rules or font families anywhere in web/home.css
    const homeCssNoComments = homeCssFile.replace(/\/\*[\s\S]*?\*\//g, "");
    assert.equal(
      /@font-face\s*\{/i.test(homeCssNoComments),
      false,
      "web/home.css must never declare @font-face rules",
    );
    for (const fontName of SERIES10_FONT_FAMILIES) {
      assert.equal(
        homeCssNoComments.includes(fontName),
        false,
        `web/home.css must never reference Series-10 card font "${fontName}"`,
      );
    }
  });

  it("allows user zoom in viewport meta and uses font-display: swap on all Series-10 @font-face rules", () => {
    const viewportMatch = html.match(/<meta\s+name="viewport"[^>]*>/i);
    assert.ok(viewportMatch, "expected <meta name=\"viewport\"> in web/index.html");
    const viewportTag = viewportMatch[0];
    assert.ok(
      viewportTag.includes("width=device-width") &&
        viewportTag.includes("initial-scale=1.0"),
      "viewport meta must preserve width=device-width and initial-scale=1.0",
    );
    assert.equal(
      /user-scalable\s*=\s*no/i.test(viewportTag),
      false,
      "viewport meta must NOT contain user-scalable=no (fails Lighthouse Accessibility zoom audit)",
    );
    assert.equal(
      /maximum-scale\s*=\s*1(\.0)?\b/i.test(viewportTag),
      false,
      "viewport meta must NOT contain maximum-scale=1 (fails Lighthouse Accessibility zoom audit)",
    );

    const fontFaceBlocks = css.match(/@font-face\s*\{[^}]*\}/g) ?? [];
    assert.equal(
      fontFaceBlocks.length,
      SERIES10_FONT_FACE_BLOCKS,
      `expected ${SERIES10_FONT_FACE_BLOCKS} Series-10 @font-face rules in web/styles.css`,
    );
    for (const block of fontFaceBlocks) {
      assert.ok(
        /font-display\s*:\s*swap\s*;/i.test(block),
        `every @font-face rule must use font-display: swap; offending block:\n${block}`,
      );
      assert.equal(
        /font-display\s*:\s*block\s*;/i.test(block),
        false,
        `no @font-face rule may use font-display: block; offending block:\n${block}`,
      );
    }

    const robotsPath = path.join(WEB_DIR, "public/robots.txt");
    assert.ok(
      fs.existsSync(robotsPath),
      "web/public/robots.txt must exist so /robots.txt does not fall back to SPA HTML",
    );
    const robotsTxt = fs.readFileSync(robotsPath, "utf8");
    assert.ok(
      /User-agent:\s*\*/i.test(robotsTxt) && /Allow:\s*\//i.test(robotsTxt),
      "web/public/robots.txt must declare User-agent: * and Allow: /",
    );
    assert.ok(
      /Sitemap:\s*https:\/\/ygocardcompiler\.site\/sitemap\.xml/i.test(
        robotsTxt,
      ),
      "web/public/robots.txt must declare the ygocardcompiler.site sitemap URL",
    );
  });

  it("ships GitHub Pages custom-domain config (CNAME, sitemap, canonical/OG URLs, and 404.html SPA fallback)", () => {
    const cnamePath = path.join(WEB_DIR, "public/CNAME");
    assert.ok(fs.existsSync(cnamePath), "web/public/CNAME must exist");
    assert.equal(
      fs.readFileSync(cnamePath, "utf8").trim(),
      "ygocardcompiler.site",
      "web/public/CNAME must pin ygocardcompiler.site",
    );

    const sitemapPath = path.join(WEB_DIR, "public/sitemap.xml");
    assert.ok(
      fs.existsSync(sitemapPath),
      "web/public/sitemap.xml must exist",
    );
    const sitemapXml = fs.readFileSync(sitemapPath, "utf8");
    for (const loc of [
      "https://ygocardcompiler.site/",
      "https://ygocardcompiler.site/bootcamp",
      "https://ygocardcompiler.site/studio",
    ]) {
      assert.ok(
        sitemapXml.includes(`<loc>${loc}</loc>`),
        `sitemap.xml must include ${loc}`,
      );
    }
    assert.ok(
      !sitemapXml.includes("https://ygocardcompiler.site/browse"),
      "sitemap.xml must not advertise the removed /browse route",
    );

    assert.ok(
      html.includes('<link rel="canonical" href="https://ygocardcompiler.site/" />'),
      "web/index.html must declare canonical URL for https://ygocardcompiler.site/",
    );
    assert.ok(
      html.includes('property="og:url" content="https://ygocardcompiler.site/"') &&
        html.includes(
          "https://ygocardcompiler.site/images/home/dragoon/effect-breakdown.webp",
        ),
      "web/index.html must declare OpenGraph URL and preview image on ygocardcompiler.site",
    );

    const distIndexPath = path.join(DIST_DIR, "index.html");
    const dist404Path = path.join(DIST_DIR, "404.html");
    const distCnamePath = path.join(DIST_DIR, "CNAME");
    if (fs.existsSync(distIndexPath)) {
      assert.ok(
        fs.existsSync(dist404Path),
        "web/dist/404.html must be emitted alongside web/dist/index.html for GitHub Pages SPA routing",
      );
      assert.equal(
        fs.readFileSync(dist404Path, "utf8"),
        fs.readFileSync(distIndexPath, "utf8"),
        "web/dist/404.html must match built web/dist/index.html byte-for-byte",
      );
      assert.equal(
        fs.readFileSync(distCnamePath, "utf8").trim(),
        "ygocardcompiler.site",
        "web/dist/CNAME must contain ygocardcompiler.site",
      );
    }
  });

  it("enforces thin SRP entrypoint and strict DRY + SRP boundaries (including Native CSS Nesting) with zero duplicated tokens, keyframes, loader/home selectors, or (media, selector, property) declarations between bundled web/home.css and web/styles.css", () => {
    // 0. `web/home.css` must be a thin SRP entrypoint containing ONLY `@import` directives for the 5 focused partials
    const entryLines = homeEntryCss
      .replace(/\/\*[\s\S]*?\*\//g, "")
      .split(/\r?\n/)
      .map((l) => l.trim())
      .filter(Boolean);
    assert.deepEqual(
      entryLines,
      [
        '@import "./styles/tokens.css";',
        '@import "./styles/base.css";',
        '@import "./styles/shell.css";',
        '@import "./styles/loader.css";',
        '@import "./styles/landing.css";',
      ],
      "web/home.css must remain a thin 5-line SRP entrypoint importing tokens, base, shell, loader, and landing partials",
    );

    interface ParsedCssRule {
      media: string;
      selector: string;
      declarations: Array<{ prop: string; value: string }>;
    }

    const normalizeWs = (s: string): string => s.replace(/\s+/g, " ").trim();

    const splitTopLevel = (input: string, delimiter: string): string[] => {
      const parts: string[] = [];
      let parenDepth = 0;
      let bracketDepth = 0;
      let inStr: string | null = null;
      let start = 0;
      for (let i = 0; i < input.length; i++) {
        const ch = input[i];
        if (inStr) {
          if (ch === inStr && input[i - 1] !== "\\") inStr = null;
          continue;
        }
        if (ch === '"' || ch === "'") {
          inStr = ch;
        } else if (ch === "(") {
          parenDepth++;
        } else if (ch === ")") {
          parenDepth = Math.max(0, parenDepth - 1);
        } else if (ch === "[") {
          bracketDepth++;
        } else if (ch === "]") {
          bracketDepth = Math.max(0, bracketDepth - 1);
        } else if (
          ch === delimiter &&
          parenDepth === 0 &&
          bracketDepth === 0
        ) {
          const seg = input.slice(start, i).trim();
          if (seg) parts.push(seg);
          start = i + 1;
        }
      }
      const tail = input.slice(start).trim();
      if (tail) parts.push(tail);
      return parts;
    };

    const resolveNestedSelectors = (
      parents: string[],
      children: string[],
    ): string[] => {
      if (parents.length === 0) return children;
      const resolved: string[] = [];
      for (const parent of parents) {
        for (const child of children) {
          if (child.includes("&")) {
            resolved.push(normalizeWs(child.replace(/&/g, parent)));
          } else {
            resolved.push(normalizeWs(`${parent} ${child}`));
          }
        }
      }
      return resolved;
    };

    const parseCss = (
      source: string,
    ): { rules: ParsedCssRule[]; keyframes: Set<string> } => {
      const clean = source.replace(/\/\*[\s\S]*?\*\//g, "");
      const rules: ParsedCssRule[] = [];
      const keyframes = new Set<string>();

      const walk = (
        start: number,
        end: number,
        media: string,
        parentSelectors: string[],
      ): void => {
        const directDecls: Array<{ prop: string; value: string }> = [];
        let i = start;

        const pushDeclaration = (rawDecl: string): void => {
          const trimmed = rawDecl.trim();
          if (!trimmed || trimmed.startsWith("@")) return;
          const colonIdx = trimmed.indexOf(":");
          if (colonIdx === -1) return;
          const prop = normalizeWs(trimmed.slice(0, colonIdx)).toLowerCase();
          const value = normalizeWs(trimmed.slice(colonIdx + 1));
          if (prop) directDecls.push({ prop, value });
        };

        while (i < end) {
          while (i < end && /\s/.test(clean[i])) i++;
          if (i >= end) break;

          const itemStart = i;
          let brace = -1;
          let semi = -1;
          let parenDepth = 0;
          let bracketDepth = 0;
          let inStr: string | null = null;

          for (let j = i; j < end; j++) {
            const ch = clean[j];
            if (inStr) {
              if (ch === inStr && clean[j - 1] !== "\\") inStr = null;
              continue;
            }
            if (ch === '"' || ch === "'") {
              inStr = ch;
              continue;
            }
            if (ch === "(") {
              parenDepth++;
            } else if (ch === ")") {
              parenDepth = Math.max(0, parenDepth - 1);
            } else if (ch === "[") {
              bracketDepth++;
            } else if (ch === "]") {
              bracketDepth = Math.max(0, bracketDepth - 1);
            } else if (parenDepth === 0 && bracketDepth === 0) {
              if (ch === "{") {
                brace = j;
                break;
              }
              if (ch === ";") {
                semi = j;
                break;
              }
            }
          }

          if (semi !== -1 && (brace === -1 || semi < brace)) {
            if (parentSelectors.length > 0) {
              pushDeclaration(clean.slice(itemStart, semi));
            }
            i = semi + 1;
            continue;
          }

          if (brace === -1) {
            if (parentSelectors.length > 0) {
              pushDeclaration(clean.slice(itemStart, end));
            }
            break;
          }

          const header = normalizeWs(clean.slice(itemStart, brace));
          let depth = 0;
          let close = -1;
          inStr = null;
          for (let j = brace; j < end; j++) {
            const ch = clean[j];
            if (inStr) {
              if (ch === inStr && clean[j - 1] !== "\\") inStr = null;
              continue;
            }
            if (ch === '"' || ch === "'") {
              inStr = ch;
              continue;
            }
            if (ch === "{") {
              depth++;
            } else if (ch === "}") {
              depth--;
              if (depth === 0) {
                close = j;
                break;
              }
            }
          }
          if (close === -1) break;

          if (/^@(media|supports|layer)\b/i.test(header)) {
            const nextMedia = media ? `${media} && ${header}` : header;
            walk(brace + 1, close, nextMedia, parentSelectors);
          } else if (/^@(?:-webkit-)?keyframes\b/i.test(header)) {
            const name = header.replace(/^@(?:-webkit-)?keyframes\s+/i, "").trim();
            if (name) keyframes.add(name);
          } else if (!header.startsWith("@")) {
            const childSelectors = splitTopLevel(header, ",").map(normalizeWs);
            const resolvedSelectors = resolveNestedSelectors(
              parentSelectors,
              childSelectors,
            );
            walk(brace + 1, close, media, resolvedSelectors);
          }
          i = close + 1;
        }

        if (parentSelectors.length > 0 && directDecls.length > 0) {
          for (const selector of parentSelectors) {
            rules.push({ media, selector, declarations: directDecls });
          }
        }
      };

      walk(0, clean.length, "", []);
      return { rules, keyframes };
    };

    const parsedHome = parseCss(homeCssFile);
    const parsedStyles = parseCss(css);

    // Sanity-check that our recursive Native CSS Nesting parser actually expanded nested rules
    assert.ok(
      parsedHome.rules.some(
        (r) =>
          r.media === "@media (hover: hover) and (pointer: fine)" &&
          r.selector === ".tab-btn:hover",
      ),
      "recursive CSS parser must expand nested @media + &:hover rules",
    );
    assert.ok(
      parsedHome.rules.some(
        (r) =>
          r.selector === '.home-honesty-card[data-tone="rule"]' &&
          r.declarations.some((d) => d.prop === "--tone"),
      ) &&
        parsedHome.rules.some(
          (r) =>
            r.selector === '.home-honesty-card[data-tone="speed"]' &&
            r.declarations.some((d) => d.prop === "--tone"),
        ),
      "recursive CSS parser must expand nested &[data-tone] rules",
    );

    // 1. Zero overlapping `:root` custom property names (`--*`)
    const homeRootTokens = new Set<string>();
    for (const rule of parsedHome.rules) {
      if (rule.media === "" && rule.selector === ":root") {
        for (const { prop } of rule.declarations) {
          if (prop.startsWith("--")) homeRootTokens.add(prop);
        }
      }
    }
    const overlappingRootTokens: string[] = [];
    for (const rule of parsedStyles.rules) {
      if (rule.media === "" && rule.selector === ":root") {
        for (const { prop } of rule.declarations) {
          if (prop.startsWith("--") && homeRootTokens.has(prop)) {
            overlappingRootTokens.push(prop);
          }
        }
      }
    }
    assert.deepEqual(
      overlappingRootTokens,
      [],
      `web/styles.css must not re-declare :root custom properties already owned by web/home.css: ${overlappingRootTokens.join(", ")}`,
    );

    // 2. Zero overlapping `@keyframes` names
    const overlappingKeyframes = [...parsedStyles.keyframes].filter((name) =>
      parsedHome.keyframes.has(name),
    );
    assert.deepEqual(
      overlappingKeyframes,
      [],
      `web/styles.css must not duplicate @keyframes already owned by web/home.css: ${overlappingKeyframes.join(", ")}`,
    );

    // 3. Zero `.app-loader*` or `.home-*` selectors anywhere in `web/styles.css`
    const forbiddenStylesSelectors = parsedStyles.rules
      .map((r) => (r.media ? `${r.media} -> ${r.selector}` : r.selector))
      .filter((sel) => /\.app-loader\b|\.home-/.test(sel));
    assert.deepEqual(
      forbiddenStylesSelectors,
      [],
      `web/styles.css must contain ZERO .app-loader* or .home-* selectors: ${forbiddenStylesSelectors.join(" | ")}`,
    );

    // 4. Zero identical `(mediaContext, selector, property)` declarations duplicated across `web/home.css` and `web/styles.css`
    const homeDeclKeys = new Set<string>();
    for (const rule of parsedHome.rules) {
      for (const { prop } of rule.declarations) {
        homeDeclKeys.add(`${rule.media} ||| ${rule.selector} ||| ${prop}`);
      }
    }
    const duplicatedDeclarations: string[] = [];
    for (const rule of parsedStyles.rules) {
      for (const { prop } of rule.declarations) {
        const key = `${rule.media} ||| ${rule.selector} ||| ${prop}`;
        if (homeDeclKeys.has(key)) {
          duplicatedDeclarations.push(
            `[${rule.media || "root"}] ${rule.selector} { ${prop} }`,
          );
        }
      }
    }
    assert.deepEqual(
      duplicatedDeclarations,
      [],
      `web/styles.css must not duplicate (mediaContext, selector, property) declarations already owned by web/home.css:\n${duplicatedDeclarations.join("\n")}`,
    );

    // 5. Zero dead classes, IDs, or @keyframes in bundled `web/home.css` (`web/styles/*.css`)
    const collectSourceFiles = (
      dir: string,
      exts: string[],
      out: string[] = [],
    ): string[] => {
      for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
        const full = path.join(dir, entry.name);
        if (entry.isDirectory()) {
          if (!["node_modules", "dist", "pkg", "target"].includes(entry.name)) {
            collectSourceFiles(full, exts, out);
          }
        } else if (exts.some((ext) => entry.name.endsWith(ext))) {
          out.push(full);
        }
      }
      return out;
    };

    const refSources = [
      INDEX_HTML_PATH,
      ...collectSourceFiles(path.join(WEB_DIR, "src"), [".ts", ".tsx", ".js"]),
      ...collectSourceFiles(
        path.resolve(WEB_DIR, "../crates/ygo-psct-wasm/src"),
        [".rs"],
      ),
    ]
      .map((p) => fs.readFileSync(p, "utf8"))
      .join("\n");

    const definedClasses = new Set<string>();
    const definedIds = new Set<string>();
    const animValues: string[] = [];

    for (const rule of parsedHome.rules) {
      const selNoAttrs = rule.selector.replace(/\[[^\]]*\]/g, "");
      for (const m of selNoAttrs.matchAll(/\.([a-zA-Z_-][a-zA-Z0-9_-]*)/g)) {
        definedClasses.add(m[1]);
      }
      for (const m of selNoAttrs.matchAll(/#([a-zA-Z_-][a-zA-Z0-9_-]*)/g)) {
        definedIds.add(m[1]);
      }
      for (const decl of rule.declarations) {
        if (decl.prop === "animation" || decl.prop === "animation-name") {
          animValues.push(decl.value);
        }
      }
    }

    const tokenInCorpus = (tok: string): boolean => {
      const escaped = tok.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
      return new RegExp(`(?<![a-zA-Z0-9_-])${escaped}(?![a-zA-Z0-9_-])`).test(
        refSources,
      );
    };

    const deadClasses = [...definedClasses].filter((c) => !tokenInCorpus(c));
    const deadIds = [...definedIds].filter((id) => !tokenInCorpus(id));
    const allAnimText = animValues.join("\n");
    const deadKeyframes = [...parsedHome.keyframes].filter((kf) => {
      const escaped = kf.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
      return !new RegExp(`(?<![a-zA-Z0-9_-])${escaped}(?![a-zA-Z0-9_-])`).test(
        allAnimText,
      );
    });

    assert.deepEqual(
      deadClasses,
      [],
      `web/styles/*.css contains dead/unreferenced class selectors: ${deadClasses.join(", ")}`,
    );
    assert.deepEqual(
      deadIds,
      [],
      `web/styles/*.css contains dead/unreferenced ID selectors: ${deadIds.join(", ")}`,
    );
    assert.deepEqual(
      deadKeyframes,
      [],
      `web/styles/*.css contains dead/unreferenced @keyframes: ${deadKeyframes.join(", ")}`,
    );
  });

  it("resolves .home-hero-stage width to min(94vw, 1600px) and split-rail .home-chapter-stage width to 100%", () => {
    const clean = homeCssFile.replace(/\/\*[\s\S]*?\*\//g, "");

    const splitCommaTopLevel = (input: string): string[] => {
      const out: string[] = [];
      let paren = 0;
      let start = 0;
      for (let i = 0; i < input.length; i++) {
        const ch = input[i];
        if (ch === "(") paren++;
        else if (ch === ")") paren = Math.max(0, paren - 1);
        else if (ch === "," && paren === 0) {
          const s = input.slice(start, i).trim();
          if (s) out.push(s);
          start = i + 1;
        }
      }
      const tail = input.slice(start).trim();
      if (tail) out.push(tail);
      return out;
    };

    // Evaluates whether a simple class-based selector (including :is(...) and :where(...))
    // matches an element with `classes`, returning its CSS Selectors Level 4 specificity
    // [id, class, type] or null if it does not match.
    const matchClassSelector = (
      rawSel: string,
      classes: ReadonlySet<string>,
    ): [number, number, number] | null => {
      const sel = rawSel.replace(/\s+/g, " ").trim();
      // Skip complex descendant/child/sibling selectors (e.g. `.home-chapter-rail-flip .home-chapter-stage`)
      // when evaluating outside `:is()`/`:where()`
      const fnMatch = sel.match(/^:(is|where)\(([\s\S]+)\)$/);
      if (fnMatch) {
        const fnName = fnMatch[1];
        const branches = splitCommaTopLevel(fnMatch[2]);
        let matched = false;
        let maxClassSpec = 0;
        for (const branch of branches) {
          const spec = matchClassSelector(branch, classes);
          if (spec) matched = true;
          const branchClasses = branch.match(/\.[a-zA-Z_-][a-zA-Z0-9_-]*/g)?.length ?? 0;
          if (branchClasses > maxClassSpec) maxClassSpec = branchClasses;
        }
        if (!matched) return null;
        return fnName === "where" ? [0, 0, 0] : [0, maxClassSpec, 0];
      }
      if (/[\s>+~:#[\]]/.test(sel)) {
        return null;
      }
      const classTokens = sel.match(/\.[a-zA-Z_-][a-zA-Z0-9_-]*/g);
      if (!classTokens || classTokens.join("") !== sel) {
        return null;
      }
      for (const tok of classTokens) {
        if (!classes.has(tok.slice(1))) {
          return null;
        }
      }
      return [0, classTokens.length, 0];
    };

    const compareSpec = (
      a: [number, number, number],
      b: [number, number, number],
    ): number => a[0] - b[0] || a[1] - b[1] || a[2] - b[2];

    // Collect top-level (non-@media) rules in source order
    const topRules: Array<{ selector: string; body: string }> = [];
    let i = 0;
    while (i < clean.length) {
      while (i < clean.length && /\s/.test(clean[i])) i++;
      if (i >= clean.length) break;
      const brace = clean.indexOf("{", i);
      if (brace === -1) break;
      const header = clean.slice(i, brace).trim();
      let depth = 0;
      let close = -1;
      for (let j = brace; j < clean.length; j++) {
        if (clean[j] === "{") depth++;
        else if (clean[j] === "}") {
          depth--;
          if (depth === 0) {
            close = j;
            break;
          }
        }
      }
      if (close === -1) break;
      if (!header.startsWith("@")) {
        const body = clean.slice(brace + 1, close);
        for (const sel of splitCommaTopLevel(header)) {
          topRules.push({ selector: sel, body });
        }
      }
      i = close + 1;
    }

    const resolveProp = (
      classes: string[],
      targetProp: string,
    ): string | null => {
      const classSet = new Set(classes);
      let bestSpec: [number, number, number] | null = null;
      let bestValue: string | null = null;
      for (const rule of topRules) {
        const spec = matchClassSelector(rule.selector, classSet);
        if (!spec) continue;
        // Read only direct declarations (strip any nested blocks)
        const directBody = rule.body.replace(/\{[\s\S]*?\}/g, "");
        for (const decl of directBody.split(";")) {
          const colon = decl.indexOf(":");
          if (colon === -1) continue;
          const prop = decl.slice(0, colon).trim().toLowerCase();
          if (prop !== targetProp) continue;
          const value = decl.slice(colon + 1).replace(/\s+/g, " ").trim();
          if (!bestSpec || compareSpec(spec, bestSpec) >= 0) {
            bestSpec = spec;
            bestValue = value;
          }
        }
      }
      return bestValue;
    };

    assert.equal(
      resolveProp(["home-chapter-stage"], "width"),
      "100%",
      "standard split-column .home-chapter-stage must resolve width to 100%",
    );
    assert.equal(
      resolveProp(["home-hero-stage"], "width"),
      "min(94vw, 1600px)",
      ".home-hero-stage must resolve width to min(94vw, 1600px)",
    );
    assert.equal(
      resolveProp(["home-hero-stage"], "max-width"),
      "100%",
      ".home-hero-stage must clamp max-width to 100%",
    );
  });
});

describe("reproducible homepage screenshot script invariants (web/scripts/generate-home-screenshots.ts)", () => {
  const scriptPath = path.join(
    WEB_DIR,
    "scripts",
    "generate-home-screenshots.ts",
  );
  const scriptSource = fs.readFileSync(scriptPath, "utf8");
  const packageJson = JSON.parse(
    fs.readFileSync(path.join(WEB_DIR, "package.json"), "utf8"),
  ) as { scripts?: Record<string, string> };

  it("wires bun run screenshots:home in web/package.json and stays strictly client-only (never starts any server)", () => {
    assert.equal(
      packageJson.scripts?.["screenshots:home"],
      "bun scripts/generate-home-screenshots.ts",
      'web/package.json must register "screenshots:home"',
    );
    assert.equal(
      DEFAULT_BASE_URL,
      "http://localhost:8080",
      "default screenshot base URL must target http://localhost:8080",
    );
    for (const forbidden of [
      /\bBun\.serve\b/,
      /\bcreateServer\b/,
      /\bvite\b\s+preview/,
      /\bhttp\.server\b/,
    ]) {
      assert.equal(
        forbidden.test(scriptSource),
        false,
        `screenshot script must never start or spawn a server (matched ${forbidden})`,
      );
    }
    for (const bin of [
      "agent-browser",
      "ffmpeg",
      "ffprobe",
      "avifenc",
      "cwebp",
      "img2webp",
    ]) {
      assert.ok(
        (REQUIRED_BINARIES as readonly string[]).includes(bin),
        `REQUIRED_BINARIES must preflight-check "${bin}"`,
      );
    }
  });

  it("keeps screenshot manifest stems, wide HiDPI stems, and byte budgets in exact 1-to-1 sync with homepage tests", () => {
    assert.deepEqual(
      HOME_SCREENSHOT_MANIFEST.map((s) => s.stem),
      [...EXPECTED_SCREENSHOT_STEMS],
      "HOME_SCREENSHOT_MANIFEST stems must match EXPECTED_SCREENSHOT_STEMS 1-to-1",
    );
    assert.deepEqual(
      [...WIDE_HIDPI_STEMS].sort(),
      [...WIDE_HIDPI_SCREENSHOT_STEMS].sort(),
      "WIDE_HIDPI_STEMS must match WIDE_HIDPI_SCREENSHOT_STEMS 1-to-1",
    );

    assert.equal(SCREENSHOT_BUDGETS["800w"].width, EXPECTED_MOBILE_WIDTH);
    assert.equal(SCREENSHOT_BUDGETS["800w"].height, EXPECTED_MOBILE_HEIGHT);
    assert.equal(SCREENSHOT_BUDGETS["800w"].maxAvifBytes, MAX_800W_AVIF_BYTES);
    assert.equal(SCREENSHOT_BUDGETS["800w"].maxWebpBytes, MAX_800W_WEBP_BYTES);

    assert.equal(SCREENSHOT_BUDGETS["1600w"].width, EXPECTED_WIDTH);
    assert.equal(SCREENSHOT_BUDGETS["1600w"].height, EXPECTED_HEIGHT);
    assert.equal(SCREENSHOT_BUDGETS["1600w"].maxAvifBytes, MAX_AVIF_BYTES);
    assert.equal(SCREENSHOT_BUDGETS["1600w"].maxWebpBytes, MAX_WEBP_BYTES);

    assert.equal(SCREENSHOT_BUDGETS["3200w"].width, EXPECTED_HIDPI_WIDTH);
    assert.equal(SCREENSHOT_BUDGETS["3200w"].height, EXPECTED_HIDPI_HEIGHT);
    assert.equal(
      SCREENSHOT_BUDGETS["3200w"].maxAvifBytes,
      MAX_3200W_AVIF_BYTES,
    );
    assert.equal(
      SCREENSHOT_BUDGETS["3200w"].maxWebpBytes,
      MAX_3200W_WEBP_BYTES,
    );

    assert.equal(ANIMATED_SCREENSHOT_BUDGETS["800w"].width, EXPECTED_MOBILE_WIDTH);
    assert.equal(
      ANIMATED_SCREENSHOT_BUDGETS["800w"].height,
      EXPECTED_MOBILE_HEIGHT,
    );
    assert.equal(
      ANIMATED_SCREENSHOT_BUDGETS["800w"].maxAvifBytes,
      MAX_ANIMATED_800W_AVIF_BYTES,
    );
    assert.equal(
      ANIMATED_SCREENSHOT_BUDGETS["800w"].maxWebpBytes,
      MAX_ANIMATED_800W_WEBP_BYTES,
    );
    assert.equal(ANIMATED_SCREENSHOT_BUDGETS["1600w"].width, EXPECTED_WIDTH);
    assert.equal(ANIMATED_SCREENSHOT_BUDGETS["1600w"].height, EXPECTED_HEIGHT);
    assert.equal(
      ANIMATED_SCREENSHOT_BUDGETS["1600w"].maxAvifBytes,
      MAX_ANIMATED_1600W_AVIF_BYTES,
    );
    assert.equal(
      ANIMATED_SCREENSHOT_BUDGETS["1600w"].maxWebpBytes,
      MAX_ANIMATED_1600W_WEBP_BYTES,
    );

    const boardSpec = HOME_SCREENSHOT_MANIFEST.find(
      (s) => s.stem === "board-playthrough",
    );
    assert.ok(boardSpec, "manifest must include board-playthrough");
    assert.equal(
      boardSpec.selectRecipeIndex,
      3,
      "board-playthrough must select Dragoon Effect #4 (index 3)",
    );
    assert.equal(boardSpec.scrollToSelector, ".workspace-seg-bar");
    assert.equal(boardSpec.scrollOffsetPx, -16);
    assert.equal(boardSpec.hideTopbar, true);
    assert.equal(
      getCaptureDprForShot(boardSpec),
      1,
      "non-wideHiDpi animated shots must capture directly at 1600x900 @ DPR 1",
    );
    const heroSpec = HOME_SCREENSHOT_MANIFEST.find(
      (s) => s.stem === "effect-breakdown",
    );
    assert.ok(heroSpec);
    assert.equal(
      getCaptureDprForShot(heroSpec),
      2,
      "static/wideHiDpi shots must retain 2x Retina capture DPR",
    );
    assert.deepEqual(
      getVariantsForShot(boardSpec),
      [
        ANIMATED_SCREENSHOT_BUDGETS["800w"],
        ANIMATED_SCREENSHOT_BUDGETS["1600w"],
      ],
      "animated shots must use dedicated ANIMATED_SCREENSHOT_BUDGETS",
    );
    assert.ok(
      boardSpec.animation && boardSpec.animation.stops.length === 1,
      "board-playthrough must configure a single seamless stop (Stop 1 Negate/Pop/Gain ATK only, no Discard Stop 0)",
    );
    assert.equal(
      boardSpec.animation.avifTimescale,
      EXPECTED_ANIMATED_AVIF_TIMESCALE,
      "board-playthrough AVIF timescale must be 60 for exact 60fps playback",
    );
    assert.equal(
      boardSpec.animation.avifDurationTicks,
      1,
      "board-playthrough AVIF frame duration must be 1 tick at timescale 60",
    );
    assert.ok(
      /60fps/i.test(boardSpec.description) &&
        /negate activation/i.test(boardSpec.description) &&
        /1000 atk/i.test(boardSpec.description) &&
        !/discard/i.test(boardSpec.description) &&
        !/stop 0/i.test(boardSpec.description),
      `board-playthrough manifest description must describe 60fps Stop 1 Negate/Pop/Gain ATK without Stop 0 Discard: "${boardSpec.description}"`,
    );

    const onlyStop = boardSpec.animation.stops[0];
    assert.equal(onlyStop.clickSelector, ".visual-step-card");
    assert.equal(onlyStop.clickIndex, 1);
    assert.equal(onlyStop.svgSelector, ".duel-board-stage svg");
    assert.equal(onlyStop.loopDurationSec, 1.15);
    assert.equal(onlyStop.fps, 60);
    assert.equal(
      onlyStop.frameDurationMs,
      EXPECTED_ANIMATED_WEBP_FRAME_DURATION_MS,
      "board-playthrough WebP frame duration must be uniform 17ms",
    );
    assert.equal(
      "endHoldMs" in onlyStop,
      false,
      "board-playthrough must not configure endHoldMs freeze frames",
    );
    assert.equal(
      onlyStop.timestampsSec.length,
      EXPECTED_ANIMATED_FRAME_COUNT,
      `board-playthrough must capture exactly ${EXPECTED_ANIMATED_FRAME_COUNT} frames over 1.15s @ 60fps`,
    );
    assert.equal(
      onlyStop.timestampsSec[0],
      0,
      "board-playthrough should start scrubbing at t=0s",
    );
    assert.ok(
      onlyStop.timestampsSec[onlyStop.timestampsSec.length - 1] <
        onlyStop.loopDurationSec,
      "board-playthrough final frame must end cleanly one frame before loop wrap at 1.15s",
    );
    for (let i = 1; i < onlyStop.timestampsSec.length; i++) {
      assert.ok(
        onlyStop.timestampsSec[i] > onlyStop.timestampsSec[i - 1],
        "board-playthrough timestamps must be strictly increasing",
      );
    }

    const boardExpectedDurations = getExpectedAnimatedFrameDurations(
      boardSpec.animation,
    );
    assert.equal(
      boardExpectedDurations.length,
      EXPECTED_ANIMATED_FRAME_COUNT,
      `board-playthrough manifest must produce ${EXPECTED_ANIMATED_FRAME_COUNT} frame durations`,
    );
    assert.ok(
      boardExpectedDurations.every(
        (d) => d === EXPECTED_ANIMATED_WEBP_FRAME_DURATION_MS,
      ),
      "board-playthrough frame durations must all be uniform 17ms",
    );

    // Helper invariants: buildFrameTimestamps, buildSvgNormalizeSmilExpression, & buildSvgScrubExpression (SMIL + proportional Web Animations)
    const sampleTs = buildFrameTimestamps(1.15, 60);
    assert.equal(sampleTs.length, 69);
    assert.equal(sampleTs[0], 0);
    assert.equal(sampleTs[68], Number(((68 / 69) * 1.15).toFixed(6)));
    assert.ok(sampleTs[sampleTs.length - 1] < 1.15);

    const mockSmilAttrs = [
      { dur: "1.15s" },
      { dur: "1.35s" },
      { dur: null as string | null },
    ];
    const mockSmilNodes = mockSmilAttrs.map((entry) => ({
      getAttribute(name: string) {
        return name === "dur" ? entry.dur : null;
      },
      setAttribute(name: string, val: string) {
        if (name === "dur") entry.dur = val;
      },
    }));
    const normExpr = buildSvgNormalizeSmilExpression(
      ".duel-board-stage svg",
      1.15,
    );
    const normResult = new Function("document", `return ${normExpr}`)({
      querySelector(sel: string) {
        return sel === ".duel-board-stage svg"
          ? {
              querySelectorAll(q: string) {
                assert.ok(
                  q.includes("animate") &&
                    q.includes("animateTransform") &&
                    q.includes("animateMotion"),
                );
                return mockSmilNodes;
              },
            }
          : null;
      },
    });
    assert.equal(normResult, true);
    assert.equal(mockSmilAttrs[0].dur, "1.15s");
    assert.equal(
      mockSmilAttrs[1].dur,
      "1.15s",
      "buildSvgNormalizeSmilExpression must normalize non-1.15s SMIL dur (e.g. 1.35s stroke-opacity) to 1.15s",
    );
    assert.equal(mockSmilAttrs[2].dur, null);

    const scrubExpr = buildSvgScrubExpression(
      ".duel-board-stage svg",
      0.575,
      0.5,
    );
    const shatterNode = { id: "shatter-burst" };
    const spinNode = { id: "tuner-spin" };
    const surgeNode = { id: "surge-pop" };
    const outsideNode = { id: "unrelated-dom" };
    let smilPaused = false;
    let smilTimeSec = -1;
    const makeAnim = (target: object, duration: number, initialTime = 0) => ({
      effect: {
        target,
        getTiming() {
          return { duration };
        },
      },
      paused: false,
      currentTime: initialTime,
      pause() {
        this.paused = true;
      },
    });
    const shatterAnim = makeAnim(shatterNode, 1050);
    const spinAnim = makeAnim(spinNode, 3200);
    const surgeAnim = makeAnim(surgeNode, 1100);
    const outsideAnim = makeAnim(outsideNode, 2000, 99);
    const mockSvg = {
      pauseAnimations() {
        smilPaused = true;
      },
      setCurrentTime(t: number) {
        smilTimeSec = t;
      },
      contains(node: unknown) {
        return (
          node === shatterNode ||
          node === spinNode ||
          node === surgeNode ||
          node === mockSvg
        );
      },
    };
    const mockDocument = {
      querySelector(sel: string) {
        return sel === ".duel-board-stage svg" ? mockSvg : null;
      },
      getAnimations() {
        return [shatterAnim, spinAnim, surgeAnim, outsideAnim];
      },
    };
    const scrubResult = new Function("document", `return ${scrubExpr}`)(
      mockDocument,
    );
    assert.equal(scrubResult, true);
    assert.equal(smilPaused, true, "scrub must pause SVG SMIL animations");
    assert.equal(smilTimeSec, 0.575, "scrub must set SVG SMIL currentTime");
    for (const [label, anim, expectedMs] of [
      ["duel-shatter-burst", shatterAnim, 525],
      ["duel-tuner-spin", spinAnim, 1600],
      ["duel-surge-pop", surgeAnim, 550],
    ] as const) {
      assert.equal(
        anim.paused,
        true,
        `scrub must pause ${label} CSS Web Animation inside SVG`,
      );
      assert.equal(
        anim.currentTime,
        expectedMs,
        `scrub must scale ${label} currentTime proportionally to its own duration (frac * dur = ${expectedMs}ms)`,
      );
    }
    assert.equal(
      outsideAnim.paused,
      false,
      "scrub must not pause Web Animations outside the target SVG",
    );
    assert.equal(outsideAnim.currentTime, 99);
    assert.throws(
      () => buildSvgScrubExpression(".duel-board-stage svg", 0, -0.1),
      /progressFraction/,
    );
    assert.throws(
      () => buildSvgScrubExpression(".duel-board-stage svg", 0, 1.1),
      /progressFraction/,
    );

    // Animated encoder CLI builders must emit exact 60fps AVIF (--timescale 60 --duration 1) & uniform 17ms WebP (-d 17)
    const sampleFrames = [
      { pngPath: "/tmp/f0.png", durationMs: 17 },
      { pngPath: "/tmp/f1.png", durationMs: 17 },
    ];
    const avifArgs = buildAnimatedAvifArgs(sampleFrames, "/tmp/out.avif", 72, {
      timescale: 60,
      durationTicks: 1,
    });
    const tsIdx = avifArgs.indexOf("--timescale");
    const durIdx = avifArgs.indexOf("--duration");
    assert.ok(
      tsIdx !== -1 &&
        avifArgs[tsIdx + 1] === "60" &&
        durIdx !== -1 &&
        avifArgs[durIdx + 1] === "1" &&
        avifArgs.includes("--repetition-count") &&
        avifArgs.includes("infinite") &&
        avifArgs.includes("/tmp/f0.png") &&
        avifArgs.includes("/tmp/f1.png") &&
        avifArgs.at(-2) === "-o" &&
        avifArgs.at(-1) === "/tmp/out.avif",
      `animated avifenc args must configure --timescale 60 --duration 1, infinite repetition, frame paths, and -o output: ${avifArgs.join(" ")}`,
    );
    const webpArgs = buildAnimatedWebpArgs(sampleFrames, "/tmp/out.webp", 84);
    assert.ok(
      webpArgs.includes("-loop") &&
        webpArgs.includes("0") &&
        webpArgs.includes("-min_size") &&
        webpArgs.includes("-lossy") &&
        webpArgs.filter((a) => a === "-d").length === sampleFrames.length &&
        webpArgs.includes("17") &&
        webpArgs.at(-2) === "-o" &&
        webpArgs.at(-1) === "/tmp/out.webp",
      `animated img2webp args must configure -loop 0, -min_size, -lossy, uniform -d 17 per frame, and -o output: ${webpArgs.join(" ")}`,
    );

    const browserSpec = HOME_SCREENSHOT_MANIFEST.find(
      (s) => s.stem === "card-browser",
    );
    assert.ok(browserSpec, "manifest must include card-browser");
    assert.equal(
      browserSpec.hideTopbar,
      true,
      "card-browser must hide .topbar to avoid ghosted blurred silhouettes",
    );
    assert.equal(
      browserSpec.wideHiDpi,
      false,
      "split-rail card-browser must not generate unused 3200w HiDPI variants",
    );
    assert.equal(browserSpec.dispatchResize, true);
    assert.equal(browserSpec.clickSelector, ".mdm-filter-toggle-btn");
    assert.equal(browserSpec.hoverCardId, "21140872");
    assert.ok(
      (browserSpec.extraCss ?? "").includes("var(--bg-dark)") &&
        (browserSpec.extraCss ?? "").includes(".overlay-close-btn"),
      "card-browser must inject full-bleed dark capture CSS removing modal backdrop blur, box border, and Close button",
    );

    const studioSpec = HOME_SCREENSHOT_MANIFEST.find(
      (s) => s.stem === "custom-studio",
    );
    assert.ok(studioSpec, "manifest must include custom-studio");
    assert.ok(
      studioSpec.scrollY !== undefined &&
        studioSpec.scrollY >= 140 &&
        studioSpec.scrollY <= 168,
      `custom-studio scrollY must stay unclamped within [140, 168] so .psct-legend and .studio-footer-actions fit cleanly, got ${studioSpec.scrollY}`,
    );

    const bootcampOverviewSpec = HOME_SCREENSHOT_MANIFEST.find(
      (s) => s.stem === "duelist-bootcamp",
    );
    assert.ok(
      bootcampOverviewSpec,
      "manifest must include duelist-bootcamp (overview hub)",
    );
    assert.equal(
      bootcampOverviewSpec.route,
      "/bootcamp",
      "duelist-bootcamp screenshot must capture the /bootcamp overview hub",
    );
    assert.equal(bootcampOverviewSpec.readySelector, ".bootcamp-overview-card");
    assert.equal(bootcampOverviewSpec.scrollY, 0);
    assert.equal(bootcampOverviewSpec.clearStorage, true);
    assert.equal(bootcampOverviewSpec.hideTopbar, true);
    assert.equal(
      bootcampOverviewSpec.wideHiDpi,
      false,
      "split-rail duelist-bootcamp must not generate unused 3200w HiDPI variants",
    );

    const bootcampLessonSpec = HOME_SCREENSHOT_MANIFEST.find(
      (s) => s.stem === "duelist-bootcamp-lesson",
    );
    assert.ok(
      bootcampLessonSpec,
      "manifest must include duelist-bootcamp-lesson (tutorial lesson)",
    );
    assert.match(
      bootcampLessonSpec.route,
      /^\/bootcamp\/[^/]+\/[^/]+$/,
      "duelist-bootcamp-lesson screenshot must target a specific tutorial lesson route (/bootcamp/<module>/<lesson>)",
    );
    assert.equal(bootcampLessonSpec.route, "/bootcamp/chains/chains-lifo");
    assert.equal(bootcampLessonSpec.readySelector, ".bootcamp-scrubber-btn");
    assert.equal(bootcampLessonSpec.clickSelector, ".bootcamp-scrubber-btn");
    assert.equal(bootcampLessonSpec.clickIndex, 3);
    assert.equal(bootcampLessonSpec.scrollToSelector, ".bootcamp-lesson");
    assert.ok(
      (bootcampLessonSpec.extraCss ?? "").includes(".bootcamp-rail") &&
        (bootcampLessonSpec.extraCss ?? "").includes("sticky"),
      "duelist-bootcamp-lesson must keep .bootcamp-rail sticky so Module 01 is never clipped off the top",
    );
    assert.equal(bootcampLessonSpec.clearStorage, true);
    assert.equal(bootcampLessonSpec.hideTopbar, true);
    assert.equal(bootcampLessonSpec.wideHiDpi, false);

    // 8 stems * (800w + 1600w) * 2 formats + 1 hero wide stem * 3200w * 2 formats = 34 files
    const expectedFiles = getExpectedOutputFiles();
    assert.equal(expectedFiles.length, 34);
    assert.ok(expectedFiles.includes("dragoon/effect-breakdown-3200w.avif"));
    assert.ok(expectedFiles.includes("dragoon/effect-breakdown-3200w.webp"));
    assert.equal(expectedFiles.includes("dragoon/card-browser-3200w.avif"), false);
    assert.equal(expectedFiles.includes("dragoon/card-browser-3200w.webp"), false);
    assert.equal(expectedFiles.includes("duelist-bootcamp-3200w.avif"), false);
    assert.equal(expectedFiles.includes("duelist-bootcamp-3200w.webp"), false);
    assert.ok(expectedFiles.includes("duelist-bootcamp.avif"));
    assert.ok(expectedFiles.includes("duelist-bootcamp.webp"));
    assert.ok(expectedFiles.includes("duelist-bootcamp-800w.avif"));
    assert.ok(expectedFiles.includes("duelist-bootcamp-800w.webp"));
    assert.ok(expectedFiles.includes("duelist-bootcamp-lesson.avif"));
    assert.ok(expectedFiles.includes("duelist-bootcamp-lesson.webp"));
    assert.ok(expectedFiles.includes("duelist-bootcamp-lesson-800w.avif"));
    assert.ok(expectedFiles.includes("duelist-bootcamp-lesson-800w.webp"));

    // Unused 3200w files for split-rail stems must not linger in public/images/home
    for (const stale of [
      "card-browser-3200w.avif",
      "card-browser-3200w.webp",
      "duelist-bootcamp-3200w.avif",
      "duelist-bootcamp-3200w.webp",
    ]) {
      assert.equal(
        fs.existsSync(path.join(HOME_IMAGES_DIR, stale)),
        false,
        `unused split-rail asset ${stale} must be deleted from public/images/home`,
      );
    }

    // Script resilience invariants: async recipe-to-step settle, throw on missing scrollToSelector, and aligned summary table
    assert.match(
      scriptSource,
      /export async function applyScrollAndSelection\b/,
      "applyScrollAndSelection must be async to await Dioxus re-render between selectRecipeIndex and clickSelector",
    );
    assert.match(
      scriptSource,
      /if\s*\(\s*scrolledY\s*<\s*0\s*\)\s*\{\s*throw new Error\(/,
      "applyScrollAndSelection must throw when scrollToSelector does not match any element",
    );
    const table = formatSummaryTable([
      {
        stem: "board-playthrough",
        variant: "1600w",
        dimensions: "1600x900",
        avifBytes: 75_000,
        avifBudget: 135 * 1024,
        avifQ: 72,
        webpBytes: 98_000,
        webpBudget: 180 * 1024,
        webpQ: 86,
      },
      {
        stem: "duelist-bootcamp-lesson",
        variant: "1600w",
        dimensions: "1600x900",
        avifBytes: 111_000,
        avifBudget: 135 * 1024,
        avifQ: 72,
        webpBytes: 146_000,
        webpBudget: 180 * 1024,
        webpQ: 86,
      },
    ]);
    const tableLines = table.split("\n");
    assert.equal(tableLines.length, 4);
    const pipeIdx0 = tableLines[0].indexOf("|");
    const plusIdx1 = tableLines[1].indexOf("+");
    const pipeIdx2 = tableLines[2].indexOf("|");
    const pipeIdx3 = tableLines[3].indexOf("|");
    assert.ok(
      pipeIdx0 >= 23 &&
        plusIdx1 === pipeIdx0 &&
        pipeIdx2 === pipeIdx0 &&
        pipeIdx3 === pipeIdx0,
      `formatSummaryTable must align all column separators dynamically for long stems:\n${table}`,
    );
  });

  it("parses CLI flags, env defaults, stem filters, URLs, and ffprobe dimensions cleanly", () => {
    const defaults = parseCliArgs([], {});
    assert.equal(defaults.baseUrl, "http://localhost:8080");
    assert.equal(defaults.only, null);
    assert.equal(defaults.session, DEFAULT_SESSION_NAME);
    assert.equal(defaults.help, false);

    const fromEnv = parseCliArgs([], { BASE_URL: "http://127.0.0.1:8080/" });
    assert.equal(fromEnv.baseUrl, "http://127.0.0.1:8080");

    const explicit = parseCliArgs(
      [
        "--base-url",
        "http://localhost:8080/",
        "--only=card-browser,duelist-bootcamp",
        "--out-dir",
        "/tmp/ygo-shots",
        "--session",
        "custom-sess",
      ],
      { BASE_URL: "http://ignored.example" },
    );
    assert.equal(explicit.baseUrl, "http://localhost:8080");
    assert.deepEqual(explicit.only, ["card-browser", "duelist-bootcamp"]);
    assert.equal(explicit.outDir, path.resolve("/tmp/ygo-shots"));
    assert.equal(explicit.session, "custom-sess");

    assert.equal(parseCliArgs(["--help"], {}).help, true);
    assert.throws(() => parseCliArgs(["--unknown"], {}), /Unknown CLI argument/);
    assert.throws(
      () => parseCliArgs(["--base-url", "ftp://localhost:8080"], {}),
      /http:\/\/ or https:\/\//,
    );
    assert.throws(() => parseCliArgs(["--only"], {}), /Missing value/);

    const filtered = selectShots(["duelist-bootcamp", "card-browser", "duelist-bootcamp"]);
    assert.deepEqual(
      filtered.map((s) => s.stem),
      ["duelist-bootcamp", "card-browser"],
    );
    assert.throws(() => selectShots(["nonexistent-shot"]), /Unknown screenshot stem/);

    assert.equal(
      buildTargetUrl("http://localhost:8080/", "/bootcamp"),
      "http://localhost:8080/bootcamp",
    );
    assert.deepEqual(parseImageDimensionsFromFfprobe("3200x1800\n"), {
      width: 3200,
      height: 1800,
    });
    assert.throws(() => parseImageDimensionsFromFfprobe("invalid"), /Could not parse/);

    const themedCli = parseCliArgs(
      ["--theme", "sky-striker-raye,mirrorjade", "--only=effect-breakdown,card-browser"],
      {},
    );
    assert.deepEqual(themedCli.themes, ["sky-striker-raye", "mirrorjade"]);
    const themedShots = selectShotsForThemes(themedCli.themes, themedCli.only);
    assert.deepEqual(
      themedShots.map((s) => `${s.outSubdir ?? ""}/${s.stem}`),
      [
        "sky-striker-raye/effect-breakdown",
        "sky-striker-raye/card-browser",
        "mirrorjade/effect-breakdown",
        "mirrorjade/card-browser",
      ],
    );
    assert.throws(
      () => selectShotsForThemes(["nonexistent-theme"], null),
      /Unknown theme/,
    );
    assert.deepEqual(
      HOME_THEME_CAPTURE_CONFIGS.map((c) => c.slug),
      HOME_THEMES.map((t) => t.slug),
      "HOME_THEME_CAPTURE_CONFIGS must stay in exact 1-to-1 sync with HOME_THEMES",
    );
    for (const cfg of HOME_THEME_CAPTURE_CONFIGS) {
      const specs = buildThemeScreenshotSpecs(cfg);
      assert.deepEqual(
        specs.map((s) => s.stem),
        [...HOME_THEMED_STEMS],
        `theme "${cfg.slug}" must generate all 5 themed screenshot stems`,
      );
    }
  });

  it("fails fast in applyScrollAndSelection when recipe activation times out instead of capturing the wrong effect", async () => {
    const boardSpec = HOME_SCREENSHOT_MANIFEST.find(
      (s) => s.stem === "board-playthrough",
    );
    assert.ok(boardSpec, "manifest must include board-playthrough");

    let evalCount = 0;
    await assert.rejects(
      () =>
        applyScrollAndSelection("unit-timeout-session", boardSpec, {
          evalFn: <T>(_session: string, _expr: string): T => {
            evalCount++;
            // Call 1: prevStepSignature, Call 2: click recipe row => true, Call 3+: poll settled => false
            if (evalCount === 1) return "step-old" as T;
            if (evalCount === 2) return true as T;
            return false as T;
          },
          waitFramesAndSettle: async () => {},
          sleepFn: async () => {
            await new Promise((r) => setTimeout(r, 5));
          },
          recipeTimeoutMs: 25,
        }),
      /Timed out waiting for recipe index 3 to activate and re-render step cards for screenshot "board-playthrough"/,
      "applyScrollAndSelection must throw a descriptive error when recipe selection times out",
    );

    // Positive control: succeeds cleanly once the recipe row settles and scroll target resolves
    let okCount = 0;
    await applyScrollAndSelection("unit-settle-session", boardSpec, {
      evalFn: <T>(_session: string, _expr: string): T => {
        okCount++;
        if (okCount === 1) return "step-old" as T;
        if (okCount === 2) return true as T;
        if (okCount === 3) return false as T; // not settled on first poll
        if (okCount === 4) return true as T; // settled on second poll
        if (okCount === 5) return 420 as T; // scrollToSelector returns scrollY >= 0
        return true as T; // blur activeElement
      },
      waitFramesAndSettle: async () => {},
      sleepFn: async () => {},
      recipeTimeoutMs: 1_000,
    });
    assert.equal(okCount, 6);
  });
});

describe("multi-theme randomized homepage showcase (home-themes.ts + index.html + themed assets)", () => {
  const html = fs.readFileSync(INDEX_HTML_PATH, "utf8");

  it("keeps HOME_THEMES in exact 1-to-1 sync with index.html inline <head> theme table and data-home-stem slots", () => {
    assert.equal(HOME_THEMES.length, 13);
    assert.equal(getDefaultHomeTheme().slug, DEFAULT_HOME_THEME_SLUG);

    const headMatch = html.match(/<head>([\s\S]*?)<\/head>/i);
    assert.ok(headMatch, "expected <head>");
    const head = headMatch[1];

    const inlineEntries = Array.from(
      head.matchAll(/\["([a-z0-9-]+)",\s*"(\/images\/home(?:\/[a-z0-9-]+)?)"\]/g),
    ).map((m) => ({ slug: m[1], imageBasePath: m[2] }));

    assert.deepEqual(
      inlineEntries,
      HOME_THEMES.map((t) => ({ slug: t.slug, imageBasePath: t.imageBasePath })),
      "index.html <head> inline themes table must match HOME_THEMES 1-to-1",
    );

    const htmlThemedStems = Array.from(
      html.matchAll(/<picture\s+data-home-stem="([a-z0-9-]+)"/g),
    ).map((m) => m[1]);
    assert.deepEqual(
      htmlThemedStems,
      [...HOME_THEMED_STEMS],
      "index.html must tag all 5 card-themed <picture> elements with data-home-stem",
    );
  });

  it("picks random homepage themes uniformly, never repeats the immediately previous theme, and hydrates <picture> slots cleanly", () => {
    assert.equal(findHomeThemeBySlug("SKY-STRIKER-RAYE")?.cardId, 26077387);
    assert.equal(findHomeThemeBySlug("unknown"), null);

    // Every previousSlug must be strictly excluded across the entire [0, 1) random range.
    for (const prev of HOME_THEMES) {
      for (const r of [0, 0.17, 0.5, 0.83, 0.999999]) {
        const picked = pickRandomHomeTheme(HOME_THEMES, prev.slug, r);
        assert.notEqual(
          picked.slug,
          prev.slug,
          `pickRandomHomeTheme must never repeat previous slug "${prev.slug}" at r=${r}`,
        );
      }
    }

    // All 13 themes are reachable when no previous slug is recorded.
    const reached = new Set<string>();
    for (let i = 0; i < HOME_THEMES.length; i++) {
      const picked = pickRandomHomeTheme(
        HOME_THEMES,
        null,
        (i + 0.5) / HOME_THEMES.length,
      );
      reached.add(picked.slug);
    }
    assert.equal(reached.size, HOME_THEMES.length);

    // applyHomeThemeToDocument updates all 5 themed <picture> slots cleanly.
    const raye = findHomeThemeBySlug("sky-striker-raye");
    assert.ok(raye);
    const updatedMap = new Map<string, Record<string, string>>();
    const dataset: Record<string, string | undefined> = {};
    const count = applyHomeThemeToDocument(
      {
        documentElement: { dataset },
        querySelectorAll: () =>
          HOME_THEMED_STEMS.map((stem) => {
            const record: Record<string, string> = {};
            updatedMap.set(stem, record);
            return {
              getAttribute: (name: string) =>
                name === "data-home-stem" ? stem : null,
              querySelector: (selector: string) => ({
                setAttribute: (k: string, v: string) => {
                  record[`${selector}:${k}`] = v;
                },
              }),
            };
          }),
      },
      raye,
    );
    assert.equal(count, HOME_THEMED_STEMS.length);
    assert.equal(dataset.homeTheme, "sky-striker-raye");
    for (const stem of HOME_THEMED_STEMS) {
      const expected = buildHomePictureAttrs(raye, stem);
      const rec = updatedMap.get(stem);
      assert.ok(rec);
      assert.equal(rec['source[type="image/avif"]:srcset'], expected.avifSrcset);
      assert.equal(rec["img:src"], expected.webpSrc);
      assert.equal(rec["img:srcset"], expected.webpSrcset);
      assert.equal(rec["img:alt"], expected.alt);
    }
  });

  it("collects only loaded /images/home/* URLs and detects fully cached themes including shared assets", () => {
    const theme = findHomeThemeBySlug("sky-striker-raye");
    assert.ok(theme);
    const urls = collectLoadedHomeImageUrls(
      [
        {
          complete: true,
          naturalWidth: 1600,
          currentSrc:
            "http://localhost:8080/images/home/sky-striker-raye/effect-breakdown.avif",
          getAttribute: () =>
            "/images/home/sky-striker-raye/effect-breakdown.webp",
        },
        {
          complete: false,
          naturalWidth: 0,
          currentSrc: "/images/home/dragoon/effect-breakdown.avif",
        },
        {
          complete: true,
          naturalWidth: 1,
          currentSrc: "https://example.com/images/home/other.webp",
        },
        {
          complete: true,
          naturalWidth: 1600,
          currentSrc:
            "http://localhost:8080/images/home/sky-striker-raye/effect-breakdown.avif",
          getAttribute: () =>
            "/images/home/sky-striker-raye/effect-breakdown.webp",
        },
      ],
      "http://localhost:8080",
    );
    assert.deepEqual(urls, [
      "/images/home/sky-striker-raye/effect-breakdown.avif",
      "/images/home/sky-striker-raye/effect-breakdown.webp",
    ]);

    const cachedPaths = buildHomeThemeRequiredPaths(theme);
    assert.equal(cachedPaths.length, HOME_THEMED_STEMS.length * 4 + 2 + HOME_SHARED_STEMS.length * 4);
    assert.equal(isHomeThemeCached(theme, cachedPaths), true);
    assert.equal(
      isHomeThemeCached(findHomeThemeBySlug("dragoon") as NonNullable<typeof theme>, cachedPaths),
      false,
    );
    assert.equal(findCachedHomeTheme(HOME_THEMES, cachedPaths)?.slug, theme.slug);
    assert.equal(
      isHomeThemeCached(
        theme,
        cachedPaths.filter((pathname) => !pathname.includes("custom-studio")),
      ),
      false,
      "missing shared Home assets must prevent declaring the theme fully cached",
    );
    assert.equal(
      isHomeThemeCached(
        theme,
        cachedPaths.filter((pathname) => !pathname.endsWith("-800w.avif")),
      ),
      false,
      "missing responsive variants must prevent declaring the theme fully cached",
    );
    assert.equal(
      isHomeThemeCached(
        theme,
        cachedPaths.filter((pathname) => !pathname.includes("effect-breakdown-3200w")),
      ),
      false,
      "missing HiDPI wide variants must prevent declaring the theme fully cached",
    );

    const currentRevisions: Record<string, string> = {};
    for (const pathname of cachedPaths) {
      currentRevisions[pathname] = "0123456789abcdef";
    }
    const currentEntries = cachedPaths.map((pathname) => ({
      pathname,
      revision: "0123456789abcdef",
      schema: "1",
    }));
    const staleEntries = cachedPaths.map((pathname) => ({
      pathname,
      revision: "deadbeef00000000",
      schema: "1",
    }));
    assert.equal(
      isHomeThemeCached(theme, currentEntries, {
        revisions: currentRevisions,
        schemaVersion: 1,
      }),
      true,
    );
    assert.equal(
      isHomeThemeCached(theme, staleEntries, {
        revisions: currentRevisions,
        schemaVersion: 1,
      }),
      false,
      "stale-revision cache entries must not count as current offline coverage",
    );
    assert.equal(
      isHomeThemeCached(theme, currentEntries, {
        revisions: currentRevisions,
        schemaVersion: 2,
      }),
      false,
      "stale-schema cache entries must not count as current offline coverage",
    );
    assert.equal(
      isHomeThemeCached(theme, currentEntries, {
        revisions: null,
        schemaVersion: 1,
      }),
      false,
      "unknown current revision cannot be confirmed as cached",
    );
    assert.equal(
      findCachedHomeTheme(HOME_THEMES, staleEntries, theme.slug, {
        revisions: currentRevisions,
        schemaVersion: 1,
      }),
      null,
    );
    assert.deepEqual(
      parseHomeCachedAssetKey(
        `https://example.test${cachedPaths[0]}?__ygo_static_rev=abc123&__ygo_static_schema=1`,
      ),
      { pathname: cachedPaths[0], revision: "abc123", schema: "1" },
    );
    assert.deepEqual(
      parseCachedHomeThemeSlugs("Mirrorjade, dragoon,,mirrorjade"),
      ["mirrorjade", "dragoon"],
    );
    assert.equal(
      formatCachedHomeThemeSlugs(["mirrorjade", "Dragoon", "mirrorjade"]),
      "mirrorjade,dragoon",
    );
  });

  it("selects a cached Home theme offline instead of rotating to an uncached theme", () => {
    const headMatch = html.match(/<head>([\s\S]*?)<\/head>/i);
    assert.ok(headMatch, "expected <head>");
    const scriptMatch = headMatch[1].match(/<script>([\s\S]*?)<\/script>/i);
    assert.ok(scriptMatch, "expected inline head theme script");
    const script = scriptMatch[1];
    const runHeadScript = (options: {
      online: boolean;
      sessionTheme?: string;
      localTheme?: string;
      cachedSlugs?: string;
      releaseId?: string;
      cachedReleaseId?: string;
      search?: string;
    }) => {
      const session = new Map<string, string>();
      const local = new Map<string, string>();
      if (options.sessionTheme) {
        session.set("ygo:home-theme", options.sessionTheme);
      }
      if (options.localTheme) {
        local.set("ygo:home-theme", options.localTheme);
      }
      if (options.cachedSlugs) {
        local.set("ygo:home-theme-cached", options.cachedSlugs);
      }
      if (options.cachedReleaseId) {
        local.set(
          HOME_THEME_CACHE_RELEASE_STORAGE_KEY,
          options.cachedReleaseId,
        );
      }
      const math = Object.assign(Object.create(Math) as Math, {
        random: () => 0,
      });
      const context = {
        location: { pathname: "/", search: options.search ?? "" },
        navigator: { onLine: options.online },
        document: {
          documentElement: { dataset: {} as Record<string, string> },
          querySelector: (selector: string) =>
            selector === 'meta[name="ygo-pwa-release"]' && options.releaseId
              ? {
                  getAttribute: (name: string) =>
                    name === "content" ? options.releaseId ?? null : null,
                }
              : null,
          querySelectorAll: () => [],
          createElement: () => ({ setAttribute: () => {} }),
          head: { appendChild: () => {} },
        },
        window: {} as Record<string, unknown>,
        sessionStorage: {
          getItem: (key: string) => session.get(key) ?? null,
          setItem: (key: string, value: string) => {
            session.set(key, value);
          },
        },
        localStorage: {
          getItem: (key: string) => local.get(key) ?? null,
          setItem: (key: string, value: string) => {
            local.set(key, value);
          },
        },
        URLSearchParams,
        Math: math,
      };
      vm.runInNewContext(script, context, {
        filename: "index-head-theme.js",
      });
      return {
        dataset: context.document.documentElement.dataset,
        session,
        local,
      };
    };

    const offlineKeepPrevious = runHeadScript({
      online: false,
      sessionTheme: "madolche-queen-tiaramisu",
      cachedSlugs: "madolche-queen-tiaramisu",
      releaseId: "release-current",
      cachedReleaseId: "release-current",
    });
    assert.equal(
      offlineKeepPrevious.dataset.homeTheme,
      "madolche-queen-tiaramisu",
      "offline reload must keep the cached previous theme instead of rotating",
    );

    const offlineFallbackToCached = runHeadScript({
      online: false,
      sessionTheme: "dragoon",
      cachedSlugs: "mirrorjade",
      releaseId: "release-current",
      cachedReleaseId: "release-current",
    });
    assert.equal(
      offlineFallbackToCached.dataset.homeTheme,
      "mirrorjade",
      "offline reload must pick a cached theme when the previous theme is not cached",
    );

    const offlineRequestedUncached = runHeadScript({
      online: false,
      sessionTheme: "dragoon",
      cachedSlugs: "mirrorjade",
      releaseId: "release-current",
      cachedReleaseId: "release-current",
      search: "?theme=endymion",
    });
    assert.equal(
      offlineRequestedUncached.dataset.homeTheme,
      "mirrorjade",
      "offline uncached ?theme= must fall back to the cached theme",
    );

    const offlineStaleCachedRelease = runHeadScript({
      online: false,
      sessionTheme: "dragoon",
      cachedSlugs: "mirrorjade",
      releaseId: "release-current",
      cachedReleaseId: "release-old",
    });
    assert.equal(
      offlineStaleCachedRelease.dataset.homeTheme,
      "dragoon",
      "offline head script must not trust cached slugs confirmed for a stale release",
    );

    const offlineMissingReleaseMetadata = runHeadScript({
      online: false,
      sessionTheme: "dragoon",
      cachedSlugs: "mirrorjade",
      releaseId: "release-current",
    });
    assert.equal(
      offlineMissingReleaseMetadata.dataset.homeTheme,
      "dragoon",
      "revision-unconfirmed cached slugs must not be prioritized offline",
    );

    const onlineRotates = runHeadScript({
      online: true,
      sessionTheme: "madolche-queen-tiaramisu",
      cachedSlugs: "madolche-queen-tiaramisu",
    });
    assert.equal(
      onlineRotates.dataset.homeTheme,
      "dragoon",
      "online visits must continue rotating away from the previous theme",
    );
  });

  it("ships valid, in-budget AVIF + WebP static and 60fps animated screenshots for all 13 card themes", () => {
    assert.equal(HOME_THEMES.length, 13);

    for (const theme of HOME_THEMES) {
      const themeDir = path.join(HOME_IMAGES_DIR, theme.slug);
      assert.ok(
        fs.existsSync(themeDir),
        `missing themed screenshot directory: ${themeDir}`,
      );

      for (const stem of HOME_THEMED_STEMS) {
        const isAnimated = ANIMATED_SCREENSHOT_STEMS.has(stem);
        const variants = [
          {
            suffix: "-800w",
            width: EXPECTED_MOBILE_WIDTH,
            height: EXPECTED_MOBILE_HEIGHT,
            maxAvif: isAnimated
              ? MAX_ANIMATED_800W_AVIF_BYTES
              : MAX_800W_AVIF_BYTES,
            maxWebp: isAnimated
              ? MAX_ANIMATED_800W_WEBP_BYTES
              : MAX_800W_WEBP_BYTES,
          },
          {
            suffix: "",
            width: EXPECTED_WIDTH,
            height: EXPECTED_HEIGHT,
            maxAvif: isAnimated ? MAX_ANIMATED_1600W_AVIF_BYTES : MAX_AVIF_BYTES,
            maxWebp: isAnimated ? MAX_ANIMATED_1600W_WEBP_BYTES : MAX_WEBP_BYTES,
          },
        ];
        if (WIDE_HIDPI_SCREENSHOT_STEMS.has(stem)) {
          variants.push({
            suffix: "-3200w",
            width: EXPECTED_HIDPI_WIDTH,
            height: EXPECTED_HIDPI_HEIGHT,
            maxAvif: MAX_3200W_AVIF_BYTES,
            maxWebp: MAX_3200W_WEBP_BYTES,
          });
        }

        for (const v of variants) {
          const avifPath = path.join(themeDir, `${stem}${v.suffix}.avif`);
          const webpPath = path.join(themeDir, `${stem}${v.suffix}.webp`);
          assert.ok(fs.existsSync(avifPath), `missing ${avifPath}`);
          assert.ok(fs.existsSync(webpPath), `missing ${webpPath}`);

          const avifBuf = fs.readFileSync(avifPath);
          const webpBuf = fs.readFileSync(webpPath);
          assert.ok(
            avifBuf.length <= v.maxAvif,
            `${theme.slug}/${stem}${v.suffix}.avif exceeds budget: ${avifBuf.length} > ${v.maxAvif}`,
          );
          assert.ok(
            webpBuf.length <= v.maxWebp,
            `${theme.slug}/${stem}${v.suffix}.webp exceeds budget: ${webpBuf.length} > ${v.maxWebp}`,
          );

          const avifMeta = parseAvifHeaderAndDimensions(avifBuf);
          const webpMeta = parseWebpHeaderAndDimensions(webpBuf);
          assert.equal(avifMeta.width, v.width);
          assert.equal(avifMeta.height, v.height);
          assert.equal(webpMeta.width, v.width);
          assert.equal(webpMeta.height, v.height);

          if (isAnimated) {
            assert.equal(avifMeta.isAnimated, true);
            assert.equal(avifMeta.frameCount, EXPECTED_ANIMATED_FRAME_COUNT);
            assert.equal(avifMeta.timescale, EXPECTED_ANIMATED_AVIF_TIMESCALE);
            assert.equal(webpMeta.isAnimated, true);
            assert.equal(webpMeta.frameCount, EXPECTED_ANIMATED_FRAME_COUNT);
          } else {
            assert.equal(avifMeta.isAnimated, false);
            assert.equal(webpMeta.isAnimated, false);
          }
        }
      }
    }
  });
});
