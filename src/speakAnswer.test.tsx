import { cleanup, render } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import { Markdown } from "./Items.tsx";
import { inWords, sentencesOf } from "./speakAnswer.ts";

afterEach(cleanup);

const sentences = (text: string) => {
  const { container } = render(<Markdown text={text} sources={[]} onOpenLink={() => {}} />);
  return sentencesOf(container.querySelector(".markdown")!);
};
const spoken = (text: string) => sentences(text).map((sentence) => sentence.text);
const formula = (latex: string) => spoken(`$$${latex}$$`).join(" ");

test("each sentence knows its place in the answer, and headings belong to what follows", () => {
  const found = sentences(
    "## Einstieg\n\nDie Schüler sehen eine **Karte**. Sie vergleichen!\n\n- Was fällt auf?\n- Atlas\n\n" +
      "Danach geht es weiter.",
  );
  expect(found.map(({ text, paragraph }) => [paragraph, text])).toEqual([
    [0, "Einstieg."],
    [0, "Die Schüler sehen eine Karte."],
    [0, "Sie vergleichen!"],
    [1, "Was fällt auf?"],
    [1, "Atlas."],
    [2, "Danach geht es weiter."],
  ]);
  expect(found.map(({ place }) => place.toString())).toEqual([
    "Einstieg",
    "Die Schüler sehen eine Karte.",
    "Sie vergleichen!",
    "Was fällt auf?",
    "Atlas",
    "Danach geht es weiter.",
  ]);
  expect(found[0]!.pause).toBeGreaterThan(found[1]!.pause);
});

test("a sentence does not end behind an abbreviation, a date or a number", () => {
  expect(spoken("Am 18. Januar gibt es z. B. Karten, vgl. S. 47 und Nr. 3. Dann ist Schluss."))
    .toEqual([
      "Am 18. Januar gibt es zum Beispiel Karten, vergleiche Seite 47 und Nummer 3. Dann ist Schluss.",
    ]);
  expect(spoken("Das dauert ca. 10 Minuten. Danach folgt etwas. Und noch etwas.")).toEqual([
    "Das dauert circa 10 Minuten.",
    "Danach folgt etwas.",
    "Und noch etwas.",
  ]);
});

test("numbered and nested lists, tables, code and what cannot be said", () => {
  expect(spoken("3. Lesen\n   - leise\n4. Schreiben")).toEqual([
    "3, Lesen.",
    "leise.",
    "4, Schreiben.",
  ]);
  expect(
    spoken("| Phase | Zeit | |\n|---|---|---|\n| Einstieg | 8–10 Min. | Karte |\n| Ende | | |"),
  ).toEqual(["Einstieg.", "Zeit: 8 bis 10 Minuten.", "Karte.", "Ende."]);
  expect(spoken("```\nlet a = 1;\n```")).toEqual(["Hier steht Programmcode."]);
  expect(spoken("🙂\n\n---\n\n…")).toEqual([]);
});

test("a very long sentence is cut between two words", () => {
  const long = Array.from({ length: 200 }, (_, number) => `Wort${number}`).join(" ");
  const parts = spoken(`${long}.`);
  expect(parts.length).toBeGreaterThan(2);
  expect(parts.every((part) => part.length <= 401)).toBe(true);
  expect(parts.join(" ").replaceAll(".", "")).toBe(long);
  expect(spoken("a".repeat(1_000)).join("").replaceAll(".", "")).toHaveLength(1_000);
});

