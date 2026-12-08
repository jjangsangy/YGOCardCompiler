import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

export interface SyncCardChange {
  id: number;
  name: string;
}

export interface SyncMigratedCard {
  old_id: number;
  new_id: number;
  name: string;
}

export interface SyncRunSummary {
  prev_card_count: number;
  card_count: number;
  prev_archetype_count: number;
  archetype_count: number;
  added_count: number;
  updated_count: number;
  migrated_count: number;
  added_cards: SyncCardChange[];
  updated_cards: SyncCardChange[];
  migrated_prerelease: SyncMigratedCard[];
  release_dates_count: number;
  popularity_ranks_count: number;
  index_bytes: number;
  has_card_changes: boolean;
}

export interface WeeklySummaryOptions {
  assetsDir: string;
  summaryJsonPath: string;
  stepSummaryPath?: string;
  dateStamp?: string;
}

export interface WeeklySummaryResult {
  dateStamp: string;
  markdown: string;
  checksumsPath: string;
  assetPaths: string[];
}

const ARTIFACT_FILENAMES = [
  "cards-index.bin",
  "popularity.bin",
  "manifest.json",
  "sync-summary.json",
] as const;

export function formatUtcDateStamp(now: Date = new Date()): string {
  const year = now.getUTCFullYear();
  const month = String(now.getUTCMonth() + 1).padStart(2, "0");
  const day = String(now.getUTCDate()).padStart(2, "0");
  return `${year}-${month}-${day}`;
}

export function formatNumber(n: number): string {
  return n.toLocaleString("en-US");
}

function formatSignedDelta(delta: number): string {
  if (delta > 0) return `+${formatNumber(delta)}`;
  if (delta < 0) return `-${formatNumber(Math.abs(delta))}`;
  return "0";
}

function formatBytesMiB(bytes: number): string {
  if (bytes >= 1024 * 1024) {
    return `${(bytes / (1024 * 1024)).toFixed(2)} MiB (${formatNumber(bytes)} bytes)`;
  }
  return `${formatNumber(bytes)} bytes`;
}

export function formatWeeklySyncMarkdown(
  summary: SyncRunSummary,
  dateStamp: string,
): string {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(dateStamp)) {
    throw new Error(
      `Invalid dateStamp '${dateStamp}': expected YYYY-MM-DD format`,
    );
  }

  const isColdRebuild = summary.prev_card_count === 0;
  const cardDelta = isColdRebuild
    ? "fresh rebuild"
    : formatSignedDelta(summary.card_count - summary.prev_card_count);
  const archDelta = isColdRebuild
    ? "fresh rebuild"
    : formatSignedDelta(summary.archetype_count - summary.prev_archetype_count);

  const lines: string[] = [
    `## Weekly Card Corpus Deployment (${dateStamp})`,
    "",
    "Deployed to [ygocardcompiler.site](https://ygocardcompiler.site) via GitHub Pages (zero git commits or tags).",
    "",
    "| Metric | Value | Change |",
    "| --- | ---: | ---: |",
    `| Total Cards | ${formatNumber(summary.card_count)} | ${cardDelta} |`,
    `| Archetypes & Series | ${formatNumber(summary.archetype_count)} | ${archDelta} |`,
    `| Newly Added Cards | ${isColdRebuild ? "—" : formatNumber(summary.added_count)} | — |`,
    `| Updated / Errata Cards | ${isColdRebuild ? "—" : formatNumber(summary.updated_count)} | — |`,
    `| Pre-Release ID Migrations | ${formatNumber(summary.migrated_count)} | — |`,
    `| Popularity & Meta Ranks | ${formatNumber(summary.popularity_ranks_count)} | — |`,
    `| Compiled \`cards-index.bin\` Size | ${formatBytesMiB(summary.index_bytes)} | — |`,
  ];

  if (isColdRebuild) {
    lines.push(
      "",
      "*Built from a fresh manifest (no prior cached `manifest.json` was available).*",
    );
  } else {
    const MAX_ADDED_LISTED = 50;
    if (summary.added_cards.length > 0) {
      lines.push("", `### Newly Added Cards (${summary.added_cards.length})`, "");
      for (const card of summary.added_cards.slice(0, MAX_ADDED_LISTED)) {
        lines.push(`- **${card.name}** (\`${card.id}\`)`);
      }
      if (summary.added_cards.length > MAX_ADDED_LISTED) {
        lines.push(
          `- *...and ${summary.added_cards.length - MAX_ADDED_LISTED} more newly added cards (see \`sync-summary.json\`).*`,
        );
      }
    }

    const MAX_UPDATED_LISTED = 25;
    if (summary.updated_cards.length > 0) {
      lines.push(
        "",
        `### Updated / Errata Cards (${summary.updated_cards.length})`,
        "",
      );
      for (const card of summary.updated_cards.slice(0, MAX_UPDATED_LISTED)) {
        lines.push(`- **${card.name}** (\`${card.id}\`)`);
      }
      if (summary.updated_cards.length > MAX_UPDATED_LISTED) {
        lines.push(
          `- *...and ${summary.updated_cards.length - MAX_UPDATED_LISTED} more updated cards (see \`sync-summary.json\`).*`,
        );
      }
    }

    if (summary.migrated_prerelease.length > 0) {
      lines.push(
        "",
        `### Pre-Release Passcode Migrations (${summary.migrated_prerelease.length})`,
        "",
      );
      for (const mig of summary.migrated_prerelease.slice(
        0,
        MAX_UPDATED_LISTED,
      )) {
        lines.push(`- **${mig.name}**: \`${mig.old_id}\` -> \`${mig.new_id}\``);
      }
    }

    if (!summary.has_card_changes) {
      lines.push(
        "",
        "*No new or modified card texts in BabelCDB since the previous sync; popularity rankings, Master Duel metadata, and static site assets were refreshed.*",
      );
    }
  }

  lines.push("");
  return lines.join("\n");
}

