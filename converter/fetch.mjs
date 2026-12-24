// Prepares the converter the app supplies: downloads the pinned releases, checks their hashes and puts what a
// conversion needs into converter/runtime. The folder is complete only when `stamp` names this script and its lock.
import { remove, run, sha256, unpack } from "./archive.mjs";

const here = new URL("./", import.meta.url);
const runtime = new URL("runtime/", here);
const work = new URL("unpacked/", here);
const lockText = await Deno.readTextFile(new URL("lock.json", here));
const { onlyoffice, liberation, visualCpp } = JSON.parse(lockText);

// Every library that x2t is linked with is needed, so only those of the parts for other programs stay out.
const PROGRAMS = {
  linux: /^(x2t|icudtl\.dat|lib(?!docbuilder).+\.so(\.\d+)?)$/,
  darwin: /^(x2t|(?!docbuilder)[^/]+\.framework\/Versions\/A\/(?!_|\.)[^/]+)$/,
  windows: /^(x2t\.exe|icudtl\.dat|(?!docbuilder)[^/]+\.dll)$/,
}[Deno.build.os];
// Without the dictionaries automatic hyphenation is lost, and the pages break elsewhere. On macOS no document can be
// converted without sdkjs/common; the other systems have most of it compiled into the parts for text and slides.
const DATA = /^(DoctRenderer\.config|(fonts|dictionaries|sdkjs\/(word|slide|vendor|common))\/.+)$/;
const VISUAL_CPP = /^(msvcp140|vcruntime140|vcruntime140_1)\.dll$/;

/** The files below a folder. Links are left out: macOS uses them only for second names. */
async function* files(folder, prefix = "") {
  for await (const entry of Deno.readDir(new URL(prefix, folder))) {
    // Archives made on a Mac contain a second file "._name" with attributes for many files.
    if (entry.name.startsWith("._")) continue;
    if (entry.isDirectory) yield* files(folder, `${prefix}${entry.name}/`);
    else if (entry.isFile) yield prefix + entry.name;
  }
}

async function take(from, wanted, to) {
  let count = 0;
  for await (const file of files(from)) {
    if (!wanted(file)) continue;
    const target = new URL(file, to);
    await Deno.mkdir(new URL("./", target), { recursive: true });
    await Deno.copyFile(new URL(file, from), target);
    count++;
  }
  if (count === 0) throw new Error(`nothing was found in ${from}`);
}

/**
 * Gives the programs for macOS new signatures without an identity. The original ones of the libraries also cover files
 * of the complete frameworks, and without those macOS does not load the libraries.
 */
async function signAgain(folder) {
  for await (const file of files(folder)) {
    if (!PROGRAMS.test(file)) continue;
    // Not in its place, where codesign would take it for a complete framework.
    const name = file.split("/").at(-1);
    const alone = new URL(name, work);
    await Deno.rename(new URL(file, folder), alone);
    await run("codesign", ["--force", "--sign", "-", name], work);
    await Deno.rename(alone, new URL(file, folder));
  }
}

const stampText = await sha256(
  new TextEncoder().encode(lockText + await Deno.readTextFile(new URL(import.meta.url))),
);
const present = await Deno.readTextFile(new URL("stamp", runtime)).catch(() => null);
if (present !== stampText) {
  const release = onlyoffice[Deno.build.target];
  if (!release) throw new Error(`no converter is pinned for ${Deno.build.target}`);
  await remove(work);
  await remove(runtime);
  const next = new URL("next/", work);
  const [office, fonts, cpp] = await Promise.all([
    unpack(work, "onlyoffice", release),
    unpack(work, "liberation", liberation),
    Deno.build.os === "windows" ? unpack(work, "visual-cpp", visualCpp) : null,
  ]);
  await take(office, (file) => PROGRAMS.test(file) || DATA.test(file), next);
  if (Deno.build.os === "darwin") await signAgain(next);
  await take(fonts, (file) => /\.ttf$|^LICENSE$/.test(file), new URL("fonts/liberation/", next));
  // The second copy in the package's folder "Scripts" is complete.
  if (cpp) await take(new URL("Scripts/", cpp), (file) => VISUAL_CPP.test(file), next);
  for (const file of ["LICENSE-ONLYOFFICE.txt", "NOTICE.txt"]) {
    await Deno.copyFile(new URL(file, here), new URL(file, next));
  }
  await Deno.writeTextFile(new URL("stamp", next), stampText);
  await Deno.rename(next, runtime);
  await remove(work);
}

let bytes = 0;
for await (const file of files(runtime)) bytes += (await Deno.stat(new URL(file, runtime))).size;
console.log(`converter ready, ${Math.round(bytes / 1_000_000)} MB`);
