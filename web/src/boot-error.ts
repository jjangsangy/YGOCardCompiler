export const BOOT_ERROR_USER_MESSAGE =
  "Please check your connection and try again.";

const FRIENDLY_BOOT_ERROR_MESSAGES: ReadonlySet<string> = new Set([
  BOOT_ERROR_USER_MESSAGE,
  "Failed to load the app. Please refresh or click Retry.",
]);

export function sanitizeBootErrorMessage(message?: string): string {
  if (typeof message === "string" && FRIENDLY_BOOT_ERROR_MESSAGES.has(message)) {
    return message;
  }
  return BOOT_ERROR_USER_MESSAGE;
}
