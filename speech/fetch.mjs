// Puts the libraries with which the app recognises speech into speech/libs, where src-tauri/.cargo/config.toml expects
// them. The folder is complete only when `stamp` names the pinned hash.
import { remove, unpack } from "../converter/archive.mjs";
import lock from "./lock.json" with { type: "json" };

const here = new URL("./", import.meta.url);
const libs = new URL("libs/", here);
const work = new URL("unpacked/", here);

const release = lock.libraries[Deno.build.target];
if (!release) throw new Error(`no libraries are pinned for ${Deno.build.target}`);
const present = await Deno.readTextFile(new URL("stamp", libs)).catch(() => null);
if (present !== release.sha256) {
  await remove(work);
  await remove(libs);
  const unpacked = await unpack(work, "sherpa-onnx", release);
  await Deno.writeTextFile(new URL("stamp", unpacked), release.sha256);
  await Deno.rename(unpacked, libs);
  await remove(work);
}
console.log(`libraries of sherpa-onnx ${lock.libraries.version} ready`);
