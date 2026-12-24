// Downloads pinned archives, checks their hashes and unpacks them. Also used by speech/fetch.mjs and workspace/fetch-runtime.mjs.

export async function sha256(bytes) {
  const digest = await crypto.subtle.digest("SHA-256", bytes);
  return [...new Uint8Array(digest)].map((byte) => byte.toString(16).padStart(2, "0")).join("");
}

export async function remove(folder) {
  await Deno.remove(folder, { recursive: true }).catch((error) => {
    if (!(error instanceof Deno.errors.NotFound)) throw error;
  });
}

export async function run(program, args, cwd) {
  const { success, code, signal, stderr } = await new Deno.Command(program, { args, cwd }).output();
  if (!success) {
    const message = new TextDecoder().decode(stderr);
    throw new Error(`${program} ${args.join(" ")} ended with ${signal ?? code}: ${message}`);
  }
}

/** Downloads and unpacks an archive below the folder `work` and returns the folder in it that matters. */
export async function unpack(work, name, { url, sha256: expected, folder }) {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
  const bytes = new Uint8Array(await response.arrayBuffer());
  const actual = await sha256(bytes);
  if (actual !== expected) throw new Error(`${url}: expected ${expected}, got ${actual}`);
  const target = new URL(`${name}/`, work);
  await Deno.mkdir(target, { recursive: true });
  await Deno.writeFile(new URL(`${name}.archive`, work), bytes);
  // The tar of Windows also reads zip files. Another one may come first on the PATH, for example Git's.
  const tar = Deno.build.os === "windows" ? "C:\\Windows\\System32\\tar.exe" : "tar";
  await run(tar, ["-xf", `../${name}.archive`], target);
  return new URL(`${folder}/`, target);
}
