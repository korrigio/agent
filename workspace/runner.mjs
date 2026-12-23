// Runs the agent's Python code. Started by the app as its own process without network, write,
// environment or program access; it may read only this folder. Files come in and go out as a frame.
import { decode, encode } from "./frames.mjs";
import { loadPyodide } from "./runtime/pyodide.mjs";

const WORK = "/work";
const runtime = new URL("./runtime/", import.meta.url);

/** The path of a file URL as the system writes it; on Windows without the slash before the drive. */
function systemPath(url) {
  return decodeURIComponent(url.pathname).replace(/^\/([A-Za-z]:)/, "$1");
}

const { header, files } = decode(
  new Uint8Array(await new Response(Deno.stdin.readable).arrayBuffer()),
);

let output = "";
const collect = (line) => {
  output += `${line}\n`;
};
const python = await loadPyodide({
  indexURL: systemPath(runtime),
  stdout: collect,
  stderr: collect,
});
const packages = python.runPython("import site; site.getsitepackages()[0]");
for (const { name } of Deno.readDirSync(runtime)) {
  if (!name.endsWith(".whl")) continue;
  const wheel = Deno.readFileSync(new URL(encodeURIComponent(name), runtime));
  python.unpackArchive(wheel, "wheel", { extractDir: packages });
}

python.FS.mkdirTree(WORK);
for (const [name, bytes] of Object.entries(files)) python.FS.writeFile(`${WORK}/${name}`, bytes);
python.runPython(`import os; os.chdir("${WORK}")`);

let error = null;
try {
  await python.runPythonAsync(header.code);
} catch (cause) {
  error = String(cause);
}

const results = {};
for (const name of python.FS.readdir(WORK)) {
  const path = `${WORK}/${name}`;
  // lstat: a link is not followed, it may lead nowhere.
  if (python.FS.isFile(python.FS.lstat(path).mode)) results[name] = python.FS.readFile(path);
}
const frame = encode({ output, error }, results);
for (let sent = 0; sent < frame.length;) sent += await Deno.stdout.write(frame.subarray(sent));
Deno.exit(0);
