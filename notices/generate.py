#!/usr/bin/env python3
"""Writes Lizenzen.txt: every part the app is made of, with its licence and copyright notices.

The parts come from the lock files. What the packages leave out, above all the libraries compiled into them, is listed
in inside.json for exactly one version, so that an update has to look at it again. An entry with the name of the package
itself has notices that the package lacks, and an empty list says that nothing foreign is compiled in. A part
without a notice stops the script. It needs the results of "deno task runtime" and "deno task converter", cargo and
the internet.
"""

import hashlib
import http.client
import io
import json
import os
import re
import subprocess
import tarfile
import tempfile
import textwrap
import tomllib
import urllib.request
import zipfile
from concurrent.futures import ThreadPoolExecutor
from functools import cache
from itertools import chain
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
RESULT = HERE / "Lizenzen.txt"
# notices.test.mjs compares these files with the hashes at the end of the result.
INPUTS = [
    "LICENSE", "converter/LICENSE-ONLYOFFICE.txt", "converter/NOTICE.txt", "converter/fetch.mjs", "converter/lock.json",
    "notices/generate.py", "notices/inside.json", "package.json", "pnpm-lock.yaml", "speech/lock.json",
    "src-tauri/Cargo.lock", "src-tauri/Cargo.toml", "src-tauri/rust-toolchain.toml",
    "workspace/office/LICENSE-HERMES.txt", "workspace/office/NOTICE.txt", "workspace/runtime-lock.json",
    *sorted(path.relative_to(ROOT).as_posix() for path in (HERE / "texts").iterdir()),
]
# Characters in a line. Some programs warn about lines that are much longer.
WIDTH = 120
TARGETS = ["x86_64-unknown-linux-gnu", "aarch64-apple-darwin", "x86_64-pc-windows-msvc"]
SPDX = "https://raw.githubusercontent.com/spdx/license-list-data/v3.27.0/text/"
RUST = "https://raw.githubusercontent.com/rust-lang/rust/"
# The names of files with notices, but not of code such as "license.rs".
NOTICE = re.compile(r"licen[cs]e|copying|notice|copyright|authors|third[-_ ]?party", re.IGNORECASE)
CODE = {".rs", ".py", ".pyi", ".js", ".ts", ".c", ".cc", ".h", ".json", ".toml", ".gn", ".yml", ".yaml", ".html"}
# Old files that are not in UTF-8.
ENCODINGS = {
    "README_hyph_de.txt": "iso-8859-1", "README_hyph_lv_LV.txt": "iso-8859-13", "README_hyph_nb_NO.txt": "iso-8859-1",
}
NOT_SUPPLIED = {"test", "tests", "testdata", "benches", "examples", "fuzz", "target"}

HEAD = """Korrigio Agent
Copyright (C) 2026 Felix Beck

Korrigio Agent ist freie Software unter der GNU General Public License, Version 3. Du darfst die App unter den
Bedingungen dieser Lizenz weitergeben und verändern. Es gibt keine Gewährleistung, soweit das Gesetz es zulässt.
Quelltext: https://github.com/korrigio/agent

Die App enthält Programme, Bibliotheken und Schriften anderer Urheber. Diese Datei nennt jeden Teil mit seiner Lizenz
und der Adresse, unter der du seinen Quelltext findest. Einige Teile gehören nur zur App für Windows, macOS oder Linux.
Die Nummern verweisen auf die Texte am Ende.
"""

# The parts compiled into a package, by its name and version, and the names of those that the app contains.
INSIDE = {entry["inside"]: entry["parts"] for entry in json.loads((HERE / "inside.json").read_text(encoding="utf-8"))}
USED = set()


def fail(message):
    raise SystemExit(message)


@cache
def fetch(url):
    try:
        with urllib.request.urlopen(url, timeout=120) as response:
            return response.read()
    except (OSError, http.client.HTTPException) as error:
        fail(f"{url}: {error}")


def is_notice(path):
    """Whether a file in a package contains notices, seen from its path inside the package."""
    folders = {folder.lower() for folder in path.parts[:-1]}
    if folders & NOT_SUPPLIED or path.suffix.lower() in CODE:
        return False
    return bool(NOTICE.search(path.name) or folders & {"licenses", "licences"})


def notices_in(folder):
    """The files with notices below a folder."""
    files = (Path(place) / name for place, _, names in os.walk(folder) for name in names)
    return sorted(file for file in files if is_notice(file.relative_to(folder)))


