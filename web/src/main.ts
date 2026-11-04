import initWasm, { mount_dioxus_app } from "./pkg/ygo_psct_wasm.js";
import {
  ensureArtServiceWorkerReady,
  loadIndexBinWithCache,
  loadLocalPopularityWithCache,
  registerYgoStorageBridge,
} from "./storage-cache";

async function bootstrapDioxusApp(): Promise<void> {
  registerYgoStorageBridge();
  void loadIndexBinWithCache(false).catch(() => {});
  void loadLocalPopularityWithCache().catch(() => {});
  await initWasm();
  mount_dioxus_app();
  void ensureArtServiceWorkerReady();
}

void bootstrapDioxusApp();
