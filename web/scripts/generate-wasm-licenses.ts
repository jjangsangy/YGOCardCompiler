import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

interface CargoTarget {
  kind: string[];
}

interface CargoPackage {
  id: string;
  name: string;
  version: string;
  license?: string | null;
  authors?: string[];
  repository?: string | null;
  homepage?: string | null;
  manifest_path: string;
}

interface CargoDepKind {
  kind: string | null;
}

interface CargoResolveDep {
  pkg: string;
  dep_kinds?: CargoDepKind[];
}

interface CargoResolveNode {
  id: string;
  deps: CargoResolveDep[];
}

interface CargoMetadata {
  packages: CargoPackage[];
  workspace_members: string[];
  resolve: {
    nodes: CargoResolveNode[];
  };
}

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const WEB_DIR = path.resolve(SCRIPT_DIR, "..");
const REPO_ROOT = path.resolve(WEB_DIR, "..");
const OUTPUT_PATH = path.join(WEB_DIR, "public", "THIRD_PARTY_LICENSES.txt");
const FONTS_DIR = path.join(WEB_DIR, "public", "fonts");

const BUNDLED_FONTS = [
  {
    name: "YGOCardTitle",
    detail: "SIL OFL 1.1 derivative of Spectral SC SemiBold (latin, latin-ext)",
    copyright:
      "Copyright 2017 The Spectral Project Authors (https://github.com/productiontype/Spectral)",
    source: "https://github.com/productiontype/Spectral",
    licenseFile: "OFL-Spectral.txt",
  },
  {
    name: "YGOCardStats",
    detail: "SIL OFL 1.1 derivative of Spectral SC Bold (latin ATK/DEF stat glyphs)",
    copyright:
      "Copyright 2017 The Spectral Project Authors (https://github.com/productiontype/Spectral)",
    source: "https://github.com/productiontype/Spectral",
    licenseFile: "OFL-Spectral.txt",
  },
  {
    name: "Spectral",
    detail: "weights 400/400 italic/600/700 (latin, latin-ext)",
    copyright:
      "Copyright 2017 The Spectral Project Authors (https://github.com/productiontype/Spectral)",
    source: "https://github.com/productiontype/Spectral",
    licenseFile: "OFL-Spectral.txt",
  },
  {
    name: "Spectral SC",
    detail: "weight 700 (latin, latin-ext)",
    copyright:
      "Copyright 2017 The Spectral Project Authors (https://github.com/productiontype/Spectral)",
    source: "https://github.com/productiontype/Spectral",
    licenseFile: "OFL-Spectral.txt",
  },
  {
    name: "Noto Serif",
    detail: "Greek subset, weight 400 (used as Greek fallback)",
    copyright:
      "Copyright 2022 The Noto Project Authors (https://github.com/notofonts/latin-greek-cyrillic)",
    source: "https://github.com/notofonts/latin-greek-cyrillic",
    licenseFile: "OFL-NotoSerif.txt",
  },
] as const;

const STANDARD_MIT_TEXT = `Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.`;

const NO_BINARY_ATTRIBUTION_LICENSES = new Set([
  "Zlib",
  "CC0-1.0",
  "Unlicense",
  "Unlicense OR MIT",
  "MIT OR Unlicense",
  "Unlicense/MIT",
  "MIT/Unlicense",
]);

const MIT_ELECTABLE_LICENSES = new Set([
  "MIT",
  "MIT OR Apache-2.0",
  "Apache-2.0 OR MIT",
  "MIT/Apache-2.0",
  "Apache-2.0/MIT",
  "MIT / Apache-2.0",
  "Apache-2.0 / MIT",
  "(MIT OR Apache-2.0) AND Unicode-3.0",
]);

function isProcMacroOnly(pkg: CargoPackage & { targets?: CargoTarget[] }): boolean {
  const kinds = (pkg.targets ?? []).flatMap((target) => target.kind);
  return (
    kinds.includes("proc-macro") &&
    !kinds.includes("lib") &&
    !kinds.includes("rlib")
  );
}

