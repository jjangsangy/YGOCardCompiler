import assert from "node:assert/strict";
import fs from "node:fs";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import vm from "node:vm";
import {
  BOOT_ERROR_USER_MESSAGE,
  sanitizeBootErrorMessage,
} from "../src/boot-error.ts";

const INDEX_HTML_PATH = fileURLToPath(
  new URL("../index.html", import.meta.url),
);
const DIST_INDEX_HTML_PATH = fileURLToPath(
  new URL("../dist/index.html", import.meta.url),
);
const DIST_404_HTML_PATH = fileURLToPath(
  new URL("../dist/404.html", import.meta.url),
);
const MAIN_TS_PATH = fileURLToPath(new URL("../src/main.ts", import.meta.url));

function extractBootModuleScript(html: string): string {
  const scripts = Array.from(html.matchAll(/<script>([\s\S]*?)<\/script>/g)).map(
    (match) => match[1],
  );
  const script = scripts.find((source) =>
    source.includes("recoverFromModuleLoadFailure"),
  );
  assert.ok(script, "index.html must include inline module recovery script");
  return script;
}

function flushPromises(): Promise<void> {
  return new Promise((resolve) => {
    setTimeout(resolve, 0);
  });
}

function createBootRecoveryEnv(options: {
  confirmControllerChange: boolean;
  html?: string;
  online?: boolean;
}) {
  const reloads: string[] = [];
  const unregisters: string[] = [];
  const deletedCaches: string[] = [];
  const timers: Array<() => void> = [];
  const controllerListeners = new Set<() => void>();
  const sessionMap = new Map<string, string>();
  const elements = new Map<string, Record<string, unknown>>();
  const elementListeners = new Map<string, Array<() => void>>();
  const makeElement = (id?: string) => ({
    dataset: {},
    hidden: false,
    textContent: "",
    addEventListener: (type: string, listener: () => void) => {
      if (!id || type !== "click") return;
      const list = elementListeners.get(id) ?? [];
      list.push(listener);
      elementListeners.set(id, list);
    },
    removeAttribute: () => {},
    setAttribute: () => {},
    style: {},
  });
  for (const id of [
    "app-loader",
    "app-loader-progress-stage",
    "app-loader-error",
    "app-loader-error-msg",
    "app-loader-retry-btn",
    "app-loader-home-link",
  ]) {
    elements.set(id, makeElement(id));
  }
  const registrations: Array<Record<string, unknown>> = [];
  const waitingWorker = {
    postMessage(message: unknown) {
      assert.equal((message as { type?: string }).type, "SKIP_WAITING");
      if (options.confirmControllerChange) {
        for (const listener of [...controllerListeners]) {
          listener();
        }
      }
    },
  };
  const registration = {
    waiting: waitingWorker,
    unregister: async () => {
      unregisters.push("unregister");
      const index = registrations.indexOf(registration);
      if (index >= 0) registrations.splice(index, 1);
      return true;
    },
  };
  registrations.push(registration);

  const serviceWorker = {
    getRegistrations: async () => [...registrations],
    addEventListener: (type: string, listener: () => void) => {
      if (type === "controllerchange") controllerListeners.add(listener);
    },
    removeEventListener: (type: string, listener: () => void) => {
      if (type === "controllerchange") controllerListeners.delete(listener);
    },
  };
  const windowObject: Record<string, unknown> = {
    sessionStorage: {
      getItem: (key: string) => sessionMap.get(key) ?? null,
      setItem: (key: string, value: string) => {
        sessionMap.set(key, String(value));
      },
      removeItem: (key: string) => {
        sessionMap.delete(key);
      },
    },
    location: {
      reload: () => {
        reloads.push("reload");
      },
      href: "http://localhost:8080/studio",
      pathname: "/studio",
      search: "",
      hash: "",
    },
    setTimeout: (fn: () => void) => {
      timers.push(fn);
      return timers.length;
    },
    clearTimeout: () => {},
    caches: {
      keys: async () => [
        "ygo-shell-v1-old",
        "ygo-wasm-assets-v1",
        "ygo-data-v1",
        "ygo-static-assets-v1",
      ],
      delete: async (key: string) => {
        deletedCaches.push(key);
        return true;
      },
    },
  };
  const documentObject = {
    documentElement: { dataset: {} },
    getElementById: (id: string) => elements.get(id) ?? null,
    addEventListener: () => {},
  };
  const context = {
    window: windowObject,
    document: documentObject,
    navigator: { serviceWorker, onLine: options.online !== false },
    console,
  };
  windowObject.window = windowObject;
  const html =
    options.html ?? fs.readFileSync(INDEX_HTML_PATH, "utf8");
  vm.runInNewContext(extractBootModuleScript(html), context, {
    filename: "index-inline-recovery.js",
  });
  return {
    windowObject,
    elements,
    reloads,
    unregisters,
    deletedCaches,
    timers,
    click: (id: string) => {
      for (const listener of [...(elementListeners.get(id) ?? [])]) {
        listener();
      }
    },
    flush: async () => {
      for (let i = 0; i < 10; i += 1) await flushPromises();
    },
  };
}