export function computeSha256Sums(filePaths: string[]): string {
  const entries = filePaths.map((filePath) => {
    const hash = crypto
      .createHash("sha256")
      .update(fs.readFileSync(filePath))
      .digest("hex");
    return `${hash}  ${path.basename(filePath)}`;
  });
  return `${entries.join("\n")}\n`;
}

export function generateWeeklySyncSummary(
  options: WeeklySummaryOptions,
): WeeklySummaryResult {
  const assetsDir = path.resolve(options.assetsDir);
  const summaryJsonPath = path.resolve(options.summaryJsonPath);
  const dateStamp = options.dateStamp ?? formatUtcDateStamp();

  const summary: SyncRunSummary = JSON.parse(
    fs.readFileSync(summaryJsonPath, "utf8"),
  );
  const coreAssetPaths = ARTIFACT_FILENAMES.map((filename) => {
    const fullPath = path.join(assetsDir, filename);
    if (!fs.existsSync(fullPath)) {
      throw new Error(`Missing required card data artifact: ${fullPath}`);
    }
    return fullPath;
  });

  const checksumsPath = path.join(assetsDir, "SHA256SUMS.txt");
  fs.writeFileSync(checksumsPath, computeSha256Sums(coreAssetPaths), "utf8");

  const markdown = formatWeeklySyncMarkdown(summary, dateStamp);
  if (options.stepSummaryPath) {
    fs.mkdirSync(path.dirname(path.resolve(options.stepSummaryPath)), {
      recursive: true,
    });
    fs.appendFileSync(options.stepSummaryPath, markdown, "utf8");
  }

  return {
    dateStamp,
    markdown,
    checksumsPath,
    assetPaths: [...coreAssetPaths, checksumsPath],
  };
}

export function parseCliArgs(argv: string[]): WeeklySummaryOptions {
  let assetsDir = "";
  let summaryJsonPath = "";
  let stepSummaryPath: string | undefined;
  let dateStamp: string | undefined;

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    const next = argv[i + 1];
    switch (arg) {
      case "--assets-dir":
        if (!next) throw new Error("--assets-dir requires a value");
        assetsDir = next;
        i++;
        break;
      case "--summary-json":
        if (!next) throw new Error("--summary-json requires a value");
        summaryJsonPath = next;
        i++;
        break;
      case "--step-summary":
        if (!next) throw new Error("--step-summary requires a value");
        stepSummaryPath = next;
        i++;
        break;
      case "--date":
        if (!next) throw new Error("--date requires a value");
        dateStamp = next;
        i++;
        break;
      default:
        throw new Error(`Unknown CLI argument: ${arg}`);
    }
  }

  if (!assetsDir) {
    throw new Error("--assets-dir is required");
  }
  if (!summaryJsonPath) {
    summaryJsonPath = path.join(assetsDir, "sync-summary.json");
  }

  return {
    assetsDir,
    summaryJsonPath,
    stepSummaryPath: stepSummaryPath ?? process.env.GITHUB_STEP_SUMMARY,
    dateStamp,
  };
}

const isMainModule =
  process.argv[1] !== undefined &&
  path.resolve(process.argv[1]) ===
    path.resolve(fileURLToPath(import.meta.url));

if (isMainModule) {
  const opts = parseCliArgs(process.argv.slice(2));
  const result = generateWeeklySyncSummary(opts);
  process.stdout.write(result.markdown);
}
