import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { HOME_THEMES } from "../src/home-themes";

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
export const WEB_DIR = path.resolve(SCRIPT_DIR, "..");
export const DEFAULT_BASE_URL = "http://localhost:8080";
export const DEFAULT_SESSION_NAME = "home-screenshots";
export const DEFAULT_OUT_DIR = path.join(WEB_DIR, "public", "images", "home");

export const CAPTURE_VIEWPORT = {
  width: 1600,
  height: 900,
  dpr: 2,
  rawWidth: 3200,
  rawHeight: 1800,
} as const;

export const REQUIRED_BINARIES = [
  "agent-browser",
  "ffmpeg",
  "ffprobe",
  "avifenc",
  "cwebp",
  "img2webp",
] as const;

export interface VariantSpec {
  readonly label: "800w" | "1600w" | "3200w";
  readonly suffix: "" | "-800w" | "-3200w";
  readonly width: number;
  readonly height: number;
  readonly maxAvifBytes: number;
  readonly maxWebpBytes: number;
}

export const SCREENSHOT_BUDGETS: Record<
  "800w" | "1600w" | "3200w",
  VariantSpec
> = {
  "800w": {
    label: "800w",
    suffix: "-800w",
    width: 800,
    height: 450,
    maxAvifBytes: 85 * 1024,
    maxWebpBytes: 115 * 1024,
  },
  "1600w": {
    label: "1600w",
    suffix: "",
    width: 1600,
    height: 900,
    maxAvifBytes: 220 * 1024,
    maxWebpBytes: 280 * 1024,
  },
  "3200w": {
    label: "3200w",
    suffix: "-3200w",
    width: 3200,
    height: 1800,
    maxAvifBytes: 420 * 1024,
    maxWebpBytes: 560 * 1024,
  },
};

export const ANIMATED_SCREENSHOT_BUDGETS: Record<
  "800w" | "1600w",
  VariantSpec
> = {
  "800w": {
    label: "800w",
    suffix: "-800w",
    width: 800,
    height: 450,
    maxAvifBytes: 120 * 1024,
    maxWebpBytes: 180 * 1024,
  },
  "1600w": {
    label: "1600w",
    suffix: "",
    width: 1600,
    height: 900,
    maxAvifBytes: 240 * 1024,
    maxWebpBytes: 380 * 1024,
  },
};

export interface AnimatedStopSpec {
  readonly clickSelector: string;
  readonly clickIndex: number;
  readonly svgSelector: string;
  readonly loopDurationSec: number;
  readonly fps: number;
  readonly timestampsSec: readonly number[];
  readonly frameDurationMs: number;
}

export function buildFrameTimestamps(
  durationSec: number,
  fps: number,
): number[] {
  if (durationSec <= 0 || fps <= 0) {
    throw new Error(
      `buildFrameTimestamps requires positive durationSec (${durationSec}) and fps (${fps})`,
    );
  }
  const frameCount = Math.max(1, Math.round(durationSec * fps));
  const timestamps: number[] = [];
  for (let i = 0; i < frameCount; i++) {
    timestamps.push(Number(((i / frameCount) * durationSec).toFixed(6)));
  }
  return timestamps;
}

export function getExpectedAnimatedFrameDurations(
  animation: AnimatedCaptureSpec,
): number[] {
  const durations: number[] = [];
  for (const stop of animation.stops) {
    for (let i = 0; i < stop.timestampsSec.length; i++) {
      durations.push(stop.frameDurationMs);
    }
  }
  return durations;
}

export function getCaptureDprForShot(spec: HomeScreenshotSpec): number {
  return spec.animation && !spec.wideHiDpi ? 1 : CAPTURE_VIEWPORT.dpr;
}

export function buildSvgNormalizeSmilExpression(
  svgSelector: string,
  loopDurationSec: number,
): string {
  if (!Number.isFinite(loopDurationSec) || loopDurationSec <= 0) {
    throw new Error(
      `buildSvgNormalizeSmilExpression requires positive loopDurationSec (${loopDurationSec})`,
    );
  }
  const targetDur = `${loopDurationSec}s`;
  return `(() => {
          const svg = document.querySelector(${JSON.stringify(svgSelector)});
          if (!svg) return false;
          const smilEls = svg.querySelectorAll("animate, animateTransform, animateMotion");
          for (const el of smilEls) {
            const dur = el.getAttribute("dur");
            if (dur && dur !== ${JSON.stringify(targetDur)}) {
              el.setAttribute("dur", ${JSON.stringify(targetDur)});
            }
          }
          return true;
        })()`;
}

export function buildSvgScrubExpression(
  svgSelector: string,
  timestampSec: number,
  progressFraction: number,
): string {
  if (
    !Number.isFinite(progressFraction) ||
    progressFraction < 0 ||
    progressFraction > 1
  ) {
    throw new Error(
      `buildSvgScrubExpression requires progressFraction in [0, 1], got ${progressFraction}`,
    );
  }
  return `(() => {
          const svg = document.querySelector(${JSON.stringify(svgSelector)});
          if (!svg) return false;
          if (typeof svg.pauseAnimations === "function") {
            svg.pauseAnimations();
          }
          if (typeof svg.setCurrentTime === "function") {
            svg.setCurrentTime(${timestampSec});
          }
          if (typeof document.getAnimations === "function") {
            for (const anim of document.getAnimations()) {
              const target = anim.effect && anim.effect.target;
              if (target && svg.contains(target)) {
                anim.pause();
                const timing =
                  typeof anim.effect.getTiming === "function"
                    ? anim.effect.getTiming()
                    : null;
                const rawDur = timing ? Number(timing.duration) : Number.NaN;
                const dur =
                  Number.isFinite(rawDur) && rawDur > 0 ? rawDur : 1000;
                anim.currentTime = ${progressFraction} * dur;
              }
            }
          }
          return true;
        })()`;
}

export interface AnimatedCaptureSpec {
  readonly avifTimescale: number;
  readonly avifDurationTicks: number;
  readonly stops: readonly AnimatedStopSpec[];
}

export interface AnimatedFrameInput {
  readonly pngPath: string;
  readonly durationMs: number;
}

export interface HomeScreenshotSpec {
  readonly stem: string;
  readonly outSubdir?: string;
  readonly route: string;
  readonly wideHiDpi: boolean;
  readonly hideTopbar: boolean;
  readonly clearStorage?: boolean;
  readonly extraCss?: string;
  readonly dispatchResize?: boolean;
  readonly readySelector: string;
  readonly scrollToSelector?: string;
  readonly scrollOffsetPx?: number;
  readonly scrollY?: number;
  readonly selectRecipeIndex?: number;
  readonly clickSelector?: string;
  readonly clickIndex?: number;
  readonly hoverSelector?: string;
  readonly hoverCardId?: string;
  readonly animation?: AnimatedCaptureSpec;
  readonly settleMs: number;
  readonly description: string;
}

const CARD_BROWSER_CAPTURE_CSS = [
  ".search-overlay-backdrop {",
  "  background: var(--bg-dark) !important;",
  "  backdrop-filter: none !important;",
  "  -webkit-backdrop-filter: none !important;",
  "  padding: 1.85rem 2rem !important;",
  "  align-items: flex-start !important;",
  "}",
  ".search-overlay-dialog {",
  "  width: 100% !important;",
  "  max-width: none !important;",
  "  height: auto !important;",
  "  max-height: calc(100dvh - 3.7rem) !important;",
  "  border: none !important;",
  "  border-radius: 0 !important;",
  "  background: transparent !important;",
  "  box-shadow: none !important;",
  "  padding: 0 !important;",
  "  gap: 0.95rem !important;",
  "}",
  ".search-overlay-dialog #card-list {",
  "  row-gap: 1.35rem !important;",
  "}",
  ".overlay-close-btn {",
  "  display: none !important;",
  "}",
].join("\n");

const BOOTCAMP_LESSON_CAPTURE_CSS = [
  ".bootcamp-rail {",
  "  position: sticky !important;",
  "  top: 16px !important;",
  "  align-self: start !important;",
  "}",
].join("\n");

