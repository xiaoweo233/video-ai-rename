// Cooperative cancellation used by the TSX queue pipeline (AI fetch, timers, native transcription).

export class CancelledError extends Error {
  constructor(message = "已取消") {
    super(message);
    this.name = "CancelledError";
  }
}

export interface CancelToken {
  cancelled: boolean;
  cancelledAt?: string;
  listeners: Set<() => void>;
}

export function createCancelToken(): CancelToken {
  return { cancelled: false, listeners: new Set() };
}

export function isCancelled(token: CancelToken): boolean {
  return token.cancelled;
}

export function checkCancelled(token: CancelToken): void {
  if (token.cancelled) throw new CancelledError();
}

export function cancelToken(token: CancelToken, reason = "用户取消"): void {
  if (token.cancelled) return;
  token.cancelled = true;
  token.cancelledAt = reason;
  const listeners = Array.from(token.listeners);
  token.listeners.clear();
  for (const listener of listeners) {
    try {
      listener();
    } catch {
      // A listener failing must not stop the others from being told.
    }
  }
}

export function onCancel(token: CancelToken, listener: () => void): () => void {
  if (token.cancelled) {
    listener();
    return () => {};
  }
  token.listeners.add(listener);
  return () => token.listeners.delete(listener);
}

export function delay(ms: number, token: CancelToken): Promise<void> {
  return new Promise((resolve, reject) => {
    if (token.cancelled) {
      reject(new CancelledError());
      return;
    }
    let done = false;
    let off = () => {};
    const timer = setTimeout(() => {
      if (done) return;
      done = true;
      off();
      resolve();
    }, ms);
    off = onCancel(token, () => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      reject(new CancelledError());
    });
  });
}

/** Waits for `promise`, rejecting on cancellation or after `timeoutMs`. The underlying work is ignored once settled. */
export function raceToken<T>(
  promise: Promise<T>,
  token: CancelToken,
  timeoutMs?: number,
  timeoutMessage = "请求超时",
): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    if (token.cancelled) {
      reject(new CancelledError());
      return;
    }
    let settled = false;
    let timer: number | null = null;
    let off = () => {};
    const finish = (fn: () => void) => {
      if (settled) return;
      settled = true;
      if (timer !== null) clearTimeout(timer);
      off();
      fn();
    };
    off = onCancel(token, () => finish(() => reject(new CancelledError())));
    if (timeoutMs !== undefined && timeoutMs > 0) {
      timer = setTimeout(() => finish(() => reject(new Error(timeoutMessage))), timeoutMs);
    }
    promise.then(
      (value) => finish(() => resolve(value)),
      (error) => finish(() => reject(error)),
    );
  });
}
