import { decode, encode } from "./frames.mjs";
import { check } from "./testing.mjs";

function refused(header) {
  const json = new TextEncoder().encode(JSON.stringify(header));
  const frame = new Uint8Array(4 + json.length);
  new DataView(frame.buffer).setUint32(0, json.length, true);
  frame.set(json, 4);
  try {
    decode(frame);
  } catch (error) {
    return error.message === "invalid frame";
  }
  return false;
}

Deno.test("returns what was sent", () => {
  const { header, files } = decode(
    encode({ code: "ü" }, { "a.txt": new Uint8Array([1, 2]), b: new Uint8Array() }),
  );
  check(header.code === "ü" && files["a.txt"].join() === "1,2" && files.b.length === 0, "changed");
});

Deno.test("refuses a manipulated frame", () => {
  check(refused({}), "no files");
  check(refused({ files: [null] }), "no entry");
  check(refused({ files: [{ name: 1, size: 0 }] }), "name");
  check(refused({ files: [{ name: "a", size: -5 }, { name: "b", size: 5 }] }), "negative size");
  check(refused({ files: [{ name: "a", size: "" }] }), "size is text");
  check(refused({ files: [{ name: "a", size: 9 }] }), "too large");
  check(refused({ files: [{ name: "a", size: 0 }, { name: "a", size: 0 }] }), "same name twice");
});

Deno.test("treats every name as a plain name", () => {
  const sent = Object.fromEntries([["__proto__", new Uint8Array([7])]]);
  const { files } = decode(encode({}, sent));
  check(Object.keys(files).join() === "__proto__" && files["__proto__"][0] === 7, "lost");
});
