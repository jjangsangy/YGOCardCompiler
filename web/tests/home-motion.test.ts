import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

const REPO_ROOT = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../..",
);

interface CssDecl {
  selector: string;
  media: string | null;
  prop: string;
  value: string;
}

interface CssFrame {
  prelude: string;
  selector: string;
  media: string | null;
  kind: "rule" | "at-rule" | "keyframes";
}

function resolveSelector(parentSelector: string, prelude: string): string {
  const trimmed = prelude.trim();
  if (!parentSelector) return trimmed;
  if (trimmed.includes("&")) {
    return trimmed.replace(/&/g, parentSelector);
  }
  return `${parentSelector} ${trimmed}`;
}

function parseDeclarations(cssSource: string): CssDecl[] {
  const css = cssSource.replace(/\/\*[\s\S]*?\*\//g, "");
  const declarations: CssDecl[] = [];
  const stack: CssFrame[] = [];
  let index = 0;

  const currentSelector = (): string =>
    stack.length > 0 ? stack[stack.length - 1].selector : "";
  const currentMedia = (): string | null => {
    for (let i = stack.length - 1; i >= 0; i -= 1) {
      if (stack[i].media) return stack[i].media;
    }
    return null;
  };
  const inKeyframes = (): boolean =>
    stack.some((frame) => frame.kind === "keyframes");

  while (index < css.length) {
    while (index < css.length && /\s/.test(css[index])) index += 1;
    if (index >= css.length) break;
    const start = index;
    let quote: string | null = null;
    while (index < css.length) {
      const ch = css[index];
      if (quote) {
        if (ch === "\\") {
          index += 2;
          continue;
        }
        if (ch === quote) quote = null;
        index += 1;
        continue;
      }
      if (ch === '"' || ch === "'") {
        quote = ch;
        index += 1;
        continue;
      }
      if (ch === "{" || ch === "}" || ch === ";") break;
      index += 1;
    }
    const text = css.slice(start, index).trim();
    const terminator = css[index];
    if (terminator === "{") {
      index += 1;
      const parentSelector = currentSelector();
      const isAtRule = text.startsWith("@");
      const isKeyframes = /^@(?:-webkit-)?keyframes\b/i.test(text);
      const isMedia = /^@media\b/i.test(text);
      const selector = isKeyframes
        ? ""
        : isAtRule
          ? parentSelector
          : resolveSelector(parentSelector, text);
      stack.push({
        prelude: text,
        selector,
        media: isMedia ? text : currentMedia(),
        kind: isKeyframes ? "keyframes" : isAtRule ? "at-rule" : "rule",
      });
      continue;
    }
    if (terminator === "}") {
      index += 1;
      stack.pop();
      continue;
    }
    if (terminator === ";") {
      index += 1;
      if (!text || inKeyframes()) continue;
      const colon = text.indexOf(":");
      if (colon <= 0) continue;
      const prop = text.slice(0, colon).trim().toLowerCase();
      const value = text.slice(colon + 1).trim().toLowerCase();
      declarations.push({
        selector: currentSelector(),
        media: currentMedia(),
        prop,
        value,
      });
      continue;
    }
    break;
  }
  return declarations;
}

function splitSelectorList(selector: string): string[] {
  const out: string[] = [];
  let current = "";
  let paren = 0;
  for (const ch of selector) {
    if (ch === "(") paren += 1;
    else if (ch === ")") paren = Math.max(0, paren - 1);
    if (ch === "," && paren === 0) {
      out.push(current.trim());
      current = "";
      continue;
    }
    current += ch;
  }
  if (current.trim()) out.push(current.trim());
  return out;
}

const HAS_INFINITE_TOKEN = /(?:^|\s)infinite(?:\s|$)/;
const HAS_PAUSED_TOKEN = /(?:^|\s)paused(?:\s|$)/;
const HAS_NONE_TOKEN = /(?:^|\s)none(?:\s|$)/;
const REDUCED_MOTION_MEDIA = /prefers-reduced-motion\s*:\s*reduce/i;

describe("Home resting motion invariants", () => {
  const landingCssPath = path.resolve(
    path.dirname(fileURLToPath(import.meta.url)),
    "../styles/landing.css",
  );
  const css = fs.readFileSync(landingCssPath, "utf8");
  const declarations = parseDeclarations(css);

  it("keeps every decorative infinite animation paused at rest", () => {
    const runningAtRest: string[] = [];
    for (const decl of declarations) {
      if (decl.media && REDUCED_MOTION_MEDIA.test(decl.media)) continue;
      const isAnimationProp =
        decl.prop === "animation" || decl.prop === "animation-name";
      if (!isAnimationProp) continue;
      if (!HAS_INFINITE_TOKEN.test(decl.value)) continue;
      if (decl.selector.includes('[data-img-state="loading"]')) continue;
      if (!HAS_PAUSED_TOKEN.test(decl.value)) {
        runningAtRest.push(`${decl.selector} { ${decl.prop}: ${decl.value} }`);
      }
    }
    assert.deepEqual(
      runningAtRest,
      [],
      `infinite decorative animations must be paused at rest:\n${runningAtRest.join("\n")}`,
    );
  });

  it("resumes every decorative infinite animation while the Home route is visible", () => {
    const normalizeSelector = (selector: string): string =>
      selector.replace(/\s+/g, " ").trim();
    const infiniteSelectors = new Set<string>();
    for (const decl of declarations) {
      if (decl.media && REDUCED_MOTION_MEDIA.test(decl.media)) continue;
      if (
        (decl.prop !== "animation" && decl.prop !== "animation-name") ||
        !HAS_INFINITE_TOKEN.test(decl.value)
      ) {
        continue;
      }
      if (decl.selector.includes('[data-img-state="loading"]')) continue;
      for (const selector of splitSelectorList(decl.selector)) {
        infiniteSelectors.add(normalizeSelector(selector));
      }
    }
    const homeActiveScope =
      'html:not([data-boot="app"]):not([data-route="app"])' +
      " #home-landing:not([hidden])";
    const runningSelectors = new Set<string>();
    for (const decl of declarations) {
      if (decl.prop !== "animation-play-state" || decl.value !== "running") {
        continue;
      }
      if (
        decl.media &&
        !/prefers-reduced-motion\s*:\s*no-preference/i.test(decl.media)
      ) {
        continue;
      }
      for (const selector of splitSelectorList(decl.selector)) {
        const normalized = normalizeSelector(selector);
        if (normalized.startsWith(`${homeActiveScope} `)) {
          runningSelectors.add(normalized);
        }
      }
    }
    const missing = [...infiniteSelectors].filter(
      (selector) => !runningSelectors.has(`${homeActiveScope} ${selector}`),
    );
    assert.deepEqual(
      missing,
      [],
      `decorative infinite animations must resume while the Home route is visible:\n${missing.join("\n")}`,
    );
    assert.ok(
      infiniteSelectors.size > 0,
      "expected at least one infinite animation declaration to verify",
    );
  });

  it("keeps calm drift live but gentle under prefers-reduced-motion: reduce while disabling pulse, glow, and rails", () => {
    const reducedMotionDecls = declarations.filter(
      (decl) => decl.media && REDUCED_MOTION_MEDIA.test(decl.media),
    );
    const disabledSelectors = new Set<string>();
    const gentledSelectors = new Set<string>();
    for (const decl of reducedMotionDecls) {
      for (const selector of splitSelectorList(decl.selector)) {
        const disables =
          (decl.prop === "animation" || decl.prop === "animation-name") &&
          HAS_NONE_TOKEN.test(decl.value);
        if (disables) {
          disabledSelectors.add(selector);
          continue;
        }
        const gentles =
          decl.prop === "animation-duration" ||
          decl.prop === "--float-amp" ||
          decl.prop === "--levitate-y";
        if (gentles) {
          gentledSelectors.add(selector);
        }
      }
    }
    for (const selector of [
      ".home-hero-aurora",
      ".home-hero-rail",
      ".home-eyebrow-dot::after",
      ".home-hero-shot-glow",
    ]) {
      assert.ok(
        disabledSelectors.has(selector),
        `reduced-motion must disable ${selector}`,
      );
    }
    for (const selector of [
      ".home-float-card",
      ".home-marquee-track",
      ".home-hero-levitate",
    ]) {
      assert.ok(
        !disabledSelectors.has(selector),
        `reduced-motion must keep calm drift live for ${selector}`,
      );
      assert.ok(
        gentledSelectors.has(selector),
        `reduced-motion must slow or soften ${selector}`,
      );
    }
  });

  it("does not leave resting GPU layer promotion hints in landing.css", () => {
    const lingering = declarations.filter(
      (decl) =>
        decl.prop === "will-change" &&
        !HAS_NONE_TOKEN.test(decl.value) &&
        decl.value !== "auto",
    );
    assert.deepEqual(
      lingering.map(
        (decl) => `${decl.selector} { will-change: ${decl.value} }`,
      ),
      [],
      "resting Home elements must not keep will-change layer promotions",
    );
  });
});

describe("Bootcamp Duel Board resting motion invariants", () => {
  const stylesCssPath = path.join(REPO_ROOT, "web", "styles.css");
  const declarations = parseDeclarations(fs.readFileSync(stylesCssPath, "utf8"));

  const isBoardMotionSelector = (selector: string): boolean =>
    selector.startsWith(".duel-anim-") || selector === ".duel-or-feeder-path";

  const boardInfiniteSelectors = new Set<string>();
  for (const decl of declarations) {
    if (decl.media && REDUCED_MOTION_MEDIA.test(decl.media)) continue;
    if (decl.prop !== "animation" && decl.prop !== "animation-name") continue;
    if (!HAS_INFINITE_TOKEN.test(decl.value)) continue;
    for (const selector of splitSelectorList(decl.selector)) {
      if (isBoardMotionSelector(selector)) boardInfiniteSelectors.add(selector);
    }
  }

  it("covers the Bootcamp Duel Board animation selectors", () => {
    assert.ok(
      boardInfiniteSelectors.size >= 40,
      `expected the full Duel Board animation selector set, found ${boardInfiniteSelectors.size}`,
    );
  });

  it("pauses every Duel Board infinite animation at rest", () => {
    const pausedSelectors = new Set<string>();
    for (const decl of declarations) {
      if (decl.media && REDUCED_MOTION_MEDIA.test(decl.media)) continue;
      if (decl.prop !== "animation-play-state" || !HAS_PAUSED_TOKEN.test(decl.value)) {
        continue;
      }
      for (const selector of splitSelectorList(decl.selector)) {
        pausedSelectors.add(selector);
      }
    }
    const unpaused = [...boardInfiniteSelectors].filter(
      (selector) => !pausedSelectors.has(selector),
    );
    assert.deepEqual(
      unpaused,
      [],
      `Duel Board animations must be paused at rest:\n${unpaused.join("\n")}`,
    );
  });

  it("resumes Duel Board animations only inside the active-motion board state", () => {
    const runningSelectors = new Set<string>();
    for (const decl of declarations) {
      if (decl.media && REDUCED_MOTION_MEDIA.test(decl.media)) continue;
      const isPlayStateProp =
        decl.prop === "animation-play-state" || decl.prop === "animation";
      if (!isPlayStateProp) continue;
      if (!/(?:^|\s)running(?:\s|$)/.test(decl.value)) continue;
      for (const selector of splitSelectorList(decl.selector)) {
        runningSelectors.add(selector);
      }
    }
    const missing = [...boardInfiniteSelectors].filter(
      (selector) =>
        !runningSelectors.has(`.duel-board-motion-active ${selector}`),
    );
    assert.deepEqual(
      missing,
      [],
      `Duel Board animations must resume only under .duel-board-motion-active:\n${missing.join("\n")}`,
    );
  });

  it("keeps Duel Board playback animations live under prefers-reduced-motion: reduce while resting boards remain paused", () => {
    const reducedDisabled = new Set<string>();
    for (const decl of declarations) {
      if (!decl.media || !REDUCED_MOTION_MEDIA.test(decl.media)) continue;
      if (decl.prop !== "animation" && decl.prop !== "animation-name") continue;
      if (!HAS_NONE_TOKEN.test(decl.value)) continue;
      for (const selector of splitSelectorList(decl.selector)) {
        reducedDisabled.add(selector);
      }
    }
    const killedActivePlayback = [...boardInfiniteSelectors].filter((selector) =>
      reducedDisabled.has(selector),
    );
    assert.deepEqual(
      killedActivePlayback,
      [],
      `reduced-motion must not disable Duel Board playback animations (resting pause already prevents motion at rest):\n${killedActivePlayback.join("\n")}`,
    );
  });
});

describe("All web/styles.css infinite animation resting invariants", () => {
  const stylesCssPath = path.join(REPO_ROOT, "web", "styles.css");
  const declarations = parseDeclarations(fs.readFileSync(stylesCssPath, "utf8"));

  const normalizeSelector = (selector: string): string =>
    selector.replace(/\s+/g, " ").trim();

  const isExplicitLoadingStateSelector = (selector: string): boolean => {
    const normalized = normalizeSelector(selector);
    if (normalized === ".card-list-loading-spinner") return true;
    const excludesArtworkState = (state: string): boolean =>
      new RegExp(`:not\\(\\s*\\[data-artwork-state="${state}"\\]\\s*\\)`).test(
        normalized,
      );
    const gatedOnLoadingArtwork =
      normalized.includes('[data-artwork-state="loading"]') ||
      (excludesArtworkState("loaded") &&
        excludesArtworkState("fallback") &&
        excludesArtworkState("placeholder"));
    if (!gatedOnLoadingArtwork) return false;
    if (
      normalized.startsWith(".ygo-card-artwork-image") &&
      normalized.includes(".ygo-card-artwork-loading-overlay")
    ) {
      return true;
    }
    return (
      normalized.startsWith(".mdm-tile-art-wrap") &&
      (normalized.endsWith("::before") || normalized.endsWith("::after"))
    );
  };

  const infiniteSelectors = new Set<string>();
  for (const decl of declarations) {
    if (decl.media && REDUCED_MOTION_MEDIA.test(decl.media)) continue;
    if (decl.prop !== "animation" && decl.prop !== "animation-name") continue;
    if (!HAS_INFINITE_TOKEN.test(decl.value)) continue;
    for (const selector of splitSelectorList(decl.selector)) {
      infiniteSelectors.add(selector);
    }
  }

  const persistentInfiniteSelectors = [...infiniteSelectors].filter(
    (selector) => !isExplicitLoadingStateSelector(selector),
  );

  it("covers the web/styles.css infinite animation surface", () => {
    assert.ok(
      persistentInfiniteSelectors.length > 0,
      "expected persistent infinite animations to audit in web/styles.css",
    );
    assert.ok(
      infiniteSelectors.size > persistentInfiniteSelectors.length,
      "expected loading-state-only animations to be classified explicitly",
    );
  });

  it("pauses every persistent infinite animation at rest", () => {
    const pausedSelectors = new Set<string>();
    for (const decl of declarations) {
      if (decl.media && REDUCED_MOTION_MEDIA.test(decl.media)) continue;
      const pausesAnimation =
        ((decl.prop === "animation" || decl.prop === "animation-name") &&
          HAS_PAUSED_TOKEN.test(decl.value)) ||
        (decl.prop === "animation-play-state" && HAS_PAUSED_TOKEN.test(decl.value));
      if (!pausesAnimation) continue;
      for (const selector of splitSelectorList(decl.selector)) {
        pausedSelectors.add(selector);
      }
    }
    const unpaused = persistentInfiniteSelectors.filter(
      (selector) => !pausedSelectors.has(selector),
    );
    assert.deepEqual(
      unpaused,
      [],
      `persistent infinite animations must be paused at rest:\n${unpaused.join("\n")}`,
    );
  });

  it("resumes persistent infinite animations only under .duel-board-motion-active", () => {
    const runningSelectors = new Set<string>();
    for (const decl of declarations) {
      if (decl.media && REDUCED_MOTION_MEDIA.test(decl.media)) continue;
      if (decl.prop !== "animation" && decl.prop !== "animation-play-state") {
        continue;
      }
      if (!/(?:^|\s)running(?:\s|$)/.test(decl.value)) continue;
      for (const selector of splitSelectorList(decl.selector)) {
        runningSelectors.add(selector);
      }
    }
    const missing = persistentInfiniteSelectors.filter(
      (selector) => !runningSelectors.has(`.duel-board-motion-active ${selector}`),
    );
    assert.deepEqual(
      missing,
      [],
      `persistent infinite animations must resume only under .duel-board-motion-active:\n${missing.join("\n")}`,
    );
  });

  it("keeps persistent infinite animations non-running under prefers-reduced-motion: reduce at rest", () => {
    const reducedDisabled = new Set<string>();
    const pausedOrDisabled = new Set<string>();
    for (const decl of declarations) {
      if (!decl.media || !REDUCED_MOTION_MEDIA.test(decl.media)) continue;
      if (decl.prop !== "animation" && decl.prop !== "animation-name") continue;
      if (!HAS_NONE_TOKEN.test(decl.value)) continue;
      for (const selector of splitSelectorList(decl.selector)) {
        reducedDisabled.add(selector);
      }
    }
    for (const decl of declarations) {
      if (decl.media && REDUCED_MOTION_MEDIA.test(decl.media)) continue;
      const pausesAnimation =
        ((decl.prop === "animation" || decl.prop === "animation-name") &&
          HAS_PAUSED_TOKEN.test(decl.value)) ||
        (decl.prop === "animation-play-state" && HAS_PAUSED_TOKEN.test(decl.value));
      if (!pausesAnimation) continue;
      for (const selector of splitSelectorList(decl.selector)) {
        pausedOrDisabled.add(selector);
      }
    }
    const missing = persistentInfiniteSelectors.filter(
      (selector) =>
        !reducedDisabled.has(selector) && !pausedOrDisabled.has(selector),
    );
    assert.deepEqual(
      missing,
      [],
      `reduced-motion must leave every persistent infinite animation paused or disabled at rest:\n${missing.join("\n")}`,
    );
  });
});

describe("Bootcamp Duel Board SMIL resting invariants", () => {
  const smilFiles = [
    path.join(REPO_ROOT, "crates/ygo-psct-wasm/src/components/duel_board.rs"),
    path.join(
      REPO_ROOT,
      "crates/ygo-psct-wasm/src/components/duel_board_aura.rs",
    ),
  ];
  const smilTagLine = /^(?:animateMotion|animateTransform|animate)\s*\{$/;

  interface SmilBlock {
    file: string;
    line: number;
    body: string;
  }

  const blocks: SmilBlock[] = [];
  for (const file of smilFiles) {
    const lines = fs.readFileSync(file, "utf8").split("\n");
    for (let i = 0; i < lines.length; i += 1) {
      if (!smilTagLine.test(lines[i].trim())) continue;
      const start = i + 1;
      const bodyLines: string[] = [];
      let depth = 1;
      i += 1;
      while (i < lines.length && depth > 0) {
        const line = lines[i];
        depth += (line.match(/\{/g)?.length ?? 0) - (line.match(/\}/g)?.length ?? 0);
        bodyLines.push(line);
        i += 1;
      }
      blocks.push({ file, line: start, body: bodyLines.join("\n") });
      i -= 1;
    }
  }

  it("emits no hard-coded indefinite SMIL timing at rest", () => {
    assert.ok(blocks.length > 0, "expected SMIL emissions in Duel Board sources");
    const hardCoded: string[] = [];
    const missingGuards: string[] = [];
    for (const block of blocks) {
      if (/"repeatCount"\s*:\s*"indefinite"|repeat_count\s*:\s*"indefinite"/.test(block.body)) {
        hardCoded.push(`${path.basename(block.file)}:${block.line}`);
      }
      const missing: string[] = [];
      if (!/smil_repeat_count\(\)/.test(block.body)) missing.push("repeatCount");
      if (!/smil_begin\(/.test(block.body)) missing.push("begin");
      if (!/fill\s*:\s*"freeze"/.test(block.body)) missing.push("fill=freeze");
      if (missing.length > 0) {
        missingGuards.push(`${path.basename(block.file)}:${block.line} (${missing.join(", ")})`);
      }
    }
    assert.deepEqual(
      hardCoded,
      [],
      `SMIL elements must not hard-code repeatCount=indefinite:\n${hardCoded.join("\n")}`,
    );
    assert.deepEqual(
      missingGuards,
      [],
      `every SMIL element must use shared resting-motion guards:\n${missingGuards.join("\n")}`,
    );
  });
});
