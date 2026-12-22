export const HOME_THEMED_STEMS = [
  "effect-breakdown",
  "card-matches",
  "board-playthrough",
  "archetype-explorer",
  "card-browser",
] as const;

export type HomeThemedStem = (typeof HOME_THEMED_STEMS)[number];

export const HOME_SHARED_STEMS = [
  "custom-studio",
  "duelist-bootcamp",
  "duelist-bootcamp-lesson",
] as const;

export type HomeSharedStem = (typeof HOME_SHARED_STEMS)[number];

export const HOME_THEME_STORAGE_KEY = "ygo:home-theme";
export const HOME_THEME_CACHED_STORAGE_KEY = "ygo:home-theme-cached";
export const HOME_THEME_CACHE_RELEASE_STORAGE_KEY =
  "ygo:home-theme-cache-release";

export const DEFAULT_HOME_THEME_SLUG = "dragoon";

export interface HomeThemeSpec {
  readonly slug: string;
  readonly cardId: number;
  readonly cardName: string;
  readonly imageBasePath: string;
  readonly alts: Readonly<Record<HomeThemedStem, string>>;
}

export const HOME_THEMES: readonly HomeThemeSpec[] = [
  {
    slug: "dragoon",
    cardId: 37818794,
    cardName: "Red-Eyes Dark Dragoon",
    imageBasePath: "/images/home/dragoon",
    alts: {
      "effect-breakdown":
        "YGO Card Compiler showing Red-Eyes Dark Dragoon with rarity badges, numbered effects, and color-coded conditions, costs, and outcomes",
      "card-matches":
        "Clickable card matches listing Dark Magician, Red-Eyes Black Dragon, and 755 Dragon Effect Monsters in a five-column grid",
      "board-playthrough":
        "Animated two-player playmat smoothly looping Red-Eyes Dark Dragoon's Effect #4 resolution step (negate activation, destroy from Chain Link to Opponent GY, and gain 1000 ATK) with live Opponent and Player LP gauges, phase tracker, and effect breakdown",
      "archetype-explorer":
        "Archetype explorer displaying Red-Eyes, Prophecy, and Dark Magician card families with a five-column Red-Eyes card grid",
      "card-browser":
        "Full-bleed Card Browser searching red-eyes with open category and archetype filters, a multi-column card grid, and a hover summary breakdown for Red-Eyes Slash Dragon",
    },
  },
  {
    slug: "sky-striker-raye",
    cardId: 26077387,
    cardName: "Sky Striker Ace - Raye",
    imageBasePath: "/images/home/sky-striker-raye",
    alts: {
      "effect-breakdown":
        "YGO Card Compiler showing Sky Striker Ace - Raye with rarity badges, numbered effects, and color-coded conditions, costs, and outcomes",
      "card-matches":
        "Clickable card matches listing Sky Striker Ace Link Monsters and related Sky Striker cards in a five-column grid",
      "board-playthrough":
        "Animated two-player playmat smoothly looping Sky Striker Ace - Raye's Quick Effect resolution step (Special Summon a Sky Striker Ace monster from the Extra Deck to the Extra Monster Zone)",
      "archetype-explorer":
        "Archetype explorer displaying the Sky Striker Ace and Sky Striker card families in a five-column grid",
      "card-browser":
        "Full-bleed Card Browser searching sky striker with open filters, a multi-column card grid, and a hover summary breakdown for Sky Striker Ace - Kagari",
    },
  },
  {
    slug: "blue-eyes-spirit",
    cardId: 59822133,
    cardName: "Blue-Eyes Spirit Dragon",
    imageBasePath: "/images/home/blue-eyes-spirit",
    alts: {
      "effect-breakdown":
        "YGO Card Compiler showing Blue-Eyes Spirit Dragon with rarity badges, numbered effects, and color-coded conditions, costs, and outcomes",
      "card-matches":
        "Clickable card matches listing Blue-Eyes monsters and LIGHT Dragon Synchro Monsters in a five-column grid",
      "board-playthrough":
        "Animated two-player playmat smoothly looping Blue-Eyes Spirit Dragon's Quick Effect resolution step (Special Summon 1 LIGHT Dragon Synchro Monster from the Extra Deck)",
      "archetype-explorer":
        "Archetype explorer displaying the Blue-Eyes card family in a five-column grid",
      "card-browser":
        "Full-bleed Card Browser searching blue-eyes with open filters, a multi-column card grid, and a hover summary breakdown for Deep-Eyes White Dragon",
    },
  },
  {
    slug: "tearlaments-kitkallos",
    cardId: 92731385,
    cardName: "Tearlaments Kitkallos",
    imageBasePath: "/images/home/tearlaments-kitkallos",
    alts: {
      "effect-breakdown":
        "YGO Card Compiler showing Tearlaments Kitkallos with rarity badges, numbered effects, and color-coded conditions, costs, and outcomes",
      "card-matches":
        "Clickable card matches listing Tearlaments monsters, Spells, and Aqua Fusion Materials in a five-column grid",
      "board-playthrough":
        "Animated two-player playmat smoothly looping Tearlaments Kitkallos's GY Trigger Effect resolution step (send the top 5 cards of the Deck to the GY)",
      "archetype-explorer":
        "Archetype explorer displaying the Tearlaments card family in a five-column grid",
      "card-browser":
        "Full-bleed Card Browser searching tearlaments with open filters, a multi-column card grid, and a hover summary breakdown for Tearlaments Kashtira",
    },
  },
  {
    slug: "endymion",
    cardId: 3611830,
    cardName: "Endymion, the Mighty Master of Magic",
    imageBasePath: "/images/home/endymion",
    alts: {
      "effect-breakdown":
        "YGO Card Compiler showing Endymion, the Mighty Master of Magic with Pendulum and Monster effects, rarity badges, and color-coded conditions, costs, and outcomes",
      "card-matches":
        "Clickable card matches listing Endymion and Spell Counter support cards in a five-column grid",
      "board-playthrough":
        "Animated two-player playmat smoothly looping Endymion, the Mighty Master of Magic's Pendulum Effect resolution step (Special Summon from the Pendulum Zone to the Monster Zone)",
      "archetype-explorer":
        "Archetype explorer displaying the Endymion and Prophecy card families in a five-column grid",
      "card-browser":
        "Full-bleed Card Browser searching endymion with open filters, a multi-column card grid, and a hover summary breakdown for Endymion, the Crescent Magistus",
    },
  },
  {
    slug: "dark-magical-curtain",
    cardId: 41350417,
    cardName: "Dark Magical Curtain",
    imageBasePath: "/images/home/dark-magical-curtain",
    alts: {
      "effect-breakdown":
        "YGO Card Compiler showing Dark Magical Curtain with Quick-Play Spell framing, numbered effects, and color-coded conditions and outcomes",
      "card-matches":
        "Clickable card matches listing Dark Magician, Dark Magician Girl, and DARK Spellcaster monsters in a five-column grid",
      "board-playthrough":
        "Animated two-player playmat smoothly looping Dark Magical Curtain's follow-up search step (add 1 Spell/Trap that mentions Dark Magician from the Deck to the hand)",
      "archetype-explorer":
        "Archetype explorer displaying Dark Magician and Dark Magician Girl card families in a five-column grid",
      "card-browser":
        "Full-bleed Card Browser searching dark magician with open filters, a multi-column card grid, and a hover summary breakdown for Dark Magician Girl the Magician's Apprentice",
    },
  },
  {
    slug: "elemental-hero-stratos",
    cardId: 40044918,
    cardName: "Elemental HERO Stratos",
    imageBasePath: "/images/home/elemental-hero-stratos",
    alts: {
      "effect-breakdown":
        "YGO Card Compiler showing Elemental HERO Stratos with rarity badges, numbered effects, and color-coded conditions and outcomes",
      "card-matches":
        "Clickable card matches listing HERO monsters and Elemental HERO support cards in a five-column grid",
      "board-playthrough":
        "Animated two-player playmat smoothly looping Elemental HERO Stratos's On-Summon search resolution step (add 1 HERO monster from the Deck to the hand)",
      "archetype-explorer":
        "Archetype explorer displaying the Elemental HERO and HERO card families in a five-column grid",
      "card-browser":
        "Full-bleed Card Browser searching elemental hero with open filters, a multi-column card grid, and a hover summary breakdown for Elemental HERO Absolute Zero",
    },
  },
  {
    slug: "madolche-queen-tiaramisu",
    cardId: 37164373,
    cardName: "Madolche Queen Tiaramisu",
    imageBasePath: "/images/home/madolche-queen-tiaramisu",
    alts: {
      "effect-breakdown":
        "YGO Card Compiler showing Madolche Queen Tiaramisu with Xyz rarity badges, numbered effects, and color-coded conditions, costs, and outcomes",
      "card-matches":
        "Clickable card matches listing Madolche monsters and Xyz materials in a five-column grid",
      "board-playthrough":
        "Animated two-player playmat smoothly looping Madolche Queen Tiaramisu's Xyz material detach step (detach 1 material from Xyz Overlay to the GY)",
      "archetype-explorer":
        "Archetype explorer displaying the Madolche card family in a five-column grid",
      "card-browser":
        "Full-bleed Card Browser searching madolche with open filters, a multi-column card grid, and a hover summary breakdown for Madolche Magileine",
    },
  },
  {
    slug: "evil-twin-trouble-sunny",
    cardId: 93672138,
    cardName: "Evil★Twin's Trouble Sunny",
    imageBasePath: "/images/home/evil-twin-trouble-sunny",
    alts: {
      "effect-breakdown":
        "YGO Card Compiler showing Evil★Twin's Trouble Sunny with Link rarity badges, numbered effects, and color-coded conditions, costs, and outcomes",
      "card-matches":
        "Clickable card matches listing Evil★Twin, Ki-sikil, and Lil-la monsters in a five-column grid",
      "board-playthrough":
        "Animated two-player playmat smoothly looping Evil★Twin's Trouble Sunny's Quick Effect resolution step (Special Summon Ki-sikil and Lil-la monsters from the GY)",
      "archetype-explorer":
        "Archetype explorer displaying the Evil★Twin, Ki-sikil, and Lil-la card families in a five-column grid",
      "card-browser":
        "Full-bleed Card Browser searching evil twin with open filters, a multi-column card grid, and a hover summary breakdown for Evil★Twin Ki-sikil Deal",
    },
  },
  {
    slug: "labrynth-labyrinth",
    cardId: 33407125,
    cardName: "Labrynth Labyrinth",
    imageBasePath: "/images/home/labrynth-labyrinth",
    alts: {
      "effect-breakdown":
        "YGO Card Compiler showing Labrynth Labyrinth with Field Spell framing, numbered effects, and color-coded conditions and outcomes",
      "card-matches":
        "Clickable card matches listing Welcome Labrynth Traps and Fiend monsters in a five-column grid",
      "board-playthrough":
        "Animated two-player playmat smoothly looping Labrynth Labyrinth's Trigger Effect resolution step (Special Summon 1 Fiend monster from the hand or GY)",
      "archetype-explorer":
        "Archetype explorer displaying the Labrynth card family in a five-column grid",
      "card-browser":
        "Full-bleed Card Browser searching labrynth with open filters, a multi-column card grid, and a hover summary breakdown for Lovely Labrynth of the Silver Castle",
    },
  },
  {
    slug: "ohime-mikanko",
    cardId: 81260679,
    cardName: "Ohime the Manifested Mikanko",
    imageBasePath: "/images/home/ohime-mikanko",
    alts: {
      "effect-breakdown":
        "YGO Card Compiler showing Ohime the Manifested Mikanko with Ritual rarity badges, numbered effects, and color-coded conditions, costs, and outcomes",
      "card-matches":
        "Clickable card matches listing Mikanko Ritual Spells, Equip Spells, and monsters in a five-column grid",
      "board-playthrough":
        "Animated two-player playmat smoothly looping Ohime the Manifested Mikanko's Hand Ignition Effect resolution step (add 1 Mikanko card from the Deck to the hand)",
      "archetype-explorer":
        "Archetype explorer displaying the Mikanko card family in a five-column grid",
      "card-browser":
        "Full-bleed Card Browser searching mikanko with open filters, a multi-column card grid, and a hover summary breakdown for Hu-Li the Jewel Mikanko",
    },
  },
  {
    slug: "dragon-master-magia",
    cardId: 12381100,
    cardName: "Dragon Master Magia",
    imageBasePath: "/images/home/dragon-master-magia",
    alts: {
      "effect-breakdown":
        "YGO Card Compiler showing Dragon Master Magia with Fusion rarity badges, numbered effects, and color-coded conditions, costs, and outcomes",
      "card-matches":
        "Clickable card matches listing Blue-Eyes Ultimate Dragon, Blue-Eyes monsters, and Chaos Ritual Monsters in a five-column grid",
      "board-playthrough":
        "Animated two-player playmat smoothly looping Dragon Master Magia's Quick Effect resolution step (negate the activation and destroy that card from the Chain Link to the GY)",
      "archetype-explorer":
        "Archetype explorer displaying Blue-Eyes, Chaos, and Black Luster Soldier card families in a five-column grid",
      "card-browser":
        "Full-bleed Card Browser searching chaos with open filters, a multi-column card grid, and a hover summary breakdown for Illusion of Chaos",
    },
  },
  {
    slug: "mirrorjade",
    cardId: 44146295,
    cardName: "Mirrorjade the Iceblade Dragon",
    imageBasePath: "/images/home/mirrorjade",
    alts: {
      "effect-breakdown":
        "YGO Card Compiler showing Mirrorjade the Iceblade Dragon with Fusion rarity badges, numbered effects, and color-coded conditions, costs, and outcomes",
      "card-matches":
        "Clickable card matches listing Fallen of Albaz and Fusion Monsters mentioning Fallen of Albaz in a five-column grid",
      "board-playthrough":
        "Animated two-player playmat smoothly looping Mirrorjade the Iceblade Dragon's Quick Effect resolution step (non-targeting banish 1 monster on the field)",
      "archetype-explorer":
        "Archetype explorer displaying Fallen of Albaz and related Branded Fusion card families in a five-column grid",
      "card-browser":
        "Full-bleed Card Browser searching branded with open filters, a multi-column card grid, and a hover summary breakdown for Branded Opening",
    },
  },
] as const;

