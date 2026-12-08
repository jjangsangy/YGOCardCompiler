import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import {
  computeSha256Sums,
  formatWeeklySyncMarkdown,
  generateWeeklySyncSummary,
  parseCliArgs,
  type SyncRunSummary,
} from "../scripts/weekly-sync-summary.ts";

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

describe("weekly-sync-summary formatting & artifact checksums", () => {
  it("formats incremental weekly card changes cleanly for GitHub Actions step summary", () => {
    const md = formatWeeklySyncMarkdown(makeSampleSummary(), "2026-12-07");
    assert.match(md, /Weekly Card Corpus Deployment \(2026-12-07\)/);
    assert.match(md, /\| Total Cards \| 14,145 \| \+6 \|/);
    assert.match(md, /\| Archetypes & Series \| 731 \| \+1 \|/);
    assert.match(md, /\*\*Dark Magician of Weekly CI\*\* \(`101309001`\)/);
    assert.match(md, /\*\*Dark Magician\*\* \(`46986414`\)/);
    assert.match(md, /\*\*Magicians' Souls\*\*: `101204001` -> `97631303`/);
  });

  it("handles cold-cache fresh manifest rebuilds without listing all 14k cards as newly added", () => {
    const md = formatWeeklySyncMarkdown(
      makeSampleSummary({
        prev_card_count: 0,
        prev_archetype_count: 0,
        card_count: 14139,
        archetype_count: 730,
        added_count: 14139,
        updated_count: 0,
        migrated_count: 0,
      }),
      "2026-12-07",
    );
    assert.match(md, /\| Total Cards \| 14,139 \| fresh rebuild \|/);
    assert.match(md, /Built from a fresh manifest/);
    assert.doesNotMatch(md, /Newly Added Cards \(14139\)/);
  });

  it("truncates added card lists cleanly when >50 new cards release at once", () => {
    const manyAdded = Array.from({ length: 65 }, (_, idx) => ({
      id: 101310000 + idx,
      name: `Synthetic Set Card ${idx + 1}`,
    }));
    const md = formatWeeklySyncMarkdown(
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
    assert.match(md, /Newly Added Cards \(65\)/);
    assert.match(md, /and 15 more newly added cards/);
  });

  it("handles zero-change weekly refreshes cleanly", () => {
    const md = formatWeeklySyncMarkdown(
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
    assert.match(md, /No new or modified card texts in BabelCDB/);
  });

  it("generates SHA256SUMS.txt and appends Markdown to step summary without touching git", () => {
    const tmpRoot = fs.mkdtempSync(
      path.join(os.tmpdir(), "ygo-weekly-summary-test-"),
    );
    try {
      const assetsDir = path.join(tmpRoot, "assets");
      const stepSummaryPath = path.join(tmpRoot, "step-summary.md");
      fs.mkdirSync(assetsDir, { recursive: true });

      const summary = makeSampleSummary();
      fs.writeFileSync(
        path.join(assetsDir, "cards-index.bin"),
        Buffer.from("YGO_INDEX_BYTES"),
      );
      fs.writeFileSync(
        path.join(assetsDir, "popularity.bin"),
        Buffer.from("YPOP_BYTES"),
      );
      fs.writeFileSync(
        path.join(assetsDir, "manifest.json"),
        JSON.stringify({ version: 7, card_count: summary.card_count }),
      );
      fs.writeFileSync(
        path.join(assetsDir, "sync-summary.json"),
        JSON.stringify(summary),
      );

      const res = generateWeeklySyncSummary({
        assetsDir,
        summaryJsonPath: path.join(assetsDir, "sync-summary.json"),
        stepSummaryPath,
        dateStamp: "2026-12-07",
      });

      assert.equal(res.assetPaths.length, 5);
      const expectedSums = computeSha256Sums(res.assetPaths.slice(0, 4));
      assert.equal(fs.readFileSync(res.checksumsPath, "utf8"), expectedSums);
      assert.equal(fs.readFileSync(stepSummaryPath, "utf8"), res.markdown);
    } finally {
      fs.rmSync(tmpRoot, { recursive: true, force: true });
    }
  });

  it("parses CLI arguments and validates --assets-dir", () => {
    const parsed = parseCliArgs([
      "--assets-dir",
      "target/weekly-card-data",
      "--date",
      "2026-12-07",
      "--step-summary",
      "/tmp/summary.md",
    ]);
    assert.equal(parsed.assetsDir, "target/weekly-card-data");
    assert.equal(
      parsed.summaryJsonPath,
      path.join("target/weekly-card-data", "sync-summary.json"),
    );
    assert.equal(parsed.stepSummaryPath, "/tmp/summary.md");
    assert.equal(parsed.dateStamp, "2026-12-07");
    assert.throws(() => parseCliArgs([]), /--assets-dir is required/);
  });
});

describe("zero-commit weekly deployment workflow contract", () => {
  it("deploys weekly via GitHub Pages with read-only repo permissions, zero git commits/tags, and gitignored manifest.json", () => {
    const workflow = fs.readFileSync(
      path.join(REPO_ROOT, ".github", "workflows", "sync-cards.yml"),
      "utf8",
    );
    const gitignore = fs.readFileSync(
      path.join(REPO_ROOT, ".gitignore"),
      "utf8",
    );

    assert.match(gitignore, /^\/web\/public\/data\/manifest\.json$/m);
    assert.match(workflow, /cron:\s*"0 6 \* \* 1"/);
    assert.match(workflow, /workflow_dispatch:/);
    assert.match(workflow, /contents:\s*read/);
    assert.match(workflow, /actions\/deploy-pages@v5/);
    assert.match(workflow, /--summary-json\s+target\/sync-summary\.json/);
    assert.match(workflow, /bun\s+web\/scripts\/weekly-sync-summary\.ts/);
    assert.match(
      workflow,
      /not test\(tier1_cdb_engine_oracle_and_psct_cohort_invariants\)/,
    );

    // Strictly guarantee zero repository write permissions, git pushes, git tags, or GitHub Release mutations
    assert.doesNotMatch(workflow, /contents:\s*write/);
    assert.doesNotMatch(workflow, /\bgit\s+(commit|push|tag)\b/);
    assert.doesNotMatch(workflow, /\bgh\s+release\s+create\b/);
  });
});