def decode(content, place):
    """The text of the file at a place, which is a path or an address."""
    try:
        text = content.decode("utf-8-sig")
    except UnicodeDecodeError as error:
        encoding = ENCODINGS.get(re.split(r"[/\\#]", str(place))[-1])
        if not encoding:
            fail(f"{place}: {error}. If it is a text, add its encoding to ENCODINGS.")
        text = content.decode(encoding)
    return fail(f"{place} is no text") if "\0" in text else text


def text_of(file):
    return decode(file.read_bytes(), file)


def text_at(url):
    return decode(fetch(url), url)


def part(name, licence, source, texts, note=None):
    texts = [text for text in texts if text.strip()]
    if not texts:
        fail(f"{name} has no notice. Add it to notices/inside.json or replace the part.")
    return {"name": name, "licence": licence or "siehe Text", "source": source, "texts": texts, "note": note}


def standard_texts(expression):
    """The texts of all licences in an expression such as "MIT OR Apache-2.0"."""
    names = [name for name in re.split(r"[\s()/]+", expression) if name not in ("", "AND", "OR", "WITH")]
    return [text_at(f"{SPDX}{name.rstrip('+')}.txt") for name in names]


def crates(manifest, root):
    """The crates that a program contains on any of the three systems, without those only for building or testing."""

    def metadata(target):
        command = ["cargo", "metadata", "--locked", "--format-version=1", f"--filter-platform={target}"]
        # Deno's source asks for another toolchain, which rustup would install.
        environment = os.environ | {"RUSTUP_TOOLCHAIN": rust_version()}
        result = subprocess.run(
            [*command, "--manifest-path", manifest], env=environment, stdout=subprocess.PIPE, check=True
        )
        return json.loads(result.stdout)

    found = {}
    with ThreadPoolExecutor() as pool:
        for data in pool.map(metadata, TARGETS):
            packages = {package["id"]: package for package in data["packages"]}
            nodes = {node["id"]: node for node in data["resolve"]["nodes"]}
            programs = {key for key, it in packages.items() if it["name"] == root and not it["source"]}
            waiting = [one(programs, f"the program {root} in {manifest}")]
            seen = set()
            while waiting:
                key = waiting.pop()
                if key in seen:
                    continue
                seen.add(key)
                for dependency in nodes[key]["deps"]:
                    if any(kind["kind"] is None for kind in dependency["dep_kinds"]):
                        waiting.append(dependency["pkg"])
            # Without a source it is a part of the program itself.
            found |= {key: packages[key] for key in seen if packages[key]["source"]}
    return list(found.values())


def package_parts(name, licence, source, texts, note=None, required=False):
    """A package and what is compiled into it."""
    inside = inside_parts(name, required)
    for place, it in enumerate(inside):
        if it["name"] == name:
            inside[place] = part(name, it["licence"], it["source"], it["texts"] + texts)
            return inside
    return [part(name, licence, source, texts, note), *inside]


def crate_parts(crate):
    folder = Path(crate["manifest_path"]).parent
    files = notices_in(folder)
    if crate["license_file"]:
        files.append((folder / crate["license_file"]).resolve())
    texts = [text_of(file) for file in files]
    name = f"{crate['name']} {crate['version']}"
    note = None
    if not texts and crate["license"]:
        texts = standard_texts(crate["license"])
        authors = ", ".join(re.sub(r"\s*<[^>]*>", "", author) for author in crate["authors"])
        note = "Das Paket enthält keinen eigenen Lizenztext." + (f" Urheber: {authors}." if authors else "")
    source = f"https://crates.io/crates/{crate['name']}/{crate['version']}"
    return package_parts(name, crate["license"], source, texts, note)


def wheel_parts(file, url):
    with zipfile.ZipFile(ROOT / "workspace/runtime" / file) as wheel:
        names = wheel.namelist()
        metadata = decode(wheel.read(one({name for name in names if name.endswith(".dist-info/METADATA")}, file)), file)
        files = [name for name in names if not name.endswith("/") and is_notice(Path(name))]
        texts = [decode(wheel.read(name), f"{file}#{name}") for name in files]
    fields = metadata.split("\n\n")[0]

    def field(name):
        return ", ".join(re.findall(rf"^{name}: (.+)$", fields, re.MULTILINE))

    licence = field("License-Expression") or field(r"Classifier: License :: OSI Approved :") or field("License")
    name = f"{re.sub(r'[-_.]+', '-', field('Name')).lower()} {field('Version')}"
    return package_parts(name, licence, url, texts, required="wasm32" in file)