export function findHomeThemeBySlug(slug: string | null | undefined): HomeThemeSpec | null {
  if (!slug) {
    return null;
  }
  const normalized = slug.trim().toLowerCase();
  return HOME_THEMES.find((t) => t.slug === normalized) ?? null;
}

export function getDefaultHomeTheme(): HomeThemeSpec {
  const found = findHomeThemeBySlug(DEFAULT_HOME_THEME_SLUG);
  if (!found) {
    throw new Error(`Missing default home theme "${DEFAULT_HOME_THEME_SLUG}"`);
  }
  return found;
}

/**
 * Picks a homepage showcase theme uniformly at random, avoiding repeating `previousSlug`
 * whenever at least two themes exist so consecutive page refreshes always switch cards.
 */
export function pickRandomHomeTheme(
  themes: readonly HomeThemeSpec[] = HOME_THEMES,
  previousSlug?: string | null,
  randomValue: number = Math.random(),
): HomeThemeSpec {
  if (themes.length === 0) {
    throw new Error("HOME_THEMES must contain at least one theme");
  }
  const normalizedPrev = previousSlug?.trim().toLowerCase() ?? "";
  const pool =
    themes.length > 1 && normalizedPrev
      ? themes.filter((t) => t.slug !== normalizedPrev)
      : themes;
  const candidates = pool.length > 0 ? pool : themes;
  const clamped = Number.isFinite(randomValue)
    ? Math.min(Math.max(randomValue, 0), 0.999999999999)
    : 0;
  const idx = Math.floor(clamped * candidates.length);
  return candidates[idx] ?? candidates[0];
}

