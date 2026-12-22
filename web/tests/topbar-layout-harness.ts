/**
 * Deterministic topbar CSS-grid geometry evaluator used by web tests.
 *
 * Reads the real shipped CSS (`shell.css` + `pwa.css`) and resolves the
 * applicable `@media` rules + `:has(...)` PWA state selectors for a viewport,
 * then computes the actual grid track/box geometry for representative group
 * intrinsic widths. This verifies row assignment, bounded gaps, no overflow,
 * no brand-internal phantom space, and no PWA internal wrapping without
 * requiring a browser layout engine in Bun.
 */

export type TopbarPwaState =
  | "compact"
  | "update"
  | "data"
  | "storage"
  | "update-data"
  | "update-storage"
  | "data-storage"
  | "all";

export const TOPBAR_PWA_STATES: TopbarPwaState[] = [
  "compact",
  "update",
  "data",
  "storage",
  "update-data",
  "update-storage",
  "data-storage",
  "all",
];

export const TOPBAR_PWA_NOTICE_STATES: TopbarPwaState[] =
  TOPBAR_PWA_STATES.filter((state) => state !== "compact");

/** Visible compact labels rendered by the optional PWA notice controls. */
export const TOPBAR_PWA_COMPACT_LABELS = {
  update: "Update",
  data: "Refresh",
  storage: "Storage low",
} as const;

export type TopbarPwaCompactLabel =
  (typeof TOPBAR_PWA_COMPACT_LABELS)[keyof typeof TOPBAR_PWA_COMPACT_LABELS];

export interface TopbarPwaComponentWidths {
  status: number;
  install: number;
  gap: number;
  labels: Record<TopbarPwaCompactLabel, number>;
}

const PWA_LABELS_BY_STATE: Record<
  TopbarPwaState,
  Array<keyof typeof TOPBAR_PWA_COMPACT_LABELS>
> = {
  compact: [],
  update: ["update"],
  data: ["data"],
  storage: ["storage"],
  "update-data": ["update", "data"],
  "update-storage": ["update", "storage"],
  "data-storage": ["data", "storage"],
  all: ["update", "data", "storage"],
};

export function computePwaIntrinsicWidths(
  components: TopbarPwaComponentWidths,
): Record<TopbarPwaState, number> {
  const widths = {} as Record<TopbarPwaState, number>;
  for (const state of TOPBAR_PWA_STATES) {
    let width = components.status + components.gap + components.install;
    for (const labelKey of PWA_LABELS_BY_STATE[state]) {
      const label =
        TOPBAR_PWA_COMPACT_LABELS[
          labelKey as keyof typeof TOPBAR_PWA_COMPACT_LABELS
        ];
      width += components.gap + components.labels[label];
    }
    widths[state] = Math.round(width * 100) / 100;
  }
  return widths;
}

export interface TopbarIntrinsicWidths {
  brand: number;
  actions: number;
  pwa: Record<TopbarPwaState, number>;
}

export interface TopbarScenario {
  name: string;
  width: number;
  height: number;
  state: TopbarPwaState;
  intrinsic: TopbarIntrinsicWidths;
}

export interface TopbarBox {
  x: number;
  width: number;
  right: number;
  colStart: number;
  colEnd: number;
  rowStart: number;
  rowEnd: number;
}

export interface TopbarGeometry {
  contentWidth: number;
  columnGap: number;
  rowGap: number;
  columns: number[];
  rows: number;
  gridTemplateColumns: string;
  gridTemplateAreas: string;
  boxes: Record<"brand" | "search" | "pwa" | "actions", TopbarBox>;
  rowGaps: number[][];
  trailingGaps: number[];
  pwaJustifyContent: string;
  pwaSlotFlex: string;
  pwaSlotMinWidth: string;
  pwaExperienceFlexWrap: string;
  brandTitleHidden: boolean;
  brandTitlePosition: string;
  brandTitleClipPath: string;
  appWordmarkHidden: boolean;
  appWordmarkPosition: string;
  appWordmarkClipPath: string;
  wordmarkHidden: boolean;
  brandFlexDeclarations: string[];
  brandMinWidth: string;
  brandLinkMinWidth: string;
  searchMinWidth: number;
  searchBoxWidth: number;
  searchInputPaddingLeft: number;
  searchInputPaddingRight: number;
  searchInputBorderLeft: number;
  searchInputBorderRight: number;
  searchInputFontSize: number;
  /** Editable text area inside the search input after padding/borders/hint. */
  searchInputContentWidth: number;
  overflow: number;
}