def window_parts():
    """The packages in the window, as Vite puts them together."""
    with tempfile.TemporaryDirectory() as folder:
        script = (
            'import { build } from "vite"; await build({ logLevel: "error", build: { outDir: process.argv[1], '
            'emptyOutDir: true, license: { fileName: "licences.json" } } });'
        )
        subprocess.run(["node", "--input-type=module", "-e", script, folder], cwd=ROOT, check=True)
        packages = json.loads((Path(folder) / "licences.json").read_text(encoding="utf-8"))
    return [
        it
        for package in packages
        for it in package_parts(
            f"{package['name']} {package['version']}", package.get("identifier"),
            f"https://www.npmjs.com/package/{package['name']}/v/{package['version']}", [package.get("text") or ""],
        )
    ]


def deno_parts(version):
    source = fetch(f"https://github.com/denoland/deno/releases/download/v{version}/deno_src.tar.gz")
    with tempfile.TemporaryDirectory() as folder, tarfile.open(fileobj=io.BytesIO(source)) as archive:

        def wanted(member, target):
            # Of the tests cargo needs only the names of the packages.
            if member.name.startswith("deno/tests/") and Path(member.name).suffix not in ("", ".toml", ".rs"):
                return None
            return tarfile.data_filter(member, target)

        archive.extractall(folder, filter=wanted)
        deno = Path(folder) / "deno"
        texts = [text_of(file) for file in notices_in(deno)]
        own = part(f"Deno {version}", "MIT", f"https://github.com/denoland/deno/tree/v{version}", texts)
        with ThreadPoolExecutor() as pool:
            parts = pool.map(crate_parts, crates(deno / "cli/Cargo.toml", "deno"))
            return [own, *inside_parts(f"Deno {version}", required=True), *chain(*parts)]


def converter_parts():
    lock = json.loads(read("converter/lock.json"))
    urls = {release["url"] for release in lock["onlyoffice"].values()}
    releases = set()
    for url in urls:
        release = re.fullmatch(r"(.+)/download/v([^/]+)/[^/]+", url)
        releases.add(release.groups() if release else fail(f"{url} in converter/lock.json names no release"))
    source, version = one(releases, "the releases in converter/lock.json")
    office = [read("converter/NOTICE.txt"), read("converter/LICENSE-ONLYOFFICE.txt")]
    parts = package_parts(f"ONLYOFFICE Document Builder {version}", "AGPL-3.0-only", source, office, required=True)
    runtime = re.search(r"/msvc_runtime-([^-/]+)-[^/]+$", lock["visualCpp"]["url"])
    if not runtime:
        fail("visualCpp in converter/lock.json names no version")
    parts += inside_parts(f"Microsoft Visual C++ Runtime {runtime[1]}", required=True)
    for folder, title in (("fonts", "Schrift"), ("dictionaries", "Silbentrennung")):
        for place in sorted((ROOT / "converter/runtime" / folder).iterdir()):
            if place.is_dir():
                files = [file for file in sorted(place.iterdir()) if re.match("LICENSE|README", file.name)]
                texts = [text_of(file) for file in files]
                parts += package_parts(f"{title} {place.name}", None, source, texts)
    return parts


def speech_parts():
    """The model and the voice that the teacher loads. The libraries for them are a part of the crate sherpa-onnx-sys."""
    lock = json.loads(read("speech/lock.json"))
    crate = f"sherpa-onnx-sys {lock['libraries']['version']}"
    if crate not in INSIDE:
        fail(f"notices/inside.json does not say what is compiled into {crate}, the libraries in speech/lock.json")
    return [part for name in ("model", "voice") for part in inside_parts(lock[name]["name"], required=True)]


def holiday_parts():
    """The holidays that the app loads for the teacher's state."""
    name = "OpenHolidays"
    note = "Die App lädt diese Daten für dein Bundesland. Sie stammen aus der Datenbank von OpenHolidays."
    return [part(name, "ODbL-1.0", "https://github.com/openpotato/openholidaysapi.data", standard_texts("ODbL-1.0"), note)]


def inside_parts(name, required=False):
    """What inside.json says about the parts compiled into a package."""

    def text(place):
        if not place.startswith("https://"):
            return read(f"notices/texts/{place}")
        url, _, member = place.partition("#")
        content = fetch(url)
        if member:
            with zipfile.ZipFile(io.BytesIO(content)) as archive:
                content = archive.read(member)
        return decode(content, place)

    if name not in INSIDE:
        if required:
            fail(f"notices/inside.json does not say what is compiled into {name}")
        return []
    USED.add(name)
    return [
        part(it["name"] if it["name"] == name else f"{it['name']} (in {name})", it["licence"], it["source"],
             [text(place) for place in it["texts"]])
        for it in INSIDE[name]
    ]