export interface HomePictureAttrs {
  readonly avifSrcset: string;
  readonly webpSrcset: string;
  readonly webpSrc: string;
  readonly alt: string;
}

export function buildHomePictureAttrs(
  theme: HomeThemeSpec,
  stem: HomeThemedStem,
): HomePictureAttrs {
  const base = theme.imageBasePath;
  const isWideHiDpi = stem === "effect-breakdown";
  const avifCandidates = [
    `${base}/${stem}-800w.avif 800w`,
    `${base}/${stem}.avif 1600w`,
  ];
  const webpCandidates = [
    `${base}/${stem}-800w.webp 800w`,
    `${base}/${stem}.webp 1600w`,
  ];
  if (isWideHiDpi) {
    avifCandidates.push(`${base}/${stem}-3200w.avif 3200w`);
    webpCandidates.push(`${base}/${stem}-3200w.webp 3200w`);
  }
  return {
    avifSrcset: avifCandidates.join(", "),
    webpSrcset: webpCandidates.join(", "),
    webpSrc: `${base}/${stem}.webp`,
    alt: theme.alts[stem],
  };
}

/** Every responsive variant required for a stem to render offline at any viewport/DPR. */
export function buildHomeStemResponsivePaths(
  basePath: string,
  stem: string,
): string[] {
  const paths = [
    `${basePath}/${stem}-800w.avif`,
    `${basePath}/${stem}-800w.webp`,
    `${basePath}/${stem}.avif`,
    `${basePath}/${stem}.webp`,
  ];
  if (stem === "effect-breakdown") {
    paths.push(
      `${basePath}/${stem}-3200w.avif`,
      `${basePath}/${stem}-3200w.webp`,
    );
  }
  return paths;
}