export const HOME_SCREENSHOT_MANIFEST: readonly HomeScreenshotSpec[] = [
  {
    stem: "effect-breakdown",
    outSubdir: "dragoon",
    route: "/card/37818794",
    wideHiDpi: true,
    hideTopbar: true,
    readySelector: ".workspace-seg-bar",
    scrollY: 0,
    settleMs: 500,
    description: "Hero workspace top view for Red-Eyes Dark Dragoon",
  },
  {
    stem: "card-matches",
    outSubdir: "dragoon",
    route: "/card/37818794",
    wideHiDpi: false,
    hideTopbar: true,
    readySelector: ".workspace-seg-bar",
    scrollToSelector: ".workspace-seg-bar",
    scrollOffsetPx: -20,
    settleMs: 500,
    description: "Related & Searchable Cards pane for Red-Eyes Dark Dragoon",
  },
  {
    stem: "board-playthrough",
    outSubdir: "dragoon",
    route: "/card/37818794/board",
    wideHiDpi: false,
    hideTopbar: true,
    readySelector: ".duel-board-stage",
    selectRecipeIndex: 3,
    scrollToSelector: ".workspace-seg-bar",
    scrollOffsetPx: -16,
    animation: {
      avifTimescale: 60,
      avifDurationTicks: 1,
      stops: [
        {
          clickSelector: ".visual-step-card",
          clickIndex: 1,
          svgSelector: ".duel-board-stage svg",
          loopDurationSec: 1.15,
          fps: 60,
          timestampsSec: buildFrameTimestamps(1.15, 60),
          frameDurationMs: 17,
        },
      ],
    },
    settleMs: 500,
    description:
      "Animated 60fps 2-player Duel Board Playthrough seamlessly looping Dragoon Effect #4 Stop 1 (Simultaneous Negate Activation + Pop Chain Link -> O.GY + Gain 1000 ATK)",
  },
  {
    stem: "archetype-explorer",
    outSubdir: "dragoon",
    route: "/card/37818794/archetype",
    wideHiDpi: false,
    hideTopbar: true,
    readySelector: "#view-archetype .mdm-card-tile",
    scrollToSelector: ".workspace-seg-bar",
    scrollOffsetPx: -20,
    settleMs: 500,
    description: "Archetype Membership explorer for Red-Eyes Dark Dragoon",
  },
  {
    stem: "card-browser",
    outSubdir: "dragoon",
    route: "/browse?q=red-eyes",
    wideHiDpi: false,
    hideTopbar: true,
    extraCss: CARD_BROWSER_CAPTURE_CSS,
    dispatchResize: true,
    readySelector: '#view-corpus .card-list-item[data-card-id="21140872"]',
    clickSelector: ".mdm-filter-toggle-btn",
    clickIndex: 0,
    hoverSelector:
      '#view-corpus .card-list-item[data-card-id="21140872"] > div[data-card-id="21140872"]',
    hoverCardId: "21140872",
    settleMs: 550,
    description:
      "Full-bleed Card Browser search for red-eyes with open Filters bar and Red-Eyes Slash Dragon hover summary popover",
  },
  {
    stem: "custom-studio",
    route: "/studio",
    wideHiDpi: false,
    hideTopbar: true,
    readySelector: ".studio-footer-actions",
    scrollY: 162,
    settleMs: 500,
    description: "Custom Card Studio upper breakdown and builder form",
  },
  {
    stem: "duelist-bootcamp",
    route: "/bootcamp",
    wideHiDpi: false,
    hideTopbar: true,
    clearStorage: true,
    readySelector: ".bootcamp-overview-card",
    scrollY: 0,
    settleMs: 500,
    description:
      "Duelist Bootcamp overview hub with top search bar, quick-try pills, entry tracks, and curriculum modules",
  },
  {
    stem: "duelist-bootcamp-lesson",
    route: "/bootcamp/chains/chains-lifo",
    wideHiDpi: false,
    hideTopbar: true,
    clearStorage: true,
    extraCss: BOOTCAMP_LESSON_CAPTURE_CSS,
    readySelector: ".bootcamp-scrubber-btn",
    clickSelector: ".bootcamp-scrubber-btn",
    clickIndex: 3,
    scrollToSelector: ".bootcamp-lesson",
    scrollOffsetPx: -8,
    settleMs: 500,
    description:
      "Duelist Bootcamp Lesson 2.1 (What Is a Chain?) with full 6-module sidebar and interactive 3-Link Chain Simulator resolving down",
  },
] as const;

export const WIDE_HIDPI_STEMS: ReadonlySet<string> = new Set(
  HOME_SCREENSHOT_MANIFEST.filter((s) => s.wideHiDpi).map((s) => s.stem),
);

export interface HomeThemeCaptureConfig {
  readonly slug: string;
  readonly cardId: number;
  readonly cardName: string;
  readonly outSubdir: string;
  readonly boardSelectRecipeIndex?: number;
  readonly boardStopClickIndex: number;
  readonly boardDescription: string;
  readonly browserQuery: string;
  readonly browserHoverCardId: string;
  readonly browserDescription: string;
}

