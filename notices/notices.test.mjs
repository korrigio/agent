import project from "../package.json" with { type: "json" };
import speech from "../speech/lock.json" with { type: "json" };
import lock from "../workspace/runtime-lock.json" with { type: "json" };
import { check } from "../workspace/testing.mjs";

const root = new URL("../", import.meta.url);
const notices = await Deno.readTextFile(new URL("notices/Lizenzen.txt", root));

async function sha256(path) {
  const digest = await crypto.subtle.digest("SHA-256", await Deno.readFile(new URL(path, root)));
  return new Uint8Array(digest).toHex();
}

Deno.test("the licences belong to the current versions of all parts", async () => {
  const inputs = [...notices.matchAll(/^([0-9a-f]{64}) {2}(.+)$/gm)];
  check(inputs.length > 0, "Lizenzen.txt does not say what it was made from");
  for (const [, expected, path] of inputs) {
    check(await sha256(path) === expected, `${path} has changed, run python3 notices/generate.py`);
  }
});

Deno.test("every part has a licence text", () => {
  const texts = new Set(
    [...notices.matchAll(/^-+ Text (\d+) -+\n\n(?=.*\S)/gm)].map(([, number]) => number),
  );
  const parts = notices.split("\nTexte\n=====\n")[0].split("\n\n").filter((it) =>
    /^ {2}Quelle: /m.test(it)
  );
  check(parts.length > 0, "Lizenzen.txt names no parts");
  for (const part of parts) {
    const numbers = part.match(/^ {2}Texte?: ([\d, ]+)$/m)?.[1].split(", ") ?? [];
    check(numbers.length > 0 && numbers.every((it) => texts.has(it)), `no text for: ${part}`);
  }
  // "dragon4_LICENSE.txt" in a subfolder of the wheel of NumPy, "THIRD_PARTY" of
  // security-framework, and a text that is not in UTF-8.
  for (
    const notice of [
      "Copyright (c) 2014 Ryan Juckett",
      "APPLE PUBLIC SOURCE LICENSE",
      "Jānis Vilims",
    ]
  ) {
    check(notices.includes(notice), `not found: ${notice}`);
  }
});

Deno.test("no program has to warn about lines that are too long", () => {
  const texts = notices.split("\nTexte\n=====\n")[1].split("\n");
  // As `WIDTH` in generate.py. An address has no place for a new line.
  const long = texts.filter((line) => line.length > 120 && line.trim().includes(" "));
  check(long.length === 0, `too long: ${long[0]}`);
});

Deno.test("the licences name every wheel, Pyodide, Deno, what recognises speech and speaks, and the holidays", () => {
  const wheels = lock.files.filter(({ file }) => file.endsWith(".whl"));
  check(wheels.length > 0, "no wheel is pinned");
  const sources = wheels.map(({ url }) => `  Quelle: ${url}`);
  const names = [
    `Pyodide ${lock.pyodide}`,
    `Deno ${project.devDependencies.deno}`,
    speech.model.name,
    speech.voice.name,
    "OpenHolidays",
  ];
  const lines = new Set(notices.split("\n"));
  for (const line of [...names, ...sources]) check(lines.has(line), `missing: ${line}`);
});
