import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import {
  generatePwaServiceWorker,
  hashPwaBytes,
  type PwaAssetCatalogEntry,
} from "../scripts/pwa-build.ts";
import {
  parseGeneratedServiceWorkerCatalog,
  validatePwaDist,
} from "../scripts/pwa-dist-check.ts";
import { PWA_INDEX_SNAPSHOT_VERSION } from "../src/sw/protocol.ts";
import {
  isServableDataAssetRelPath,
  removeDistJunkFiles,
  stripRedundantRawWasmAssets,
} from "../vite.config.ts";

const PUBLIC_DIR = fileURLToPath(new URL("../public", import.meta.url));
const TEMPLATE_PATH = fileURLToPath(
  new URL("../src/sw/service-worker.template.js", import.meta.url),
);

const SHELL_PUBLIC_FILES = [
  "site.webmanifest",
  "logo.svg",
  "favicon.ico",
  "favicon.svg",
  "favicon-16x16.png",
  "favicon-32x32.png",
  "apple-touch-icon.png",
  "icon-192.png",
  "icon-512.png",
  "maskable-192.png",
  "maskable-512.png",
] as const;

const SHELL_HTML = `<!doctype html>
<html>
  <head>
    <link rel="manifest" href="/site.webmanifest" />
  </head>
  <body>
    <div id="app"></div>
    <script type="module" src="/assets/index-Fixture.js"></script>
  </body>
</html>
`;

const ZSTD_MAGIC = Uint8Array.from([0x28, 0xb5, 0x2f, 0xfd]);

function copyFixtureFile(
  distDir: string,
  relPath: string,
  publicRelPath: string = relPath,
): void {
  const target = path.join(distDir, relPath);
  fs.mkdirSync(path.dirname(target), { recursive: true });
  fs.copyFileSync(path.join(PUBLIC_DIR, publicRelPath), target);
}

function makeIndexBytes(): Buffer {
  const bytes = Buffer.alloc(24, 0x42);
  bytes.writeUInt32LE(PWA_INDEX_SNAPSHOT_VERSION, 0);
  return bytes;
}

function createValidDist(
  tmpRoot: string,
  name: string,
  options: {
    omitShellFile?: string;
    mutateManifest?: (manifest: Record<string, unknown>) => void;
  } = {},
): string {
  const distDir = path.join(tmpRoot, name);
  fs.mkdirSync(path.join(distDir, "assets"), { recursive: true });
  fs.mkdirSync(path.join(distDir, "data"), { recursive: true });
  fs.writeFileSync(path.join(distDir, "index.html"), SHELL_HTML);
  fs.writeFileSync(path.join(distDir, "404.html"), SHELL_HTML);

  for (const file of SHELL_PUBLIC_FILES) {
    if (options.omitShellFile === file) {
      continue;
    }
    copyFixtureFile(distDir, file);
  }
  if (options.mutateManifest) {
    const manifestPath = path.join(distDir, "site.webmanifest");
    const manifest = JSON.parse(
      fs.readFileSync(manifestPath, "utf8"),
    ) as Record<string, unknown>;
    options.mutateManifest(manifest);
    fs.writeFileSync(manifestPath, JSON.stringify(manifest, null, 2));
  }

  copyFixtureFile(
    distDir,
    "images/home/dragoon/effect-breakdown.webp",
  );
  copyFixtureFile(
    distDir,
    "images/home/dragoon/board-playthrough-800w.webp",
  );

  fs.writeFileSync(
    path.join(distDir, "assets", "index-Fixture.js"),
    "console.log('fixture main');",
  );
  fs.writeFileSync(
    path.join(distDir, "assets", "styles-Fixture.css"),
    "body { color: #fff; }",
  );
  fs.writeFileSync(
    path.join(distDir, "assets", "ygo_psct_wasm-Fixture.js"),
    "export default function init() {}",
  );
  fs.writeFileSync(
    path.join(distDir, "assets", "ygo_psct_wasm_bg.wasm-Fixture.zst"),
    ZSTD_MAGIC,
  );
  fs.writeFileSync(
    path.join(distDir, "data", "cards-index.bin"),
    makeIndexBytes(),
  );
  fs.writeFileSync(
    path.join(distDir, "data", "cards-index.bin.zst"),
    ZSTD_MAGIC,
  );
  fs.writeFileSync(
    path.join(distDir, "data", "popularity.bin"),
    Buffer.concat([Buffer.from("YPOP", "ascii"), Buffer.alloc(16, 0x11)]),
  );

  generatePwaServiceWorker({ distDir, templatePath: TEMPLATE_PATH });
  return distDir;
}

