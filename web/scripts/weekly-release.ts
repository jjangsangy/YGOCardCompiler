import { execFileSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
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

export interface WeeklyReleasePlan {
  dateStamp: string;
  tag: string;
  title: string;
  commitMessage: string;
  notesMarkdown: string;
}

export interface WeeklyReleaseOptions {
  repoDir: string;
  summaryJsonPath: string;
  manifestPath: string;
  assetsDir: string;
  readmePath?: string;
  dateStamp?: string;
  branch?: string;
  remote?: string;
  ghBin?: string;
  dryRun?: boolean;
  skipGitPush?: boolean;
  skipGhRelease?: boolean;
}

export interface WeeklyReleaseResult {
  plan: WeeklyReleasePlan;
  repoFilesUpdated: boolean;
  committedSha: string | null;
  pushed: boolean;
  releaseAction: "created" | "updated" | "skipped-dry-run" | "skipped";
  checksumsPath: string;
  assetPaths: string[];
}

const RELEASE_ASSET_FILENAMES = [
  "cards-index.bin",
  "popularity.bin",
  "manifest.json",
  "sync-summary.json",
] as const;

const BOT_NAME = "github-actions[bot]";
const BOT_EMAIL = "41898282+github-actions[bot]@users.noreply.github.com";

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

/**
 * Updates the four corpus card/archetype count markers in `README.md` while preserving
 * all surrounding Markdown formatting verbatim.
 */
export function updateReadmeCounts(
  readmeContent: string,
  cardCount: number,
  archetypeCount: number,
): string {
  const cardsFmt = formatNumber(cardCount);
  const archFmt = formatNumber(archetypeCount);

  let updated = readmeContent;

  // 1. Top shield badge alt text & URL
  updated = updated.replace(
    /\[!\[Cards: [\d,]+ · [\d,]+ archetypes\]\(https:\/\/badgen\.net\/static\/Cards\/[\d,]+%20%C2%B7%20[\d,]+%20archetypes\/10b981\)\]/g,
    `[![Cards: ${cardsFmt} · ${archFmt} archetypes](https://badgen.net/static/Cards/${cardsFmt}%20%C2%B7%20${archFmt}%20archetypes/10b981)]`,
  );

  // 2. Closed-World NER feature bullet
  updated = updated.replace(
    /across \*\*[\d,]+ cards\*\*/g,
    `across **${cardsFmt} cards**`,
  );

  // 3. Archetype Explorer feature bullet
  updated = updated.replace(
    /Browse all \*\*[\d,]+ archetypes and card series\*\*/g,
    `Browse all **${archFmt} archetypes and card series**`,
  );

  // 4. Visual Tour table caption
  updated = updated.replace(
    /Archetype Explorer \([\d,]+ Archetypes\)/g,
    `Archetype Explorer (${archFmt} Archetypes)`,
  );

  return updated;
}

export function buildWeeklyReleasePlan(
  summary: SyncRunSummary,
  dateStamp: string,
): WeeklyReleasePlan {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(dateStamp)) {
    throw new Error(
      `Invalid dateStamp '${dateStamp}': expected YYYY-MM-DD format`,
    );
  }

  const tag = `cards-${dateStamp}`;
  const cardDelta = summary.card_count - summary.prev_card_count;
  const archDelta = summary.archetype_count - summary.prev_archetype_count;

  const title = summary.has_card_changes
    ? `Weekly Card Corpus Update (${dateStamp}) — ${formatNumber(summary.card_count)} Cards`
    : `Weekly Card Corpus Sync (${dateStamp}) — ${formatNumber(summary.card_count)} Cards`;

  const commitDetail = summary.has_card_changes
    ? `+${summary.added_count} added, ${summary.updated_count} updated, ${formatNumber(summary.card_count)} total`
    : `${formatNumber(summary.card_count)} cards, ${formatNumber(summary.archetype_count)} archetypes`;
  const commitMessage = `chore(cards): weekly card corpus sync (${dateStamp}: ${commitDetail}) [skip ci]`;

  const lines: string[] = [
    `Automated weekly Yu-Gi-Oh! card corpus sync for **${dateStamp}**, published to [ygocardcompiler.site](https://ygocardcompiler.site).`,
    "",
    "### Corpus Summary",
    "",
    "| Metric | Value | Change |",
    "| --- | ---: | ---: |",
    `| Total Cards | ${formatNumber(summary.card_count)} | ${formatSignedDelta(cardDelta)} |`,
    `| Archetypes & Series | ${formatNumber(summary.archetype_count)} | ${formatSignedDelta(archDelta)} |`,
    `| Newly Added Cards | ${formatNumber(summary.added_count)} | — |`,
    `| Updated / Errata Cards | ${formatNumber(summary.updated_count)} | — |`,
    `| Pre-Release ID Migrations | ${formatNumber(summary.migrated_count)} | — |`,
    `| Popularity & Meta Ranks | ${formatNumber(summary.popularity_ranks_count)} | — |`,
    `| Compiled \`cards-index.bin\` Size | ${formatBytesMiB(summary.index_bytes)} | — |`,
  ];

  const MAX_ADDED_LISTED = 50;
  if (summary.added_cards.length > 0) {
    lines.push("", `### Newly Added Cards (${summary.added_cards.length})`, "");
    for (const card of summary.added_cards.slice(0, MAX_ADDED_LISTED)) {
      lines.push(`- **${card.name}** (\`${card.id}\`)`);
    }
    if (summary.added_cards.length > MAX_ADDED_LISTED) {
      lines.push(
        `- *...and ${summary.added_cards.length - MAX_ADDED_LISTED} more newly added cards (see \`sync-summary.json\` for the complete list).*`,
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
        `- *...and ${summary.updated_cards.length - MAX_UPDATED_LISTED} more updated cards (see \`sync-summary.json\` for the complete list).*`,
      );
    }
  }

  if (summary.migrated_prerelease.length > 0) {
    lines.push(
      "",
      `### Pre-Release Passcode Migrations (${summary.migrated_prerelease.length})`,
      "",
    );
    for (const mig of summary.migrated_prerelease.slice(0, MAX_UPDATED_LISTED)) {
      lines.push(`- **${mig.name}**: \`${mig.old_id}\` -> \`${mig.new_id}\``);
    }
  }

  if (!summary.has_card_changes) {
    lines.push(
      "",
      "*No new or modified card texts in BabelCDB since the previous manifest; popularity rankings, Master Duel metadata, and release artifacts were refreshed.*",
    );
  }

  lines.push(
    "",
    "### Upstream Data Sources",
    "",
    "- `ProjectIgnis/BabelCDB` (`cards.cdb`)",
    "- `ProjectIgnis/Distribution` & `ProjectIgnis/DeltaBagooska` (`strings.conf`)",
    "- Attached checksums verified in `SHA256SUMS.txt`.",
    "",
  );

  return {
    dateStamp,
    tag,
    title,
    commitMessage,
    notesMarkdown: lines.join("\n"),
  };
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

function runCmd(
  bin: string,
  args: string[],
  cwd: string,
  envOverrides?: Record<string, string | undefined>,
): string {
  return execFileSync(bin, args, {
    cwd,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
    env: envOverrides ? { ...process.env, ...envOverrides } : process.env,
  }).trim();
}

function gitHasRemote(repoDir: string, remote: string): boolean {
  try {
    runCmd("git", ["remote", "get-url", remote], repoDir);
    return true;
  } catch {
    return false;
  }
}

function applyTrackedCorpusFiles(
  repoDir: string,
  sourceManifestPath: string,
  readmeRelPath: string,
  summary: SyncRunSummary,
): boolean {
  const targetManifestPath = path.join(
    repoDir,
    "web",
    "public",
    "data",
    "manifest.json",
  );
  const targetReadmePath = path.resolve(repoDir, readmeRelPath);

  fs.mkdirSync(path.dirname(targetManifestPath), { recursive: true });
  const newManifestContent = fs.readFileSync(sourceManifestPath, "utf8");
  const prevManifestContent = fs.existsSync(targetManifestPath)
    ? fs.readFileSync(targetManifestPath, "utf8")
    : "";
  if (newManifestContent !== prevManifestContent) {
    fs.writeFileSync(targetManifestPath, newManifestContent, "utf8");
  }

  if (fs.existsSync(targetReadmePath)) {
    const prevReadme = fs.readFileSync(targetReadmePath, "utf8");
    const nextReadme = updateReadmeCounts(
      prevReadme,
      summary.card_count,
      summary.archetype_count,
    );
    if (nextReadme !== prevReadme) {
      fs.writeFileSync(targetReadmePath, nextReadme, "utf8");
    }
  }

  const trackedPaths = ["web/public/data/manifest.json"];
  if (fs.existsSync(targetReadmePath)) {
    trackedPaths.push(path.relative(repoDir, targetReadmePath));
  }

  const statusOut = runCmd(
    "git",
    ["status", "--porcelain", "--", ...trackedPaths],
    repoDir,
  );
  return statusOut.length > 0;
}

function syncRepoBranchAndCommit(
  options: WeeklyReleaseOptions,
  summary: SyncRunSummary,
  plan: WeeklyReleasePlan,
): { repoFilesUpdated: boolean; committedSha: string | null; pushed: boolean } {
  const repoDir = options.repoDir;
  const branch = options.branch ?? "main";
  const remote = options.remote ?? "origin";
  const readmeRelPath = options.readmePath ?? "README.md";
  const hasRemote = gitHasRemote(repoDir, remote);

  const attemptSyncAndPush = (): {
    repoFilesUpdated: boolean;
    committedSha: string | null;
    pushed: boolean;
  } => {
    if (hasRemote && !options.dryRun) {
      runCmd("git", ["fetch", remote, branch], repoDir);
      runCmd("git", ["checkout", "-B", branch, `${remote}/${branch}`], repoDir);
    }

    const changed = applyTrackedCorpusFiles(
      repoDir,
      options.manifestPath,
      readmeRelPath,
      summary,
    );
    if (!changed) {
      return { repoFilesUpdated: false, committedSha: null, pushed: false };
    }

    if (options.dryRun) {
      return { repoFilesUpdated: true, committedSha: null, pushed: false };
    }

    const stagePaths = ["web/public/data/manifest.json"];
    const targetReadmePath = path.resolve(repoDir, readmeRelPath);
    if (fs.existsSync(targetReadmePath)) {
      stagePaths.push(path.relative(repoDir, targetReadmePath));
    }

    runCmd("git", ["add", "--", ...stagePaths], repoDir);
    runCmd(
      "git",
      [
        "-c",
        `user.name=${BOT_NAME}`,
        "-c",
        `user.email=${BOT_EMAIL}`,
        "commit",
        "-m",
        plan.commitMessage,
      ],
      repoDir,
    );

    const committedSha = runCmd("git", ["rev-parse", "HEAD"], repoDir);
    let pushed = false;
    if (hasRemote && !options.skipGitPush) {
      runCmd("git", ["push", remote, `HEAD:${branch}`], repoDir);
      pushed = true;
    }

    return { repoFilesUpdated: true, committedSha, pushed };
  };

  try {
    return attemptSyncAndPush();
  } catch (firstError) {
    // If another commit landed on origin/main during the build, re-fetch and retry once cleanly.
    if (hasRemote && !options.dryRun && !options.skipGitPush) {
      return attemptSyncAndPush();
    }
    throw firstError;
  }
}

function ghReleaseExists(ghBin: string, tag: string, cwd: string): boolean {
  try {
    runCmd(ghBin, ["release", "view", tag], cwd);
    return true;
  } catch {
    return false;
  }
}

export function runWeeklyRelease(
  options: WeeklyReleaseOptions,
): WeeklyReleaseResult {
  const repoDir = path.resolve(options.repoDir);
  const summaryJsonPath = path.resolve(options.summaryJsonPath);
  const manifestPath = path.resolve(options.manifestPath);
  const assetsDir = path.resolve(options.assetsDir);
  const dateStamp = options.dateStamp ?? formatUtcDateStamp();
  const ghBin = options.ghBin ?? "gh";

  const summary: SyncRunSummary = JSON.parse(
    fs.readFileSync(summaryJsonPath, "utf8"),
  );
  const plan = buildWeeklyReleasePlan(summary, dateStamp);

  const coreAssetPaths = RELEASE_ASSET_FILENAMES.map((filename) => {
    const fullPath = path.join(assetsDir, filename);
    if (!fs.existsSync(fullPath)) {
      throw new Error(`Missing required weekly release asset: ${fullPath}`);
    }
    return fullPath;
  });

  const checksumsPath = path.join(assetsDir, "SHA256SUMS.txt");
  fs.writeFileSync(checksumsPath, computeSha256Sums(coreAssetPaths), "utf8");
  const assetPaths = [...coreAssetPaths, checksumsPath];

  const gitRes = syncRepoBranchAndCommit(
    { ...options, repoDir, summaryJsonPath, manifestPath, assetsDir },
    summary,
    plan,
  );

  if (options.dryRun) {
    return {
      plan,
      ...gitRes,
      releaseAction: "skipped-dry-run",
      checksumsPath,
      assetPaths,
    };
  }

  if (options.skipGhRelease) {
    return {
      plan,
      ...gitRes,
      releaseAction: "skipped",
      checksumsPath,
      assetPaths,
    };
  }

  const targetSha =
    gitRes.committedSha ?? runCmd("git", ["rev-parse", "HEAD"], repoDir);
  const notesDir = fs.mkdtempSync(path.join(os.tmpdir(), "ygo-weekly-notes-"));
  const notesFile = path.join(notesDir, "release-notes.md");

  try {
    fs.writeFileSync(notesFile, plan.notesMarkdown, "utf8");

    if (ghReleaseExists(ghBin, plan.tag, repoDir)) {
      runCmd(
        ghBin,
        [
          "release",
          "edit",
          plan.tag,
          "--title",
          plan.title,
          "--notes-file",
          notesFile,
        ],
        repoDir,
      );
      runCmd(
        ghBin,
        ["release", "upload", plan.tag, ...assetPaths, "--clobber"],
        repoDir,
      );
      return {
        plan,
        ...gitRes,
        releaseAction: "updated",
        checksumsPath,
        assetPaths,
      };
    }

    runCmd(
      ghBin,
      [
        "release",
        "create",
        plan.tag,
        ...assetPaths,
        "--target",
        targetSha,
        "--title",
        plan.title,
        "--notes-file",
        notesFile,
      ],
      repoDir,
    );

    return {
      plan,
      ...gitRes,
      releaseAction: "created",
      checksumsPath,
      assetPaths,
    };
  } finally {
    fs.rmSync(notesDir, { recursive: true, force: true });
  }
}

export function parseCliArgs(argv: string[]): WeeklyReleaseOptions {
  let repoDir = ".";
  let summaryJsonPath = "";
  let manifestPath = "";
  let assetsDir = "";
  let readmePath = "README.md";
  let dateStamp: string | undefined;
  let branch = "main";
  let remote = "origin";
  let ghBin = "gh";
  let dryRun = false;
  let skipGitPush = false;
  let skipGhRelease = false;

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    const next = argv[i + 1];
    switch (arg) {
      case "--repo-dir":
        if (!next) throw new Error("--repo-dir requires a value");
        repoDir = next;
        i++;
        break;
      case "--summary-json":
        if (!next) throw new Error("--summary-json requires a value");
        summaryJsonPath = next;
        i++;
        break;
      case "--manifest":
        if (!next) throw new Error("--manifest requires a value");
        manifestPath = next;
        i++;
        break;
      case "--assets-dir":
        if (!next) throw new Error("--assets-dir requires a value");
        assetsDir = next;
        i++;
        break;
      case "--readme":
        if (!next) throw new Error("--readme requires a value");
        readmePath = next;
        i++;
        break;
      case "--date":
        if (!next) throw new Error("--date requires a value");
        dateStamp = next;
        i++;
        break;
      case "--branch":
        if (!next) throw new Error("--branch requires a value");
        branch = next;
        i++;
        break;
      case "--remote":
        if (!next) throw new Error("--remote requires a value");
        remote = next;
        i++;
        break;
      case "--gh-bin":
        if (!next) throw new Error("--gh-bin requires a value");
        ghBin = next;
        i++;
        break;
      case "--dry-run":
        dryRun = true;
        break;
      case "--skip-git-push":
        skipGitPush = true;
        break;
      case "--skip-gh-release":
        skipGhRelease = true;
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
  if (!manifestPath) {
    manifestPath = path.join(assetsDir, "manifest.json");
  }

  return {
    repoDir,
    summaryJsonPath,
    manifestPath,
    assetsDir,
    readmePath,
    dateStamp,
    branch,
    remote,
    ghBin,
    dryRun,
    skipGitPush,
    skipGhRelease,
  };
}

const isMainModule =
  process.argv[1] !== undefined &&
  path.resolve(process.argv[1]) ===
    path.resolve(fileURLToPath(import.meta.url));

if (isMainModule) {
  const opts = parseCliArgs(process.argv.slice(2));
  const result = runWeeklyRelease(opts);
  console.log(
    JSON.stringify(
      {
        tag: result.plan.tag,
        title: result.plan.title,
        repoFilesUpdated: result.repoFilesUpdated,
        committedSha: result.committedSha,
        pushed: result.pushed,
        releaseAction: result.releaseAction,
        assetCount: result.assetPaths.length,
      },
      null,
      2,
    ),
  );
}