export const HOME_THEME_CAPTURE_CONFIGS: readonly HomeThemeCaptureConfig[] = [
  {
    slug: "dragoon",
    cardId: 37818794,
    cardName: "Red-Eyes Dark Dragoon",
    outSubdir: "dragoon",
    boardSelectRecipeIndex: 3,
    boardStopClickIndex: 1,
    boardDescription:
      "Animated 60fps 2-player Duel Board Playthrough seamlessly looping Dragoon Effect #4 Stop 1 (Simultaneous Negate Activation + Pop Chain Link -> O.GY + Gain 1000 ATK)",
    browserQuery: "red-eyes",
    browserHoverCardId: "21140872",
    browserDescription:
      "Full-bleed Card Browser search for red-eyes with open Filters bar and Red-Eyes Slash Dragon hover summary popover",
  },
  {
    slug: "sky-striker-raye",
    cardId: 26077387,
    cardName: "Sky Striker Ace - Raye",
    outSubdir: "sky-striker-raye",
    boardStopClickIndex: 1,
    boardDescription:
      "Animated 60fps 2-player Duel Board Playthrough seamlessly looping Sky Striker Ace - Raye Quick Effect Stop 1 (Special Summon Sky Striker Ace from Extra Deck -> EMZ)",
    browserQuery: "sky striker",
    browserHoverCardId: "63288573",
    browserDescription:
      "Full-bleed Card Browser search for sky striker with open Filters bar and Sky Striker Ace - Kagari hover summary popover",
  },
  {
    slug: "blue-eyes-spirit",
    cardId: 59822133,
    cardName: "Blue-Eyes Spirit Dragon",
    outSubdir: "blue-eyes-spirit",
    boardSelectRecipeIndex: 2,
    boardStopClickIndex: 1,
    boardDescription:
      "Animated 60fps 2-player Duel Board Playthrough seamlessly looping Blue-Eyes Spirit Dragon Effect #3 Stop 1 (Special Summon LIGHT Dragon Synchro from Extra Deck)",
    browserQuery: "blue-eyes",
    browserHoverCardId: "67886895",
    browserDescription:
      "Full-bleed Card Browser search for blue-eyes with open Filters bar and Deep-Eyes White Dragon hover summary popover",
  },
  {
    slug: "tearlaments-kitkallos",
    cardId: 92731385,
    cardName: "Tearlaments Kitkallos",
    outSubdir: "tearlaments-kitkallos",
    boardSelectRecipeIndex: 2,
    boardStopClickIndex: 0,
    boardDescription:
      "Animated 60fps 2-player Duel Board Playthrough seamlessly looping Tearlaments Kitkallos Effect #3 Stop 0 (Mill top 5 cards from Deck -> GY)",
    browserQuery: "tearlaments",
    browserHoverCardId: "4928565",
    browserDescription:
      "Full-bleed Card Browser search for tearlaments with open Filters bar and Tearlaments Kashtira hover summary popover",
  },
  {
    slug: "endymion",
    cardId: 3611830,
    cardName: "Endymion, the Mighty Master of Magic",
    outSubdir: "endymion",
    boardStopClickIndex: 1,
    boardDescription:
      "Animated 60fps 2-player Duel Board Playthrough seamlessly looping Endymion Pendulum Effect Stop 1 (Special Summon self from Pendulum Zone -> Monster Zone)",
    browserQuery: "endymion",
    browserHoverCardId: "20714553",
    browserDescription:
      "Full-bleed Card Browser search for endymion with open Filters bar and Endymion, the Crescent Magistus hover summary popover",
  },
  {
    slug: "dark-magical-curtain",
    cardId: 41350417,
    cardName: "Dark Magical Curtain",
    outSubdir: "dark-magical-curtain",
    boardStopClickIndex: 1,
    boardDescription:
      "Animated 60fps 2-player Duel Board Playthrough seamlessly looping Dark Magical Curtain Effect #1 Stop 1 (Search Spell/Trap mentioning Dark Magician from Deck -> Hand)",
    browserQuery: "dark magician",
    browserHoverCardId: "2501624",
    browserDescription:
      "Full-bleed Card Browser search for dark magician with open Filters bar and Dark Magician Girl the Magician's Apprentice hover summary popover",
  },
  {
    slug: "elemental-hero-stratos",
    cardId: 40044918,
    cardName: "Elemental HERO Stratos",
    outSubdir: "elemental-hero-stratos",
    boardStopClickIndex: 1,
    boardDescription:
      "Animated 60fps 2-player Duel Board Playthrough seamlessly looping Elemental HERO Stratos Effect #1 Stop 1 (Search HERO monster from Deck -> Hand)",
    browserQuery: "elemental hero",
    browserHoverCardId: "40854197",
    browserDescription:
      "Full-bleed Card Browser search for elemental hero with open Filters bar and Elemental HERO Absolute Zero hover summary popover",
  },
  {
    slug: "madolche-queen-tiaramisu",
    cardId: 37164373,
    cardName: "Madolche Queen Tiaramisu",
    outSubdir: "madolche-queen-tiaramisu",
    boardStopClickIndex: 0,
    boardDescription:
      "Animated 60fps 2-player Duel Board Playthrough seamlessly looping Madolche Queen Tiaramisu Effect #1 Stop 0 (Detach 1 Xyz material from Xyz Overlay -> GY)",
    browserQuery: "madolche",
    browserHoverCardId: "11868731",
    browserDescription:
      "Full-bleed Card Browser search for madolche with open Filters bar and Madolche Magileine hover summary popover",
  },
  {
    slug: "evil-twin-trouble-sunny",
    cardId: 93672138,
    cardName: "Evil★Twin's Trouble Sunny",
    outSubdir: "evil-twin-trouble-sunny",
    boardStopClickIndex: 1,
    boardDescription:
      "Animated 60fps 2-player Duel Board Playthrough seamlessly looping Evil★Twin's Trouble Sunny Effect #1 Stop 1 (Reborn Ki-sikil and Lil-la from GY -> Monster Zone)",
    browserQuery: "evil twin",
    browserHoverCardId: "6636319",
    browserDescription:
      "Full-bleed Card Browser search for evil twin with open Filters bar and Evil★Twin Ki-sikil Deal hover summary popover",
  },
  {
    slug: "labrynth-labyrinth",
    cardId: 33407125,
    cardName: "Labrynth Labyrinth",
    outSubdir: "labrynth-labyrinth",
    boardSelectRecipeIndex: 1,
    boardStopClickIndex: 0,
    boardDescription:
      "Animated 60fps 2-player Duel Board Playthrough seamlessly looping Labrynth Labyrinth Effect #2 Stop 0 (Special Summon 1 Fiend monster from Hand/GY -> Monster Zone)",
    browserQuery: "labrynth",
    browserHoverCardId: "2347656",
    browserDescription:
      "Full-bleed Card Browser search for labrynth with open Filters bar and Lovely Labrynth of the Silver Castle hover summary popover",
  },
  {
    slug: "ohime-mikanko",
    cardId: 81260679,
    cardName: "Ohime the Manifested Mikanko",
    outSubdir: "ohime-mikanko",
    boardSelectRecipeIndex: 1,
    boardStopClickIndex: 1,
    boardDescription:
      "Animated 60fps 2-player Duel Board Playthrough seamlessly looping Ohime the Manifested Mikanko Effect #2 Stop 1 (Search 1 Mikanko card from Deck -> Hand)",
    browserQuery: "mikanko",
    browserHoverCardId: "6327734",
    browserDescription:
      "Full-bleed Card Browser search for mikanko with open Filters bar and Hu-Li the Jewel Mikanko hover summary popover",
  },
  {
    slug: "dragon-master-magia",
    cardId: 12381100,
    cardName: "Dragon Master Magia",
    outSubdir: "dragon-master-magia",
    boardStopClickIndex: 1,
    boardDescription:
      "Animated 60fps 2-player Duel Board Playthrough seamlessly looping Dragon Master Magia Effect #1 Stop 1 (Negate activation and destroy Chain Link -> GY)",
    browserQuery: "chaos",
    browserHoverCardId: "12266229",
    browserDescription:
      "Full-bleed Card Browser search for chaos with open Filters bar and Illusion of Chaos hover summary popover",
  },
  {
    slug: "mirrorjade",
    cardId: 44146295,
    cardName: "Mirrorjade the Iceblade Dragon",
    outSubdir: "mirrorjade",
    boardStopClickIndex: 1,
    boardDescription:
      "Animated 60fps 2-player Duel Board Playthrough seamlessly looping Mirrorjade the Iceblade Dragon Effect #1 Stop 1 (Non-targeting banish 1 monster from Field -> Banished)",
    browserQuery: "branded",
    browserHoverCardId: "36637374",
    browserDescription:
      "Full-bleed Card Browser search for branded with open Filters bar and Branded Opening hover summary popover",
  },
] as const;

export function buildThemeScreenshotSpecs(
  config: HomeThemeCaptureConfig,
): HomeScreenshotSpec[] {
  const subdir = config.outSubdir || undefined;
  return [
    {
      stem: "effect-breakdown",
      outSubdir: subdir,
      route: `/card/${config.cardId}`,
      wideHiDpi: true,
      hideTopbar: true,
      readySelector: ".workspace-seg-bar",
      scrollY: 0,
      settleMs: 500,
      description: `Hero workspace top view for ${config.cardName}`,
    },
    {
      stem: "card-matches",
      outSubdir: subdir,
      route: `/card/${config.cardId}`,
      wideHiDpi: false,
      hideTopbar: true,
      readySelector: ".workspace-seg-bar",
      scrollToSelector: ".workspace-seg-bar",
      scrollOffsetPx: -20,
      settleMs: 500,
      description: `Related & Searchable Cards pane for ${config.cardName}`,
    },
    {
      stem: "board-playthrough",
      outSubdir: subdir,
      route: `/card/${config.cardId}/board`,
      wideHiDpi: false,
      hideTopbar: true,
      readySelector: ".duel-board-stage",
      ...(config.boardSelectRecipeIndex !== undefined
        ? { selectRecipeIndex: config.boardSelectRecipeIndex }
        : {}),
      scrollToSelector: ".workspace-seg-bar",
      scrollOffsetPx: -16,
      animation: {
        avifTimescale: 60,
        avifDurationTicks: 1,
        stops: [
          {
            clickSelector: ".visual-step-card",
            clickIndex: config.boardStopClickIndex,
            svgSelector: ".duel-board-stage svg",
            loopDurationSec: 1.15,
            fps: 60,
            timestampsSec: buildFrameTimestamps(1.15, 60),
            frameDurationMs: 17,
          },
        ],
      },
      settleMs: 500,
      description: config.boardDescription,
    },
    {
      stem: "archetype-explorer",
      outSubdir: subdir,
      route: `/card/${config.cardId}/archetype`,
      wideHiDpi: false,
      hideTopbar: true,
      readySelector: "#view-archetype .mdm-card-tile",
      scrollToSelector: ".workspace-seg-bar",
      scrollOffsetPx: -20,
      settleMs: 500,
      description: `Archetype Membership explorer for ${config.cardName}`,
    },
    {
      stem: "card-browser",
      outSubdir: subdir,
      route: `/browse?q=${encodeURIComponent(config.browserQuery)}`,
      wideHiDpi: false,
      hideTopbar: true,
      extraCss: CARD_BROWSER_CAPTURE_CSS,
      dispatchResize: true,
      readySelector: `#view-corpus .card-list-item[data-card-id="${config.browserHoverCardId}"]`,
      clickSelector: ".mdm-filter-toggle-btn",
      clickIndex: 0,
      hoverSelector: `#view-corpus .card-list-item[data-card-id="${config.browserHoverCardId}"] > div[data-card-id="${config.browserHoverCardId}"]`,
      hoverCardId: config.browserHoverCardId,
      settleMs: 550,
      description: config.browserDescription,
    },
  ];
}