function withFixture(
  prefix: string,
  fn: (tmpRoot: string) => void,
): void {
  const tmpRoot = fileURLToPath(
    new URL(
      `../../target/${prefix}-${process.pid}-${Date.now()}-${Math.random().toString(16).slice(2)}/`,
      import.meta.url,
    ),
  );
  try {
    fs.mkdirSync(tmpRoot, { recursive: true });
    fn(tmpRoot);
  } finally {
    fs.rmSync(tmpRoot, { recursive: true, force: true });
  }
}

function rewriteCatalog(
  swPath: string,
  mutate: (entries: PwaAssetCatalogEntry[]) => void,
): void {
  const source = fs.readFileSync(swPath, "utf8");
  const match = /^const ASSET_CATALOG = (\[.*\]);$/m.exec(source);
  assert.ok(match, "generated sw.js must include ASSET_CATALOG");
  const entries = JSON.parse(match[1]) as PwaAssetCatalogEntry[];
  mutate(entries);
  fs.writeFileSync(
    swPath,
    source.replace(
      match[0],
      `const ASSET_CATALOG = ${JSON.stringify(entries)};`,
    ),
  );
}

function syncCatalogSizes(distDir: string): void {
  rewriteCatalog(path.join(distDir, "sw.js"), (entries) => {
    for (const entry of entries) {
      const filePath = path.join(distDir, entry.url.slice(1));
      if (fs.existsSync(filePath) && fs.statSync(filePath).isFile()) {
        const bytes = fs.readFileSync(filePath);
        entry.bytes = bytes.length;
        entry.revision = hashPwaBytes(bytes).slice(0, 16);
      }
    }
  });
}

