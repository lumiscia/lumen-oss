/**
 * Calls a callback the page gave, on the object it came from. What it throws is thrown again on a
 * task of its own, where it reaches the page's error handling without stopping the preview from
 * updating its own state.
 */
export function invokeCallback<TThis, TArgs extends unknown[]>(
  owner: TThis,
  callback: ((this: TThis, ...args: TArgs) => void) | null | undefined,
  ...args: TArgs
): void {
  try {
    callback?.apply(owner, args);
  } catch (error) {
    setTimeout(() => {
      throw error;
    });
  }
}
