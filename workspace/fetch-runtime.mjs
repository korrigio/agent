// Prepares what the app supplies: downloads the pinned Python runtime into workspace/runtime, checks every
// file's hash, and copies the Deno that runs this script to the place where Tauri expects it.
import project from "../package.json" with { type: "json" };

if (Deno.version.deno !== project.devDependencies.deno) {
  throw new Error(`Deno ${project.devDependencies.deno} is needed, this is ${Deno.version.deno}`);
}
const lock = JSON.parse(await Deno.readTextFile(new URL("./runtime-lock.json", import.meta.url)));
const target = new URL("./runtime/", import.meta.url);

async function sha256(bytes) {
  const digest = await crypto.subtle.digest("SHA-256", bytes);
  return [...new Uint8Array(digest)].map((byte) => byte.toString(16).padStart(2, "0")).join("");
}

await Deno.mkdir(target, { recursive: true });
await Promise.all(lock.files.map(async ({ file, url, sha256: expected }) => {
  const path = new URL(encodeURIComponent(file), target);
  const present = await Deno.readFile(path).catch((error) => {
    if (error instanceof Deno.errors.NotFound) return null;
    throw error;
  });
  if (present && await sha256(present) === expected) return;
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
  const bytes = new Uint8Array(await response.arrayBuffer());
  const actual = await sha256(bytes);
  if (actual !== expected) throw new Error(`${file}: expected ${expected}, got ${actual}`);
  await Deno.writeFile(path, bytes);
}));

// A file that is no longer pinned must not stay in the runtime: the runner installs every wheel.
const pinned = new Set(lock.files.map(({ file }) => file));
for await (const { name } of Deno.readDir(target)) {
  if (!pinned.has(name)) await Deno.remove(new URL(encodeURIComponent(name), target));
}

// Its own name, because a Linux package puts it into /usr/bin, where another "deno" may exist.
const programs = new URL("../src-tauri/binaries/", import.meta.url);
const suffix = Deno.build.os === "windows" ? ".exe" : "";
await Deno.mkdir(programs, { recursive: true });
await Deno.copyFile(
  Deno.execPath(),
  new URL(`korrigio-agent-workspace-${Deno.build.target}${suffix}`, programs),
);
console.log(`${lock.files.length} files and Deno ${Deno.version.deno} ready`);
