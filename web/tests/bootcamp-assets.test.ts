import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

const WEB_DIR = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
);
const BOOTCAMP_SVG_DIR = path.join(WEB_DIR, "public", "bootcamp");

const EXPECTED_BOOTCAMP_SVGS = [
  "spell-trap-timing.svg",
  "psct-formula.svg",
  "cost-vs-effect.svg",
  "cost-send-vs-effect-send.svg",
  "targeting-vs-nontargeting.svg",
  "chain-litmus-test.svg",
  "monster-effect-types.svg",
  "spell-speed-chain.svg",
  "fast-effect-timing.svg",
  "chain-blocking.svg",
  "resolving-without-effect.svg",
  "conjunction-causation.svg",
  "missing-the-timing.svg",
  "duel-setup-overview.svg",
  "turn-phases.svg",
  "playmat-basics.svg",
  "battle-combat-replay.svg",
  "main-deck-summoning.svg",
  "summoning-primer.svg",
  "extra-deck-proper-summon.svg",
  "fusion-flow.svg",
  "synchro-math.svg",
  "xyz-overlay-rules.svg",
  "link-emz-colinking.svg",
  "pendulum-scales-zones.svg",
  "removal-hierarchy.svg",
  "boss-protections-matrix.svg",
  "floodgate-lingering-condition.svg",
  "hand-trap-chokepoints.svg",
  "opt-taxonomy.svg",
  "activation-vs-effect.svg",
  "summon-negation-windows.svg",
  "trigger-location-leaves-field.svg",
] as const;

const DELETED_BOOTCAMP_SVGS = [
  "card-anatomy.svg",
  "board-zones-map.svg",
  "chain-lifo.svg",
  "conjunction-matrix.svg",
  "modern-zones-link-pendulum.svg",
] as const;