function findMatchingFiles(dir: string, predicate: (name: string) => boolean): string[] {
  if (!fs.existsSync(dir)) {
    return [];
  }
  return fs
    .readdirSync(dir)
    .filter((entry) => predicate(entry))
    .sort((a, b) => a.localeCompare(b));
}

function readFirstExisting(dir: string, candidates: string[]): string | null {
  for (const candidate of candidates) {
    const full = path.join(dir, candidate);
    if (fs.existsSync(full) && fs.statSync(full).isFile()) {
      return fs.readFileSync(full, "utf8").replace(/\r\n/g, "\n").trim();
    }
  }
  return null;
}

function extractCopyrightLines(licenseText: string): string[] {
  const out: string[] = [];
  for (const rawLine of licenseText.split("\n")) {
    const line = rawLine.trim();
    if (!line) {
      continue;
    }
    const lower = line.toLowerCase();
    if (
      lower.includes("the above copyright notice") ||
      lower.includes("authors or copyright holders") ||
      lower.includes("copyright and permission notice") ||
      lower.includes("copyright holder")
    ) {
      continue;
    }
    if (lower.startsWith("copyright") || line.includes("©")) {
      out.push(line);
    }
  }
  return out;
}

function formatCrateHeader(pkg: CargoPackage): string {
  const url = pkg.repository || pkg.homepage || "";
  return url ? `${pkg.name} ${pkg.version} (${url})` : `${pkg.name} ${pkg.version}`;
}

