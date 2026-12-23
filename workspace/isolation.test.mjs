import { run } from "./start.mjs";
import { check, succeed } from "./testing.mjs";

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
const attempts = {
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

const attempt = (script) => `
import js
try:
    await js.eval(${JSON.stringify(script)})
    print("escaped")
except BaseException as error:
    print("refused", error)
`;

Deno.test("the attempts would be noticed if they worked", async () => {
  const { output } = await succeed(
    attempt(`Promise.resolve("in")`) + attempt(viaWorker(`postMessage("in")`)),
    { seconds: 30 },
  );
  check(output === "escaped\nescaped\n", output);
});

for (const [name, [script, reason]] of Object.entries(attempts)) {
  Deno.test(`refuses to ${name}`, async () => {
    const result = await run(attempt(script), { seconds: 30 });
    check(
      result.output?.startsWith("refused") && result.output.includes(reason),
      JSON.stringify(result),
    );
  });
}