describe("Bootcamp static SVG asset safety, accessibility & legibility invariants", () => {
  it("ships the exact 33 single-concept SVGs and removes obsolete diagrams", () => {
    assert.ok(
      fs.existsSync(BOOTCAMP_SVG_DIR),
      `Expected directory ${BOOTCAMP_SVG_DIR} to exist`,
    );
    for (const removed of DELETED_BOOTCAMP_SVGS) {
      assert.ok(
        !fs.existsSync(path.join(BOOTCAMP_SVG_DIR, removed)),
        `Obsolete SVG ${removed} must be deleted`,
      );
    }
    const actualFiles = fs
      .readdirSync(BOOTCAMP_SVG_DIR)
      .filter((f) => f.endsWith(".svg"))
      .sort();
    const expectedSorted = [...EXPECTED_BOOTCAMP_SVGS].sort();
    assert.deepEqual(actualFiles, expectedSorted);
  });

  for (const filename of EXPECTED_BOOTCAMP_SVGS) {
    it(`${filename} is well-formed, uniform 760px wide, accessible, script/animation-free, plain-English, and legible`, () => {
      const fullPath = path.join(BOOTCAMP_SVG_DIR, filename);
      const raw = fs.readFileSync(fullPath, "utf8");

      // 1. Non-empty & well-formed root <svg> ... </svg>
      assert.ok(
        raw.length > 500,
        `${filename} should be a real vector diagram`,
      );
      assert.match(
        raw,
        /^<svg\b[^>]*>/,
        `${filename} must start with root <svg> tag`,
      );
      assert.match(
        raw.trimEnd(),
        /<\/svg>$/,
        `${filename} must end with closing </svg> tag`,
      );

      // 2. Proper SVG namespace, uniform numeric viewBox="0 0 760 H", role="img", aria-labelledby, <title>, <desc>
      const rootTag = raw.match(/^<svg\b[^>]*>/)?.[0] ?? "";
      assert.ok(
        rootTag.includes('xmlns="http://www.w3.org/2000/svg"'),
        `${filename} must declare xmlns="http://www.w3.org/2000/svg"`,
      );
      const vbMatch = rootTag.match(/viewBox="0 0 (\d+) (\d+)"/);
      assert.ok(
        vbMatch,
        `${filename} must declare valid numeric viewBox="0 0 W H"`,
      );
      const vbWidth = Number(vbMatch[1]);
      const vbHeight = Number(vbMatch[2]);
      assert.equal(
        vbWidth,
        760,
        `${filename} viewBox width (${vbWidth}) must be uniform 760 for consistent typography scale`,
      );
      assert.ok(
        vbHeight >= 180 && vbHeight <= 400,
        `${filename} viewBox height (${vbHeight}) should stay within 180..400`,
      );
      assert.ok(
        rootTag.includes('role="img"') && rootTag.includes("aria-labelledby="),
        `${filename} must declare role="img" and aria-labelledby`,
      );
      assert.match(
        raw,
        /<title\b[^>]*>[^<]+<\/title>/,
        `${filename} must include a non-empty <title> for accessibility`,
      );
      assert.match(
        raw,
        /<desc\b[^>]*>[^<]+<\/desc>/,
        `${filename} must include a non-empty <desc> for accessibility`,
      );

      // 3. STRICT SAFETY & ZERO-ANIMATION RULES: zero scripts, inline event handlers, SMIL, <style>, or CSS animations
      assert.doesNotMatch(
        raw,
        /<script\b/i,
        `${filename} must contain ZERO <script> tags`,
      );
      assert.doesNotMatch(
        raw,
        /<style\b/i,
        `${filename} must contain ZERO <style> tags`,
      );
      assert.doesNotMatch(
        raw,
        /\bon[a-z]+\s*=/i,
        `${filename} must contain ZERO inline event handlers (on*=)`,
      );
      assert.doesNotMatch(
        raw,
        /<(?:animate|animateMotion|animateTransform|set)\b/i,
        `${filename} must contain ZERO SMIL animation tags`,
      );
      assert.doesNotMatch(
        raw,
        /@keyframes|animation\s*:|animation-iteration-count\s*:|repeatCount\s*=\s*["']indefinite["']/i,
        `${filename} must contain ZERO CSS @keyframes or infinite animations`,
      );

      // 4. Plain English: ZERO "PSCT" in visible text/titles/descriptions
      assert.doesNotMatch(
        raw,
        /\bpsct\b/i,
        `${filename} must contain ZERO "PSCT" jargon`,
      );

      // 5. Legibility: all explicit numeric font-size attributes must be >= 11
      const fontSizes = Array.from(
        raw.matchAll(/font-size="([0-9]+(?:\.[0-9]+)?)"/g),
      ).map((m) => Number(m[1]));
      assert.ok(
        fontSizes.length > 0,
        `${filename} must declare explicit font-size attributes`,
      );
      const tooSmall = fontSizes.filter((sz) => sz < 11);
      assert.deepEqual(
        tooSmall,
        [],
        `${filename} has font-size values < 11 (unreadable on 360px mobile): ${tooSmall.join(", ")}`,
      );

      // 6. Single-concept pedagogical scope & factual accuracy guards
      if (filename === "spell-trap-timing.svg") {
        assert.match(
          raw,
          /Cannot activate the same turn you Set it/i,
          "spell-trap-timing.svg must explicitly state the Quick-Play Spell same-turn Set lock",
        );
      }

      if (filename === "monster-effect-types.svg") {
        assert.doesNotMatch(
          raw,
          /\b(?:pendulum|link)\b/i,
          "monster-effect-types.svg must stay strictly within Module 01 Main Deck scope",
        );
        assert.doesNotMatch(
          raw,
          /flips FD/,
          "monster-effect-types.svg must write 'flips face-down' in Module 01 before FD is defined",
        );
      }

      if (filename === "main-deck-summoning.svg") {
        assert.doesNotMatch(
          raw,
          /no FU DEF|inherent drops/,
          "main-deck-summoning.svg must avoid undefined 'FU' and casual slang 'inherent drops'",
        );
      }

      if (filename === "floodgate-lingering-condition.svg") {
        assert.doesNotMatch(
          raw,
          /Veiler\/Imperm\b/,
          "floodgate-lingering-condition.svg must spell out Veiler / Impermanence",
        );
      }

      if (filename === "hand-trap-chokepoints.svg") {
        assert.doesNotMatch(
          raw,
          /\b(?:STARTER|extender|recruit|Bystials)\b/,
          "hand-trap-chokepoints.svg must use plain English labels instead of undefined competitive slang",
        );
        assert.match(
          raw,
          /Bystial Magnamhut/,
          "hand-trap-chokepoints.svg must name Bystial Magnamhut explicitly",
        );
      }

      if (filename === "trigger-location-leaves-field.svg") {
        assert.match(
          raw,
          /OWNER vs\. CONTROLLER/,
          "trigger-location-leaves-field.svg must include the Owner vs. Controller footer strip",
        );
        assert.doesNotMatch(
          raw,
          /APRIL 2020/i,
          "trigger-location-leaves-field.svg must omit repetitive 'April 2020' date callouts",
        );
      }

      if (filename === "cost-send-vs-effect-send.svg") {
        assert.doesNotMatch(
          raw,
          /Chain Link resolves/,
          "cost-send-vs-effect-send.svg must use plain 'effect resolves' before Chain Links are taught in Lesson 2.1",
        );
      }

      if (filename === "removal-hierarchy.svg") {
        assert.doesNotMatch(
          raw,
          /Tribute Removal \(Cost \/ Kaiju\)/,
          "removal-hierarchy.svg Rung 6 must classify Kaiju removal as Inherent / Kaiju, not activation Cost",
        );
        assert.match(
          raw,
          /Tribute Removal \(Inherent \/ Kaiju\)/,
          "removal-hierarchy.svg Rung 6 must label Kaiju removal as Tribute Removal (Inherent / Kaiju)",
        );
      }

      if (filename === "playmat-basics.svg") {
        assert.doesNotMatch(
          raw,
          /\b(?:pendulum|link|xyz)\b/i,
          "playmat-basics.svg must avoid Pendulum, Link, or Xyz clutter",
        );
        assert.match(
          raw,
          /MONSTER 5/,
          "playmat-basics.svg must show mirrored opponent zones using plain-English MONSTER labels",
        );
        assert.doesNotMatch(
          raw,
          /O\.MMZ/,
          "playmat-basics.svg must not use nonexistent O.MMZ rim tags",
        );
        assert.match(
          raw,
          /EXTRA ZONE L/,
          "playmat-basics.svg must include subtle dashed Extra Zone placeholders between the halves",
        );
      }

      if (filename === "chain-litmus-test.svg") {
        assert.match(
          raw,
          /Spell\/Trap Card itself ALWAYS starts a Chain/i,
          "chain-litmus-test.svg must state that activating a Spell/Trap Card itself always starts a Chain",
        );
        const bannerTextMatch = raw.match(
          /<text\s+x="([\d.]+)"[^>]*font-size="([\d.]+)"[^>]*>Activating a Spell\/Trap Card[^<]*<\/text>/,
        );
        assert.ok(
          bannerTextMatch,
          "chain-litmus-test.svg must include the Rule 0 Spell/Trap Card banner text",
        );
        assert.ok(
          Number(bannerTextMatch[1]) <= 156 &&
            Number(bannerTextMatch[2]) <= 11.5,
          `chain-litmus-test.svg Rule 0 banner text must start at x<=156 with font-size<=11.5 to stay inside x=740 (got x=${bannerTextMatch[1]}, font-size=${bannerTextMatch[2]})`,
        );
      }

      if (filename === "conjunction-causation.svg") {
        const pillRects = Array.from(
          raw.matchAll(
            /<rect\s+x="12"\s+y="10"\s+width="([\d.]+)"\s+height="22"/g,
          ),
        );
        assert.equal(
          pillRects.length,
          3,
          "conjunction-causation.svg must declare 3 aligned connector pill rects",
        );
        for (const match of pillRects) {
          assert.ok(
            Number(match[1]) >= 196,
            `conjunction-causation.svg connector pill width must be >= 196 to fit longest monospace label with >= 8px padding (got ${match[1]})`,
          );
        }
        const outcomeTexts = Array.from(
          raw.matchAll(/<text\s+x="([\d.]+)"\s+y="25"\s+fill="(?:#fda4af|#6ee7b7|#c7d2fe)"/g),
        );
        assert.equal(
          outcomeTexts.length,
          3,
          "conjunction-causation.svg must declare 3 aligned outcome labels",
        );
        for (const match of outcomeTexts) {
          assert.ok(
            Number(match[1]) >= 218,
            `conjunction-causation.svg outcome label x must be >= 218 to clear widened pills (got ${match[1]})`,
          );
        }
      }

      if (filename === "spell-speed-chain.svg") {
        assert.match(
          raw,
          /Starts CL1 \(or simultaneous Triggers\)/,
          "spell-speed-chain.svg SS1 subtitle must acknowledge simultaneous Triggers",
        );
        assert.doesNotMatch(
          raw,
          /Never chains/,
          "spell-speed-chain.svg must not claim SS1 'Never chains' (simultaneous Triggers legally chain)",
        );
        assert.doesNotMatch(
          raw,
          /\bImperm\b/,
          "spell-speed-chain.svg must not abbreviate Infinite Impermanence as Imperm",
        );
        assert.doesNotMatch(
          raw,
          /QUICK RESPONSE CHECKLIST/,
          "spell-speed-chain.svg must not duplicate the SPELL_SPEED_TIERS checklist panel (Ticket .67)",
        );
      }

      if (filename === "pendulum-scales-zones.svg") {
        assert.match(
          raw,
          /negated Pendulum Scale card activations from hand still go to the Graveyard/,
          "pendulum-scales-zones.svg <desc> must qualify negated Pendulum Scale card activations from hand",
        );
        assert.match(
          raw,
          /Summon or Scale Activation Negated/,
          "pendulum-scales-zones.svg warning box must specify 'Summon or Scale Activation Negated'",
        );
      }

      if (filename === "fast-effect-timing.svg") {
        assert.match(
          raw,
          /Other player gets 1st response/,
          "fast-effect-timing.svg Step 3 must note that activating passes first response priority to the other player",
        );
        assert.match(
          raw,
          /SS1 ACTIVATION → BYPASSES BOX 2/,
          "fast-effect-timing.svg must visually branch SS1 chain-starting activations around Box 2 directly to Box 3",
        );
      }

      if (filename === "targeting-vs-nontargeting.svg") {
        assert.doesNotMatch(
          raw,
          /\btag out\b/i,
          "targeting-vs-nontargeting.svg must use plain English instead of 'tag out'",
        );
        assert.match(
          raw,
          /Equip Spell/i,
          "targeting-vs-nontargeting.svg must include the official Equip Spell targeting exception",
        );
      }

      if (filename === "psct-formula.svg") {
        assert.match(
          raw,
          /\(Quick Effect\):/,
          "psct-formula.svg must preserve Effect Veiler's '(Quick Effect):' condition text",
        );
        assert.match(
          raw,
          /from your hand to the<\/text>\s*<text[^>]*>GY, then target 1/,
          "psct-formula.svg Stage 2 must quote Effect Veiler verbatim ('from your hand to the GY, then target 1')",
        );
        assert.match(
          raw,
          /that face-up/,
          "psct-formula.svg must preserve Effect Veiler's 'that face-up monster' resolution check",
        );
      }

      if (filename === "opt-taxonomy.svg") {
        assert.doesNotMatch(
          raw,
          /entire match/i,
          "opt-taxonomy.svg must say 'entire Duel' (not 'entire match')",
        );
        assert.match(
          raw,
          /entire Duel/i,
          "opt-taxonomy.svg must clarify Once per Duel applies to the current Duel",
        );
      }

      if (filename === "activation-vs-effect.svg") {
        assert.match(
          raw,
          /5 KEY RULING SPLITS/,
          "activation-vs-effect.svg header must match Lesson 5.6's 5 key ruling splits",
        );
        assert.doesNotMatch(
          raw,
          /4 TOURNAMENT RULING SPLITS/,
          "activation-vs-effect.svg header must not contradict Lesson 5.6's 5 ruling splits",
        );
        assert.match(
          raw,
          /Only activate 1\/turn/,
          "activation-vs-effect.svg Row 1 must use plain card wording",
        );
        assert.match(
          raw,
          /Only use 1\/turn/,
          "activation-vs-effect.svg Row 2 must use plain card wording",
        );
        assert.match(
          raw,
          /4\. Cont\. \/ Field \/ Equip Presence/,
          "activation-vs-effect.svg Row 4 must cover Continuous / Field / Equip field presence",
        );
        assert.match(
          raw,
          /Stays face-up on field/,
          "activation-vs-effect.svg Row 4 must state Continuous/Field/Equip cards stay face-up on field",
        );
        assert.match(
          raw,
          /5\. Spell Counter Placement/,
          "activation-vs-effect.svg Row 5 must cover Spell Counter placement",
        );
      }

      if (filename === "resolving-without-effect.svg") {
        assert.doesNotMatch(
          raw,
          /\bHOPT\b/,
          "resolving-without-effect.svg must use plain once-per-turn labels before Lesson 5.5",
        );
        assert.match(
          raw,
          /Fire Formation - Tenki/,
          "resolving-without-effect.svg must show Tenki in the 2-link Chain visual",
        );
        assert.match(
          raw,
          /Reinforcement of the Army/,
          "resolving-without-effect.svg must show ROTA in the 2-link Chain visual",
        );
        assert.match(
          raw,
          /PENDULUM/i,
          "resolving-without-effect.svg must include Pendulum Zone cards alongside Continuous/Field/Equip",
        );
      }

      if (filename === "xyz-overlay-rules.svg") {
        assert.doesNotMatch(
          raw,
          /were never on the field/i,
          "xyz-overlay-rules.svg must not claim overlaid monsters were never on the field",
        );
        assert.match(
          raw,
          /are not considered on the field/i,
          "xyz-overlay-rules.svg must state attached materials are not considered on the field",
        );
      }

      if (filename === "extra-deck-proper-summon.svg") {
        assert.doesNotMatch(
          raw,
          /SEMI-NOMI/i,
          "extra-deck-proper-summon.svg must use plain English instead of SEMI-NOMI",
        );
        assert.match(
          raw,
          /REVIVAL CHECK/,
          "extra-deck-proper-summon.svg must display REVIVAL CHECK header",
        );
      }

      if (filename === "summoning-primer.svg") {
        assert.doesNotMatch(
          raw,
          /\britual\b/i,
          "summoning-primer.svg must focus on Module 04 Extra Deck & Pendulum mechanics (not Main Deck Ritual)",
        );
        assert.match(
          raw,
          /Goes to any open MMZ or EMZ/,
          "summoning-primer.svg Fusion row must state 'Goes to any open MMZ or EMZ'",
        );
      }

      if (filename === "link-emz-colinking.svg") {
        assert.doesNotMatch(
          raw,
          /\bpendulum\b/i,
          "link-emz-colinking.svg must focus exclusively on Link Summoning / EMZ / Co-Linking with ZERO Pendulum clutter",
        );

        // Link Rating must strictly match the number of Link Arrows displayed on the Left Extra Zone.
        assert.match(
          raw,
          /LEFT EXTRA ZONE/,
          "link-emz-colinking.svg Left Extra Zone box must use plain-English LEFT EXTRA ZONE",
        );
        const emzLinkMatch = raw.match(/Link-(\d+)\s*·\s*Points\s+([^<]+)<\/text>/i);
        assert.ok(
          emzLinkMatch,
          "link-emz-colinking.svg Left Extra Zone box must declare `Link-N · Points <arrows>`",
        );
        const arrowCount = (emzLinkMatch[2].match(/[↙↓↘↖↑↗←→]/g) ?? []).length;
        assert.equal(
          Number(emzLinkMatch[1]),
          arrowCount,
          `Left Extra Zone Link Rating (Link-${emzLinkMatch[1]}) must strictly equal its arrow count (${arrowCount})`,
        );

        // Zero <line> arrow shafts may intersect or cross the CO-LINK ↔ badge rect.
        const badgeMatch = raw.match(
          /<rect\s+x="([\d.]+)"\s+y="([\d.]+)"\s+width="([\d.]+)"\s+height="([\d.]+)"[^>]*\/>\s*<text[^>]*>CO-LINK ↔<\/text>/,
        );
        assert.ok(
          badgeMatch,
          "link-emz-colinking.svg must include the CO-LINK ↔ badge rect immediately before its text label",
        );
        const bx1 = Number(badgeMatch[1]);
        const by1 = Number(badgeMatch[2]);
        const bx2 = bx1 + Number(badgeMatch[3]);
        const by2 = by1 + Number(badgeMatch[4]);

        const segmentIntersectsRect = (
          x1: number,
          y1: number,
          x2: number,
          y2: number,
        ): boolean => {
          // Liang-Barsky parametric segment-vs-AABB clipping.
          const dx = x2 - x1;
          const dy = y2 - y1;
          let t0 = 0;
          let t1 = 1;
          const checks: [number, number][] = [
            [-dx, x1 - bx1],
            [dx, bx2 - x1],
            [-dy, y1 - by1],
            [dy, by2 - y1],
          ];
          for (const [p, q] of checks) {
            if (p === 0) {
              if (q < 0) return false;
            } else {
              const r = q / p;
              if (p < 0) {
                if (r > t1) return false;
                if (r > t0) t0 = r;
              } else {
                if (r < t0) return false;
                if (r < t1) t1 = r;
              }
            }
          }
          return t0 <= t1;
        };

        for (const lineMatch of raw.matchAll(
          /<line\s+x1="([\d.]+)"\s+y1="([\d.]+)"\s+x2="([\d.]+)"\s+y2="([\d.]+)"/g,
        )) {
          const x1 = Number(lineMatch[1]);
          const y1 = Number(lineMatch[2]);
          const x2 = Number(lineMatch[3]);
          const y2 = Number(lineMatch[4]);
          assert.equal(
            segmentIntersectsRect(x1, y1, x2, y2),
            false,
            `Arrow line (${x1},${y1})->(${x2},${y2}) must NOT intersect CO-LINK ↔ badge [${bx1},${by1}]..[${bx2},${by2}]`,
          );
        }
      }

      if (filename === "pendulum-scales-zones.svg") {
        assert.match(
          raw,
          /Pendulum/i,
          "pendulum-scales-zones.svg must teach Pendulum Scales and Face-Up Extra Deck rules",
        );
        assert.match(
          raw,
          /FACE-UP EXTRA DECK/i,
          "pendulum-scales-zones.svg must highlight the Face-Up Extra Deck redirect",
        );
      }
    });
  }
});

describe("Bootcamp full-width 2400px viewport parity regression guard", () => {
  it("enforces max-width: min(2400px, 100%) on .bootcamp-page and forbids restrictive max-width on .bootcamp-overview-page", () => {
    const stylesCss = fs.readFileSync(path.join(WEB_DIR, "styles.css"), "utf8");

    const bootcampPageMatch = stylesCss.match(
      /\.bootcamp-page\s*\{([^}]*)\}/,
    );
    assert.ok(bootcampPageMatch, "Expected .bootcamp-page rule in web/styles.css");
    const bootcampPageBody = bootcampPageMatch[1];
    assert.match(
      bootcampPageBody,
      /max-width:\s*min\(\s*2400px\s*,\s*100%\s*\)/,
      ".bootcamp-page must use max-width: min(2400px, 100%) to match .topbar and .workspace-grid",
    );
    assert.match(
      bootcampPageBody,
      /padding:\s*1\.25rem\s+clamp\(\s*1\.25rem\s*,\s*2\.2vw\s*,\s*2\.5rem\s*\)/,
      ".bootcamp-page must preserve exact inline padding parity with .workspace-grid",
    );

    const overviewPageMatches = Array.from(
      stylesCss.matchAll(/\.bootcamp-overview-page\s*\{([^}]*)\}/g),
    );
    assert.ok(
      overviewPageMatches.length > 0,
      "Expected .bootcamp-overview-page rule in web/styles.css",
    );
    for (const match of overviewPageMatches) {
      assert.doesNotMatch(
        match[1],
        /max-width\s*:/i,
        ".bootcamp-overview-page must NEVER declare a restrictive max-width",
      );
    }
  });

  it("keeps .bootcamp-lesson-full-intro as a full-width editorial flow with a 2-column guardrail strip below (Ticket .65)", () => {
    const stylesCss = fs.readFileSync(path.join(WEB_DIR, "styles.css"), "utf8");
    const fullIntroRule = stylesCss.match(
      /^\.bootcamp-lesson-full-intro\s*\{([^}]*)\}/m,
    );
    assert.ok(fullIntroRule, "Expected .bootcamp-lesson-full-intro rule in web/styles.css");
    assert.match(
      fullIntroRule[1],
      /flex-direction:\s*column/,
      ".bootcamp-lesson-full-intro must stack full-width narrative above the 2-column guardrail strip",
    );
    assert.doesNotMatch(
      stylesCss,
      /\.bootcamp-lesson-full-side[\s\S]{0,120}display\s*:\s*contents/i,
      ".bootcamp-lesson-full-side must NOT use display: contents",
    );
    assert.match(
      stylesCss,
      /\.bootcamp-lesson-full-intro\s+\.bootcamp-lesson-narrative\s*\{[^}]*max-width:\s*none/i,
      ".bootcamp-lesson-full-intro .bootcamp-lesson-narrative must remove max-width cap",
    );
  });

  it("enforces 2x2 conjunction matrix container query, auto-fit callout strips, 2x2 speed grid, balanced >=1600px split, and 100% static layout (Ticket .65)", () => {
    const stylesCss = fs.readFileSync(path.join(WEB_DIR, "styles.css"), "utf8");

    // 1. Conjunction matrix owns its own inline-size container so Lesson 2.6 renders 2x2 inside its stage.
    const conjMatrixRule = stylesCss.match(/\.bootcamp-conj-matrix\s*\{([^}]*)\}/);
    assert.ok(conjMatrixRule, "Expected .bootcamp-conj-matrix rule in web/styles.css");
    assert.match(
      conjMatrixRule[1],
      /container-type:\s*inline-size/,
      ".bootcamp-conj-matrix must declare container-type: inline-size",
    );
    assert.match(
      conjMatrixRule[1],
      /container-name:\s*bootcamp-conj-matrix/,
      ".bootcamp-conj-matrix must declare container-name: bootcamp-conj-matrix",
    );
    assert.match(
      stylesCss,
      /@container\s+bootcamp-conj-matrix\s*\(\s*min-width:\s*540px\s*\)\s*\{\s*\.bootcamp-conj-matrix-grid\s*\{[^}]*grid-template-columns:\s*minmax\(112px,\s*0\.72fr\)\s+minmax\(0,\s*1fr\)\s+minmax\(0,\s*1fr\)/,
      "2x2 conjunction matrix grid must query @container bootcamp-conj-matrix (min-width: 540px)",
    );

    // 2. Callout strips inside stage/companion use auto-fit (never hardcoded 3-column tracks that strand 1-item strips).
    assert.doesNotMatch(
      stylesCss,
      /\.bootcamp-stage-(?:primary|companion)\s+\.bootcamp-callout-strip\s*\{[^}]*repeat\(\s*3\s*,/,
      ".bootcamp-callout-strip inside stage/companion must not hardcode repeat(3, ...)",
    );
    assert.match(
      stylesCss,
      /\.bootcamp-stage-primary\s+\.bootcamp-callout-strip\s*\{[^}]*repeat\(\s*auto-fit\s*,/,
      ".bootcamp-stage-primary .bootcamp-callout-strip must use repeat(auto-fit, ...)",
    );
    assert.match(
      stylesCss,
      /\.bootcamp-stage-companion\s+\.bootcamp-callout-strip\s*\{[^}]*repeat\(\s*auto-fit\s*,/,
      ".bootcamp-stage-companion .bootcamp-callout-strip must use repeat(auto-fit, ...)",
    );

    // 3. Spell Speed grid and Compare grid arrange in 2 columns inside @container bootcamp-stage (min-width: 500px).
    const stage500CqMatch = stylesCss.match(
      /@container\s+bootcamp-stage\s*\(\s*min-width:\s*500px\s*\)\s*\{([\s\S]*?)\n\}/,
    );
    assert.ok(
      stage500CqMatch,
      "Expected @container bootcamp-stage (min-width: 500px) block in web/styles.css",
    );
    assert.match(
      stage500CqMatch[1],
      /\.bootcamp-stage-primary\s+:is\([^)]*\.bootcamp-speed-grid[^)]*\)\s*\{[^}]*repeat\(\s*2\s*,\s*minmax\(\s*0\s*,\s*1fr\s*\)\s*\)/,
      ".bootcamp-speed-grid must render 2x2 inside @container bootcamp-stage (min-width: 500px)",
    );
    assert.match(
      stage500CqMatch[1],
      /\.bootcamp-stage-primary\s+:is\([^)]*\.bootcamp-compare-grid[^)]*\)\s*\{[^}]*repeat\(\s*2\s*,\s*minmax\(\s*0\s*,\s*1fr\s*\)\s*\)/,
      ".bootcamp-stage-primary .bootcamp-compare-grid must switch to 2 columns at min-width: 500px",
    );
    const speedCardRule = stylesCss.match(/\.bootcamp-speed-card\s*\{([^}]*)\}/);
    assert.ok(speedCardRule, "Expected .bootcamp-speed-card rule in web/styles.css");
    assert.match(
      speedCardRule[1],
      /min-width:\s*0/,
      ".bootcamp-speed-card must declare min-width: 0 to prevent 2x2 grid track overflow",
    );

    // 4. Ticket .65 static layout & balanced >=1600px 2-column split (ZERO position: sticky inside Bootcamp).
    assert.doesNotMatch(
      stylesCss,
      /\.bootcamp-[^{]*\{[^}]*position:\s*sticky/i,
      "ZERO .bootcamp-* selectors may use position: sticky (100% static layout — Ticket .65)",
    );
    assert.match(
      stylesCss,
      /@media\s*\(\s*min-width:\s*1600px\s*\)\s*\{\s*\.bootcamp-lesson-split\s*\{[^}]*grid-template-columns:\s*minmax\(520px,\s*0\.9fr\)\s+minmax\(0,\s*1\.1fr\)/,
      ".bootcamp-lesson-split must switch to a balanced 2-column split at >=1600px",
    );
    assert.match(
      stylesCss,
      /\.bootcamp-stage-primary\s+\.bootcamp-protections-grid\s*\{[^}]*repeat\(\s*2\s*,/,
      ".bootcamp-protections-grid must transition to multi-column inside @container bootcamp-stage",
    );
    assert.match(
      stylesCss,
      /\.bootcamp-speed-card-tile\s*\{[^}]*margin-top:\s*auto/,
      ".bootcamp-speed-card-tile must set margin-top: auto for symmetric bottom alignment across 2-column rows",
    );

    // 5. Anatomy showcase switches side-by-side at 640px and never splits landmark buttons into 2 cols at 1080px.
    const anatomyCqMatch = stylesCss.match(
      /@container\s*\(\s*min-width:\s*(\d+)px\s*\)\s*\{\s*\.bootcamp-anatomy-grid\s*\{/,
    );
    assert.ok(
      anatomyCqMatch && Number(anatomyCqMatch[1]) === 640,
      `.bootcamp-anatomy-grid must switch side-by-side at 640px (got ${anatomyCqMatch?.[1]})`,
    );
    assert.doesNotMatch(
      stylesCss,
      /@container\s*\(\s*min-width:\s*1080px\s*\)\s*\{\s*\.bootcamp-anatomy-list/,
      "2-column .bootcamp-anatomy-list override at 1080px must be removed to prevent vertical imbalance (Ticket .65)",
    );
  });

  it("enforces spatial SVG 1:1 viewBox embeds, 30 native diagram embeds, and zero-void static CSS invariants (Tickets .44 & .65)", () => {
    const repoRoot = path.resolve(WEB_DIR, "..");
    const bootcampRs = fs.readFileSync(
      path.join(
        repoRoot,
        "crates",
        "ygo-psct-wasm",
        "src",
        "components",
        "bootcamp.rs",
      ),
      "utf8",
    );
    const stylesCss = fs.readFileSync(path.join(WEB_DIR, "styles.css"), "utf8");

    // 1. Only BootcampSvgFigure itself may render figure { class: "bootcamp-figure" }.
    const rawFigureMatches = Array.from(
      bootcampRs.matchAll(/figure\s*\{\s*class:\s*"bootcamp-figure"/g),
    );
    assert.equal(
      rawFigureMatches.length,
      1,
      `Expected exactly 1 figure { class: "bootcamp-figure" } definition (inside BootcampSvgFigure), found ${rawFigureMatches.length}`,
    );

    // 2. Exactly the 2 true spatial geometric illustrations use BootcampSvgFigure with exact 1:1 viewBox dimensions.
    const SPATIAL_SVGS = ["playmat-basics.svg", "link-emz-colinking.svg"];
    const embedMatches = Array.from(
      bootcampRs.matchAll(
        /BootcampSvgFigure\s*\{\s*src:\s*"\/bootcamp\/([^"]+\.svg)"[\s\S]*?width:\s*(\d+),\s*height:\s*(\d+),/g,
      ),
    );
    assert.equal(
      embedMatches.length,
      SPATIAL_SVGS.length,
      `Expected ${SPATIAL_SVGS.length} spatial BootcampSvgFigure embeds in bootcamp.rs, found ${embedMatches.length}`,
    );

    const seenSvgs = new Set<string>();
    for (const m of embedMatches) {
      const fileName = m[1];
      const htmlW = Number(m[2]);
      const htmlH = Number(m[3]);
      seenSvgs.add(fileName);

      const svgPath = path.join(BOOTCAMP_SVG_DIR, fileName);
      assert.ok(fs.existsSync(svgPath), `Missing SVG asset referenced by BootcampSvgFigure: ${fileName}`);
      const svgRaw = fs.readFileSync(svgPath, "utf8");
      const vbMatch = svgRaw.match(/viewBox="0 0 (\d+) (\d+)"/);
      assert.ok(vbMatch, `${fileName} must have an integer viewBox="0 0 W H"`);
      assert.equal(
        htmlW,
        Number(vbMatch[1]),
        `${fileName}: BootcampSvgFigure width=${htmlW} must match viewBox width=${vbMatch[1]}`,
      );
      assert.equal(
        htmlH,
        Number(vbMatch[2]),
        `${fileName}: BootcampSvgFigure height=${htmlH} must match viewBox height=${vbMatch[2]}`,
      );
    }

    for (const expected of SPATIAL_SVGS) {
      assert.ok(
        seenSvgs.has(expected),
        `Expected spatial SVG ${expected} to be embedded via BootcampSvgFigure in bootcamp.rs`,
      );
    }

    // 3. Accessible lightbox modal attributes must exist in bootcamp.rs.
    assert.match(bootcampRs, /role:\s*"dialog"/);
    assert.match(bootcampRs, /"aria-modal":\s*"true"/);
    assert.match(bootcampRs, /Expand Diagram ⤢/);
    assert.match(bootcampRs, /Close ✕/);

    // 4. Spatial SVG full-width responsive scaling on desktop & mobile (zero pillarbox voids & zero mobile crop, Ticket .94 SVG-01).
    const figRule = stylesCss.match(/^\.bootcamp-figure\s*\{([^}]*)\}/m);
    assert.ok(figRule, "Expected .bootcamp-figure rule in web/styles.css");
    assert.match(
      figRule[1],
      /max-width:\s*100%/,
      ".bootcamp-figure must span 100% flush with siblings",
    );

    const figStageImgRule = stylesCss.match(
      /\.bootcamp-figure-stage\s+img\s*\{([^}]*)\}/,
    );
    assert.ok(figStageImgRule, "Expected .bootcamp-figure-stage img rule in web/styles.css");
    assert.match(
      figStageImgRule[1],
      /max-width:\s*100%/,
      ".bootcamp-figure-stage img must scale cleanly to container width without desktop pillarbox voids (SVG-01)",
    );
    assert.doesNotMatch(
      stylesCss,
      /\.bootcamp-figure-stage\s+img\s*\{[^}]*min-width:\s*690px/,
      ".bootcamp-figure-stage img must never enforce min-width: 690px mobile horizontal cropping (SVG-01)",
    );

    const lightboxBackdrop = stylesCss.match(
      /\.bootcamp-lightbox-backdrop\s*\{([^}]*)\}/,
    );
    assert.ok(lightboxBackdrop, "Expected .bootcamp-lightbox-backdrop rule");
    const zMatch = lightboxBackdrop[1].match(/z-index:\s*(\d+)/);
    assert.ok(
      zMatch && Number(zMatch[1]) >= 240,
      `.bootcamp-lightbox-backdrop z-index must sit above .topbar (>=240), got ${zMatch?.[1]}`,
    );

    const temporalLegend = stylesCss.match(
      /\.bootcamp-temporal-legend\s*\{([^}]*)\}/,
    );
    assert.ok(temporalLegend, "Expected .bootcamp-temporal-legend rule");
    assert.match(
      temporalLegend[1],
      /display:\s*flex/,
      ".bootcamp-temporal-legend must use flex-wrap",
    );
    assert.match(
      temporalLegend[1],
      /flex-wrap:\s*wrap/,
      ".bootcamp-temporal-legend must declare flex-wrap: wrap",
    );

    // 5. Inner figure-vs-cards pairing & lopsided 3-column 2040px companion grid must stay deleted (Ticket .65).
    assert.doesNotMatch(
      stylesCss,
      /@container\s+bootcamp-stage-outer\s*\(\s*min-width:\s*900px\s*\)/,
      "Inner @container bootcamp-stage-outer figure-vs-cards pairing grid must be deleted (caused 301-1,198px voids)",
    );
    assert.doesNotMatch(
      stylesCss,
      /@media\s*\(\s*min-width:\s*2040px\s*\)\s*\{\s*\.bootcamp-lesson-split\.has-companion/,
      "Lopsided 3-column 2040px .has-companion grid must be deleted (Ticket .65)",
    );
    assert.match(
      stylesCss,
      /@media\s+screen\s+and\s*\(\s*max-width:\s*639px\s*\)\s*\{\s*\.bootcamp-figure-stage\s*\{[^}]*overflow-x:\s*hidden/,
      "Spatial SVGs must scale cleanly at 100% width with zero horizontal cropping on <640px mobile (Ticket .94 SVG-01)",
    );
    assert.match(
      stylesCss,
      /\.bootcamp-ndiag\s*\{[^}]*container-name:\s*bootcamp-ndiag/,
      "Native responsive HTML/CSS diagrams must declare .bootcamp-ndiag container query (Ticket .65)",
    );
    assert.match(
      bootcampRs,
      /Tap diagram for fullscreen zoom ⤢/,
      "BootcampSvgFigure must render 'Tap diagram for fullscreen zoom ⤢' hint for narrow viewports (Ticket .94 SVG-01)",
    );
    assert.match(
      stylesCss,
      /\.bootcamp-inline-card-mention\s*\{[^}]*font-size:\s*inherit;[^}]*line-height:\s*inherit;/,
      ".bootcamp-inline-card-mention must inherit surrounding sentence font-size and line-height",
    );
    assert.match(
      stylesCss,
      /\.bootcamp-handtrap-examples\s*\{[^}]*font-size:\s*0\.78rem/,
      ".bootcamp-handtrap-examples must declare font-size: 0.78rem below h4",
    );
    assert.match(
      stylesCss,
      /\.bootcamp-temporal-pill\s*\{[^}]*flex:\s*0\s+1\s+auto/,
      ".bootcamp-temporal-pill must use flex: 0 1 auto so trailing pills never stretch full-width",
    );
    assert.match(
      stylesCss,
      /@media\s+screen\s+and\s*\(\s*min-width:\s*1720px\s*\)\s*\{\s*\.bootcamp-glossary-grid\s*\{[^}]*repeat\(\s*5\s*,\s*minmax\(\s*0\s*,\s*1fr\s*\)\s*\)/,
      ".bootcamp-glossary-grid must use 5 columns at >=1720px (120 = 24x5, zero orphan slots)",
    );
    assert.match(
      stylesCss,
      /@container\s+duel-board-stage\s*\(\s*width\s*>=\s*820px\s*\)/,
      ".bootcamp-board-frame must enable side-by-side Duel Board at container width >= 820px",
    );
    assert.match(
      bootcampRs,
      /is_narrow_viewport/,
      "BootcampDiagramLightbox must default full_size to true on < 768px viewports",
    );
    assert.match(
      bootcampRs,
      /request_animation_frame/,
      "scroll_active_pill_into_view must defer via requestAnimationFrame",
    );
    assert.match(
      stylesCss,
      /@container\s+bootcamp-companion\s*\(\s*max-width:\s*559px\s*\)\s*\{\s*\.bootcamp-icons-grid/,
      ".bootcamp-icons-grid inside companion must stay 1-col below 560px",
    );
    const glossarySearchWrap = stylesCss.match(
      /\.bootcamp-glossary-search-wrap\s*\{([^}]*)\}/,
    );
    assert.ok(glossarySearchWrap, "Expected .bootcamp-glossary-search-wrap rule");
    assert.doesNotMatch(
      glossarySearchWrap[1],
      /max-width:\s*780px/,
      ".bootcamp-glossary-search-wrap must not cap width at 780px",
    );
    assert.match(
      stylesCss,
      /\.bootcamp-overview-lesson-tags:has\(>\s*:nth-child\(odd\):last-child\)\s*>\s*:last-child\s*\{[^}]*grid-column:\s*1\s*\/\s*-1/,
      "Odd-count final pills on Hub must span full width at >=1680px",
    );

    const zoneCallouts = stylesCss.match(
      /^\.bootcamp-zone-callouts\s*\{([^}]*)\}/m,
    );
    assert.ok(zoneCallouts, "Expected .bootcamp-zone-callouts rule");
    assert.match(
      zoneCallouts[1],
      /align-items:\s*stretch/,
      ".bootcamp-zone-callouts must declare align-items: stretch for equal-height callout cards",
    );
    assert.match(
      stylesCss,
      /\.bootcamp-anatomy-showcase\s*\{[^}]*max-width:\s*none[^}]*margin-inline:\s*0/,
      ".bootcamp-anatomy-showcase must span 100% flush with max-width: none; margin-inline: 0",
    );
    assert.match(
      stylesCss,
      /\.bootcamp-verdict-proof\s*\{[^}]*grid-template-columns:\s*minmax\(0,\s*1fr\)\s+minmax\(280px,\s*420px\)/,
      ".bootcamp-verdict-proof must align the example card pill flush-right without a right void",
    );
    assert.match(
      stylesCss,
      /\.bootcamp-verdict-proof-copy\s+p\s*\{[^}]*max-width:\s*68ch/,
      ".bootcamp-verdict-proof-copy p must preserve a comfortable 68ch reading measure",
    );
    assert.match(
      stylesCss,
      /\.bootcamp-lightbox-canvas\s*\{[^}]*color-scheme:\s*dark[^}]*scrollbar-color:/,
      ".bootcamp-lightbox-canvas must declare dark scrollbars",
    );
    assert.match(
      bootcampRs,
      /Full Size \(100%\)/,
      "BootcampDiagramLightbox must provide a Fit / Full Size (100%) toggle button",
    );
    assert.match(
      stylesCss,
      /@container\s+bootcamp-companion\s*\(\s*min-width:\s*520px\s*\)\s*\{[^}]*\.bootcamp-stage-companion\s+\.bootcamp-proof-strip/,
      "@container bootcamp-companion must switch .bootcamp-proof-strip to 2 columns at min-width: 520px",
    );
    assert.match(
      stylesCss,
      /@container\s+bootcamp-companion\s*\(\s*min-width:\s*720px\s*\)\s*\{[^}]*\.bootcamp-stage-companion\s+\.bootcamp-proof-strip:has\(>\s*:nth-child\(3\):last-child\)/,
      "@container bootcamp-companion must switch 3-item .bootcamp-proof-strip to 3 columns at min-width: 720px",
    );
  });

  it("enforces multi-viewport anatomy, step-list, and dissector polish invariants (Ticket .65)", () => {
    const stylesCss = fs.readFileSync(path.join(WEB_DIR, "styles.css"), "utf8");

    assert.match(
      stylesCss,
      /@media\s*\(\s*hover:\s*none\s*\)\s*,\s*\(\s*max-width:\s*680px\s*\)\s*\{[\s\S]*?\.bootcamp-figure-pan-hint\s*\{[^}]*display:\s*inline-flex/,
      ".bootcamp-figure-pan-hint must be gated behind @media (hover: none), (max-width: 680px) so desktop laptops never show mobile tap hints",
    );
    const anatomyGrid = stylesCss.match(/\.bootcamp-anatomy-grid\s*\{([^}]*)\}/);
    assert.ok(anatomyGrid, "Expected .bootcamp-anatomy-grid rule");
    assert.match(
      anatomyGrid[1],
      /align-items:\s*start/,
      ".bootcamp-anatomy-grid must use align-items: start (top-aligned card + landmark list, Ticket .82)",
    );
    const anatomyList = stylesCss.match(/\.bootcamp-anatomy-list\s*\{([^}]*)\}/);
    assert.ok(anatomyList, "Expected .bootcamp-anatomy-list rule");
    assert.match(
      anatomyList[1],
      /justify-content:\s*flex-start/,
      ".bootcamp-anatomy-list must use justify-content: flex-start (never space-between)",
    );
    assert.match(
      stylesCss,
      /\.bootcamp-walkthrough\s+ol:not\(\.bootcamp-step-list\)/,
      ".bootcamp-walkthrough ol must exclude .bootcamp-step-list to prevent 20px left indentation bug",
    );
    const dissectorInsp = stylesCss.match(
      /\.bootcamp-dissector-inspector-col\s*\{([^}]*)\}/,
    );
    assert.ok(dissectorInsp, "Expected .bootcamp-dissector-inspector-col rule");
    assert.doesNotMatch(
      dissectorInsp[1],
      /max-width:\s*82ch/,
      ".bootcamp-dissector-inspector-col must not cap width at 82ch on ultrawide viewports",
    );
  });

  it("enforces static layout (zero sticky/fixed on lesson stages, columns, rail, mobile pills) and WCAG AA SVG contrast (Ticket .66)", () => {
    const stylesCss = fs.readFileSync(path.join(WEB_DIR, "styles.css"), "utf8");

    const forbiddenStaticSelectors = [
      ".bootcamp-lesson-stage",
      ".bootcamp-stage-primary",
      ".bootcamp-rail",
      ".bootcamp-mobile-pills",
    ];
    for (const selector of forbiddenStaticSelectors) {
      const escaped = selector.replace(".", "\\.");
      const stickyOrFixedRule = new RegExp(
        `${escaped}[^{]*\\{[^}]*position:\\s*(sticky|fixed)`,
        "i",
      );
      assert.doesNotMatch(
        stylesCss,
        stickyOrFixedRule,
        `${selector} must never use position: sticky or position: fixed (Ticket .66)`,
      );
    }

    for (const fileName of EXPECTED_BOOTCAMP_SVGS) {
      const svgRaw = fs.readFileSync(path.join(BOOTCAMP_SVG_DIR, fileName), "utf8");
      assert.doesNotMatch(
        svgRaw,
        /<text\b[^>]*fill="#64748b"/i,
        `${fileName} must not use sub-AA #64748b text fill on dark surfaces (use >= #8da0b8 / #94a3b8 — Ticket .66)`,
      );
    }

    const chainBlockingSvg = fs.readFileSync(
      path.join(BOOTCAMP_SVG_DIR, "chain-blocking.svg"),
      "utf8",
    );
    assert.doesNotMatch(
      chainBlockingSvg,
      /fill="#059669"/i,
      "chain-blocking.svg CL1 badge must not use sub-AA #059669 behind #ffffff text (Ticket .66)",
    );
    assert.match(
      chainBlockingSvg,
      /<rect[^>]*fill="#047857"[^>]*\/>\s*<text[^>]*>CL1<\/text>/i,
      "chain-blocking.svg CL1 badge must use >= 4.5:1 WCAG AA #047857 fill behind #ffffff text (Ticket .66)",
    );
  });

  it("enforces v13 Glossary naming, 1.2 tablist, 1.10 Solemn Strike/Fenrir presets, 2.6 matrix sync, and interactive animated 30x diagrams (Tickets .70–.74, .117)", () => {
    const repoRoot = path.resolve(WEB_DIR, "..");
    const bootcampRs = fs.readFileSync(
      path.join(repoRoot, "crates", "ygo-psct-wasm", "src", "components", "bootcamp.rs"),
      "utf8",
    );
    const diagramsRs = fs.readFileSync(
      path.join(repoRoot, "crates", "ygo-psct-wasm", "src", "components", "bootcamp_diagrams.rs"),
      "utf8",
    );
    const stylesCss = fs.readFileSync(path.join(WEB_DIR, "styles.css"), "utf8");

    // 1. Glossary naming consistency
    assert.doesNotMatch(bootcampRs, /Jargon Guide|Jargon Terms|Jargon & Terms/);

    // 2. Lesson 1.2 9-tab showcase & Lesson 2.6 matrix sync
    assert.match(bootcampRs, /fn SpellTrapAnatomyShowcase/);
    assert.match(bootcampRs, /ConjunctionMatrixDiagram\s*\{\s*selected_idx:\s*selected_conj\s*\}/);
    assert.match(bootcampRs, /ConjunctionMatrixWidget\s*\{\s*selected_idx:\s*selected_conj\s*\}/);
    assert.match(bootcampRs, /fn ConjunctionMiniGlyph/);

    // 3. All 30 v14 first-principles HTML/CSS diagrams: zero DiagPillBar tab-accordions,
    // zero SVG <text> elements, exact 13 signals (5 spotlight + 8 direct-manipulation),
    // RichSpansView coverage, zero "PSCT" leakage, and reduced-motion + orphan-punct CSS guards.
    const pubFnCount = (diagramsRs.match(/^pub fn [A-Z]\w+Diagram\(/gm) ?? []).length;
    assert.equal(pubFnCount, 30, `Expected 30 native diagram components, found ${pubFnCount}`);
    const signalCount = (diagramsRs.match(/use_signal\(/g) ?? []).length;
    assert.equal(
      signalCount,
      13,
      `Expected exact 13 use_signal( calls (5 spotlight + 8 direct-manipulation), found ${signalCount}`,
    );
    assert.doesNotMatch(diagramsRs, /DiagPillBar/, "DiagPillBar tab-accordion must stay deleted");
    assert.doesNotMatch(diagramsRs, /<text\b|\btext\s*\{/, "Inline SVGs in bootcamp_diagrams.rs must contain ZERO text elements");
    assert.doesNotMatch(diagramsRs, /psct/i, "bootcamp_diagrams.rs must contain ZERO 'PSCT' leakage");
    assert.match(diagramsRs, /RichSpansView/, "bootcamp_diagrams.rs must render rich interactive copy via RichSpansView");
    assert.match(stylesCss, /\.bootcamp-inline-card-wrap\.has-punct/, "Orphan punctuation glue rule must exist in web/styles.css");
    assert.match(stylesCss, /\.ndiag-bypass-arch-bridge\s*\{[^}]*grid-column:\s*3\s*\/\s*7/, "Lesson 3.2 Turn-1 bypass arch must use pure CSS grid-column: 3 / 7");
    assert.match(stylesCss, /@keyframes\s+ndiag-dash-flow/);
    assert.match(
      stylesCss,
      /\.ndiag-flow-anim\s*\{[^}]*animation-play-state:\s*paused/,
      "Animated diagram SVG strokes must pause at rest",
    );
    assert.match(
      stylesCss,
      /\.duel-board-motion-active\s+\.ndiag-flow-anim[\s\S]*?animation-play-state:\s*running/,
      "Animated diagram SVG strokes must resume during active playback",
    );
    assert.doesNotMatch(
      stylesCss,
      /@media\s*\(\s*prefers-reduced-motion:\s*reduce\s*\)\s*\{\s*\.ndiag-flow-anim/,
      "Reduced motion must keep active-playback diagram strokes live while resting pause prevents motion at rest",
    );
    assert.match(
      stylesCss,
      /\.bootcamp-lesson-bottom-stage\s+\.bootcamp-removal-strip/,
      "Moved full-width bottom_stage strips must declare desktop multi-column layout",
    );
  });

  it("enforces v16 9-tab Spell/Trap showcase, top-aligned anatomy list, 2.3 mobile arrow rotation, and zero legacy SVG shorthand (Tickets .81–.85)", () => {
    const repoRoot = path.resolve(WEB_DIR, "..");
    const dataRs = fs.readFileSync(
      path.join(repoRoot, "crates", "ygo-psct-wasm", "src", "bootcamp_data.rs"),
      "utf8",
    );
    const bootcampRs = fs.readFileSync(
      path.join(repoRoot, "crates", "ygo-psct-wasm", "src", "components", "bootcamp.rs"),
      "utf8",
    );
    const stylesCss = fs.readFileSync(path.join(WEB_DIR, "styles.css"), "utf8");

    // 1. Lesson 1.2 9-tab Spell/Trap subtype showcase (all 6 Spells + all 3 Traps)
    assert.match(dataRs, /pub const SPELL_TRAP_ANATOMY_TABS:\s*\[SpellTrapAnatomyTab;\s*9\]/);
    for (const label of [
      "Normal Spell",
      "Quick-Play Spell ⚡",
      "Continuous Spell ∞",
      "Field Spell ✦",
      "Equip Spell ✚",
      "Ritual Spell 🔥",
      "Normal Trap",
      "Continuous Trap ∞",
      "Counter Trap ↩",
    ]) {
      assert.ok(
        dataRs.includes(`tab_label: "${label}"`),
        `SPELL_TRAP_ANATOMY_TABS must include tab "${label}"`,
      );
    }
    assert.match(bootcampRs, /is-spell/);
    assert.match(bootcampRs, /is-trap/);

    // 2. Top-aligned .bootcamp-anatomy-grid / .bootcamp-anatomy-card-col / .bootcamp-anatomy-list
    assert.match(
      stylesCss,
      /\.bootcamp-anatomy-grid\s*\{[^}]*align-items:\s*start;/,
      ".bootcamp-anatomy-grid must use align-items: start",
    );
    assert.match(
      stylesCss,
      /\.bootcamp-anatomy-card-col\s*\{[^}]*align-self:\s*start;/,
      ".bootcamp-anatomy-card-col must use align-self: start",
    );
    assert.match(
      stylesCss,
      /\.bootcamp-anatomy-list\s*\{[^}]*align-self:\s*start;/,
      ".bootcamp-anatomy-list must use align-self: start",
    );

    // 3. Lesson 2.3 mobile arrow rotation (< 600px vertical stack -> rotate(90deg), >= 600px -> none)
    assert.match(
      stylesCss,
      /\.ndiag-swim-conn\s+\.bootcamp-ndiag-svg\s*\{[^}]*transform:\s*rotate\(90deg\);/,
      ".ndiag-swim-conn .bootcamp-ndiag-svg must rotate 90deg on stacked mobile viewports",
    );
    assert.match(
      stylesCss,
      /@container\s+bootcamp-ndiag\s*\(min-width:\s*600px\)\s*\{[\s\S]*?\.ndiag-swim-conn\s+\.bootcamp-ndiag-svg\s*\{[^}]*transform:\s*none;/,
      ".ndiag-swim-conn .bootcamp-ndiag-svg must reset transform: none at >= 600px",
    );

    // 4. Zero unexplained shorthand (MST, T1, ROTA, HOPT) in any shipped SVG under web/public/bootcamp/
    for (const filename of EXPECTED_BOOTCAMP_SVGS) {
      const raw = fs.readFileSync(path.join(BOOTCAMP_SVG_DIR, filename), "utf8");
      assert.doesNotMatch(
        raw,
        /\b(?:MST|T1|ROTA|HOPT)\b/,
        `${filename} must not contain unexplained shorthand (MST, T1, ROTA, HOPT)`,
      );
    }
  });
});
