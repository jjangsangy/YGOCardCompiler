import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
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
  shouldInterceptLinkClick,
} from "../src/home-bridge.ts";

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
] as const;

const WIDE_HIDPI_SCREENSHOT_STEMS = new Set<string>([
  "effect-breakdown",
  "card-browser",
]);

const MAX_AVIF_BYTES = 135 * 1024;
const MAX_WEBP_BYTES = 180 * 1024;
const MAX_3200W_AVIF_BYTES = 290 * 1024;
const MAX_3200W_WEBP_BYTES = 460 * 1024;
const MAX_800W_AVIF_BYTES = 50 * 1024;
const MAX_800W_WEBP_BYTES = 75 * 1024;

const SERIES10_FONT_FAMILIES = [
  "MatrixRegularSmallCaps",
  "MatrixBoldSmallCaps",
  "MatrixBook",
  "StoneSerifITCTTBold-ArtificialSC",
  "ITCStoneSerifStdBold",
  "ITCStoneSerifMedium",
  "ITCStoneSerifMediumItalic",
  "DFP-ReiSho-W6",
  "Stone Serif ITC Semi",
] as const;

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
}

/**
 * Parses a WebP container (`RIFF` + `WEBP` + `VP8 ` / `VP8L` / `VP8X`)
 * directly from raw bytes and extracts exact pixel dimensions.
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
    return { format: "VP8 ", width, height };
  }

  if (chunkFourCc === "VP8L") {
    // Lossless VP8L bitstream: 0x2f signature byte followed by 28-bit packed (w-1, h-1).
    assert.equal(buf[20], 0x2f, "VP8L signature byte 0x2f mismatch");
    const bits = buf.readUInt32LE(21);
    const width = (bits & 0x3fff) + 1;
    const height = ((bits >>> 14) & 0x3fff) + 1;
    return { format: "VP8L", width, height };
  }

  if (chunkFourCc === "VP8X") {
    // Extended VP8X header: 24-bit LE canvas width-1 at bytes 24..27, height-1 at 27..30.
    const width = (buf[24] | (buf[25] << 8) | (buf[26] << 16)) + 1;
    const height = (buf[27] | (buf[28] << 8) | (buf[29] << 16)) + 1;
    return { format: "VP8X", width, height };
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
  return { format: `ftyp:${majorBrand}`, width, height };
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
    assert.equal(resolveBootMode("/index.html"), "home");
    assert.equal(resolveBootMode("/card/37818794"), "app");
    assert.equal(resolveBootMode("/browse"), "app");
    assert.equal(resolveBootMode("/studio"), "app");
    assert.equal(resolveBootMode("/bootcamp"), "app");
    assert.equal(resolveBootMode("/bootcamp/glossary"), "app");
  });

  it("builds clean browse URLs from topbar search queries", () => {
    assert.equal(buildBrowseSearchUrl(""), "/browse");
    assert.equal(buildBrowseSearchUrl("   "), "/browse");
    assert.equal(buildBrowseSearchUrl("dragoon"), "/browse?q=dragoon");
    assert.equal(
      buildBrowseSearchUrl("  Red-Eyes Dark Dragoon  "),
      "/browse?q=Red-Eyes%20Dark%20Dragoon",
    );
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
        "http://127.0.0.1:18766/images/home/card-browser-3200w.avif",
      imgSrc: "/images/home/card-browser.webp",
      imgSrcset:
        "/images/home/card-browser-800w.webp 800w, /images/home/card-browser.webp 1600w, /images/home/card-browser-3200w.webp 3200w",
      sources: [
        {
          srcset:
            "/images/home/card-browser-800w.avif 800w, /images/home/card-browser.avif 1600w, /images/home/card-browser-3200w.avif 3200w",
        },
      ],
    });
    assert.equal(fallbackPictureAvifToWebp(responsive.img), true);
    assert.deepEqual(responsive.removedSources, [0]);
    assert.deepEqual(responsive.setAttrCalls, [
      [
        "srcset",
        "/images/home/card-browser-800w.webp 800w, /images/home/card-browser.webp 1600w, /images/home/card-browser-3200w.webp 3200w",
      ],
      ["src", "/images/home/card-browser.webp"],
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
        head.includes("/images/home/effect-breakdown-800w.avif 800w") &&
        head.includes("/images/home/effect-breakdown.avif 1600w") &&
        head.includes("/images/home/effect-breakdown-3200w.avif 3200w") &&
        head.includes('preload.setAttribute("fetchpriority", "high")'),
      "<head> must conditionally preload the full responsive hero AVIF srcset (800w, 1600w, 3200w) with fetchpriority=high only on /",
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
    assert.ok(topbar.includes('href="/browse"'));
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
    assert.ok(
      topbar.includes('class="topbar-search-hint"'),
      "#boot-topbar search input must include the muted / keycap hint",
    );

    // Verify main.ts wires mousedown + click on #boot-search-input to open /browse directly
    assert.ok(
      mainTs.includes("openCardBrowserFromBootSearch") &&
        mainTs.includes('searchInput.addEventListener("mousedown"') &&
        mainTs.includes('searchInput.addEventListener("click"') &&
        mainTs.includes("bootTopbar.remove()"),
      "main.ts must open /browse on #boot-search-input mousedown/click and remove #boot-topbar once Dioxus mounts",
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
      appRs.includes('h1 { "YGO Card Compiler" }') &&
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
      featureMarketingWordCount <= 235,
      `Expected concise hero + feature copy (<= 235 words), got ${featureMarketingWordCount} words`,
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
        nextSectionMatch[0].includes("/images/home/card-matches.webp") &&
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

  it("ships all 6 crisp responsive 800x450 + 1600x900 (+ 3200x1800 HiDPI for wide spotlight stages) AVIF + WebP <picture> screenshots under compact file-size budgets with strict fallback contracts and runtime recovery", () => {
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

      const webpStemMatch = imgSrc.match(/^\/images\/home\/([a-z0-9-]+)\.webp$/);
      assert.ok(
        webpStemMatch,
        `<img src> must be a clean /images/home/<stem>.webp path, got "${imgSrc}"`,
      );
      const stem = webpStemMatch[1];

      const expectedCandidates = (ext: "avif" | "webp") => {
        const list = [
          {
            url: `/images/home/${stem}-800w.${ext}`,
            width: EXPECTED_MOBILE_WIDTH,
          },
          { url: `/images/home/${stem}.${ext}`, width: EXPECTED_WIDTH },
        ];
        if (WIDE_HIDPI_SCREENSHOT_STEMS.has(stem)) {
          list.push({
            url: `/images/home/${stem}-3200w.${ext}`,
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
      // - AVIF-capable browser selects /images/home/<stem>-800w.avif (or 1600w / 3200w)
      // - Non-AVIF browser skips <source type="image/avif"> and falls back to /images/home/<stem>.webp
      assert.equal(
        selectPictureCandidateSrc(picture, avifSupportedBrowser),
        `/images/home/${stem}-800w.avif`,
      );
      assert.equal(
        selectPictureCandidateSrc(picture, webpOnlyBrowser),
        `/images/home/${stem}.webp`,
      );

      // Hero <head> preload imagesrcset must stay in exact 1-to-1 sync with the hero AVIF <source>
      if (stem === "effect-breakdown") {
        assert.ok(
          html.includes(`"${avifSrcset}"`),
          `<head> preload imagesrcset must match hero <source srcset> verbatim: "${avifSrcset}"`,
        );
      }
    }

    assert.deepEqual(
      Array.from(seenStems).sort(),
      [...EXPECTED_SCREENSHOT_STEMS].sort(),
      "Home <picture> stems must match all 6 expected screenshots 1-to-1",
    );

    // 2. Verify binary containers + decoded 16:9 dimensions for 800w, 1600w, and 3200w (wide HiDPI)
    const hasDistImages = fs.existsSync(DIST_HOME_IMAGES_DIR);
    for (const stem of EXPECTED_SCREENSHOT_STEMS) {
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
          maxAvif: MAX_AVIF_BYTES,
          maxWebp: MAX_WEBP_BYTES,
        },
        {
          suffix: "-800w",
          width: EXPECTED_MOBILE_WIDTH,
          height: EXPECTED_MOBILE_HEIGHT,
          maxAvif: MAX_800W_AVIF_BYTES,
          maxWebp: MAX_800W_WEBP_BYTES,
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
        const avifFile = `${stem}${variant.suffix}.avif`;
        const webpFile = `${stem}${variant.suffix}.webp`;
        const avifPath = path.join(HOME_IMAGES_DIR, avifFile);
        const webpPath = path.join(HOME_IMAGES_DIR, webpFile);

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

        if (hasDistImages) {
          const distAvifPath = path.join(DIST_HOME_IMAGES_DIR, avifFile);
          const distWebpPath = path.join(DIST_HOME_IMAGES_DIR, webpFile);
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
      SERIES10_FONT_FAMILIES.length,
      `expected ${SERIES10_FONT_FAMILIES.length} Series-10 @font-face rules in web/styles.css`,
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

  it("resolves .home-chapter-stage.home-chapter-stage-wide width to min(94vw, 1600px) without being overridden by .home-chapter-stage { width: 100% }", () => {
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
      resolveProp(["home-chapter-stage", "home-chapter-stage-wide"], "width"),
      "min(94vw, 1600px)",
      ".home-chapter-stage.home-chapter-stage-wide must resolve width to min(94vw, 1600px) (never overridden to 100% by .home-chapter-stage)",
    );
    assert.equal(
      resolveProp(["home-chapter-stage", "home-chapter-stage-wide"], "max-width"),
      "100%",
      ".home-chapter-stage.home-chapter-stage-wide must clamp max-width to 100%",
    );
    assert.equal(
      resolveProp(["home-chapter-stage"], "width"),
      "100%",
      "standard split-column .home-chapter-stage must continue resolving width to 100%",
    );
    assert.equal(
      resolveProp(["home-hero-stage"], "width"),
      "min(94vw, 1600px)",
      ".home-hero-stage must resolve width to min(94vw, 1600px)",
    );
  });
});