test.each([
  ["Von 8:00 bis 9:30 Uhr", "Von 8 Uhr bis 9 Uhr 30"],
  ["um 10.15 Uhr", "um 10 Uhr 15"],
  ["am 18.01.2027 und 2027-01-18", "am 18.01.2027 und 2027-01-18"],
  ["Seite 4–6, Klasse 7-9", "Seite 4 bis 6, Klasse 7 bis 9"],
  ["25 m² und 3 km³ bei 20 °C", "25 Quadratmeter und 3 Kubikkilometer bei 20 Grad Celsius"],
  [
    "rund 40 000 km, 5 m tief, Klasse 8g mit 3 min.",
    "rund 40 000 Kilometer, 5 Meter tief, Klasse 8g mit 3 Minuten.",
  ],
  ["90 km/h und 5 m²", "90 Kilometer pro Stunde und 5 Quadratmeter"],
  ["a² + b₁ = −3", "a hoch 2 + b 1 gleich minus 3"],
  ["Einstieg → Erarbeitung", "Einstieg, dann Erarbeitung"],
  ["Die SuS – leise – lesen", "Die Schülerinnen und Schüler, leise, lesen"],
  ["Schüler:innen und Lehrer*innen", "Schüler innen und Lehrer innen"],
  ["Arbeitsblatt_Gradnetz-2.docx ist da", "Arbeitsblatt Gradnetz 2, Word-Datei ist da"],
  ["siehe https://www.zdf.de/kinder/logo?x=1 heute", "siehe zdf.de heute"],
  ["12 : 4 und 3 · 5", "12 geteilt durch 4 und 3 mal 5"],
  ["EA/PA & „Quiz“", "EA, PA und Quiz"],
  ["Dauer: ca. 5 Min. und max. 3 Std.", "Dauer: circa 5 Minuten und maximal 3 Stunden"],
  ["🙂 ☐", ""],
])("%s", (text, expected) => {
  expect(inWords(text)).toBe(expected);
});

test.each([
  [String.raw`a^2 + b^2 = c^2`, "a hoch 2 plus b hoch 2 gleich c hoch 2."],
  [String.raw`\frac{3}{4}`, "3 viertel."],
  [String.raw`\frac{1}{2}`, "ein halb."],
  [String.raw`v = \frac{s}{t}`, "v gleich s durch t."],
  [String.raw`\frac{a+b}{c}`, "Bruch mit Zähler a plus b und Nenner c."],
  [String.raw`\sqrt{16} = 4`, "Wurzel aus 16 gleich 4."],
  [String.raw`\sqrt[3]{x}`, "dritte Wurzel aus x."],
  [String.raw`x_1 \leq -3{,}5`, "x 1 kleiner gleich minus 3,5."],
  [String.raw`f(x) = 2 \cdot x`, "f von x gleich 2 mal x."],
  [String.raw`U = 2l + 2b`, "U gleich 2 l plus 2 b."],
  [String.raw`2g(x)`, "2 g von x."],
  [String.raw`f'(x)`, "f Strich von x."],
  [String.raw`\sum_{i=1}^{n} i`, "Summe von i gleich 1 bis n über i."],
  [String.raw`\lim_{x \to 0} x`, "Limes für x gegen 0 von x."],
  [String.raw`\left|x\right|`, "Betrag von x."],
  [String.raw`\vec{a} \perp \vec{b}`, "Vektor a senkrecht zu Vektor b."],
  [String.raw`\alpha = 90^\circ`, "alpha gleich 90 Grad."],
  [String.raw`\ce{2H2 + O2 -> 2H2O}`, "2 H 2 plus O 2 wird zu 2 H 2 O."],
  [String.raw`\ce{Na+}`, "Na plus."],
])("the formula %s", (latex, expected) => {
  expect(formula(latex)).toBe(expected);
});

test("a very long formula is cut between two words as well", () => {
  const parts = spoken("$$" + Array.from({ length: 90 }, () => "(x)").join("+") + "$$");
  expect(parts.length).toBeGreaterThan(2);
  const words = new Set(parts.join(" ").replaceAll(".", "").split(" "));
  expect([...words].sort()).toEqual(["Klammer", "auf", "plus", "x", "zu"]);
});

test("a formula within a sentence is marked as a whole", () => {
  const [sentence] = sentences("Es gilt $$a^2$$ immer.");
  expect(sentence!.text).toBe("Es gilt a hoch 2 immer.");
  expect(sentence!.place.cloneContents().querySelector(".formula")).not.toBeNull();
});
