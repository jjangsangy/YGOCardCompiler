export type BootMode = "home" | "app";

export function isHomePath(pathname: string): boolean {
  const normalized = pathname.replace(/\/+$/, "") || "/";
  return normalized === "/" || normalized === "/index.html";
}

export function resolveBootMode(pathname: string, search = ""): BootMode {
  if (!isHomePath(pathname)) {
    return "app";
  }
  const q = (new URLSearchParams(search).get("q") ?? "").trim();
  return q ? "app" : "home";
}

/**
 * Resolves the initial Card Browser deep-link query for cold boot:
 * - Legacy `/browse?...` URLs open the browser (empty string opens with no query).
 * - Home `/?q=...` URLs open the browser with the supplied query.
 * - Plain Home `/` returns `null` (static landing page).
 */
export function resolveInitialBrowseQuery(
  pathname: string,
  search: string,
): string | null {
  const query = (new URLSearchParams(search).get("q") ?? "").trim();
  if (pathname === "/browse") {
    return query;
  }
  if (isHomePath(pathname) && query) {
    return query;
  }
  return null;
}

export type StaticHomeShortcutAction =
  | "open-browse"
  | "open-shortcuts"
  | null;

export interface KeyEventLike {
  key: string;
  code?: string;
  defaultPrevented?: boolean;
  ctrlKey?: boolean;
  metaKey?: boolean;
  altKey?: boolean;
  shiftKey?: boolean;
}

export interface ActiveElementLike {
  tagName?: string;
  isContentEditable?: boolean;
}

export function isEditableElementLike(
  active: ActiveElementLike | null | undefined,
): boolean {
  if (!active) {
    return false;
  }
  const tag =
    typeof active.tagName === "string" ? active.tagName.toUpperCase() : "";
  if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") {
    return true;
  }
  return Boolean(active.isContentEditable);
}

/**
 * Resolves static-home keyboard shortcuts (`/`, `Cmd/Ctrl+K`, `?`) before WASM mounts,
 * honoring editable-element suppression and native browser modifier guards.
 */
export function resolveStaticHomeShortcut(
  event: KeyEventLike,
  activeElement: ActiveElementLike | null | undefined,
): StaticHomeShortcutAction {
  if (event.defaultPrevented || event.altKey) {
    return null;
  }
  const hasCmdOrCtrl = Boolean(event.ctrlKey || event.metaKey);
  if (hasCmdOrCtrl) {
    if (
      !event.shiftKey &&
      (event.key.toLowerCase() === "k" || event.code === "KeyK")
    ) {
      return "open-browse";
    }
    return null;
  }
  if (isEditableElementLike(activeElement)) {
    return null;
  }
  if (event.key === "/" && !event.shiftKey) {
    return "open-browse";
  }
  if (event.key === "?") {
    return "open-shortcuts";
  }
  return null;
}

export type LoaderKeyAction = "dismiss-loader" | "block-shortcuts" | "passthrough";

/**
 * Resolves keyboard handling while `#app-loader` is visible (`loading` or `error`),
 * allowing `Escape` to return cleanly to Home and blocking static-home shortcuts
 * from firing behind the overlay.
 */
export function resolveLoaderKeyAction(
  event: KeyEventLike,
  loaderState: string | undefined,
): LoaderKeyAction {
  if (loaderState !== "loading" && loaderState !== "error") {
    return "passthrough";
  }
  if (
    !event.defaultPrevented &&
    !event.ctrlKey &&
    !event.metaKey &&
    !event.altKey &&
    event.key === "Escape"
  ) {
    return "dismiss-loader";
  }
  return "block-shortcuts";
}

export function shouldDismissLoaderOnBackdropClick(
  isBackdropTarget: boolean,
  loaderState: string | undefined,
): boolean {
  return isBackdropTarget && loaderState === "loading";
}

export function buildBrowseSearchUrl(rawQuery: string): string {
  const trimmed = rawQuery.trim();
  if (!trimmed) {
    return "/";
  }
  return `/?q=${encodeURIComponent(trimmed)}`;
}