describe("PWA dist gate", () => {
  it("validates a clean generated dist and reports release/catalog metrics", () => {
    withFixture("pwa-dist-clean", (tmpRoot) => {
      const distDir = createValidDist(tmpRoot, "dist");
      const result = validatePwaDist(distDir);
      const swSource = fs.readFileSync(path.join(distDir, "sw.js"), "utf8");
      const { releaseId, entries } = parseGeneratedServiceWorkerCatalog(swSource);
      assert.equal(result.releaseId, releaseId);
      assert.equal(result.assetCount, entries.length);
      assert.equal(result.precacheCount, entries.filter((e) => e.precache).length);
      assert.ok(result.precacheBytes > 0);
      assert.equal(
        entries.some((entry) => entry.url === "/data/manifest.json"),
        false,
      );
    });
  });

  it("rejects a missing release.json or mismatched descriptor identity/count/revision", () => {
    withFixture("pwa-dist-release", (tmpRoot) => {
      const missing = createValidDist(tmpRoot, "missing");
      fs.rmSync(path.join(missing, "release.json"));
      assert.throws(() => validatePwaDist(missing), /release\.json is missing/);

      const wrongId = createValidDist(tmpRoot, "wrong-id");
      const descriptorPath = path.join(wrongId, "release.json");
      const descriptor = JSON.parse(fs.readFileSync(descriptorPath, "utf8")) as Record<string, unknown>;
      descriptor.releaseId = "0000000000000000";
      fs.writeFileSync(descriptorPath, JSON.stringify(descriptor));
      assert.throws(
        () => validatePwaDist(wrongId),
        /release\.json releaseId does not match sw\.js/,
      );

      const wrongCount = createValidDist(tmpRoot, "wrong-count");
      const countDescriptor = JSON.parse(
        fs.readFileSync(path.join(wrongCount, "release.json"), "utf8"),
      ) as Record<string, unknown>;
      countDescriptor.assetCount = Number(countDescriptor.assetCount) + 1;
      fs.writeFileSync(
        path.join(wrongCount, "release.json"),
        JSON.stringify(countDescriptor),
      );
      assert.throws(
        () => validatePwaDist(wrongCount),
        /release\.json assetCount mismatch/,
      );

      const wrongRevisions = createValidDist(tmpRoot, "wrong-revisions");
      const revisionDescriptor = JSON.parse(
        fs.readFileSync(path.join(wrongRevisions, "release.json"), "utf8"),
      ) as { dataRevisions: Record<string, string> };
      for (const key of Object.keys(revisionDescriptor.dataRevisions)) {
        revisionDescriptor.dataRevisions[key] = "ffffffffffffffff";
      }
      fs.writeFileSync(
        path.join(wrongRevisions, "release.json"),
        JSON.stringify(revisionDescriptor),
      );
      assert.throws(
        () => validatePwaDist(wrongRevisions),
        /data revision mismatch/,
      );
    });
  });

  it("rejects 404 parity, release-marker, and manifest-link regressions", () => {
    withFixture("pwa-dist-html", (tmpRoot) => {
      const parity = createValidDist(tmpRoot, "parity");
      fs.appendFileSync(path.join(parity, "404.html"), "\n<!-- drift -->");
      syncCatalogSizes(parity);
      assert.throws(
        () => validatePwaDist(parity),
        /index\.html and dist\/404\.html must remain byte-identical/,
      );

      const marker = createValidDist(tmpRoot, "marker");
      for (const file of ["index.html", "404.html"]) {
        const target = path.join(marker, file);
        const html = fs
          .readFileSync(target, "utf8")
          .replace(/<meta name="ygo-pwa-release"[^>]*>\s*/i, "");
        fs.writeFileSync(target, html);
      }
      syncCatalogSizes(marker);
      assert.throws(
        () => validatePwaDist(marker),
        /must carry the current release marker/,
      );

      const link = createValidDist(tmpRoot, "link");
      for (const file of ["index.html", "404.html"]) {
        const target = path.join(link, file);
        const html = fs
          .readFileSync(target, "utf8")
          .replace(/<link rel="manifest" href="\/site\.webmanifest" \/>\s*/i, "");
        fs.writeFileSync(target, html);
      }
      syncCatalogSizes(link);
      assert.throws(
        () => validatePwaDist(link),
        /index\.html must link \/site\.webmanifest/,
      );
    });
  });

  it("rejects dead runtime manifest.json, raw WASM, and host junk files", () => {
    withFixture("pwa-dist-junk", (tmpRoot) => {
      const manifest = createValidDist(tmpRoot, "manifest");
      fs.mkdirSync(path.join(manifest, "data"), { recursive: true });
      fs.writeFileSync(
        path.join(manifest, "data", "manifest.json"),
        JSON.stringify({ version: 7 }),
      );
      // Catalog must also not list it; removing it from the catalog is the
      // cleanest way to isolate the runtime-manifest assertion. The file's
      // presence alone must fail the gate.
      assert.throws(
        () => validatePwaDist(manifest),
        /build\/CI manifest\.json must not be shipped/,
      );

      const rawWasm = createValidDist(tmpRoot, "raw-wasm");
      fs.writeFileSync(
        path.join(rawWasm, "assets", "ygo_psct_wasm_bg-deadbeef.wasm"),
        Buffer.from([0x00, 0x61, 0x73, 0x6d]),
      );
      assert.throws(
        () => validatePwaDist(rawWasm),
        /catalog entry missing from dist|raw WASM/,
      );

      const junk = createValidDist(tmpRoot, "junk");
      fs.writeFileSync(path.join(junk, ".DS_Store"), "junk");
      fs.writeFileSync(path.join(junk, "assets", "Thumbs.db"), "junk");
      assert.throws(
        () => validatePwaDist(junk),
        /host junk file/,
      );
    });
  });

  it("rejects catalog byte drift and unresolved template placeholders", () => {
    withFixture("pwa-dist-drift", (tmpRoot) => {
      const drift = createValidDist(tmpRoot, "drift");
      fs.appendFileSync(path.join(drift, "assets", "styles-Fixture.css"), "\n.x{}");
      assert.throws(
        () => validatePwaDist(drift),
        /catalog byte size mismatch/,
      );

      const placeholder = createValidDist(tmpRoot, "placeholder");
      fs.appendFileSync(
        path.join(placeholder, "sw.js"),
        "\n// __PWA_RELEASE_ID_JSON__",
      );
      assert.throws(
        () => validatePwaDist(placeholder),
        /unresolved template placeholder/,
      );
    });
  });

  it("rejects same-size byte tampering and releaseId drift against dist content", () => {
    withFixture("pwa-dist-tamper", (tmpRoot) => {
      const cssTamper = createValidDist(tmpRoot, "css-tamper");
      const cssPath = path.join(cssTamper, "assets", "styles-Fixture.css");
      const cssBytes = fs.readFileSync(cssPath);
      const tamperedCss = Buffer.from(cssBytes);
      tamperedCss[0] = tamperedCss[0] === 0x62 ? 0x63 : 0x62;
      fs.writeFileSync(cssPath, tamperedCss);
      assert.equal(fs.statSync(cssPath).size, cssBytes.length);
      assert.throws(
        () => validatePwaDist(cssTamper),
        /catalog revision mismatch/,
      );

      const htmlTamper = createValidDist(tmpRoot, "html-tamper");
      for (const file of ["index.html", "404.html"]) {
        const target = path.join(htmlTamper, file);
        const bytes = Buffer.from(fs.readFileSync(target));
        const index = bytes.indexOf(Buffer.from("<!doctype html>"));
        assert.ok(index >= 0);
        bytes[index + 2] = bytes[index + 2] === 0x64 ? 0x65 : 0x64;
        fs.writeFileSync(target, bytes);
      }
      assert.throws(
        () => validatePwaDist(htmlTamper),
        /catalog revision mismatch/,
      );

      const releaseDrift = createValidDist(tmpRoot, "release-drift");
      const scriptPath = path.join(releaseDrift, "assets", "index-Fixture.js");
      const tamperedScript = Buffer.from(fs.readFileSync(scriptPath));
      tamperedScript[0] = tamperedScript[0] === 0x63 ? 0x64 : 0x63;
      fs.writeFileSync(scriptPath, tamperedScript);
      syncCatalogSizes(releaseDrift);
      assert.throws(
        () => validatePwaDist(releaseDrift),
        /RELEASE_ID does not match dist content\/template/,
      );
    });
  });

  it("rejects forbidden precache classes and budget overruns", () => {
    withFixture("pwa-dist-precache", (tmpRoot) => {
      const forbidden = createValidDist(tmpRoot, "forbidden");
      rewriteCatalog(path.join(forbidden, "sw.js"), (entries) => {
        const target = entries.find(
          (entry) => entry.url === "/images/home/dragoon/effect-breakdown.webp",
        );
        assert.ok(target);
        target.precache = true;
      });
      assert.throws(
        () => validatePwaDist(forbidden),
        /Forbidden precache class/,
      );

      const budget = createValidDist(tmpRoot, "budget");
      assert.throws(
        () => validatePwaDist(budget, { budgetBytes: 100 }),
        /Precache budget exceeded/,
      );
    });
  });

  it("rejects missing expected shell assets and invalid manifest icon paths", () => {
    withFixture("pwa-dist-shell", (tmpRoot) => {
      const missingShell = createValidDist(tmpRoot, "missing-shell", {
        omitShellFile: "logo.svg",
      });
      assert.throws(
        () => validatePwaDist(missingShell),
        /expected shell asset missing from catalog: \/logo\.svg/,
      );

      const missingIcon = createValidDist(tmpRoot, "missing-icon", {
        mutateManifest(manifest) {
          const icons = manifest.icons as Array<Record<string, unknown>>;
          icons[0].src = "/missing-icon-192.png";
        },
      });
      assert.throws(
        () => validatePwaDist(missingIcon),
        /manifest icon file missing from dist|not present in the SW asset catalog/,
      );

      const wrongSize = createValidDist(tmpRoot, "wrong-size", {
        mutateManifest(manifest) {
          const icons = manifest.icons as Array<Record<string, unknown>>;
          icons[0].sizes = "200x200";
        },
      });
      assert.throws(
        () => validatePwaDist(wrongSize),
        /dimensions 192x192 do not match sizes="200x200"/,
      );
    });
  });
});