describe("Inline module-load recovery", () => {
  it("reloads only after a confirmed controllerchange without purging caches", async () => {
    const env = createBootRecoveryEnv({ confirmControllerChange: true });
    const moduleError = env.windowObject.__YGO_BOOT_MODULE_ERROR__ as () => void;
    moduleError();
    await env.flush();
    assert.equal(env.reloads.length, 1);
    assert.equal(env.unregisters.length, 0);
    assert.deepEqual(env.deletedCaches, []);
    const errorMsg = env.elements.get("app-loader-error-msg") as {
      textContent: string;
    };
    assert.equal(
      errorMsg.textContent,
      "Failed to load the app. Please refresh or click Retry.",
    );
    assert.equal(/cards-index|WASM|snapshot|HTTP/i.test(errorMsg.textContent), false);
  });

  it("retries a fresh cache-busting boot without unregistering or deleting caches when the waiting worker never activates", async () => {
    const env = createBootRecoveryEnv({ confirmControllerChange: false });
    const moduleError = env.windowObject.__YGO_BOOT_MODULE_ERROR__ as () => void;
    moduleError();
    await env.flush();
    assert.equal(env.reloads.length, 0, "must wait for the bounded waiting-worker timeout first");
    assert.ok(env.timers.length >= 1, "waiting branch must schedule a bounded timeout");
    env.timers[env.timers.length - 1]();
    await env.flush();
    assert.equal(env.reloads.length, 1);
    assert.equal(
      env.unregisters.length,
      0,
      "transient module-load failure must never unregister the Service Worker",
    );
    assert.deepEqual(
      env.deletedCaches,
      [],
      "transient module-load failure must never delete valid shell/WASM caches",
    );
    const location = env.windowObject.location as { href: string };
    assert.ok(
      location.href.includes("__ygo_reload="),
      "online retry must use a cache-busting fresh boot URL",
    );
  });

  it("keeps the offline error UI usable without unregistering or deleting caches", async () => {
    const env = createBootRecoveryEnv({
      confirmControllerChange: false,
      online: false,
    });
    const moduleError = env.windowObject.__YGO_BOOT_MODULE_ERROR__ as () => void;
    moduleError();
    await env.flush();
    assert.equal(env.reloads.length, 0, "offline failures must not reload");
    assert.equal(env.unregisters.length, 0);
    assert.deepEqual(env.deletedCaches, []);
    const errorMsg = env.elements.get("app-loader-error-msg") as {
      textContent: string;
    };
    assert.equal(
      errorMsg.textContent,
      "Failed to load the app. Please refresh or click Retry.",
    );
    assert.equal(
      (env.elements.get("app-loader-error") as { hidden?: boolean }).hidden,
      false,
      "offline error UI must stay visible and usable",
    );
    env.click("app-loader-retry-btn");
    await env.flush();
    assert.equal(env.reloads.length, 0);
    assert.equal(env.unregisters.length, 0);
    assert.deepEqual(env.deletedCaches, []);
  });
});