export interface CliOptions {
  baseUrl: string;
  only: string[] | null;
  themes: string[] | null;
  outDir: string;
  session: string;
  help: boolean;
}

export function normalizeBaseUrl(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) {
    throw new Error("--base-url must not be empty");
  }
  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    throw new Error(`Invalid --base-url value: "${raw}"`);
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
    throw new Error(
      `--base-url must use http:// or https://, got "${parsed.protocol}"`,
    );
  }
  return trimmed.replace(/\/+$/, "");
}

export function buildTargetUrl(baseUrl: string, route: string): string {
  const base = normalizeBaseUrl(baseUrl);
  const cleanRoute = route.startsWith("/") ? route : `/${route}`;
  return `${base}${cleanRoute}`;
}

export function parseCliArgs(
  argv: readonly string[],
  env: Readonly<Record<string, string | undefined>> = process.env,
): CliOptions {
  let baseUrl = env.BASE_URL?.trim() || DEFAULT_BASE_URL;
  let only: string[] | null = null;
  let themes: string[] | null = null;
  let outDir = DEFAULT_OUT_DIR;
  let session = DEFAULT_SESSION_NAME;
  let help = false;

  const takeValue = (flag: string, i: number): [string, number] => {
    const raw = argv[i];
    const eqIdx = raw.indexOf("=");
    if (eqIdx !== -1) {
      const val = raw.slice(eqIdx + 1);
      if (!val) {
        throw new Error(`Missing value for ${flag}`);
      }
      return [val, i];
    }
    const next = argv[i + 1];
    if (next === undefined || next.startsWith("--")) {
      throw new Error(`Missing value for ${flag}`);
    }
    return [next, i + 1];
  };

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--help" || arg === "-h") {
      help = true;
      continue;
    }
    if (arg === "--base-url" || arg.startsWith("--base-url=")) {
      const [val, nextI] = takeValue("--base-url", i);
      baseUrl = val;
      i = nextI;
      continue;
    }
    if (arg === "--only" || arg.startsWith("--only=")) {
      const [val, nextI] = takeValue("--only", i);
      const stems = val
        .split(",")
        .map((s) => s.trim())
        .filter(Boolean);
      if (stems.length === 0) {
        throw new Error("--only must contain at least one screenshot stem");
      }
      only = stems;
      i = nextI;
      continue;
    }
    if (arg === "--theme" || arg.startsWith("--theme=")) {
      const [val, nextI] = takeValue("--theme", i);
      const slugs = val
        .split(",")
        .map((s) => s.trim().toLowerCase())
        .filter(Boolean);
      if (slugs.length === 0) {
        throw new Error("--theme must contain at least one theme slug or 'all'");
      }
      themes = slugs;
      i = nextI;
      continue;
    }
    if (arg === "--out-dir" || arg.startsWith("--out-dir=")) {
      const [val, nextI] = takeValue("--out-dir", i);
      outDir = path.resolve(val);
      i = nextI;
      continue;
    }
    if (arg === "--session" || arg.startsWith("--session=")) {
      const [val, nextI] = takeValue("--session", i);
      session = val.trim();
      if (!session) {
        throw new Error("--session must not be empty");
      }
      i = nextI;
      continue;
    }
    throw new Error(`Unknown CLI argument: "${arg}"`);
  }

  return {
    baseUrl: normalizeBaseUrl(baseUrl),
    only,
    themes,
    outDir,
    session,
    help,
  };
}

export function selectShotsForThemes(
  themes: readonly string[] | null,
  only: readonly string[] | null,
): HomeScreenshotSpec[] {
  if (!themes || themes.length === 0) {
    return selectShots(only);
  }
  const bySlug = new Map(HOME_THEME_CAPTURE_CONFIGS.map((t) => [t.slug, t]));
  const resolvedConfigs: HomeThemeCaptureConfig[] = [];
  const seen = new Set<string>();
  for (const raw of themes) {
    if (raw === "all") {
      for (const cfg of HOME_THEME_CAPTURE_CONFIGS) {
        if (!seen.has(cfg.slug)) {
          seen.add(cfg.slug);
          resolvedConfigs.push(cfg);
        }
      }
      continue;
    }
    const cfg = bySlug.get(raw);
    if (!cfg) {
      const valid = HOME_THEMES.map((t) => t.slug).join(", ");
      throw new Error(`Unknown theme "${raw}". Valid themes: all, ${valid}`);
    }
    if (!seen.has(cfg.slug)) {
      seen.add(cfg.slug);
      resolvedConfigs.push(cfg);
    }
  }
  const shots: HomeScreenshotSpec[] = [];
  const onlySet = only && only.length > 0 ? new Set(only) : null;
  for (const cfg of resolvedConfigs) {
    const themeSpecs = buildThemeScreenshotSpecs(cfg);
    for (const spec of themeSpecs) {
      if (!onlySet || onlySet.has(spec.stem)) {
        shots.push(spec);
      }
    }
  }
  if (onlySet) {
    const validThemeStems = new Set(
      buildThemeScreenshotSpecs(HOME_THEME_CAPTURE_CONFIGS[0]).map(
        (s) => s.stem,
      ),
    );
    for (const stem of onlySet) {
      if (!validThemeStems.has(stem)) {
        throw new Error(
          `Unknown themed screenshot stem "${stem}". Valid themed stems: ${[...validThemeStems].join(", ")}`,
        );
      }
    }
  }
  return shots;
}

export function selectShots(
  only: readonly string[] | null,
): HomeScreenshotSpec[] {
  if (!only || only.length === 0) {
    return [...HOME_SCREENSHOT_MANIFEST];
  }
  const byStem = new Map(HOME_SCREENSHOT_MANIFEST.map((s) => [s.stem, s]));
  const selected: HomeScreenshotSpec[] = [];
  const seen = new Set<string>();
  for (const stem of only) {
    const spec = byStem.get(stem);
    if (!spec) {
      const valid = HOME_SCREENSHOT_MANIFEST.map((s) => s.stem).join(", ");
      throw new Error(
        `Unknown screenshot stem "${stem}". Valid stems: ${valid}`,
      );
    }
    if (!seen.has(stem)) {
      seen.add(stem);
      selected.push(spec);
    }
  }
  return selected;
}

export function getVariantsForShot(spec: HomeScreenshotSpec): VariantSpec[] {
  const budgets = spec.animation
    ? ANIMATED_SCREENSHOT_BUDGETS
    : SCREENSHOT_BUDGETS;
  const variants: VariantSpec[] = [budgets["800w"], budgets["1600w"]];
  if (spec.wideHiDpi) {
    variants.push(SCREENSHOT_BUDGETS["3200w"]);
  }
  return variants;
}

export function getExpectedOutputFiles(
  shots: readonly HomeScreenshotSpec[] = HOME_SCREENSHOT_MANIFEST,
): string[] {
  const files: string[] = [];
  for (const spec of shots) {
    const prefix = spec.outSubdir ? `${spec.outSubdir}/` : "";
    for (const variant of getVariantsForShot(spec)) {
      files.push(`${prefix}${spec.stem}${variant.suffix}.avif`);
      files.push(`${prefix}${spec.stem}${variant.suffix}.webp`);
    }
  }
  return files.sort();
}

