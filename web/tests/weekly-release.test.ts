import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import {
  buildWeeklyReleasePlan,
  computeSha256Sums,
  parseCliArgs,
  runWeeklyRelease,
  type SyncRunSummary,
  updateReadmeCounts,
} from "../scripts/weekly-release.ts";

const TEST_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(TEST_DIR, "..", "..");

function makeSampleSummary(
  overrides: Partial<SyncRunSummary> = {},
): SyncRunSummary {
  return {
    prev_card_count: 14139,
    card_count: 14145,
    prev_archetype_count: 730,
    archetype_count: 731,
    added_count: 6,
    updated_count: 1,
    migrated_count: 1,
    added_cards: [
      { id: 101309001, name: "Dark Magician of Weekly CI" },
      { id: 101309002, name: "Shining Sarcophagus Chronicle" },
    ],
    updated_cards: [{ id: 46986414, name: "Dark Magician" }],
    migrated_prerelease: [
      { old_id: 101204001, new_id: 97631303, name: "Magicians' Souls" },
    ],
    release_dates_count: 14145,
    popularity_ranks_count: 14145,
    index_bytes: 5_600_000,
    has_card_changes: true,
    ...overrides,
  };
}

function git(cwd: string, ...args: string[]): string {
  return execFileSync("git", args, {
    cwd,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
  }).trim();
}

interface MockGhLogEntry {
  args: string[];
  notesText?: string;
}

/**
 * Creates a self-contained mock `gh` CLI executable inside `binDir` backed by a JSON
 * state file so tests can exercise `gh release view/create/edit/upload` end-to-end
 * without hitting the network.
 */
function createMockGhExecutable(binDir: string): {
  ghPath: string;
  logPath: string;
  statePath: string;
} {
  const ghPath = path.join(binDir, "mock-gh");
  const logPath = path.join(binDir, "gh-calls.jsonl");
  const statePath = path.join(binDir, "gh-releases.json");

  fs.writeFileSync(statePath, JSON.stringify({ releases: {} }), "utf8");
  fs.writeFileSync(logPath, "", "utf8");

  const script = `#!/usr/bin/env bun
import fs from "node:fs";

const statePath = ${JSON.stringify(statePath)};
const logPath = ${JSON.stringify(logPath)};
const args = process.argv.slice(2);
const state = JSON.parse(fs.readFileSync(statePath, "utf8"));

let notesText;
const notesIdx = args.indexOf("--notes-file");
if (notesIdx !== -1 && args[notesIdx + 1]) {
  notesText = fs.readFileSync(args[notesIdx + 1], "utf8");
}

fs.appendFileSync(logPath, JSON.stringify({ args, notesText }) + "\\n", "utf8");

if (args[0] !== "release") {
  process.stderr.write("Unsupported command: " + args.join(" ") + "\\n");
  process.exit(1);
}

const sub = args[1];
const tag = args[2];

if (sub === "view") {
  if (state.releases[tag]) {
    process.stdout.write(JSON.stringify(state.releases[tag]) + "\\n");
    process.exit(0);
  }
  process.stderr.write("release not found\\n");
  process.exit(1);
}

if (sub === "create") {
  if (state.releases[tag]) {
    process.stderr.write("release already exists\\n");
    process.exit(1);
  }
  state.releases[tag] = { tag, created: true, args, notesText };
  fs.writeFileSync(statePath, JSON.stringify(state, null, 2), "utf8");
  process.exit(0);
}

if (sub === "edit") {
  if (!state.releases[tag]) {
    process.stderr.write("release not found\\n");
    process.exit(1);
  }
  state.releases[tag] = { ...state.releases[tag], edited: true, notesText };
  fs.writeFileSync(statePath, JSON.stringify(state, null, 2), "utf8");
  process.exit(0);
}

if (sub === "upload") {
  if (!state.releases[tag]) {
    process.stderr.write("release not found\\n");
    process.exit(1);
  }
  state.releases[tag] = { ...state.releases[tag], uploaded: true, uploadArgs: args };
  fs.writeFileSync(statePath, JSON.stringify(state, null, 2), "utf8");
  process.exit(0);
}

process.exit(1);
`;

  fs.writeFileSync(ghPath, script, { mode: 0o755 });
  return { ghPath, logPath, statePath };
}

function readMockGhLog(logPath: string): MockGhLogEntry[] {
  const raw = fs.readFileSync(logPath, "utf8").trim();
  if (!raw) return [];
  return raw.split("\n").map((line) => JSON.parse(line) as MockGhLogEntry);
}