describe("Built production HTML module-load recovery", () => {
  it("retains the module error hook in dist/index.html and dist/404.html and recovers from a missing chunk", async () => {
    for (const [label, htmlPath] of [
      ["dist/index.html", DIST_INDEX_HTML_PATH],
      ["dist/404.html", DIST_404_HTML_PATH],
    ] as const) {
      assert.ok(
        fs.existsSync(htmlPath),
        `${label} must exist (run bun run build before tests)`,
      );
      const html = fs.readFileSync(htmlPath, "utf8");
      const moduleTags = Array.from(
        html.matchAll(
          /<script\b(?=[^>]*\btype=["']module["'])(?=[^>]*\bsrc=)[^>]*>\s*<\/script>/gi,
        ),
      ).map((match) => match[0]);
      const hookedTag = moduleTags.find((tag) =>
        /\bonerror\s*=\s*["']window\.__YGO_BOOT_MODULE_ERROR__\s*&&\s*window\.__YGO_BOOT_MODULE_ERROR__\(\)["']/.test(
          tag,
        ),
      );
      assert.ok(
        hookedTag,
        `${label} must retain the module-load error hook on the module script tag: ${moduleTags.join(" | ")}`,
      );
      assert.ok(
        /\bsrc\s*=\s*["']\/assets\/[^"']+\.js["']/.test(hookedTag),
        `${label} module script hook must be on the built asset chunk tag`,
      );
      const recoveryDefIndex = html.indexOf(
        "window.__YGO_BOOT_MODULE_ERROR__ =",
      );
      const moduleTagIndex = html.indexOf(hookedTag);
      assert.ok(recoveryDefIndex !== -1, `${label} must define the recovery hook`);
      assert.ok(
        recoveryDefIndex < moduleTagIndex,
        `${label} must define the recovery hook before the module chunk tag so a fast missing-chunk error cannot race`,
      );
      const onerrorMatch = hookedTag.match(/\bonerror\s*=\s*"([^"]*)"/);
      assert.ok(onerrorMatch, `${label} must expose the onerror handler`);

      const env = createBootRecoveryEnv({
        confirmControllerChange: true,
        html,
      });
      assert.equal(
        typeof env.windowObject.__YGO_BOOT_MODULE_ERROR__,
        "function",
        `${label} must define the module error recovery function before the module chunk loads`,
      );
      vm.runInNewContext(onerrorMatch[1], {
        window: env.windowObject,
      });
      await env.flush();
      const errorMsg = env.elements.get("app-loader-error-msg") as {
        textContent: string;
      };
      assert.equal(
        errorMsg.textContent,
        "Failed to load the app. Please refresh or click Retry.",
        `${label} missing module chunk must render the friendly error UI instead of spinning forever`,
      );
      assert.equal(
        env.elements.get("app-loader-error") &&
          (env.elements.get("app-loader-error") as { hidden?: boolean }).hidden,
        false,
        `${label} error box must be visible after a module load failure`,
      );
      assert.equal(
        env.elements.get("app-loader") &&
          (env.elements.get("app-loader") as { dataset?: Record<string, string> })
            .dataset?.state,
        "error",
        `${label} loader must leave the loading state`,
      );
    }
  });
});

describe("User-facing boot error copy", () => {
  it("maps raw WASM/index/snapshot/HTTP diagnostics to friendly copy", () => {
    for (const raw of [
      "Invalid cards-index.bin header (expected snapshot v3)",
      "Received invalid WASM binary payload",
      "Failed to fetch WASM analyzer (HTTP 503)",
      "Failed to fetch cards-index.bin (HTTP 404)",
    ]) {
      const sanitized = sanitizeBootErrorMessage(raw);
      assert.equal(sanitized, BOOT_ERROR_USER_MESSAGE);
      assert.equal(
        /cards-index|WASM|snapshot|HTTP|\.bin/i.test(sanitized),
        false,
        `friendly message must not expose developer diagnostics: ${sanitized}`,
      );
    }
    assert.equal(
      sanitizeBootErrorMessage(
        "Failed to load the app. Please refresh or click Retry.",
      ),
      "Failed to load the app. Please refresh or click Retry.",
    );
  });

  it("logs detailed boot errors to the console while rendering only friendly UI copy", () => {
    const mainTs = fs.readFileSync(MAIN_TS_PATH, "utf8");
    assert.equal(
      mainTs.includes("err instanceof Error && err.message"),
      false,
      "boot catches must not pass raw Error.message to setLoaderVisualState",
    );
    assert.ok(
      mainTs.includes('console.error("[YGOCardCompiler] Boot failed:", err)'),
      "detailed boot error must still be logged to the console",
    );
    assert.ok(
      mainTs.includes('setLoaderVisualState("error", BOOT_ERROR_USER_MESSAGE)'),
      "boot failures must render the friendly user-facing copy",
    );
    assert.ok(
      mainTs.includes("sanitizeBootErrorMessage(errorMessage)"),
      "setLoaderVisualState must sanitize any error message before rendering",
    );
  });
});