export function parseImageDimensionsFromFfprobe(stdout: string): {
  width: number;
  height: number;
} {
  const line = stdout.trim().split(/\r?\n/)[0]?.trim() ?? "";
  const match = line.match(/^(\d+)[x,](\d+)$/);
  if (!match) {
    throw new Error(`Could not parse dimensions from ffprobe output: "${line}"`);
  }
  return {
    width: Number(match[1]),
    height: Number(match[2]),
  };
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function assertBinariesOnPath(): void {
  const missing: string[] = [];
  for (const bin of REQUIRED_BINARIES) {
    try {
      execFileSync("which", [bin], { stdio: "ignore" });
    } catch {
      missing.push(bin);
    }
  }
  if (missing.length > 0) {
    throw new Error(
      `Missing required binaries on PATH: ${missing.join(", ")}`,
    );
  }
}

async function assertServerReachable(baseUrl: string): Promise<void> {
  const url = `${baseUrl}/`;
  let res: Response;
  try {
    res = await fetch(url, { method: "GET" });
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    throw new Error(
      `Cannot reach running server at ${url} (${msg}). Start the preview server externally before running this script.`,
    );
  }
  if (res.status !== 200) {
    throw new Error(
      `Expected HTTP 200 from ${url}, got HTTP ${res.status}. This script never starts a server.`,
    );
  }
}

function runAgentBrowser(session: string, args: readonly string[]): string {
  return execFileSync("agent-browser", ["--session", session, ...args], {
    encoding: "utf8",
    maxBuffer: 16 * 1024 * 1024,
  }).trim();
}

function evalInBrowser<T>(session: string, expression: string): T {
  const raw = runAgentBrowser(session, ["eval", expression]);
  return JSON.parse(raw) as T;
}

function probeDimensions(filePath: string): { width: number; height: number } {
  const out = execFileSync(
    "ffprobe",
    [
      "-v",
      "error",
      "-select_streams",
      "v:0",
      "-show_entries",
      "stream=width,height",
      "-of",
      "csv=p=0:s=x",
      filePath,
    ],
    { encoding: "utf8" },
  );
  return parseImageDimensionsFromFfprobe(out);
}

function readWebpDimensionsFromFile(filePath: string): {
  width: number;
  height: number;
} {
  const buf = fs.readFileSync(filePath);
  if (
    buf.byteLength < 30 ||
    buf.subarray(0, 4).toString("ascii") !== "RIFF" ||
    buf.subarray(8, 12).toString("ascii") !== "WEBP"
  ) {
    throw new Error(`Invalid WebP header in ${filePath}`);
  }
  const chunkFourCc = buf.subarray(12, 16).toString("ascii");
  if (chunkFourCc === "VP8 ") {
    return {
      width: buf.readUInt16LE(26) & 0x3fff,
      height: buf.readUInt16LE(28) & 0x3fff,
    };
  }
  if (chunkFourCc === "VP8L") {
    const bits = buf.readUInt32LE(21);
    return {
      width: (bits & 0x3fff) + 1,
      height: ((bits >>> 14) & 0x3fff) + 1,
    };
  }
  if (chunkFourCc === "VP8X") {
    return {
      width: (buf[24] | (buf[25] << 8) | (buf[26] << 16)) + 1,
      height: (buf[27] | (buf[28] << 8) | (buf[29] << 16)) + 1,
    };
  }
  throw new Error(
    `Unsupported WebP chunk FourCC "${chunkFourCc}" in ${filePath}`,
  );
}

function probeOutputDimensions(filePath: string): {
  width: number;
  height: number;
} {
  if (filePath.endsWith(".webp")) {
    return readWebpDimensionsFromFile(filePath);
  }
  return probeDimensions(filePath);
}

function injectCaptureOverrides(
  session: string,
  hideTopbar: boolean,
  extraCss?: string,
): void {
  const css = [
    "html, body, * { scrollbar-width: none !important; }",
    "html::-webkit-scrollbar, body::-webkit-scrollbar, *::-webkit-scrollbar { display: none !important; width: 0 !important; height: 0 !important; }",
    hideTopbar ? ".topbar, #boot-topbar { display: none !important; }" : "",
    extraCss ?? "",
  ]
    .filter(Boolean)
    .join("\n");

  const js = `(() => {
    const id = "__home_shot_overrides__";
    let el = document.getElementById(id);
    if (!el) {
      el = document.createElement("style");
      el.id = id;
      document.head.appendChild(el);
    }
    el.textContent = ${JSON.stringify(css)};
    if (document.activeElement && typeof document.activeElement.blur === "function") {
      document.activeElement.blur();
    }
    return true;
  })()`;
  evalInBrowser<boolean>(session, js);
}

interface ReadinessSnapshot {
  loaderHidden: boolean;
  selectorFound: boolean;
  fontsLoaded: boolean;
  loadingArtworks: number;
  brokenOrPendingImgs: number;
  hoverReady: boolean;
}

function readPageReadiness(
  session: string,
  readySelector: string,
  expectedHoverCardId?: string,
): ReadinessSnapshot {
  const js = `(() => {
    const loader = document.getElementById("app-loader");
    const loaderHidden = !loader || loader.hidden === true || loader.dataset.state === "hidden";
    const target = document.querySelector(${JSON.stringify(readySelector)});
    const selectorFound = Boolean(target);
    const fontsLoaded = !document.fonts || document.fonts.status === "loaded";

    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const isVisibleInViewport = (el) => {
      const style = window.getComputedStyle(el);
      if (style.display === "none" || style.visibility === "hidden" || Number(style.opacity) === 0) {
        return false;
      }
      const r = el.getBoundingClientRect();
      if (r.width <= 0 || r.height <= 0) return false;
      return r.bottom > 0 && r.top < vh && r.right > 0 && r.left < vw;
    };

    let loadingArtworks = 0;
    for (const el of document.querySelectorAll('[data-artwork-state="loading"]')) {
      if (isVisibleInViewport(el)) loadingArtworks++;
    }

    let brokenOrPendingImgs = 0;
    for (const img of document.querySelectorAll("img")) {
      if (!isVisibleInViewport(img)) continue;
      if (!img.complete || img.naturalWidth <= 0) brokenOrPendingImgs++;
    }

    let hoverReady = true;
    const expectedHover = ${JSON.stringify(expectedHoverCardId ?? null)};
    if (expectedHover) {
      const pop = document.getElementById("card-hover-preview");
      const visible = Boolean(
        pop &&
        pop.getAttribute("data-hover-visible") === "true" &&
        pop.getAttribute("data-hover-card-id") === expectedHover
      );
      const popLoading = pop
        ? pop.querySelectorAll('[data-artwork-state="loading"]').length
        : 1;
      hoverReady = visible && popLoading === 0;
    }

    return {
      loaderHidden,
      selectorFound,
      fontsLoaded,
      loadingArtworks,
      brokenOrPendingImgs,
      hoverReady,
    };
  })()`;
  return evalInBrowser<ReadinessSnapshot>(session, js);
}

async function waitForPageReady(
  session: string,
  readySelector: string,
  expectedHoverCardId?: string,
  timeoutMs = 30_000,
): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  let last: ReadinessSnapshot | null = null;
  while (Date.now() < deadline) {
    last = readPageReadiness(session, readySelector, expectedHoverCardId);
    if (
      last.loaderHidden &&
      last.selectorFound &&
      last.fontsLoaded &&
      last.loadingArtworks === 0 &&
      last.brokenOrPendingImgs === 0 &&
      last.hoverReady
    ) {
      return;
    }
    await sleep(150);
  }
  throw new Error(
    `Timed out waiting for readiness (${readySelector}): ${JSON.stringify(last)}`,
  );
}