describe("weekly-release unit logic", () => {
  it("updates all four README card and archetype count markers idempotently", () => {
    const readme = fs.readFileSync(path.join(REPO_ROOT, "README.md"), "utf8");
    const updated = updateReadmeCounts(readme, 14_250, 742);

    assert.match(
      updated,
      /\[!\[Cards: 14,250 · 742 archetypes\]\(https:\/\/badgen\.net\/static\/Cards\/14,250%20%C2%B7%20742%20archetypes\/10b981\)\]/,
    );
    assert.match(updated, /across \*\*14,250 cards\*\*/);
    assert.match(updated, /Browse all \*\*742 archetypes and card series\*\*/);
    assert.match(updated, /Archetype Explorer \(742 Archetypes\)/);

    // Running a second time with the same counts must be a byte-for-byte no-op
    assert.equal(updateReadmeCounts(updated, 14_250, 742), updated);
  });

  it("formats deterministic tag, title, commit message with [skip ci], and release notes", () => {
    const plan = buildWeeklyReleasePlan(makeSampleSummary(), "2026-12-07");
    assert.equal(plan.tag, "cards-2026-12-07");
    assert.equal(
      plan.title,
      "Weekly Card Corpus Update (2026-12-07) — 14,145 Cards",
    );
    assert.match(plan.commitMessage, /\[skip ci\]$/);
    assert.match(plan.notesMarkdown, /\| Total Cards \| 14,145 \| \+6 \|/);
    assert.match(plan.notesMarkdown, /\| Archetypes & Series \| 731 \| \+1 \|/);
    assert.match(
      plan.notesMarkdown,
      /\*\*Dark Magician of Weekly CI\*\* \(`101309001`\)/,
    );
    assert.match(plan.notesMarkdown, /\*\*Dark Magician\*\* \(`46986414`\)/);
    assert.match(
      plan.notesMarkdown,
      /\*\*Magicians' Souls\*\*: `101204001` -> `97631303`/,
    );
  });

  it("truncates release notes cleanly when >50 new cards are added in a single set", () => {
    const manyAdded = Array.from({ length: 65 }, (_, idx) => ({
      id: 101310000 + idx,
      name: `Synthetic Set Card ${idx + 1}`,
    }));
    const plan = buildWeeklyReleasePlan(
      makeSampleSummary({
        added_count: 65,
        added_cards: manyAdded,
        updated_count: 0,
        updated_cards: [],
        migrated_count: 0,
        migrated_prerelease: [],
      }),
      "2026-12-14",
    );
    assert.match(plan.notesMarkdown, /Newly Added Cards \(65\)/);
    assert.match(plan.notesMarkdown, /and 15 more newly added cards/);
  });

  it("handles zero-change weekly syncs gracefully", () => {
    const plan = buildWeeklyReleasePlan(
      makeSampleSummary({
        prev_card_count: 14139,
        card_count: 14139,
        prev_archetype_count: 730,
        archetype_count: 730,
        added_count: 0,
        updated_count: 0,
        migrated_count: 0,
        added_cards: [],
        updated_cards: [],
        migrated_prerelease: [],
        has_card_changes: false,
      }),
      "2026-12-21",
    );
    assert.equal(
      plan.title,
      "Weekly Card Corpus Sync (2026-12-21) — 14,139 Cards",
    );
    assert.match(
      plan.notesMarkdown,
      /No new or modified card texts in BabelCDB/,
    );
  });

  it("parses CLI arguments and validates required flags", () => {
    const parsed = parseCliArgs([
      "--assets-dir",
      "release-assets",
      "--date",
      "2026-12-07",
      "--dry-run",
    ]);
    assert.equal(parsed.assetsDir, "release-assets");
    assert.equal(
      parsed.summaryJsonPath,
      path.join("release-assets", "sync-summary.json"),
    );
    assert.equal(
      parsed.manifestPath,
      path.join("release-assets", "manifest.json"),
    );
    assert.equal(parsed.dateStamp, "2026-12-07");
    assert.equal(parsed.dryRun, true);
    assert.throws(() => parseCliArgs([]), /--assets-dir is required/);
  });
});