/** Full set of themed + shared responsive Home image paths for a theme. */
export function buildHomeThemeRequiredPaths(theme: HomeThemeSpec): string[] {
  const paths: string[] = [];
  for (const stem of HOME_THEMED_STEMS) {
    paths.push(...buildHomeStemResponsivePaths(theme.imageBasePath, stem));
  }
  for (const stem of HOME_SHARED_STEMS) {
    paths.push(...buildHomeStemResponsivePaths("/images/home", stem));
  }
  return paths;
}

export interface HomeThemePictureNodeLike {
  getAttribute(name: string): string | null;
  querySelector(selector: string): {
    setAttribute(name: string, value: string): void;
  } | null;
}

export interface HomeThemeDocumentLike {
  documentElement?: {
    dataset?: Record<string, string | undefined>;
  };
  querySelectorAll(selector: string): Iterable<HomeThemePictureNodeLike>;
}

/**
 * Updates all themed `<picture data-home-stem="...">` slots in `#home-landing`
 * to point at `theme`'s responsive AVIF/WebP asset set and accurate alt text.
 */
export function applyHomeThemeToDocument(
  doc: HomeThemeDocumentLike,
  theme: HomeThemeSpec,
): number {
  if (doc.documentElement?.dataset) {
    doc.documentElement.dataset.homeTheme = theme.slug;
  }
  let updated = 0;
  for (const picture of doc.querySelectorAll("picture[data-home-stem]")) {
    const stem = picture.getAttribute("data-home-stem") as HomeThemedStem | null;
    if (!stem || !(HOME_THEMED_STEMS as readonly string[]).includes(stem)) {
      continue;
    }
    const attrs = buildHomePictureAttrs(theme, stem);
    const source = picture.querySelector('source[type="image/avif"]');
    const img = picture.querySelector("img");
    const isDeferred = picture.getAttribute("data-deferred-picture") === "true";
    if (source) {
      source.setAttribute(
        isDeferred ? "data-deferred-srcset" : "srcset",
        attrs.avifSrcset,
      );
    }
    if (img) {
      img.setAttribute(isDeferred ? "data-deferred-src" : "src", attrs.webpSrc);
      img.setAttribute(
        isDeferred ? "data-deferred-srcset" : "srcset",
        attrs.webpSrcset,
      );
      img.setAttribute("alt", attrs.alt);
    }
    updated++;
  }
  return updated;
}