async function waitTwoAnimationFramesAndSettle(
  session: string,
  settleMs: number,
): Promise<void> {
  const js = `new Promise((resolve) => {
    const done = () => requestAnimationFrame(() => requestAnimationFrame(() => resolve(true)));
    if (document.fonts && document.fonts.ready) {
      document.fonts.ready.then(done, done);
    } else {
      done();
    }
  })`;
  runAgentBrowser(session, ["eval", js]);
  if (settleMs > 0) {
    await sleep(settleMs);
  }
}

export interface SelectionEvalDeps {
  evalFn?: <T>(session: string, expression: string) => T;
  waitFramesAndSettle?: (session: string, settleMs: number) => Promise<void>;
  sleepFn?: (ms: number) => Promise<void>;
  recipeTimeoutMs?: number;
}

export async function applyScrollAndSelection(
  session: string,
  spec: HomeScreenshotSpec,
  deps: SelectionEvalDeps = {},
): Promise<void> {
  const runEval = deps.evalFn ?? evalInBrowser;
  const runWaitFrames =
    deps.waitFramesAndSettle ?? waitTwoAnimationFramesAndSettle;
  const runSleep = deps.sleepFn ?? sleep;
  const recipeTimeoutMs = deps.recipeTimeoutMs ?? 5_000;

  if (spec.selectRecipeIndex !== undefined) {
    const idx = spec.selectRecipeIndex;
    const prevStepSignature = runEval<string>(
      session,
      `(() => [...document.querySelectorAll(".visual-step-card")].map((c) => c.textContent?.trim() ?? "").join("||"))()`,
    );
    const clicked = runEval<boolean>(
      session,
      `(() => {
        const rows = document.querySelectorAll("#dossier-effect-recipes .dossier-recipe-row");
        const row = rows[${idx}];
        if (!row) return false;
        row.click();
        return true;
      })()`,
    );
    if (!clicked) {
      throw new Error(
        `Could not find recipe index ${idx} for screenshot "${spec.stem}"`,
      );
    }
    // Wait for Dioxus to activate the recipe row and re-render step cards before any subsequent click
    const deadline = Date.now() + recipeTimeoutMs;
    let recipeSettled = false;
    while (Date.now() < deadline) {
      const settled = runEval<boolean>(
        session,
        `(() => {
          const rows = document.querySelectorAll("#dossier-effect-recipes .dossier-recipe-row");
          const row = rows[${idx}];
          if (!row || !row.classList.contains("active")) return false;
          const cards = [...document.querySelectorAll(".visual-step-card")];
          const sig = cards.map((c) => c.textContent?.trim() ?? "").join("||");
          return cards.length > 0 && (sig !== ${JSON.stringify(prevStepSignature)} || ${JSON.stringify(prevStepSignature)} === "");
        })()`,
      );
      if (settled) {
        recipeSettled = true;
        break;
      }
      await runSleep(50);
    }
    if (!recipeSettled) {
      throw new Error(
        `Timed out waiting for recipe index ${idx} to activate and re-render step cards for screenshot "${spec.stem}"`,
      );
    }
    await runWaitFrames(session, 100);
  }

  if (spec.clickSelector !== undefined) {
    const idx = spec.clickIndex ?? 0;
    const clicked = runEval<boolean>(
      session,
      `(() => {
        const els = document.querySelectorAll(${JSON.stringify(spec.clickSelector)});
        const el = els[${idx}];
        if (!el || typeof el.click !== "function") return false;
        el.click();
        return true;
      })()`,
    );
    if (!clicked) {
      throw new Error(
        `Could not find click target ${spec.clickSelector}[${idx}] for screenshot "${spec.stem}"`,
      );
    }
    await runWaitFrames(session, 100);
  }

  if (spec.dispatchResize) {
    runEval<boolean>(
      session,
      `(() => { window.dispatchEvent(new Event("resize")); return true; })()`,
    );
    await runWaitFrames(session, 150);
  }

  if (spec.scrollToSelector) {
    const offset = spec.scrollOffsetPx ?? 0;
    const scrolledY = runEval<number>(
      session,
      `(() => {
        const el = document.querySelector(${JSON.stringify(spec.scrollToSelector)});
        if (!el) return -1;
        const rect = el.getBoundingClientRect();
        const targetY = Math.max(0, Math.round(window.scrollY + rect.top + (${offset})));
        window.scrollTo({ top: targetY, left: 0, behavior: "instant" });
        return window.scrollY;
      })()`,
    );
    if (scrolledY < 0) {
      throw new Error(
        `Could not find scroll target "${spec.scrollToSelector}" for screenshot "${spec.stem}"`,
      );
    }
  } else if (spec.scrollY !== undefined) {
    runEval<number>(
      session,
      `(() => {
        window.scrollTo({ top: ${spec.scrollY}, left: 0, behavior: "instant" });
        return window.scrollY;
      })()`,
    );
  }

  runEval<boolean>(
    session,
    `(() => {
      if (document.activeElement && typeof document.activeElement.blur === "function") {
        document.activeElement.blur();
      }
      return true;
    })()`,
  );
}

function downscalePng(
  rawPngPath: string,
  outPngPath: string,
  width: number,
  height: number,
): void {
  execFileSync(
    "ffmpeg",
    [
      "-y",
      "-loglevel",
      "error",
      "-i",
      rawPngPath,
      "-vf",
      `scale=${width}:${height}:flags=lanczos`,
      outPngPath,
    ],
    { stdio: "pipe" },
  );
}

function encodeAvifUnderBudget(
  pngPath: string,
  outPath: string,
  maxBytes: number,
): { bytes: number; quality: number } {
  const qualities = [72, 70];
  let lastBytes = 0;
  for (const quality of qualities) {
    execFileSync(
      "avifenc",
      [
        "-q",
        String(quality),
        "-s",
        "4",
        "-y",
        "420",
        "-j",
        "all",
        pngPath,
        outPath,
      ],
      { stdio: "pipe" },
    );
    lastBytes = fs.statSync(outPath).size;
    if (lastBytes <= maxBytes) {
      return { bytes: lastBytes, quality };
    }
  }
  throw new Error(
    `Failed to encode ${path.basename(outPath)} under ${maxBytes} bytes (lowest achieved: ${lastBytes} bytes)`,
  );
}

export function buildAnimatedAvifArgs(
  frames: readonly AnimatedFrameInput[],
  outPath: string,
  quality: number,
  options: { readonly timescale?: number; readonly durationTicks?: number } = {},
): string[] {
  const timescale = options.timescale ?? 60;
  const durationTicks = options.durationTicks ?? 1;
  const args: string[] = [
    "-q",
    String(quality),
    "-s",
    "6",
    "-y",
    "420",
    "-j",
    "all",
    "--timescale",
    String(timescale),
    "--duration",
    String(durationTicks),
    "--repetition-count",
    "infinite",
  ];
  for (const frame of frames) {
    args.push(frame.pngPath);
  }
  args.push("-o", outPath);
  return args;
}

export function buildAnimatedWebpArgs(
  frames: readonly AnimatedFrameInput[],
  outPath: string,
  quality: number,
): string[] {
  const args: string[] = [
    "-loop",
    "0",
    "-min_size",
    "-lossy",
    "-q",
    String(quality),
    "-m",
    "4",
  ];
  for (const frame of frames) {
    args.push("-d", String(frame.durationMs), frame.pngPath);
  }
  args.push("-o", outPath);
  return args;
}

function encodeAnimatedAvifUnderBudget(
  frames: readonly AnimatedFrameInput[],
  outPath: string,
  maxBytes: number,
  options: { readonly timescale: number; readonly durationTicks: number },
): { bytes: number; quality: number } {
  const qualities = [72, 70];
  let lastBytes = 0;
  for (const quality of qualities) {
    execFileSync(
      "avifenc",
      buildAnimatedAvifArgs(frames, outPath, quality, options),
      {
        stdio: "pipe",
      },
    );
    lastBytes = fs.statSync(outPath).size;
    if (lastBytes <= maxBytes) {
      return { bytes: lastBytes, quality };
    }
  }
  throw new Error(
    `Failed to encode animated ${path.basename(outPath)} under ${maxBytes} bytes (lowest achieved: ${lastBytes} bytes)`,
  );
}

