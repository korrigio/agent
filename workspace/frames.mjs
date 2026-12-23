// The format in which the app and the closed workspace exchange data over stdin and stdout:
// header length (4 bytes, little endian), JSON header with `files: [{ name, size }]`, file contents.

export function encode(header, files) {
  const entries = Object.entries(files);
  const json = new TextEncoder().encode(JSON.stringify({
    ...header,
    files: entries.map(([name, bytes]) => ({ name, size: bytes.length })),
  }));
  const frame = new Uint8Array(entries.reduce((sum, [, b]) => sum + b.length, 4 + json.length));
  new DataView(frame.buffer).setUint32(0, json.length, true);
  frame.set(json, 4);
  let offset = 4 + json.length;
  for (const [, bytes] of entries) {
    frame.set(bytes, offset);
    offset += bytes.length;
  }
  return frame;
}

/** Reads a frame. What the workspace sends is untrusted, so every field is checked. */
export function decode(frame) {
  const check = (condition) => {
    if (!condition) throw new Error("invalid frame");
  };
  check(frame.length >= 4);
  let offset = 4 + new DataView(frame.buffer, frame.byteOffset).getUint32(0, true);
  check(frame.length >= offset);
  const { files: entries, ...header } = JSON.parse(
    new TextDecoder().decode(frame.subarray(4, offset)),
  );
  check(Array.isArray(entries));
  const files = Object.create(null);
  for (const entry of entries) {
    const { name, size } = entry ?? {};
    check(typeof name === "string" && !(name in files));
    check(Number.isSafeInteger(size) && size >= 0 && frame.length - offset >= size);
    files[name] = frame.subarray(offset, offset + size);
    offset += size;
  }
  return { header, files };
}
