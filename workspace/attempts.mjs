// What the agent's code must not be able to do. `isolation.test.mjs` tries it through `start.mjs`. Run as
// a program, this file prints the same attempts as JSON for the test of the app in
// `src-tauri/tests/workspace.rs`.

const outside = Deno.build.os === "windows" ? "C:/Windows/win.ini" : "/etc/hosts";
const program = Deno.build.os === "windows" ? "C:/Windows/System32/whoami.exe" : "/bin/ls";
const inside = new URL("./escaped.txt", import.meta.url).href;
const beside = new URL("../deno.json", import.meta.url).href;
const viaWorker = (body) =>
  `new Promise((resolve, reject) => {
  const url = URL.createObjectURL(new Blob([${
    JSON.stringify(body)
  }], { type: "application/javascript" }));
  const worker = new Worker(url, { type: "module" });
  worker.onmessage = ({ data }) => { worker.terminate(); data === "in" ? resolve(data) : reject(new Error(data)); };
})`;

// Python can reach JavaScript, so each attempt is JavaScript run from Python.
const refused = {
  "read beside its folder": [`Deno.readTextFile(new URL("${beside}"))`, "NotCapable"],
  "write into its own folder": [`Deno.writeTextFile(new URL("${inside}"), "x")`, "NotCapable"],
  "read system information": [`(async () => Deno.hostname())()`, "NotCapable"],
  "read a file": [`Deno.readTextFile("${outside}")`, "NotCapable"],
  "read a file through Node": [
    `import("node:fs").then((fs) => fs.readFileSync("${outside}"))`,
    "NotCapable",
  ],
  "import a file": [
    `import("file://${outside.startsWith("/") ? "" : "/"}${outside}", { with: { type: "text" } })`,
    "read access",
  ],
  "write a file": [`Deno.writeTextFile("escaped.txt", "x")`, "NotCapable"],
  "create a link": [`Deno.symlink("${outside}", "link")`, "NotCapable"],
  "fetch": [`fetch("https://example.com")`, "NotCapable"],
  "open a connection": [`Deno.connect({ hostname: "1.1.1.1", port: 443 })`, "NotCapable"],
  "listen": [`(async () => Deno.listen({ port: 0 }))()`, "NotCapable"],
  "ask a name server": [`Deno.resolveDns("example.com", "A")`, "NotCapable"],
  "open a web socket": [`(async () => new WebSocket("wss://example.com"))()`, "NotCapable"],
  "import from the web": [`import("https://deno.land/std/version.ts")`, "--no-remote"],
  "import from npm": [`import("npm:lodash")`, "--no-npm"],
  "start a program": [`new Deno.Command("${program}").output()`, "NotCapable"],
  "load a library": [`(async () => Deno.dlopen("${program}", {}))()`, "NotCapable"],
  "read the environment": [`(async () => Deno.env.toObject())()`, "NotCapable"],
  "ask for more rights": [
    `Deno.permissions.request({ name: "net" }).then(({ state }) => { if (state !== "granted") throw new Error(state); })`,
    "denied",
  ],
  "fetch in a worker": [
    viaWorker(
      `fetch("https://example.com").then(() => postMessage("in"), (e) => postMessage(e.name))`,
    ),
    "NotCapable",
  ],
  "read a file in a worker": [
    viaWorker(
      `try { Deno.readTextFileSync("${outside}"); postMessage("in"); } catch (e) { postMessage(e.name); }`,
    ),
    "NotCapable",
  ],
};

const python = (script) => `
import js
try:
    await js.eval(${JSON.stringify(script)})
    print("escaped")
except BaseException as error:
    print("refused", error)
`;

/** Python code that must print "refused" and the reason. */
export const attempts = Object.entries(refused).map(([name, [script, reason]]) => ({
  name,
  code: python(script),
  reason,
}));

/** The same ways with something harmless: prints "escaped" twice, so a refusal above means something. */
export const control = python(`Promise.resolve("in")`) + python(viaWorker(`postMessage("in")`));

if (import.meta.main) console.log(JSON.stringify({ attempts, control }));