export interface ClickEventLike {
  defaultPrevented: boolean;
  button: number;
  metaKey: boolean;
  ctrlKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
}

export function shouldInterceptLinkClick(event: ClickEventLike): boolean {
  if (event.defaultPrevented) {
    return false;
  }
  if (event.button !== 0) {
    return false;
  }
  if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) {
    return false;
  }
  return true;
}

export interface AnchorLike {
  getAttribute(name: string): string | null;
  hasAttribute?(name: string): boolean;
  target?: string;
}

/**
 * Extracts a clean internal SPA path (e.g. `"/studio"`, `"/card/37818794"`, `"/?q=dragoon"`)
 * from an anchor element, returning `null` for external URLs, hash-only links, new-tab
 * targets, or download links.
 */
export function extractInternalSpaHref(anchor: AnchorLike): string | null {
  const rawHref = anchor.getAttribute("href");
  if (!rawHref) {
    return null;
  }
  const href = rawHref.trim();
  if (!href.startsWith("/") || href.startsWith("//")) {
    return null;
  }
  const target = (anchor.target ?? anchor.getAttribute("target") ?? "").trim();
  if (target && target.toLowerCase() !== "_self") {
    return null;
  }
  if (
    anchor.hasAttribute?.("download") ||
    anchor.getAttribute("download") !== null
  ) {
    return null;
  }
  return href;
}