export function parseCachedHomeThemeSlugs(
  raw: string | null | undefined,
): string[] {
  if (!raw) {
    return [];
  }
  const slugs: string[] = [];
  const seen = new Set<string>();
  for (const part of raw.split(/[,\s]+/)) {
    const slug = part.trim().toLowerCase();
    if (!slug || seen.has(slug)) {
      continue;
    }
    seen.add(slug);
    slugs.push(slug);
  }
  return slugs;
}

export function formatCachedHomeThemeSlugs(
  slugs: Iterable<string>,
): string {
  const out: string[] = [];
  const seen = new Set<string>();
  for (const raw of slugs) {
    const slug = typeof raw === "string" ? raw.trim().toLowerCase() : "";
    if (!slug || seen.has(slug)) {
      continue;
    }
    seen.add(slug);
    out.push(slug);
  }
  return out.join(",");
}

export interface HomeImageWarmCandidate {
  complete?: boolean;
  naturalWidth?: number;
  currentSrc?: string;
  src?: string;
  getAttribute?(name: string): string | null;
}

/**
 * Collects the `/images/home/*` URLs of already-displayed Home images so a
 * first visit can warm bytes that loaded before the Service Worker took
 * control. Only successfully decoded images are included.
 */
export function collectLoadedHomeImageUrls(
  images: Iterable<HomeImageWarmCandidate>,
  origin: string = "https://placeholder.invalid",
): string[] {
  const urls: string[] = [];
  const seen = new Set<string>();
  let expectedOrigin = "";
  try {
    expectedOrigin = new URL(origin).origin;
  } catch {
    expectedOrigin = "";
  }
  const add = (raw: string | null | undefined): void => {
    if (!raw) {
      return;
    }
    let parsed: URL;
    try {
      parsed = new URL(raw, origin);
    } catch {
      return;
    }
    if (expectedOrigin && parsed.origin !== expectedOrigin) {
      return;
    }
    const pathname = parsed.pathname;
    if (!pathname.startsWith("/images/home/") || seen.has(pathname)) {
      return;
    }
    seen.add(pathname);
    urls.push(pathname);
  };
  for (const img of images) {
    if (!img?.complete || !(img.naturalWidth && img.naturalWidth > 0)) {
      continue;
    }
    add(img.currentSrc);
    add(img.getAttribute?.("src") ?? img.src);
  }
  return urls;
}

