import { spawn } from "node:child_process";
import process from "node:process";
import type { Readable, Writable } from "node:stream";

const STDERR_TAIL_CHARS = 16_384;

/** `lumen` exited with a failure: a non-zero code, or a signal. */
export class LumenCliError extends Error {
  /** The exit code, or `null` when a signal ended the process. */
  readonly exitCode: number | null;
  /** The signal that ended the process, such as `"SIGTERM"`, or `null` when it exited. */
  readonly signal: string | null;
  /** The end of what `lumen` wrote to stderr. */
  readonly stderr: string;

  constructor(exitCode: number | null, signal: string | null, stderr: string) {
    const how = signal === null ? `exited with code ${exitCode}` : `was stopped by ${signal}`;
    super(`lumen ${how}${stderr.trim() === "" ? "" : `:\n${stderr.trim()}`}`);
    this.name = "LumenCliError";
    this.exitCode = exitCode;
    this.signal = signal;
    this.stderr = stderr;
  }
}

export interface RunOptions {
  /** Keeps stdout for the caller only, instead of also passing it through. */
  readonly captureStdout?: boolean | undefined;
  readonly quiet?: boolean | undefined;
  readonly signal?: AbortSignal | undefined;
}

export interface RunResult {
  readonly exitCode: number | null;
  readonly signal: string | null;
  readonly stdout: string;
  readonly stderr: string;
}

/**
 * Runs `binary` with `input` as its stdin and resolves when it has exited, whatever the status.
 * Rejects when it can't start, or when `options.signal` aborts.
 */
export function run(
  binary: string,
  args: readonly string[],
  input: string,
  options: RunOptions,
): Promise<RunResult> {
  const { captureStdout = false, quiet = false, signal } = options;
  return new Promise((resolve, reject) => {
    if (signal?.aborted) {
      reject(signal.reason);
      return;
    }

    const child = spawn(binary, args, { stdio: "pipe" });
    let stdout = "";
    let stderr = "";

    child.stdout.setEncoding("utf8").on("data", (chunk: string) => {
      stdout += chunk;
    });
    child.stderr.setEncoding("utf8").on("data", (chunk: string) => {
      stderr = (stderr + chunk).slice(-STDERR_TAIL_CHARS);
      // The cut can fall inside a surrogate pair.
      if (/^[\uDC00-\uDFFF]/.test(stderr)) {
        stderr = stderr.slice(1);
      }
    });
    const stopForwarding = [
      ...(quiet || captureStdout ? [] : [forward(child.stdout, process.stdout)]),
      ...(quiet ? [] : [forward(child.stderr, process.stderr)]),
    ];

    // The binary can exit before reading all of its input; its exit status says what happened.
    child.stdin.on("error", () => {});
    child.stdin.end(input);

    const abort = () => {
      child.kill();
    };
    signal?.addEventListener("abort", abort, { once: true });

    const finished = () => {
      signal?.removeEventListener("abort", abort);
      for (const stop of stopForwarding) {
        stop();
      }
    };

    child.on("error", (error) => {
      finished();
      reject(new Error(`could not run ${binary}: ${error.message}`, { cause: error }));
    });
    child.on("close", (exitCode, exitSignal) => {
      finished();
      if (signal?.aborted) {
        reject(signal.reason);
      } else {
        resolve({ exitCode, signal: exitSignal, stdout, stderr });
      }
    });
  });
}

/**
 * Writes what `from` reads to `to`, pausing `from` while `to` is full instead of queueing the
 * output for a slow reader. A `to` that fails, such as a closed pipe, is no longer written to,
 * and `from` keeps flowing. Returns a function that stops forwarding.
 */
function forward(from: Readable, to: Writable): () => void {
  let waitingForDrain = false;
  let writing = 0;
  let stopped = false;
  const resume = () => {
    waitingForDrain = false;
    from.resume();
  };
  const stopWriting = () => {
    from.off("data", write);
    to.off("drain", resume);
    resume();
  };
  // A failed write calls back before `to` emits its error, so the listener stays a tick longer.
  const release = () => {
    if (stopped && writing === 0) {
      setImmediate(() => to.off("error", stopWriting));
    }
  };
  const written = () => {
    writing -= 1;
    release();
  };
  function write(chunk: string) {
    writing += 1;
    if (!to.write(chunk, written) && !waitingForDrain) {
      waitingForDrain = true;
      from.pause();
      to.once("drain", resume);
    }
  }
  from.on("data", write);
  to.on("error", stopWriting);
  return () => {
    stopped = true;
    from.off("data", write);
    to.off("drain", resume);
    release();
  };
}