function stripUrlQueryAndHash(url: string): string {
  return url.trim().split(/[?#]/, 1)[0]?.toLowerCase() ?? "";
}

export function isAvifUrl(url: string): boolean {
  return stripUrlQueryAndHash(url).endsWith(".avif");
}

export function isWebpUrl(url: string): boolean {
  return stripUrlQueryAndHash(url).endsWith(".webp");
}

function srcsetHasAvifCandidate(srcset: string): boolean {
  if (!srcset.trim()) {
    return false;
  }
  for (const rawCandidate of srcset.split(",")) {
    const candidateUrl = rawCandidate.trim().split(/\s+/, 1)[0] ?? "";
    if (candidateUrl && isAvifUrl(candidateUrl)) {
      return true;
    }
  }
  return false;
}

export interface PictureSourceLike {
  getAttribute(name: string): string | null;
  remove(): void;
}

export interface PictureLike {
  tagName: string;
  querySelectorAll(selector: string): Iterable<PictureSourceLike>;
}

export interface PictureImgLike {
  currentSrc: string;
  complete?: boolean;
  naturalWidth?: number;
  dataset: Record<string, string | undefined>;
  parentElement: PictureLike | null;
  getAttribute(name: string): string | null;
  setAttribute(name: string, value: string): void;
}

export interface PictureFallbackOptions {
  allowEmptyCurrentSrc?: boolean;
}

/**
 * Recovers a `<picture><source type="image/avif"><img src="...webp"></picture>`
 * element when a browser supports AVIF natively yet the `.avif` request fails
 * (e.g., 404, proxy block, or CDN error). Removes sibling AVIF `<source>`
 * elements and reloads the fallback `.webp` `src` at most once.
 */
export function fallbackPictureAvifToWebp(
  img: PictureImgLike,
  options: PictureFallbackOptions = {},
): boolean {
  if (img.dataset.webpFallbackTried === "true") {
    return false;
  }

  const parent = img.parentElement;
  if (parent?.tagName.toUpperCase() !== "PICTURE") {
    return false;
  }

  const fallbackSrc = img.getAttribute("src")?.trim() ?? "";
  if (!fallbackSrc || !isWebpUrl(fallbackSrc)) {
    return false;
  }

  const currentSrc = img.currentSrc.trim();
  const isRecoverableCurrentSrc =
    isAvifUrl(currentSrc) ||
    (Boolean(options.allowEmptyCurrentSrc) && currentSrc === "");
  if (!isRecoverableCurrentSrc) {
    return false;
  }

  const avifSources: PictureSourceLike[] = [];
  for (const source of parent.querySelectorAll("source")) {
    const type = (source.getAttribute("type") ?? "").trim().toLowerCase();
    const srcset = source.getAttribute("srcset") ?? "";
    if (type === "image/avif" || srcsetHasAvifCandidate(srcset)) {
      avifSources.push(source);
    }
  }

  if (avifSources.length === 0) {
    return false;
  }

  const fallbackSrcset = img.getAttribute("srcset")?.trim() ?? "";

  img.dataset.webpFallbackTried = "true";
  for (const source of avifSources) {
    source.remove();
  }
  if (fallbackSrcset) {
    img.setAttribute("srcset", fallbackSrcset);
  }
  img.setAttribute("src", fallbackSrc);
  return true;
}

export interface HomeNetworkHint {
  saveData?: boolean;
  effectiveType?: string;
}

/**
 * Maximum wait after `window.load` + paint before starting background WASM preload
 * on Home even if one of the below-the-fold chapters stalls on a flaky link.
 */
export const HOME_APP_PRELOAD_FALLBACK_MS = 15_000;

/**
 * Number of Home chapter screenshots kept in flight after Hero finishes:
 * 1 front-of-queue chapter (`fetchpriority="high"`) + 1 lookahead chapter
 * (`fetchpriority="low"`) so the next image's network RTT handshake is hidden
 * behind the current image's transfer (eliminating idle Pending gaps).
 */
export const HOME_CHAPTER_PIPELINE_CONCURRENCY = 2;

/**
 * Returns true only when the user's browser explicitly enables `Save-Data`.
 */
export function isHomeSaveDataEnabled(
  connection?: HomeNetworkHint | null,
): boolean {
  return connection?.saveData === true;
}

/**
 * Returns true when the browser signals a metered (`Save-Data`) or 2G connection
 * where multi-megabyte speculative app preloading should yield to explicit user actions.
 */
export function isConstrainedHomeConnection(
  connection?: HomeNetworkHint | null,
): boolean {
  if (!connection) {
    return false;
  }
  if (connection.saveData === true) {
    return true;
  }
  return (
    connection.effectiveType === "slow-2g" || connection.effectiveType === "2g"
  );
}

/**
 * Picks the next below-the-fold Home chapter screenshot to download without
 * waiting for scroll or cancelling in-flight downloads:
 * 1. Any unloaded chapter currently near/inside the viewport (topmost first) so
 *    users who jump down the page get immediate priority once the current image finishes.
 * 2. When `skipOffscreenPrefetch` is true (`Save-Data`), stops speculative off-screen fetches.
 * 3. Otherwise pre-emptively preloads forward from `anchorIndex` in reading order
 *    (`anchorIndex -> end`), then wraps around (`0 -> anchorIndex - 1`) so every
 *    chapter on the page eventually finishes into cache.
 */
export function pickNextHomeChapterIndex(
  totalChapters: number,
  loadedIndices: ReadonlySet<number>,
  visibleIndices: ReadonlySet<number>,
  skipOffscreenPrefetch = false,
  anchorIndex = 0,
): number | null {
  if (totalChapters <= 0) {
    return null;
  }
  let bestVisible: number | null = null;
  for (const idx of visibleIndices) {
    if (idx >= 0 && idx < totalChapters && !loadedIndices.has(idx)) {
      if (bestVisible === null || idx < bestVisible) {
        bestVisible = idx;
      }
    }
  }
  if (bestVisible !== null) {
    return bestVisible;
  }
  if (skipOffscreenPrefetch) {
    return null;
  }
  const normalizedAnchor = Math.max(0, Math.min(totalChapters - 1, anchorIndex));
  for (let offset = 0; offset < totalChapters; offset += 1) {
    const idx = (normalizedAnchor + offset) % totalChapters;
    if (!loadedIndices.has(idx)) {
      return idx;
    }
  }
  return null;
}