export interface HomeCachedAssetEntry {
  readonly pathname: string;
  readonly revision?: string | null;
  readonly schema?: string | null;
}

export type HomeCachedAssetInput = string | HomeCachedAssetEntry;

export interface HomeThemeCacheVerificationContext {
  /**
   * Current catalog revisions keyed by logical path. Pass `null` when the
   * current revision is unknown so cached coverage cannot be confirmed.
   */
  readonly revisions?: Readonly<Record<string, string>> | null;
  readonly schemaVersion?: number | string | null;
}

/** Parses a Cache Storage key into pathname + revision/schema metadata. */
export function parseHomeCachedAssetKey(
  rawKey: string,
): HomeCachedAssetEntry | null {
  if (typeof rawKey !== "string" || !rawKey) {
    return null;
  }
  try {
    const parsed = new URL(rawKey, "https://placeholder.invalid");
    return {
      pathname: parsed.pathname,
      revision: parsed.searchParams.get("__ygo_static_rev"),
      schema: parsed.searchParams.get("__ygo_static_schema"),
    };
  } catch {
    return null;
  }
}

function normalizeHomeCachedAsset(
  input: HomeCachedAssetInput,
): HomeCachedAssetEntry | null {
  if (typeof input === "string") {
    if (!input) {
      return null;
    }
    if (input.includes("?") || input.includes("://")) {
      return parseHomeCachedAssetKey(input);
    }
    return { pathname: input };
  }
  if (
    input &&
    typeof input === "object" &&
    typeof input.pathname === "string" &&
    input.pathname
  ) {
    return input;
  }
  return null;
}

/**
 * True when every themed + shared Home picture stem has its full responsive
 * variant set cached. When revision context is provided each entry must match
 * the current catalog revision/schema; `revisions: null` is unconfirmable.
 */
export function isHomeThemeCached(
  theme: HomeThemeSpec,
  cachedAssets: Iterable<HomeCachedAssetInput>,
  context: HomeThemeCacheVerificationContext = {},
): boolean {
  if (context.revisions === null) {
    return false;
  }
  const entries: HomeCachedAssetEntry[] = [];
  for (const input of cachedAssets) {
    const normalized = normalizeHomeCachedAsset(input);
    if (normalized) {
      entries.push(normalized);
    }
  }
  const requireRevision = context.revisions !== undefined;
  const expectedRevisions = context.revisions ?? {};
  const expectedSchema =
    context.schemaVersion !== undefined && context.schemaVersion !== null
      ? String(context.schemaVersion)
      : null;
  for (const requiredPath of buildHomeThemeRequiredPaths(theme)) {
    const expectedRevision = requireRevision
      ? expectedRevisions[requiredPath]
      : null;
    if (
      requireRevision &&
      (typeof expectedRevision !== "string" || !expectedRevision)
    ) {
      return false;
    }
    const matched = entries.some((entry) => {
      if (entry.pathname !== requiredPath) {
        return false;
      }
      if (requireRevision && entry.revision !== expectedRevision) {
        return false;
      }
      if (expectedSchema && entry.schema !== expectedSchema) {
        return false;
      }
      return true;
    });
    if (!matched) {
      return false;
    }
  }
  return true;
}

export function findCachedHomeTheme(
  themes: readonly HomeThemeSpec[] = HOME_THEMES,
  cachedAssets: Iterable<HomeCachedAssetInput> = [],
  preferredSlug?: string | null,
  context: HomeThemeCacheVerificationContext = {},
): HomeThemeSpec | null {
  const entries = Array.from(cachedAssets);
  const preferred = findHomeThemeBySlug(preferredSlug);
  if (
    preferred &&
    themes.some((theme) => theme.slug === preferred.slug) &&
    isHomeThemeCached(preferred, entries, context)
  ) {
    return preferred;
  }
  for (const theme of themes) {
    if (isHomeThemeCached(theme, entries, context)) {
      return theme;
    }
  }
  return null;
}