function encodeAnimatedWebpUnderBudget(
  frames: readonly AnimatedFrameInput[],
  outPath: string,
  maxBytes: number,
): { bytes: number; quality: number } {
  const qualities = [84, 82];
  let lastBytes = 0;
  for (const quality of qualities) {
    execFileSync("img2webp", buildAnimatedWebpArgs(frames, outPath, quality), {
      stdio: "pipe",
    });
    lastBytes = fs.statSync(outPath).size;
    if (lastBytes <= maxBytes) {
      return { bytes: lastBytes, quality };
    }
  }
  throw new Error(
    `Failed to encode animated ${path.basename(outPath)} under ${maxBytes} bytes (lowest achieved: ${lastBytes} bytes)`,
  );
}

async function captureAnimatedFrames(
  session: string,
  spec: HomeScreenshotSpec,
  animation: AnimatedCaptureSpec,
  tmpDir: string,
  expectedRawWidth: number,
  expectedRawHeight: number,
): Promise<AnimatedFrameInput[]> {
  const captured: AnimatedFrameInput[] = [];
  let frameIndex = 0;

  for (const [stopIdx, stop] of animation.stops.entries()) {
    const clicked = evalInBrowser<boolean>(
      session,
      `(() => {
        const els = document.querySelectorAll(${JSON.stringify(stop.clickSelector)});
        const el = els[${stop.clickIndex}];
        if (!el || typeof el.click !== "function") return false;
        el.click();
        if (document.activeElement && typeof document.activeElement.blur === "function") {
          document.activeElement.blur();
        }
        return true;
      })()`,
    );
    if (!clicked) {
      throw new Error(
        `Could not find animated stop ${stopIdx} target ${stop.clickSelector}[${stop.clickIndex}] for screenshot "${spec.stem}"`,
      );
    }

    await waitTwoAnimationFramesAndSettle(session, 180);

    const normalized = evalInBrowser<boolean>(
      session,
      buildSvgNormalizeSmilExpression(stop.svgSelector, stop.loopDurationSec),
    );
    if (!normalized) {
      throw new Error(
        `Could not find SVG "${stop.svgSelector}" to normalize SMIL durations during animated stop ${stopIdx} for screenshot "${spec.stem}"`,
      );
    }
    await waitTwoAnimationFramesAndSettle(session, 0);

    const frameCount = stop.timestampsSec.length;
    for (const [tsIdx, timestampSec] of stop.timestampsSec.entries()) {
      const progressFraction = tsIdx / frameCount;
      const scrubbed = evalInBrowser<boolean>(
        session,
        buildSvgScrubExpression(
          stop.svgSelector,
          timestampSec,
          progressFraction,
        ),
      );
      if (!scrubbed) {
        throw new Error(
          `Could not find SVG "${stop.svgSelector}" during animated stop ${stopIdx} for screenshot "${spec.stem}"`,
        );
      }

      await waitTwoAnimationFramesAndSettle(session, 0);

      const frameRawPng = path.join(
        tmpDir,
        `${spec.stem}-frame-${String(frameIndex).padStart(3, "0")}-raw.png`,
      );
      runAgentBrowser(session, ["screenshot", frameRawPng]);

      const rawDims = probeDimensions(frameRawPng);
      if (
        rawDims.width !== expectedRawWidth ||
        rawDims.height !== expectedRawHeight
      ) {
        throw new Error(
          `Expected ${expectedRawWidth}x${expectedRawHeight} raw animated frame ${frameIndex} for ${spec.stem}, got ${rawDims.width}x${rawDims.height}`,
        );
      }

      captured.push({
        pngPath: frameRawPng,
        durationMs: stop.frameDurationMs,
      });
      frameIndex++;
    }
  }

  return captured;
}

function encodeWebpUnderBudget(
  pngPath: string,
  outPath: string,
  maxBytes: number,
): { bytes: number; quality: number } {
  const qualities = [86, 84];
  let lastBytes = 0;
  for (const quality of qualities) {
    execFileSync(
      "cwebp",
      ["-quiet", "-q", String(quality), "-m", "6", pngPath, "-o", outPath],
      { stdio: "pipe" },
    );
    lastBytes = fs.statSync(outPath).size;
    if (lastBytes <= maxBytes) {
      return { bytes: lastBytes, quality };
    }
  }
  throw new Error(
    `Failed to encode ${path.basename(outPath)} under ${maxBytes} bytes (lowest achieved: ${lastBytes} bytes)`,
  );
}

export interface SummaryRow {
  stem: string;
  variant: string;
  dimensions: string;
  avifBytes: number;
  avifBudget: number;
  avifQ: number;
  webpBytes: number;
  webpBudget: number;
  webpQ: number;
}

function formatKb(bytes: number): string {
  return `${(bytes / 1024).toFixed(1)}KB`;
}

export function formatSummaryTable(rows: readonly SummaryRow[]): string {
  const stemWidth = Math.max(20, ...rows.map((r) => r.stem.length));
  const lines: string[] = [
    `${"Stem".padEnd(stemWidth)} | Variant | Dimensions | AVIF (budget, q)        | WebP (budget, q)`,
    `${"-".repeat(stemWidth + 1)}+---------+------------+-------------------------+-------------------------`,
  ];
  for (const r of rows) {
    const avifCol = `${formatKb(r.avifBytes)} / ${formatKb(r.avifBudget)} (q${r.avifQ})`;
    const webpCol = `${formatKb(r.webpBytes)} / ${formatKb(r.webpBudget)} (q${r.webpQ})`;
    lines.push(
      `${r.stem.padEnd(stemWidth)} | ${r.variant.padEnd(7)} | ${r.dimensions.padEnd(10)} | ${avifCol.padEnd(23)} | ${webpCol}`,
    );
  }
  return lines.join("\n");
}

function printSummaryTable(rows: readonly SummaryRow[]): void {
  console.log("\nGenerated Homepage Screenshots Summary:");
  console.log(formatSummaryTable(rows));
}

function printUsage(): void {
  console.log(`Usage: bun scripts/generate-home-screenshots.ts [options]

Options:
  --base-url <url>          Live server URL (default: BASE_URL env or ${DEFAULT_BASE_URL})
  --only <stem1,stem2,...>  Comma-separated subset of stems to regenerate
  --theme <slug1,...|all>   Comma-separated homepage card theme slugs (or "all")
  --out-dir <dir>           Output directory (default: ${DEFAULT_OUT_DIR})
  --session <name>          Isolated agent-browser session name (default: ${DEFAULT_SESSION_NAME})
  -h, --help                Show this help message

Available themes:
  ${HOME_THEME_CAPTURE_CONFIGS.map((t) => `${t.slug} (${t.cardName})`).join("\n  ")}

Available stems:
  ${HOME_SCREENSHOT_MANIFEST.map((s) => `${s.stem}${s.wideHiDpi ? " (800w, 1600w, 3200w)" : " (800w, 1600w)"}`).join("\n  ")}
`);
}

