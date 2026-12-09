/**
 * Calls a callback the page gave. What it throws is thrown again on a task of its own, where it
 * reaches the page's error handling without stopping the preview from updating its own state.
 */
export function invokeCallback<TArgs extends unknown[]>(
  callback: ((...args: TArgs) => void) | null | undefined,
  ...args: TArgs
): void {
  try {
    callback?.(...args);
  } catch (error) {
    setTimeout(() => {
      throw error;
    });
  }
}
