import initWasm, { mount_dioxus_app } from "./pkg/ygo_psct_wasm.js";
import {
  ensureArtServiceWorkerReady,
  registerYgoStorageBridge,
} from "./storage-cache";

async function bootstrapDioxusApp(): Promise<void> {
  registerYgoStorageBridge();
  void ensureArtServiceWorkerReady();
  await initWasm();
  mount_dioxus_app();
}

void bootstrapDioxusApp();
