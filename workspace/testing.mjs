import { run } from "./start.mjs";

export function check(condition, message) {
  if (!condition) throw new Error(message);
}

/** Runs code that must succeed. */
export async function succeed(code, options) {
  const result = await run(code, options);
  check(
    !result.stopped && result.error === null,
    `failed: ${JSON.stringify({ ...result, files: 0 })}`,
  );
  return result;
}
