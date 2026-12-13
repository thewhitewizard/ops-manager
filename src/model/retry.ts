const RETRY_DELAY_MS = 1500;

/** Tries a second time before giving up: slow connections fail now and then. */
export async function withRetry<T>(action: () => Promise<T>, delay = RETRY_DELAY_MS): Promise<T> {
  try {
    return await action();
  } catch {
    await new Promise((resolve) => setTimeout(resolve, delay));
    return action();
  }
}
