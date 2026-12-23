// Starts the closed workspace the way the app does in src-tauri/src/workspace.rs. The tests use it on
// every system.
import { decode, encode } from "./frames.mjs";
// The security boundary, used by the app as well. The process starts in the workspace folder and
// "--allow-read=." opens only that: a comma in a full path would split it into two permissions.
// The memory limit counts pages of 64 KiB, which makes 1 GiB for Python.
import DENO_ARGUMENTS from "./deno-arguments.json" with { type: "json" };

const folder = decodeURIComponent(new URL(".", import.meta.url).pathname)
  .replace(/^\/([A-Za-z]:)/, "$1");

/** Resolves to `{ output, error, files }`, or `{ stopped: true }` when the time is over. */
export async function run(code, { files = {}, seconds = 60 } = {}) {
  const frame = encode({ code }, files);
  const child = new Deno.Command(Deno.execPath(), {
    args: DENO_ARGUMENTS,
    cwd: folder,
    clearEnv: true,
    // Windows programs need SystemRoot to start at all.
    env: Deno.build.os === "windows" ? { SystemRoot: Deno.env.get("SystemRoot") } : {},
    stdin: "piped",
    stdout: "piped",
    stderr: "piped",
  }).spawn();
  let stopped = false;
  const timer = setTimeout(() => {
    stopped = true;
    child.kill("SIGKILL");
  }, seconds * 1000);
  const send = async () => {
    const writer = child.stdin.getWriter();
    await writer.write(frame);
    await writer.close();
  };
  let sendError = null;
  const [, result] = await Promise.all([
    send().catch((error) => {
      sendError = error;
    }),
    child.output(),
  ]);
  clearTimeout(timer);
  if (stopped) return { stopped: true };
  if (!result.success) {
    const reason = new TextDecoder().decode(result.stderr);
    throw new Error(`workspace ended with ${result.code}: ${reason}`, { cause: sendError });
  }
  if (sendError) throw sendError;
  const { header: { output, error }, files: written } = decode(result.stdout);
  if (typeof output !== "string" || (error !== null && typeof error !== "string")) {
    throw new Error("invalid frame");
  }
  return { output, error, files: written };
}