function main(): void {
  const rawMetadata = execFileSync(
    "cargo",
    [
      "metadata",
      "--format-version=1",
      "--filter-platform",
      "wasm32-unknown-unknown",
    ],
    {
      cwd: REPO_ROOT,
      encoding: "utf8",
      maxBuffer: 64 * 1024 * 1024,
    },
  );

  const meta = JSON.parse(rawMetadata) as CargoMetadata & {
    packages: Array<CargoPackage & { targets?: CargoTarget[] }>;
  };

  const pkgById = new Map(meta.packages.map((pkg) => [pkg.id, pkg]));
  const nodeById = new Map(meta.resolve.nodes.map((node) => [node.id, node]));
  const workspaceIds = new Set(meta.workspace_members);

  const rootPkg = meta.packages.find((pkg) => pkg.name === "ygo-psct-wasm");
  if (!rootPkg) {
    throw new Error("Could not locate ygo-psct-wasm in cargo metadata.");
  }

  const visited = new Set<string>();
  const stack: string[] = [rootPkg.id];
  while (stack.length > 0) {
    const currentId = stack.pop();
    if (!currentId || visited.has(currentId)) {
      continue;
    }
    visited.add(currentId);

    const node = nodeById.get(currentId);
    if (!node) {
      continue;
    }
    for (const dep of node.deps) {
      const hasNormalDep = (dep.dep_kinds ?? []).some(
        (dk) => dk.kind === null,
      );
      if (!hasNormalDep) {
        continue;
      }
      const depPkg = pkgById.get(dep.pkg);
      if (!depPkg || isProcMacroOnly(depPkg)) {
        continue;
      }
      stack.push(dep.pkg);
    }
  }

  const runtimeCrates = Array.from(visited)
    .filter((id) => !workspaceIds.has(id))
    .map((id) => pkgById.get(id))
    .filter((pkg): pkg is CargoPackage & { targets?: CargoTarget[] } =>
      Boolean(pkg),
    )
    .sort((a, b) =>
      a.name === b.name
        ? a.version.localeCompare(b.version)
        : a.name.localeCompare(b.name),
    );

  const mitEntries: Array<{ header: string; notice: string }> = [];
  const unicodeGroups = new Map<string, string[]>();
  const otherEntries: Array<{
    header: string;
    license: string;
    texts: string[];
  }> = [];

  for (const pkg of runtimeCrates) {
    const license = (pkg.license ?? "").trim();
    if (NO_BINARY_ATTRIBUTION_LICENSES.has(license)) {
      continue;
    }

    const crateDir = path.dirname(pkg.manifest_path);
    const hasMit = MIT_ELECTABLE_LICENSES.has(license);
    const hasUnicode =
      license === "Unicode-3.0" ||
      license === "(MIT OR Apache-2.0) AND Unicode-3.0";

    if (hasMit) {
      const mitText = readFirstExisting(crateDir, [
        "LICENSE-MIT",
        "LICENSE-MIT.txt",
        "LICENSE-MIT.md",
        "LICENSE",
        "LICENSE.txt",
        "LICENSE.md",
        "COPYING",
      ]);
      const copyrightLines = mitText ? extractCopyrightLines(mitText) : [];
      let notice: string;
      if (copyrightLines.length > 0) {
        notice = copyrightLines.join("; ");
      } else if (pkg.authors && pkg.authors.length > 0) {
        notice = `Copyright (c) ${pkg.authors.join(", ")}`;
      } else {
        notice = `Copyright (c) ${pkg.name} contributors`;
      }
      mitEntries.push({ header: formatCrateHeader(pkg), notice });
    }

    if (hasUnicode) {
      const unicodeText = readFirstExisting(crateDir, [
        "LICENSE-UNICODE",
        "LICENSE-UNICODE.txt",
        "LICENSE",
        "LICENSE.txt",
      ]);
      if (!unicodeText) {
        throw new Error(
          `Missing Unicode-3.0 license file for ${pkg.name} ${pkg.version}`,
        );
      }
      const existing = unicodeGroups.get(unicodeText) ?? [];
      existing.push(formatCrateHeader(pkg));
      unicodeGroups.set(unicodeText, existing);
    }

    if (!hasMit && !hasUnicode) {
      const files = findMatchingFiles(
        crateDir,
        (name) =>
          /licen|copying|notice/i.test(name) &&
          fs.statSync(path.join(crateDir, name)).isFile(),
      );
      const texts = files.map((fileName) => {
        const body = fs
          .readFileSync(path.join(crateDir, fileName), "utf8")
          .replace(/\r\n/g, "\n")
          .trim();
        return `--- ${fileName} ---\n${body}`;
      });
      otherEntries.push({
        header: formatCrateHeader(pkg),
        license: license || "UNKNOWN",
        texts,
      });
    }
  }

  const lines: string[] = [
    "THIRD-PARTY SOFTWARE NOTICES AND INFORMATION",
    "============================================",
    "",
    "YGOCardCompiler is licensed under the GNU Affero General Public License v3.0",
    "(AGPL-3.0-only). See /LICENSE.txt and https://github.com/jjangsangy/YGOCardCompiler.",
    "",
    "-------------------------------------------------------------------------------",
    "1. INCORPORATED & UPSTREAM AGPL-3.0 COMPONENTS",
    "-------------------------------------------------------------------------------",
    "",
    "- yugilife (https://github.com/alixsep/yugilife)",
    "  Author: Alixsep",
    "  License: AGPL-3.0-only",
    "  Scope: Series-10 card color-grading engine, bevel renderer, SVG/WebP data,",
    "  and Series-10 frame/orb/icon assets (ported/modified 2026-10-28 to 2026-11-06).",
    "",
    "- Project Ignis (CardScripts, Distribution, DeltaBagooska)",
    "  https://github.com/ProjectIgnis/CardScripts",
    "  https://github.com/ProjectIgnis/Distribution",
    "  https://github.com/ProjectIgnis/DeltaBagooska",
    "  Copyright (C) 2020-2025 Project Ignis contributors",
    "  License: AGPL-3.0",
    "  Scope: Archetype/string tables ingested into cards-index.bin and Lua test excerpts.",
    "",
    "-------------------------------------------------------------------------------",
    "1B. FRONTEND RUNTIME JAVASCRIPT DEPENDENCIES — MIT LICENSE",
    "-------------------------------------------------------------------------------",
    "",
    "- fzstd (https://github.com/101arrowz/fzstd)",
    "  Copyright (c) 2020 Arjun Barrett",
    "  License: MIT (see MIT License Text below)",
    "  Scope: Client-side Zstandard decompression for .wasm.zst and cards-index.bin.zst.",
    "",
    "-------------------------------------------------------------------------------",
    `2. COMPILED WEBASSEMBLY RUST DEPENDENCIES — MIT LICENSE (${mitEntries.length} crates)`,
    "-------------------------------------------------------------------------------",
    "",
    "The following crates are linked into the WebAssembly bundle under the MIT License",
    "(for dual-licensed MIT/Apache-2.0 crates, the MIT License is elected):",
    "",
  ];

  for (const entry of mitEntries) {
    lines.push(`- ${entry.header}`);
    lines.push(`  ${entry.notice}`);
  }

  lines.push("", "MIT License Text:", "", STANDARD_MIT_TEXT, "");

  lines.push(
    "-------------------------------------------------------------------------------",
    "1C. BUNDLED WEB FONTS — SIL OPEN FONT LICENSE 1.1",
    "-------------------------------------------------------------------------------",
    "",
  );
  for (const font of BUNDLED_FONTS) {
    lines.push(
      `- ${font.name} (${font.detail})`,
      `  ${font.copyright}`,
      `  Source: ${font.source}`,
      "  License: SIL Open Font License, Version 1.1",
    );
  }
  const seenFontLicenseFiles = new Set<string>();
  for (const font of BUNDLED_FONTS) {
    if (seenFontLicenseFiles.has(font.licenseFile)) {
      continue;
    }
    seenFontLicenseFiles.add(font.licenseFile);
    const licensePath = path.join(FONTS_DIR, font.licenseFile);
    const body = fs
      .readFileSync(licensePath, "utf8")
      .replace(/\r\n/g, "\n")
      .trim();
    lines.push("", `--- web/public/fonts/${font.licenseFile} ---`, body, "");
  }
  lines.push("");

  if (unicodeGroups.size > 0) {
    const totalUnicodeCrates = Array.from(unicodeGroups.values()).reduce(
      (sum, list) => sum + list.length,
      0,
    );
    lines.push(
      "-------------------------------------------------------------------------------",
      `3. COMPILED WEBASSEMBLY RUST DEPENDENCIES — UNICODE-3.0 (${totalUnicodeCrates} crates)`,
      "-------------------------------------------------------------------------------",
      "",
    );
    for (const [text, crateHeaders] of unicodeGroups.entries()) {
      lines.push("Applies to:");
      for (const header of crateHeaders) {
        lines.push(`- ${header}`);
      }
      lines.push("", text, "");
    }
  }

  if (otherEntries.length > 0) {
    lines.push(
      "-------------------------------------------------------------------------------",
      `4. OTHER COMPILED WEBASSEMBLY RUST DEPENDENCIES (${otherEntries.length} crates)`,
      "-------------------------------------------------------------------------------",
      "",
    );
    for (const entry of otherEntries) {
      lines.push(`- ${entry.header} [${entry.license}]`);
      if (entry.texts.length > 0) {
        lines.push("", ...entry.texts, "");
      }
    }
  }

  fs.writeFileSync(OUTPUT_PATH, `${lines.join("\n").trimEnd()}\n`, "utf8");
  console.log(
    `Generated ${path.relative(REPO_ROOT, OUTPUT_PATH)} (${mitEntries.length} MIT, ${Array.from(unicodeGroups.values()).reduce((s, l) => s + l.length, 0)} Unicode-3.0, ${otherEntries.length} other crates).`,
  );
}

main();
