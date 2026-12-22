export const UPDATE_ADOPTION_STORAGE_KEY = "ygo:pwa-update-adopted";

export interface UpdateAdoptionStorage {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
  removeItem(key: string): void;
}

function resolveStorage(
  storage?: UpdateAdoptionStorage | null,
): UpdateAdoptionStorage | null {
  if (storage !== undefined) {
    return storage;
  }
  if (typeof window === "undefined") {
    return null;
  }
  try {
    return window.sessionStorage;
  } catch {
    return null;
  }
}

export function hasAdoptedUpdateRelease(
  releaseId: string,
  storage?: UpdateAdoptionStorage | null,
): boolean {
  try {
    return (
      resolveStorage(storage)?.getItem(UPDATE_ADOPTION_STORAGE_KEY) === releaseId
    );
  } catch {
    return false;
  }
}

export function setAdoptedUpdateRelease(
  releaseId: string,
  storage?: UpdateAdoptionStorage | null,
): void {
  try {
    resolveStorage(storage)?.setItem(UPDATE_ADOPTION_STORAGE_KEY, releaseId);
  } catch {
    // Ignore private-mode storage failures.
  }
}

export function clearAdoptedUpdateRelease(
  storage?: UpdateAdoptionStorage | null,
): void {
  try {
    resolveStorage(storage)?.removeItem(UPDATE_ADOPTION_STORAGE_KEY);
  } catch {
    // Ignore private-mode storage failures.
  }
}