describe("PWA build cleanup helpers", () => {
  it("blocks build-only and junk paths from the runtime /data middleware", () => {
    assert.equal(isServableDataAssetRelPath("cards-index.bin"), true);
    assert.equal(isServableDataAssetRelPath("cards-index.bin.zst"), true);
    assert.equal(isServableDataAssetRelPath("popularity.bin"), true);
    assert.equal(isServableDataAssetRelPath("manifest.json"), false);
    assert.equal(isServableDataAssetRelPath("manifest.json.zst"), false);
    assert.equal(isServableDataAssetRelPath(""), false);
    assert.equal(isServableDataAssetRelPath("../cards-index.bin"), false);
    assert.equal(isServableDataAssetRelPath("sub/../cards-index.bin"), false);
    assert.equal(isServableDataAssetRelPath(".DS_Store"), false);
    assert.equal(isServableDataAssetRelPath("sub/.hidden"), false);
    assert.equal(isServableDataAssetRelPath("sub//file"), false);
  });

  it("removes host junk files recursively without touching real dist assets", () => {
    withFixture("pwa-dist-cleanup-junk", (tmpRoot) => {
      const dir = path.join(tmpRoot, "dist");
      fs.mkdirSync(path.join(dir, "assets"), { recursive: true });
      fs.writeFileSync(path.join(dir, ".DS_Store"), "junk");
      fs.writeFileSync(path.join(dir, "assets", "Thumbs.db"), "junk");
      fs.writeFileSync(path.join(dir, "assets", "._index.js"), "junk");
      fs.writeFileSync(path.join(dir, "assets", "index.js"), "real");
      removeDistJunkFiles(dir);
      assert.equal(fs.existsSync(path.join(dir, ".DS_Store")), false);
      assert.equal(fs.existsSync(path.join(dir, "assets", "Thumbs.db")), false);
      assert.equal(fs.existsSync(path.join(dir, "assets", "._index.js")), false);
      assert.equal(
        fs.readFileSync(path.join(dir, "assets", "index.js"), "utf8"),
        "real",
      );
      removeDistJunkFiles(path.join(tmpRoot, "does-not-exist"));
    });
  });

  it("drops dead raw WASM bundle assets while preserving .zst sidecars and JS/CSS", () => {
    const bundle = {
      "assets/ygo_psct_wasm_bg-deadbeef.wasm": {
        type: "asset",
        fileName: "assets/ygo_psct_wasm_bg-deadbeef.wasm",
      },
      "assets/ygo_psct_wasm_bg.wasm-deadbeef.zst": {
        type: "asset",
        fileName: "assets/ygo_psct_wasm_bg.wasm-deadbeef.zst",
      },
      "assets/index-abc.js": {
        type: "asset",
        fileName: "assets/index-abc.js",
      },
      "assets/index-abc.css": {
        type: "chunk",
        fileName: "assets/index-abc.css",
      },
    };
    stripRedundantRawWasmAssets(
      bundle as unknown as Parameters<typeof stripRedundantRawWasmAssets>[0],
    );
    assert.equal("assets/ygo_psct_wasm_bg-deadbeef.wasm" in bundle, false);
    assert.equal("assets/ygo_psct_wasm_bg.wasm-deadbeef.zst" in bundle, true);
    assert.equal("assets/index-abc.js" in bundle, true);
    assert.equal("assets/index-abc.css" in bundle, true);
  });
});