describe("weekly-release end-to-end git + mocked gh trigger scenarios", () => {
  function setupTempGitFixture() {
    const tmpRoot = fs.mkdtempSync(
      path.join(os.tmpdir(), "ygo-weekly-release-test-"),
    );
    const bareRemote = path.join(tmpRoot, "origin.git");
    const workRepo = path.join(tmpRoot, "repo");
    const assetsDir = path.join(tmpRoot, "release-assets");
    const binDir = path.join(tmpRoot, "bin");

    fs.mkdirSync(bareRemote, { recursive: true });
    fs.mkdirSync(workRepo, { recursive: true });
    fs.mkdirSync(assetsDir, { recursive: true });
    fs.mkdirSync(binDir, { recursive: true });

    git(bareRemote, "init", "--bare", "-b", "main");
    git(workRepo, "init", "-b", "main");
    git(workRepo, "config", "user.name", "Test User");
    git(workRepo, "config", "user.email", "test@example.com");
    git(workRepo, "remote", "add", "origin", bareRemote);

    fs.mkdirSync(path.join(workRepo, "web", "public", "data"), {
      recursive: true,
    });
    fs.writeFileSync(
      path.join(workRepo, "web", "public", "data", "manifest.json"),
      JSON.stringify(
        {
          version: 7,
          card_count: 14139,
          archetype_count: 730,
          chunk_count: 0,
          content_hashes: {},
          art_pointers: {},
          prerelease_name_art: {},
          release_dates: {},
        },
        null,
        2,
      ),
      "utf8",
    );
    fs.writeFileSync(
      path.join(workRepo, "README.md"),
      fs.readFileSync(path.join(REPO_ROOT, "README.md"), "utf8"),
      "utf8",
    );

    git(workRepo, "add", ".");
    git(workRepo, "commit", "-m", "initial commit");
    git(workRepo, "push", "-u", "origin", "main");

    const mockGh = createMockGhExecutable(binDir);
    return { tmpRoot, bareRemote, workRepo, assetsDir, mockGh };
  }

  function writeMockReleaseAssets(assetsDir: string, summary: SyncRunSummary) {
    fs.writeFileSync(
      path.join(assetsDir, "cards-index.bin"),
      Buffer.from("YGO_MOCK_INDEX_BIN_PAYLOAD"),
    );
    fs.writeFileSync(
      path.join(assetsDir, "popularity.bin"),
      Buffer.from("YPOP_MOCK_PAYLOAD"),
    );
    fs.writeFileSync(
      path.join(assetsDir, "manifest.json"),
      JSON.stringify(
        {
          version: 7,
          card_count: summary.card_count,
          archetype_count: summary.archetype_count,
          chunk_count: 0,
          content_hashes: { "101309001": 123456789 },
          art_pointers: {},
          prerelease_name_art: {},
          release_dates: {},
        },
        null,
        2,
      ),
      "utf8",
    );
    fs.writeFileSync(
      path.join(assetsDir, "sync-summary.json"),
      JSON.stringify(summary, null, 2),
      "utf8",
    );
  }

  it("commits manifest + README updates, pushes to origin/main, creates weekly GitHub Release, and is idempotent on same-day rerun", () => {
    const { tmpRoot, bareRemote, workRepo, assetsDir, mockGh } =
      setupTempGitFixture();
    try {
      const summary = makeSampleSummary();
      writeMockReleaseAssets(assetsDir, summary);

      // 1. First Monday trigger: new cards released -> updates repo, pushes commit, creates GitHub Release
      const firstRun = runWeeklyRelease({
        repoDir: workRepo,
        assetsDir,
        summaryJsonPath: path.join(assetsDir, "sync-summary.json"),
        manifestPath: path.join(assetsDir, "manifest.json"),
        dateStamp: "2026-12-07",
        ghBin: mockGh.ghPath,
      });

      assert.equal(firstRun.repoFilesUpdated, true);
      assert.equal(firstRun.pushed, true);
      assert.ok(firstRun.committedSha);
      assert.equal(firstRun.releaseAction, "created");
      assert.equal(firstRun.assetPaths.length, 5);

      // Verify SHA256SUMS.txt matches exact SHA-256 of the 4 core artifacts
      const expectedSums = computeSha256Sums(firstRun.assetPaths.slice(0, 4));
      assert.equal(
        fs.readFileSync(firstRun.checksumsPath, "utf8"),
        expectedSums,
      );

      // Verify bare remote origin/main received the bot commit with [skip ci]
      const remoteHead = git(bareRemote, "rev-parse", "refs/heads/main");
      assert.equal(remoteHead, firstRun.committedSha);
      const commitSubject = git(bareRemote, "log", "-1", "--pretty=%s", "main");
      assert.match(commitSubject, /^chore\(cards\): weekly card corpus sync/);
      assert.match(commitSubject, /\[skip ci\]$/);

      // Verify README and manifest in repo were updated
      const updatedReadme = fs.readFileSync(
        path.join(workRepo, "README.md"),
        "utf8",
      );
      assert.match(updatedReadme, /14,145 cards/);
      assert.match(updatedReadme, /731 archetypes/);

      // Verify mock `gh release create` received tag, target SHA, title, notes, and all 5 assets
      const firstCalls = readMockGhLog(mockGh.logPath);
      assert.equal(firstCalls[0].args[1], "view");
      assert.equal(firstCalls[1].args[1], "create");
      assert.equal(firstCalls[1].args[2], "cards-2026-12-07");
      assert.ok(firstCalls[1].args.includes(firstRun.committedSha));
      assert.match(
        firstCalls[1].notesText ?? "",
        /Dark Magician of Weekly CI/,
      );

      // 2. Same-day idempotent rerun (e.g. manual workflow_dispatch re-trigger):
      //    no duplicate commit, updates existing release & clobbers assets cleanly.
      const commitCountBefore = Number(
        git(bareRemote, "rev-list", "--count", "main"),
      );
      const secondRun = runWeeklyRelease({
        repoDir: workRepo,
        assetsDir,
        summaryJsonPath: path.join(assetsDir, "sync-summary.json"),
        manifestPath: path.join(assetsDir, "manifest.json"),
        dateStamp: "2026-12-07",
        ghBin: mockGh.ghPath,
      });

      assert.equal(secondRun.repoFilesUpdated, false);
      assert.equal(secondRun.committedSha, null);
      assert.equal(secondRun.pushed, false);
      assert.equal(secondRun.releaseAction, "updated");

      const commitCountAfter = Number(
        git(bareRemote, "rev-list", "--count", "main"),
      );
      assert.equal(
        commitCountAfter,
        commitCountBefore,
        "Idempotent rerun with unchanged manifest/README must not create empty commits",
      );

      const allCalls = readMockGhLog(mockGh.logPath);
      const rerunCalls = allCalls.slice(2);
      assert.equal(rerunCalls[0].args[1], "view");
      assert.equal(rerunCalls[1].args[1], "edit");
      assert.equal(rerunCalls[2].args[1], "upload");
      assert.ok(rerunCalls[2].args.includes("--clobber"));
    } finally {
      fs.rmSync(tmpRoot, { recursive: true, force: true });
    }
  });

  it("handles concurrent human push to origin/main cleanly without merge conflicts", () => {
    const { tmpRoot, bareRemote, workRepo, assetsDir, mockGh } =
      setupTempGitFixture();
    try {
      // Simulate another developer pushing a commit to origin/main while CI was building
      const otherClone = path.join(tmpRoot, "other-dev");
      git(tmpRoot, "clone", bareRemote, otherClone);
      git(otherClone, "config", "user.name", "Human Dev");
      git(otherClone, "config", "user.email", "dev@example.com");
      fs.writeFileSync(
        path.join(otherClone, "CONCURRENT_CHANGE.txt"),
        "pushed during build\n",
        "utf8",
      );
      git(otherClone, "add", "CONCURRENT_CHANGE.txt");
      git(otherClone, "commit", "-m", "feat: concurrent developer commit");
      git(otherClone, "push", "origin", "main");

      // Now run the weekly release from the stale `workRepo` checkout
      const summary = makeSampleSummary({ card_count: 14150, added_count: 11 });
      writeMockReleaseAssets(assetsDir, summary);

      const res = runWeeklyRelease({
        repoDir: workRepo,
        assetsDir,
        summaryJsonPath: path.join(assetsDir, "sync-summary.json"),
        manifestPath: path.join(assetsDir, "manifest.json"),
        dateStamp: "2026-12-14",
        ghBin: mockGh.ghPath,
      });

      assert.equal(res.repoFilesUpdated, true);
      assert.equal(res.pushed, true);
      assert.equal(res.releaseAction, "created");

      // Both the concurrent developer commit and the weekly bot commit must exist on origin/main
      const logSubjects = git(bareRemote, "log", "--pretty=%s", "main");
      assert.match(logSubjects, /feat: concurrent developer commit/);
      assert.match(logSubjects, /chore\(cards\): weekly card corpus sync/);
      assert.ok(
        fs.existsSync(path.join(workRepo, "CONCURRENT_CHANGE.txt")),
        "Concurrent developer file must be preserved on main",
      );
    } finally {
      fs.rmSync(tmpRoot, { recursive: true, force: true });
    }
  });
});

describe("sync-cards.yml workflow automation contract", () => {
  it("configures weekly cron schedule, manual dispatch, contents: write, summary JSON, and zero-interaction weekly release", () => {
    const workflow = fs.readFileSync(
      path.join(REPO_ROOT, ".github", "workflows", "sync-cards.yml"),
      "utf8",
    );

    assert.match(workflow, /cron:\s*"0 6 \* \* 1"/);
    assert.match(workflow, /workflow_dispatch:/);
    assert.match(workflow, /contents:\s*write/);
    assert.match(workflow, /--summary-json\s+target\/sync-summary\.json/);
    assert.match(workflow, /bun\s+web\/scripts\/weekly-release\.ts/);
    assert.match(
      workflow,
      /\(github\.event_name == 'schedule' \|\| github\.event_name == 'workflow_dispatch'\) && github\.ref == 'refs\/heads\/main'/,
    );
    assert.match(
      workflow,
      /not test\(tier1_cdb_engine_oracle_and_psct_cohort_invariants\)/,
    );
  });
});