export async function runScreenshotGeneration(
  options: CliOptions,
): Promise<SummaryRow[]> {
  assertBinariesOnPath();
  await assertServerReachable(options.baseUrl);

  const shots = selectShotsForThemes(options.themes, options.only);
  fs.mkdirSync(options.outDir, { recursive: true });
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "ygo-home-shots-"));
  const summaryRows: SummaryRow[] = [];

  try {
    // Initialize isolated browser session at 2x Retina (1600x900 @ DPR 2 => 3200x1800)
    let currentDpr: number = CAPTURE_VIEWPORT.dpr;
    runAgentBrowser(options.session, [
      "open",
      buildTargetUrl(options.baseUrl, "/"),
    ]);
    runAgentBrowser(options.session, [
      "set",
      "viewport",
      String(CAPTURE_VIEWPORT.width),
      String(CAPTURE_VIEWPORT.height),
      String(currentDpr),
    ]);

    for (const spec of shots) {
      const captureDpr = getCaptureDprForShot(spec);
      if (captureDpr !== currentDpr) {
        runAgentBrowser(options.session, [
          "set",
          "viewport",
          String(CAPTURE_VIEWPORT.width),
          String(CAPTURE_VIEWPORT.height),
          String(captureDpr),
        ]);
        currentDpr = captureDpr;
      }

      const shotOutDir = spec.outSubdir
        ? path.join(options.outDir, spec.outSubdir)
        : options.outDir;
      const shotTmpDir = spec.outSubdir
        ? path.join(tmpDir, spec.outSubdir)
        : tmpDir;
      fs.mkdirSync(shotOutDir, { recursive: true });
      fs.mkdirSync(shotTmpDir, { recursive: true });
      const shotLabel = spec.outSubdir
        ? `${spec.outSubdir}/${spec.stem}`
        : spec.stem;
      const expectedRawWidth = CAPTURE_VIEWPORT.width * captureDpr;
      const expectedRawHeight = CAPTURE_VIEWPORT.height * captureDpr;
      console.log(`Capturing ${shotLabel} (${spec.route})...`);

      if (spec.clearStorage) {
        evalInBrowser<boolean>(
          options.session,
          `(() => { localStorage.clear(); sessionStorage.clear(); return true; })()`,
        );
      }

      runAgentBrowser(options.session, [
        "open",
        buildTargetUrl(options.baseUrl, spec.route),
      ]);

      // Wait for initial view mount and artwork load
      await waitForPageReady(options.session, spec.readySelector);

      // Hide topbar, scrollbars, and apply shot-specific framing overrides
      injectCaptureOverrides(options.session, spec.hideTopbar, spec.extraCss);

      // Apply deterministic scroll, clicks, & optional effect recipe selection
      await applyScrollAndSelection(options.session, spec);

      // Re-check visible artwork/images after scroll reveals lower cards
      await waitForPageReady(options.session, spec.readySelector);

      // Hover target tile if configured (e.g. Card Browser hover summary popover)
      if (spec.hoverSelector) {
        runAgentBrowser(options.session, ["hover", spec.hoverSelector]);
        await waitForPageReady(
          options.session,
          spec.readySelector,
          spec.hoverCardId,
        );
      }

      // Allow 2 animation frames + SVG lore-box font fitting settle
      await waitTwoAnimationFramesAndSettle(options.session, spec.settleMs);

      if (spec.animation) {
        const rawFrames = await captureAnimatedFrames(
          options.session,
          spec,
          spec.animation,
          shotTmpDir,
          expectedRawWidth,
          expectedRawHeight,
        );

        for (const variant of getVariantsForShot(spec)) {
          const scaledFrames: AnimatedFrameInput[] = rawFrames.map(
            (frame, frameIdx) => {
              if (
                variant.width === expectedRawWidth &&
                variant.height === expectedRawHeight
              ) {
                return frame;
              }
              const scaledPng = path.join(
                shotTmpDir,
                `${spec.stem}${variant.suffix}-frame-${String(frameIdx).padStart(3, "0")}.png`,
              );
              downscalePng(
                frame.pngPath,
                scaledPng,
                variant.width,
                variant.height,
              );
              return { pngPath: scaledPng, durationMs: frame.durationMs };
            },
          );

          const avifPath = path.join(
            shotOutDir,
            `${spec.stem}${variant.suffix}.avif`,
          );
          const webpPath = path.join(
            shotOutDir,
            `${spec.stem}${variant.suffix}.webp`,
          );

          const avifRes = encodeAnimatedAvifUnderBudget(
            scaledFrames,
            avifPath,
            variant.maxAvifBytes,
            {
              timescale: spec.animation.avifTimescale,
              durationTicks: spec.animation.avifDurationTicks,
            },
          );
          const webpRes = encodeAnimatedWebpUnderBudget(
            scaledFrames,
            webpPath,
            variant.maxWebpBytes,
          );

          const avifDims = probeOutputDimensions(avifPath);
          const webpDims = probeOutputDimensions(webpPath);
          if (
            avifDims.width !== variant.width ||
            avifDims.height !== variant.height
          ) {
            throw new Error(
              `${path.basename(avifPath)} dimensions mismatch: expected ${variant.width}x${variant.height}, got ${avifDims.width}x${avifDims.height}`,
            );
          }
          if (
            webpDims.width !== variant.width ||
            webpDims.height !== variant.height
          ) {
            throw new Error(
              `${path.basename(webpPath)} dimensions mismatch: expected ${variant.width}x${variant.height}, got ${webpDims.width}x${webpDims.height}`,
            );
          }

          summaryRows.push({
            stem: shotLabel,
            variant: variant.label,
            dimensions: `${variant.width}x${variant.height}`,
            avifBytes: avifRes.bytes,
            avifBudget: variant.maxAvifBytes,
            avifQ: avifRes.quality,
            webpBytes: webpRes.bytes,
            webpBudget: variant.maxWebpBytes,
            webpQ: webpRes.quality,
          });
        }
        continue;
      }

      const rawPng = path.join(shotTmpDir, `${spec.stem}-raw.png`);
      runAgentBrowser(options.session, ["screenshot", rawPng]);

      const rawDims = probeDimensions(rawPng);
      if (
        rawDims.width !== CAPTURE_VIEWPORT.rawWidth ||
        rawDims.height !== CAPTURE_VIEWPORT.rawHeight
      ) {
        throw new Error(
          `Expected ${CAPTURE_VIEWPORT.rawWidth}x${CAPTURE_VIEWPORT.rawHeight} raw capture for ${shotLabel}, got ${rawDims.width}x${rawDims.height}`,
        );
      }

      for (const variant of getVariantsForShot(spec)) {
        const scaledPng =
          variant.width === CAPTURE_VIEWPORT.rawWidth &&
          variant.height === CAPTURE_VIEWPORT.rawHeight
            ? rawPng
            : path.join(shotTmpDir, `${spec.stem}${variant.suffix}.png`);

        if (scaledPng !== rawPng) {
          downscalePng(rawPng, scaledPng, variant.width, variant.height);
        }

        const avifPath = path.join(
          shotOutDir,
          `${spec.stem}${variant.suffix}.avif`,
        );
        const webpPath = path.join(
          shotOutDir,
          `${spec.stem}${variant.suffix}.webp`,
        );

        const avifRes = encodeAvifUnderBudget(
          scaledPng,
          avifPath,
          variant.maxAvifBytes,
        );
        const webpRes = encodeWebpUnderBudget(
          scaledPng,
          webpPath,
          variant.maxWebpBytes,
        );

        const avifDims = probeOutputDimensions(avifPath);
        const webpDims = probeOutputDimensions(webpPath);
        if (
          avifDims.width !== variant.width ||
          avifDims.height !== variant.height
        ) {
          throw new Error(
            `${path.basename(avifPath)} dimensions mismatch: expected ${variant.width}x${variant.height}, got ${avifDims.width}x${avifDims.height}`,
          );
        }
        if (
          webpDims.width !== variant.width ||
          webpDims.height !== variant.height
        ) {
          throw new Error(
            `${path.basename(webpPath)} dimensions mismatch: expected ${variant.width}x${variant.height}, got ${webpDims.width}x${webpDims.height}`,
          );
        }

        summaryRows.push({
          stem: shotLabel,
          variant: variant.label,
          dimensions: `${variant.width}x${variant.height}`,
          avifBytes: avifRes.bytes,
          avifBudget: variant.maxAvifBytes,
          avifQ: avifRes.quality,
          webpBytes: webpRes.bytes,
          webpBudget: variant.maxWebpBytes,
          webpQ: webpRes.quality,
        });
      }
    }
  } finally {
    try {
      runAgentBrowser(options.session, ["close"]);
    } catch {
      // Session may already be closed or never opened.
    }
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }

  printSummaryTable(summaryRows);
  return summaryRows;
}

if (import.meta.main) {
  const options = parseCliArgs(process.argv.slice(2));
  if (options.help) {
    printUsage();
    process.exit(0);
  }
  runScreenshotGeneration(options).catch((err) => {
    const message = err instanceof Error ? err.message : String(err);
    console.error(`Error: ${message}`);
    process.exit(1);
  });
}
