// Runs the agent's Python code. Started by the app as its own process without network, write,
// environment or program access; it may read only this folder. Files come in and go out as a frame.
import { decode, encode } from "./frames.mjs";
import { loadPyodide } from "./runtime/pyodide.mjs";

const WORK = "/work";
const runtime = new URL("./runtime/", import.meta.url);
/** Scripts and instructions for Office files. They lie beside the working folder and do not come back. */
const OFFICE = "/office";
const office = new URL("./office/", import.meta.url);

/** The path of a file URL as the system writes it; on Windows without the slash before the drive. */
function systemPath(url) {
  return decodeURIComponent(url.pathname).replace(/^\/([A-Za-z]:)/, "$1");
}

const { header, files } = decode(
  new Uint8Array(await new Response(Deno.stdin.readable).arrayBuffer()),
);

function isSame(bytes, others) {
  return bytes.length === others?.length && bytes.every((byte, at) => byte === others[at]);
}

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

python.FS.mkdirTree(OFFICE);
for (const { name } of Deno.readDirSync(office)) {
  python.FS.writeFile(`${OFFICE}/${name}`, Deno.readFileSync(new URL(name, office)));
}
python.FS.mkdirTree(WORK);
for (const [name, bytes] of Object.entries(files)) {
  const path = `${WORK}/${name}`;
  python.FS.mkdirTree(path.slice(0, path.lastIndexOf("/")));
  python.FS.writeFile(path, bytes);
}
python.runPython(`
import os, sys
os.chdir("${WORK}")
sys.path.insert(0, "${OFFICE}")
sys.dont_write_bytecode = True
`);

let error = null;
try {
  await python.runPythonAsync(header.code);
} catch (cause) {
  error = String(cause);
}

const results = Object.create(null);
function collectFiles(folder) {
  for (const name of python.FS.readdir(`${WORK}/${folder}`)) {
    if (name === "." || name === "..") continue;
    const path = `${folder}${name}`;
    // lstat: a link is not followed, it may lead nowhere.
    const { mode } = python.FS.lstat(`${WORK}/${path}`);
    if (python.FS.isFile(mode)) results[path] = python.FS.readFile(`${WORK}/${path}`);
    else if (python.FS.isDir(mode)) collectFiles(`${path}/`);
  }
}
collectFiles("");

/** The documents that the code has made or changed. Its own ones get their language, whichever way it saved them. */
const documents = Object.keys(results).filter((path) =>
  /\.(docx|pptx)$/i.test(path) && !isSame(results[path], files[path])
);
if (documents.length) {
  const paths = JSON.stringify(documents.map((path) => `${WORK}/${path}`));
  try {
    python.runPython(`import language; language.finish(${paths})`);
    for (const path of documents) results[path] = python.FS.readFile(`${WORK}/${path}`);
  } catch (cause) {
    collect(`The language of the documents could not be set: ${cause}`);
  }
}
const frame = encode({ output, error }, results);
for (let sent = 0; sent < frame.length;) sent += await Deno.stdout.write(frame.subarray(sent));
Deno.exit(0);
