export type BootMode = "home" | "app";

export function isHomePath(pathname: string): boolean {
  const normalized = pathname.replace(/\/+$/, "") || "/";
  return normalized === "/" || normalized === "/index.html";
}

export function resolveBootMode(pathname: string): BootMode {
  return isHomePath(pathname) ? "home" : "app";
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
    return "/browse";
  }
  return `/browse?q=${encodeURIComponent(trimmed)}`;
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
 * Extracts a clean internal SPA path (e.g. `"/browse"`, `"/studio"`, `"/browse?q=dragoon"`)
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