def one(found, what):
    if len(found) != 1:
        fail(f"exactly one is expected of {what}: {found or 'none'}")
    return next(iter(found))


def read(path):
    return (ROOT / path).read_text(encoding="utf-8")


def rust_version():
    return tomllib.loads(read("src-tauri/rust-toolchain.toml"))["toolchain"]["channel"]


def collect():
    """All parts, in groups with a title."""
    lock = json.loads(read("workspace/runtime-lock.json"))
    wheels = [file for file in lock["files"] if file["file"].endswith(".whl")]
    rust = rust_version()
    rust_texts = [text_at(f"{RUST}{rust}/{name}") for name in ("COPYRIGHT", "LICENSE-MIT", "LICENSE-APACHE")]
    with ThreadPoolExecutor() as pool:
        deno = pool.submit(deno_parts, json.loads(read("package.json"))["devDependencies"]["deno"])
        window = pool.submit(window_parts)
        pyodide = pool.submit(inside_parts, f"Pyodide {lock['pyodide']}", required=True)
        python = pool.map(lambda wheel: wheel_parts(wheel["file"], wheel["url"]), wheels)
        app = pool.map(crate_parts, crates(ROOT / "src-tauri/Cargo.toml", "korrigio-agent"))
        rust_part = part(
            f"Rust {rust}", "MIT OR Apache-2.0", f"https://github.com/rust-lang/rust/tree/{rust}", rust_texts
        )
        office = [read("workspace/office/NOTICE.txt"), read("workspace/office/LICENSE-HERMES.txt")]
        groups = {
            "App": [rust_part, *chain(*app)],
            "Fenster der App": window.result(),
            "Python für den Agenten": [*pyodide.result(), *chain(*python)],
            "Deno, in dem Python läuft": deno.result(),
            "Skripte und Anleitungen für Office-Dateien": [
                part("Hermes Agent", "MIT", "https://github.com/NousResearch/hermes-agent", office)
            ],
            "Umwandlung von Office-Dateien in PDF": converter_parts(),
            "Spracherkennung und Stimme, die die App erst lädt, wenn du sprechen oder zuhören möchtest": speech_parts(),
            "Ferien und Feiertage im Kalender": holiday_parts(),
        }
    # An update must not keep a list that was made for another version.
    if unused := sorted(INSIDE.keys() - USED):
        fail(f"notices/inside.json describes {', '.join(unused)}, which the app does not contain")
    return groups


def wrapped(text):
    """The text with a new line in place of a space wherever a line is too long. Everything else stays as it is."""
    lines = []
    for line in text.split("\n"):
        indent = line[: len(line) - len(line.lstrip(" "))]
        if len(line) <= WIDTH or len(indent) > WIDTH // 2:
            lines.append(line)
            continue
        lines += textwrap.wrap(
            line.lstrip(" "), WIDTH, initial_indent=indent, subsequent_indent=indent, break_long_words=False,
            break_on_hyphens=False, expand_tabs=False, replace_whitespace=False,
        )
    return "\n".join(lines)


def main():
    numbers = {}

    def number(text):
        lines = [line.rstrip() for line in text.replace("\f", "").expandtabs().splitlines()]
        return numbers.setdefault("\n".join(lines).strip("\n"), len(numbers) + 1)

    number(read("LICENSE"))
    lines = [HEAD, "Der Text der GNU General Public License ist Text 1."]
    for title, parts in collect().items():
        lines += ["", "", title, "=" * len(title)]
        for it in sorted(parts, key=lambda it: it["name"].lower()):
            found = sorted({number(text) for text in it["texts"]})
            lines += ["", it["name"], f"  Lizenz: {it['licence']}", f"  Quelle: {it['source']}"]
            if it["note"]:
                lines.append(f"  {it['note']}")
            lines.append(f"  {'Text' if len(found) == 1 else 'Texte'}: {', '.join(map(str, found))}")
    lines += ["", "", "Texte", "====="]
    for text, count in numbers.items():
        lines += ["", "", f"---------- Text {count} ----------", "", wrapped(text)]
    lines += ["", "", "---------- Erzeugt mit notices/generate.py aus ----------", ""]
    lines += [f"{hashlib.sha256((ROOT / path).read_bytes()).hexdigest()}  {path}" for path in INPUTS]
    RESULT.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    print(f"{RESULT.relative_to(ROOT)}: {len(numbers)} texts, {RESULT.stat().st_size / 1_000_000:.1f} MB")


if __name__ == "__main__":
    main()