interface Rule {
  media: string;
  selector: string;
  declarations: Array<[string, string]>;
  order: number;
}

const SCROLLBAR_WIDTH = 15;
const ROOT_FONT_SIZE = 16;

function stripComments(css: string): string {
  return css.replace(/\/\*[\s\S]*?\*\//g, "");
}

function normalizeWhitespace(value: string): string {
  return value.replace(/\s+/g, " ").trim();
}

function findMatchingBrace(text: string, openIndex: number): number {
  let depth = 0;
  let quote: string | null = null;
  for (let i = openIndex; i < text.length; i += 1) {
    const ch = text[i];
    if (quote) {
      if (ch === quote && text[i - 1] !== "\\") quote = null;
      continue;
    }
    if (ch === '"' || ch === "'") {
      quote = ch;
      continue;
    }
    if (ch === "{") depth += 1;
    else if (ch === "}") {
      depth -= 1;
      if (depth === 0) return i;
    }
  }
  return text.length - 1;
}

interface BlockContents {
  declarations: Array<[string, string]>;
  nested: Array<{ prelude: string; body: string }>;
}

function parseBlockContents(block: string): BlockContents {
  const declarations: Array<[string, string]> = [];
  const nested: Array<{ prelude: string; body: string }> = [];
  let segment = "";
  let depth = 0;
  let quote: string | null = null;
  const pushDeclaration = (raw: string): void => {
    const decl = raw.trim();
    if (!decl) return;
    const colon = decl.indexOf(":");
    if (colon > 0) {
      declarations.push([
        decl.slice(0, colon).trim(),
        normalizeWhitespace(decl.slice(colon + 1)),
      ]);
    }
  };
  for (let i = 0; i < block.length; i += 1) {
    const ch = block[i];
    if (quote) {
      segment += ch;
      if (ch === quote && block[i - 1] !== "\\") quote = null;
      continue;
    }
    if (ch === '"' || ch === "'") {
      quote = ch;
      segment += ch;
      continue;
    }
    if (ch === "(") depth += 1;
    if (ch === ")") depth = Math.max(0, depth - 1);
    if (ch === "{" && depth === 0) {
      const close = findMatchingBrace(block, i);
      const prelude = normalizeWhitespace(segment);
      segment = "";
      nested.push({ prelude, body: block.slice(i + 1, close) });
      i = close;
      continue;
    }
    if (ch === ";" && depth === 0) {
      pushDeclaration(segment);
      segment = "";
      continue;
    }
    segment += ch;
  }
  pushDeclaration(segment);
  return { declarations, nested };
}

function resolveNestedSelector(parent: string, nested: string): string {
  return splitTopLevel(nested, ",")
    .map((part) => {
      const trimmed = part.trim();
      if (!trimmed) return "";
      return trimmed.includes("&")
        ? trimmed.replace(/&/g, parent)
        : `${parent} ${trimmed}`;
    })
    .filter((part) => part.length > 0)
    .join(", ");
}

function emitRule(
  selector: string,
  body: string,
  media: string,
  counter: { order: number },
  out: Rule[],
): void {
  const { declarations, nested } = parseBlockContents(body);
  if (declarations.length > 0) {
    out.push({ media, selector, declarations, order: counter.order });
    counter.order += 1;
  }
  for (const child of nested) {
    if (child.prelude.startsWith("@media")) {
      const condition = normalizeWhitespace(
        child.prelude.slice("@media".length),
      );
      const combined = media ? `${media} and ${condition}` : condition;
      emitRule(selector, child.body, combined, counter, out);
    } else if (
      !child.prelude.startsWith("@") &&
      child.prelude.length > 0
    ) {
      emitRule(
        resolveNestedSelector(selector, child.prelude),
        child.body,
        media,
        counter,
        out,
      );
    }
  }
}

function parseRules(
  css: string,
  media: string,
  counter: { order: number },
  out: Rule[],
): void {
  let i = 0;
  while (i < css.length) {
    while (i < css.length && /\s/.test(css[i])) i += 1;
    if (i >= css.length) break;
    if (css[i] === ";") {
      i += 1;
      continue;
    }
    let open = i;
    let quote: string | null = null;
    let parenDepth = 0;
    while (open < css.length) {
      const ch = css[open];
      if (quote) {
        if (ch === quote && css[open - 1] !== "\\") quote = null;
      } else if (ch === '"' || ch === "'") {
        quote = ch;
      } else if (ch === "(") parenDepth += 1;
      else if (ch === ")") parenDepth = Math.max(0, parenDepth - 1);
      else if (parenDepth === 0 && (ch === "{" || ch === ";")) break;
      open += 1;
    }
    if (open >= css.length) break;
    const prelude = normalizeWhitespace(css.slice(i, open));
    if (css[open] === ";") {
      i = open + 1;
      continue;
    }
    const close = findMatchingBrace(css, open);
    const body = css.slice(open + 1, close);
    i = close + 1;
    if (prelude.startsWith("@media")) {
      const condition = normalizeWhitespace(prelude.slice("@media".length));
      const combined = media ? `${media} and ${condition}` : condition;
      parseRules(body, combined, counter, out);
    } else if (!prelude.startsWith("@") && prelude.length > 0) {
      emitRule(prelude, body, media, counter, out);
    }
  }
}

function extractRules(css: string): Rule[] {
  const out: Rule[] = [];
  parseRules(stripComments(css), "", { order: 0 }, out);
  return out;
}

function evalLength(value: string, layoutWidth: number, viewportWidth: number): number {
  const trimmed = value.trim();
  const pxMatch = /^(-?[\d.]+)px$/.exec(trimmed);
  if (pxMatch) return Number(pxMatch[1]);
  const remMatch = /^(-?[\d.]+)rem$/.exec(trimmed);
  if (remMatch) return Number(remMatch[1]) * ROOT_FONT_SIZE;
  const emMatch = /^(-?[\d.]+)em$/.exec(trimmed);
  if (emMatch) return Number(emMatch[1]) * ROOT_FONT_SIZE;
  const vwMatch = /^(-?[\d.]+)vw$/.exec(trimmed);
  if (vwMatch) return (Number(vwMatch[1]) / 100) * viewportWidth;
  const pctMatch = /^(-?[\d.]+)%$/.exec(trimmed);
  if (pctMatch) return (Number(pctMatch[1]) / 100) * layoutWidth;
  if (trimmed === "0") return 0;
  if (trimmed.startsWith("clamp(")) {
    const args = splitTopLevel(trimmed.slice(6, -1), ",");
    const values = args.map((arg) => evalLength(arg, layoutWidth, viewportWidth));
    return Math.min(Math.max(values[0], values[1]), values[2]);
  }
  if (trimmed.startsWith("max(")) {
    const args = splitTopLevel(trimmed.slice(4, -1), ",");
    return Math.max(...args.map((arg) => evalLength(arg, layoutWidth, viewportWidth)));
  }
  if (trimmed.startsWith("min(")) {
    const args = splitTopLevel(trimmed.slice(4, -1), ",");
    return Math.min(...args.map((arg) => evalLength(arg, layoutWidth, viewportWidth)));
  }
  if (trimmed.startsWith("calc(")) {
    const inner = trimmed.slice(5, -1).trim();
    const calcMatch =
      /^\(100% - 2400px\)\s*\/\s*2\s*\+\s*([\d.]+)rem$/.exec(inner);
    if (calcMatch) {
      return (layoutWidth - 2400) / 2 + Number(calcMatch[1]) * ROOT_FONT_SIZE;
    }
    const simple = inner.replace(/([\d.]+)(rem|px)/g, (_m, n, unit) =>
      String(unit === "rem" ? Number(n) * ROOT_FONT_SIZE : Number(n)),
    );
    if (/^[\d.+\-*/() ]+$/.test(simple)) {
      return Number(Function(`"use strict"; return (${simple});`)());
    }
  }
  const numeric = Number(trimmed);
  if (Number.isFinite(numeric)) return numeric;
  throw new Error(`Unsupported CSS length: ${value}`);
}

function splitTopLevel(value: string, separator: string): string[] {
  const parts: string[] = [];
  let depth = 0;
  let start = 0;
  let quote: string | null = null;
  for (let i = 0; i < value.length; i += 1) {
    const ch = value[i];
    if (quote) {
      if (ch === quote && value[i - 1] !== "\\") quote = null;
      continue;
    }
    if (ch === '"' || ch === "'") {
      quote = ch;
      continue;
    }
    if (ch === "(") depth += 1;
    else if (ch === ")") depth -= 1;
    else if (ch === separator && depth === 0) {
      parts.push(value.slice(start, i).trim());
      start = i + 1;
    }
  }
  parts.push(value.slice(start).trim());
  return parts.filter((part) => part.length > 0);
}

function tokenizeWhitespaceTopLevel(value: string): string[] {
  const parts: string[] = [];
  let depth = 0;
  let start = -1;
  for (let i = 0; i < value.length; i += 1) {
    const ch = value[i];
    if (ch === "(") depth += 1;
    if (ch === ")") depth = Math.max(0, depth - 1);
    if (/\s/.test(ch) && depth === 0) {
      if (start >= 0) {
        parts.push(value.slice(start, i));
        start = -1;
      }
    } else if (start < 0) {
      start = i;
    }
  }
  if (start >= 0) parts.push(value.slice(start));
  return parts;
}

function mediaMatches(media: string, width: number, height: number): boolean {
  if (!media) return true;
  const alternatives = splitTopLevel(media, ",");
  return alternatives.some((alternative) => {
    const conditions = alternative.split(/\s+and\s+/);
    return conditions.every((condition) => {
      const trimmed = condition.trim();
      const match =
        /^\((min|max)-(width|height):\s*([\d.]+)px\)$/.exec(trimmed);
      if (match) {
        const [, bound, axis, numeric] = match;
        const actual = axis === "width" ? width : height;
        const limit = Number(numeric);
        return bound === "min" ? actual >= limit : actual <= limit;
      }
      // Model the desktop fine-pointer environment so the search shortcut hint
      // and its reserved input padding are accounted for in content width.
      if (trimmed === "(hover: hover)" || trimmed === "(pointer: fine)") {
        return true;
      }
      if (trimmed === "(hover: none)" || trimmed === "(pointer: coarse)") {
        return false;
      }
      return false;
    });
  });
}

function parseHasBlocks(selector: string): {
  hasBlocks: string[];
  remainder: string;
} | null {
  if (!selector.startsWith(".topbar")) return null;
  const afterTopbar = selector[".topbar".length];
  if (
    afterTopbar !== undefined &&
    afterTopbar !== ":" &&
    !/\s/.test(afterTopbar) &&
    afterTopbar !== ">"
  ) {
    return null;
  }
  let cursor = ".topbar".length;
  const hasBlocks: string[] = [];
  while (selector.slice(cursor).startsWith(":has(")) {
    const open = cursor + 4;
    let depth = 0;
    let close = -1;
    for (let i = open; i < selector.length; i += 1) {
      if (selector[i] === "(") depth += 1;
      else if (selector[i] === ")") {
        depth -= 1;
        if (depth === 0) {
          close = i;
          break;
        }
      }
    }
    if (close < 0) return null;
    hasBlocks.push(selector.slice(open + 1, close).trim());
    cursor = close + 1;
  }
  return { hasBlocks, remainder: selector.slice(cursor).trim() };
}

const STATE_VISIBLE_OPTIONAL_IDS: Record<TopbarPwaState, string[]> = {
  compact: [],
  update: ["pwa-update-btn"],
  data: ["pwa-data-update-btn"],
  storage: ["pwa-storage-notice"],
  "update-data": ["pwa-update-btn", "pwa-data-update-btn"],
  "update-storage": ["pwa-update-btn", "pwa-storage-notice"],
  "data-storage": ["pwa-data-update-btn", "pwa-storage-notice"],
  all: ["pwa-update-btn", "pwa-data-update-btn", "pwa-storage-notice"],
};

function hasBlockMatches(block: string, state: TopbarPwaState): boolean {
  const visible = STATE_VISIBLE_OPTIONAL_IDS[state];
  const alternatives = splitTopLevel(block, ",");
  return alternatives.some((alternative) => {
    const idMatch = /#([\w-]+)/.exec(alternative);
    if (!idMatch) return false;
    return visible.includes(idMatch[1]);
  });
}

type TopbarSelectorTarget =
  | ".topbar"
  | ".topbar-pwa-slot"
  | ".pwa-experience"
  | ".brand"
  | ".brand-home-link"
  | ".brand-title"
  | ".brand-home-link > h1"
  | ".search-row input";

function selectorAlternativeMatches(
  selector: string,
  target: TopbarSelectorTarget,
  state: TopbarPwaState,
): boolean {
  if (target === ".search-row input") {
    return (
      selector === ".search-row input" ||
      selector === ".topbar-search-cluster .search-row input"
    );
  }
  if (selector === target) return true;
  const hasParsed = parseHasBlocks(selector);
  if (!hasParsed) return false;
  if (!hasParsed.hasBlocks.every((block) => hasBlockMatches(block, state))) {
    return false;
  }
  const { remainder } = hasParsed;
  if (target === ".topbar") return remainder.length === 0;
  return remainder === target;
}

function selectorMatches(
  selector: string,
  target: TopbarSelectorTarget,
  state: TopbarPwaState,
): boolean {
  return splitTopLevel(selector, ",").some((alternative) =>
    selectorAlternativeMatches(alternative.trim(), target, state),
  );
}

function specificityOf(selector: string, target: string): [number, number, number] {
  const alternatives = selector
    .split(",")
    .map((part) => part.trim())
    .filter(Boolean);
  let best: [number, number, number] = [0, 0, 0];
  for (const alternative of alternatives) {
    const hasParsed = parseHasBlocks(alternative);
    const candidate: [number, number, number] = hasParsed
      ? [
          (hasParsed.hasBlocks.join(" ") ?? "").match(/#[\w-]+/g)?.length ?? 0,
          (target === ".topbar" ? 1 : 0) +
            hasParsed.hasBlocks.length +
            (hasParsed.remainder
              ? hasParsed.remainder.match(/\.[\w-]+/g)?.length ?? 0
              : 0),
          0,
        ]
      : [
          0,
          alternative.match(/[.#]?[\w-]+/g)?.filter((part) =>
            part.startsWith(".") || part.startsWith("#"),
          ).length ?? 1,
          /(?:^|\s|>)\s*[a-zA-Z][\w-]*/.test(alternative) ? 1 : 0,
        ];
    if (compareSpecificity(candidate, best) > 0) best = candidate;
  }
  return best;
}

function isVisuallyHidden(declarations: Record<string, string>): boolean {
  return (
    declarations.position === "absolute" &&
    declarations.width === "1px" &&
    declarations.height === "1px" &&
    declarations.overflow === "hidden" &&
    (declarations["clip-path"] ?? "").includes("inset(50%)")
  );
}

function compareSpecificity(
  a: [number, number, number],
  b: [number, number, number],
): number {
  for (let i = 0; i < 3; i += 1) {
    if (a[i] !== b[i]) return a[i] - b[i];
  }
  return 0;
}

function resolveVars(value: string, vars: Record<string, string>): string {
  let result = value;
  for (let pass = 0; pass < 4; pass += 1) {
    const replaced = result.replace(
      /var\((--[\w-]+)(?:\s*,\s*([^)]+))?\)/g,
      (_m, name: string, fallback: string | undefined) => {
        if (vars[name]) return vars[name];
        return (fallback ?? "").trim();
      },
    );
    if (replaced === result) break;
    result = replaced;
  }
  return result;
}

function collectComputed(
  rules: Rule[],
  target: TopbarSelectorTarget,
  width: number,
  height: number,
  state: TopbarPwaState,
): { declarations: Record<string, string>; specificity: Record<string, [number, number, number]> } {
  const declarations: Record<string, string> = {};
  const specificity: Record<string, [number, number, number]> = {};
  const seenOrder: Record<string, number> = {};
  for (const rule of rules) {
    if (!mediaMatches(rule.media, width, height)) continue;
    if (!selectorMatches(rule.selector, target, state)) continue;
    const spec = specificityOf(rule.selector, target);
    const expanded: Array<[string, string]> = [];
    for (const [prop, value] of rule.declarations) {
      if (prop === "padding") {
        const tokens = tokenizeWhitespaceTopLevel(value);
        if (tokens.length === 1) {
          expanded.push(["padding-top", tokens[0]], ["padding-right", tokens[0]], ["padding-bottom", tokens[0]], ["padding-left", tokens[0]]);
        } else if (tokens.length === 2) {
          expanded.push(["padding-top", tokens[0]], ["padding-right", tokens[1]], ["padding-bottom", tokens[0]], ["padding-left", tokens[1]]);
        } else if (tokens.length === 3) {
          expanded.push(["padding-top", tokens[0]], ["padding-right", tokens[1]], ["padding-bottom", tokens[2]], ["padding-left", tokens[1]]);
        } else if (tokens.length >= 4) {
          expanded.push(["padding-top", tokens[0]], ["padding-right", tokens[1]], ["padding-bottom", tokens[2]], ["padding-left", tokens[3]]);
        }
      } else if (prop === "padding-inline") {
        const tokens = tokenizeWhitespaceTopLevel(value);
        if (tokens.length === 1) {
          expanded.push(["padding-left", tokens[0]], ["padding-right", tokens[0]]);
        } else if (tokens.length >= 2) {
          expanded.push(["padding-left", tokens[0]], ["padding-right", tokens[1]]);
        }
      } else {
        expanded.push([prop, value]);
      }
    }
    for (const [prop, value] of expanded) {
      const prevSpec = specificity[prop];
      const prevOrder = seenOrder[prop] ?? -1;
      const cmp = prevSpec ? compareSpecificity(spec, prevSpec) : 1;
      if (!prevSpec || cmp > 0 || (cmp === 0 && rule.order >= prevOrder)) {
        declarations[prop] = value;
        specificity[prop] = spec;
        seenOrder[prop] = rule.order;
      }
    }
  }
  return { declarations, specificity };
}

interface ParsedTrack {
  kind: "auto" | "fr";
  min: number;
}

function parseTracks(
  template: string,
  layoutWidth: number,
  viewportWidth: number,
): ParsedTrack[] {
  return tokenizeWhitespaceTopLevel(template).map((token) => {
    if (token === "auto") return { kind: "auto", min: 0 };
    const minmax = /^minmax\((.+),\s*1fr\)$/.exec(token);
    if (minmax) {
      return {
        kind: "fr",
        min: evalLength(minmax[1], layoutWidth, viewportWidth),
      };
    }
    if (token === "1fr") return { kind: "fr", min: 0 };
    throw new Error(`Unsupported topbar grid track: ${token}`);
  });
}

const parsedRulesCache = new Map<string, Rule[]>();

function parseRulesForCss(css: { shell: string; pwa: string }): Rule[] {
  const key = `${css.shell}\u0000${css.pwa}`;
  const cached = parsedRulesCache.get(key);
  if (cached) return cached;
  const rules = [
    ...extractRules(css.shell),
    ...extractRules(css.pwa),
  ];
  // Preserve source order across both files with pwa.css after shell.css.
  let order = 0;
  for (const rule of rules) {
    rule.order = order;
    order += 1;
  }
  parsedRulesCache.set(key, rules);
  return rules;
}

export function computeTopbarGeometry(
  css: { shell: string; pwa: string },
  scenario: TopbarScenario,
  layoutWidth = scenario.width - SCROLLBAR_WIDTH,
): TopbarGeometry {
  const rules = parseRulesForCss(css);

  const topbar = collectComputed(
    rules,
    ".topbar",
    scenario.width,
    scenario.height,
    scenario.state,
  ).declarations;
  const brand = collectComputed(
    rules,
    ".brand",
    scenario.width,
    scenario.height,
    scenario.state,
  ).declarations;
  const brandLink = collectComputed(
    rules,
    ".brand-home-link",
    scenario.width,
    scenario.height,
    scenario.state,
  ).declarations;
  const pwaSlot = collectComputed(
    rules,
    ".topbar-pwa-slot",
    scenario.width,
    scenario.height,
    scenario.state,
  ).declarations;
  const pwaExperience = collectComputed(
    rules,
    ".pwa-experience",
    scenario.width,
    scenario.height,
    scenario.state,
  ).declarations;
  const brandTitle = collectComputed(
    rules,
    ".brand-title",
    scenario.width,
    scenario.height,
    scenario.state,
  ).declarations;
  const brandTitlePosition = brandTitle.position ?? "static";
  const brandTitleClipPath = brandTitle["clip-path"] ?? "none";
  const brandTitleHidden = isVisuallyHidden(brandTitle);
  const appWordmark = collectComputed(
    rules,
    ".brand-home-link > h1",
    scenario.width,
    scenario.height,
    scenario.state,
  ).declarations;
  const searchInput = collectComputed(
    rules,
    ".search-row input",
    scenario.width,
    scenario.height,
    scenario.state,
  ).declarations;
  const appWordmarkPosition = appWordmark.position ?? "static";
  const appWordmarkClipPath = appWordmark["clip-path"] ?? "none";
  const appWordmarkHidden = isVisuallyHidden(appWordmark);

  if (topbar.display !== "grid") {
    throw new Error(`topbar must be CSS grid, got display=${topbar.display ?? "unset"}`);
  }
  const columnsTemplate = topbar["grid-template-columns"];
  const areasTemplate = topbar["grid-template-areas"];
  if (!columnsTemplate || !areasTemplate) {
    throw new Error("topbar grid requires grid-template-columns and grid-template-areas");
  }

  const vars: Record<string, string> = {};
  for (const [prop, value] of Object.entries(topbar)) {
    if (prop.startsWith("--")) vars[prop] = value;
  }

  const paddingLeft = topbar["padding-left"]
    ? evalLength(
        resolveVars(topbar["padding-left"], vars),
        layoutWidth,
        scenario.width,
      )
    : 0;
  const paddingRight = topbar["padding-right"]
    ? evalLength(
        resolveVars(topbar["padding-right"], vars),
        layoutWidth,
        scenario.width,
      )
    : 0;

  const contentWidth = layoutWidth - paddingLeft - paddingRight;
  const columnGapValue = resolveVars(topbar["column-gap"] ?? "0", vars);
  const rowGapValue = resolveVars(topbar["row-gap"] ?? "0", vars);
  const columnGap = evalLength(columnGapValue, layoutWidth, scenario.width);
  const rowGap = evalLength(rowGapValue, layoutWidth, scenario.width);

  const tracks = parseTracks(columnsTemplate, layoutWidth, scenario.width);
  const areaRows = (areasTemplate.match(/"([^"]+)"/g) ?? []).map((quoted) =>
    quoted.slice(1, -1).trim().split(/\s+/),
  );
  if (areaRows.length === 0) throw new Error("topbar grid-template-areas is empty");
  for (const row of areaRows) {
    if (row.length !== tracks.length) {
      throw new Error(
        `grid-template-areas row has ${row.length} cells but ${tracks.length} columns`,
      );
    }
  }

  const itemAreas = {
    brand: "brand",
    search: "search",
    pwa: "pwa",
    actions: "actions",
  } as const;
  const placement: Record<
    "brand" | "search" | "pwa" | "actions",
    { colStart: number; colEnd: number; rowStart: number; rowEnd: number }
  > = {} as never;

  for (const [item, area] of Object.entries(itemAreas)) {
    let minRow = Infinity;
    let maxRow = -1;
    let minCol = Infinity;
    let maxCol = -1;
    for (let r = 0; r < areaRows.length; r += 1) {
      for (let c = 0; c < areaRows[r].length; c += 1) {
        if (areaRows[r][c] === area) {
          minRow = Math.min(minRow, r);
          maxRow = Math.max(maxRow, r);
          minCol = Math.min(minCol, c);
          maxCol = Math.max(maxCol, c);
        }
      }
    }
    if (maxRow < 0) {
      throw new Error(`grid-template-areas missing area "${area}" for ${item}`);
    }
    if (minRow !== maxRow) {
      throw new Error(`area "${area}" must occupy a single grid row`);
    }
    placement[item as keyof typeof placement] = {
      colStart: minCol,
      colEnd: maxCol,
      rowStart: minRow,
      rowEnd: maxRow,
    };
  }

  const intrinsicByItem: Record<"brand" | "search" | "pwa" | "actions", number> = {
    brand: scenario.intrinsic.brand,
    search: 0,
    pwa: scenario.intrinsic.pwa[scenario.state],
    actions: scenario.intrinsic.actions,
  };

  const trackWidths: number[] = new Array(tracks.length).fill(0);
  for (let c = 0; c < tracks.length; c += 1) {
    if (tracks[c].kind !== "auto") continue;
    let width = 0;
    for (const item of ["brand", "search", "pwa", "actions"] as const) {
      const p = placement[item];
      if (p.colStart === p.colEnd && p.colStart === c) {
        width = Math.max(width, intrinsicByItem[item]);
      }
    }
    trackWidths[c] = width;
  }

  let totalFr = 0;
  for (const track of tracks) {
    if (track.kind === "fr") totalFr += 1;
  }
  const fixedWidth = trackWidths.reduce((sum, w) => sum + w, 0);
  const totalGaps = columnGap * Math.max(0, tracks.length - 1);
  const remaining = contentWidth - fixedWidth - totalGaps;
  if (totalFr > 0) {
    const frSize = remaining / totalFr;
    for (let c = 0; c < tracks.length; c += 1) {
      if (tracks[c].kind === "fr") {
        trackWidths[c] = Math.max(tracks[c].min, frSize);
      }
    }
  }

  const trackStarts: number[] = [];
  let cursor = 0;
  for (let c = 0; c < trackWidths.length; c += 1) {
    trackStarts.push(cursor);
    cursor += trackWidths[c] + columnGap;
  }
  const usedWidth = trackWidths.reduce((sum, w) => sum + w, 0) + totalGaps;
  const overflow = usedWidth - contentWidth;

  const boxes = {} as Record<"brand" | "search" | "pwa" | "actions", TopbarBox>;
  for (const item of ["brand", "search", "pwa", "actions"] as const) {
    const p = placement[item];
    const start = trackStarts[p.colStart];
    let width = 0;
    for (let c = p.colStart; c <= p.colEnd; c += 1) {
      width += trackWidths[c];
      if (c < p.colEnd) width += columnGap;
    }
    boxes[item] = {
      x: start,
      width,
      right: start + width,
      colStart: p.colStart,
      colEnd: p.colEnd,
      rowStart: p.rowStart,
      rowEnd: p.rowEnd,
    };
  }

  const rowCount = areaRows.length;
  const rowGaps: number[][] = Array.from({ length: rowCount }, () => []);
  const trailingGaps: number[] = [];
  for (let r = 0; r < rowCount; r += 1) {
    const rowItems = (["brand", "search", "pwa", "actions"] as const)
      .filter((item) => boxes[item].rowStart === r && boxes[item].rowEnd === r)
      .map((item) => boxes[item])
      .sort((a, b) => a.x - b.x);
    if (rowItems.length === 0) continue;
    trailingGaps.push(contentWidth - rowItems[rowItems.length - 1].right);
    for (let idx = 1; idx < rowItems.length; idx += 1) {
      rowGaps[r].push(rowItems[idx].x - rowItems[idx - 1].right);
    }
  }

  // Resolve the minimum width of the grid track containing search.
  const searchPlacement = placement.search;
  const searchMinWidth =
    searchPlacement.colStart === searchPlacement.colEnd
      ? tracks[searchPlacement.colStart].min
      : 0;

  const brandFlexDeclarations = Object.entries(brand)
    .filter(([prop]) => prop === "flex" || prop === "flex-grow")
    .map(([prop, value]) => `${prop}: ${value}`);

  const inputVars = { ...vars };
  const inputPaddingLeft = searchInput["padding-left"]
    ? evalLength(
        resolveVars(searchInput["padding-left"], inputVars),
        layoutWidth,
        scenario.width,
      )
    : 0;
  const inputPaddingRight = searchInput["padding-right"]
    ? evalLength(
        resolveVars(searchInput["padding-right"], inputVars),
        layoutWidth,
        scenario.width,
      )
    : 0;
  const borderShorthand = searchInput.border
    ? evalLength(
        tokenizeWhitespaceTopLevel(
          resolveVars(searchInput.border, inputVars),
        )[0] ?? "0",
        layoutWidth,
        scenario.width,
      )
    : 0;
  const inputBorderLeft = searchInput["border-left-width"]
    ? evalLength(
        resolveVars(searchInput["border-left-width"], inputVars),
        layoutWidth,
        scenario.width,
      )
    : borderShorthand;
  const inputBorderRight = searchInput["border-right-width"]
    ? evalLength(
        resolveVars(searchInput["border-right-width"], inputVars),
        layoutWidth,
        scenario.width,
      )
    : borderShorthand;
  const searchInputFontSize = searchInput["font-size"]
    ? evalLength(
        resolveVars(searchInput["font-size"], inputVars),
        layoutWidth,
        scenario.width,
      )
    : 0;
  const searchInputContentWidth = Math.max(
    0,
    boxes.search.width -
      inputPaddingLeft -
      inputPaddingRight -
      inputBorderLeft -
      inputBorderRight,
  );

  return {
    contentWidth,
    columnGap,
    rowGap,
    columns: trackWidths,
    rows: rowCount,
    gridTemplateColumns: columnsTemplate,
    gridTemplateAreas: areasTemplate,
    boxes,
    rowGaps,
    trailingGaps,
    pwaJustifyContent: pwaSlot["justify-content"] ?? "flex-start",
    pwaSlotFlex: pwaSlot.flex ?? "",
    pwaSlotMinWidth: pwaSlot["min-width"] ?? "",
    pwaExperienceFlexWrap: pwaExperience["flex-wrap"] ?? "nowrap",
    brandTitleHidden,
    brandTitlePosition,
    brandTitleClipPath,
    appWordmarkHidden,
    appWordmarkPosition,
    appWordmarkClipPath,
    wordmarkHidden: brandTitleHidden && appWordmarkHidden,
    brandFlexDeclarations,
    brandMinWidth: brand["min-width"] ?? "",
    brandLinkMinWidth: brandLink["min-width"] ?? "",
    searchMinWidth,
    searchBoxWidth: boxes.search.width,
    searchInputPaddingLeft: inputPaddingLeft,
    searchInputPaddingRight: inputPaddingRight,
    searchInputBorderLeft: inputBorderLeft,
    searchInputBorderRight: inputBorderRight,
    searchInputFontSize,
    searchInputContentWidth,
    overflow,
  };
}
