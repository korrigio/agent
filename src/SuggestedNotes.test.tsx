import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import type { SuggestedNote } from "./bindings.ts";
import { SuggestedNotes } from "./SuggestedNotes.tsx";

afterEach(cleanup);

const note = (rest: Pick<SuggestedNote, "place"> & Partial<SuggestedNote>): SuggestedNote => ({
  text: null,
  replaces: [],
  isNew: false,
  ...rest,
});

test("names the projects of an area", () => {
  const project = { kind: "series" as const, class: 9, name: "Kurswahl" };
  render(
    <SuggestedNotes
      kind="area"
      notes={[
        note({ place: project, text: "Ziel: Wahl bis März" }),
        note({ place: { kind: "class", class: 9 }, text: "Koordiniert die Oberstufe" }),
      ]}
    />,
  );
  const titles = screen.getAllByRole("heading", { level: 4 }).map((one) => one.textContent);
  expect(titles).toEqual(["Dieser Bereich", "Projekt „Kurswahl“"]);
});

test("shows a suggestion sorted by what it is about, with what changes and what goes", () => {
  const globe = { kind: "series" as const, class: 7, name: "Globus" };
  const group = { kind: "class" as const, class: 7 };
  render(
    <SuggestedNotes
      kind="class"
      notes={[
        note({ place: globe, replaces: [{ id: 3, text: "Ziel: Orte angeben" }] }),
        note({ place: group, text: "Laute Klasse" }),
        note({ place: { kind: "subject", name: "Geografie" }, text: "Buch: Terra 8" }),
        note({
          place: group,
          text: "Kapitel 1.8 ist fertig",
          replaces: [{ id: 1, text: "Kapitel 1.7 ist fertig" }],
        }),
        note({ place: { kind: "teacher" }, text: "Gymnasium in Bayern" }),
      ]}
    />,
  );
  const titles = screen.getAllByRole("heading", { level: 4 }).map((one) => one.textContent);
  expect(titles).toEqual([
    "Über dich",
    "Fach Geografie",
    "Diese Klasse",
    "Unterrichtssequenz „Globus“",
  ]);
  expect(screen.getAllByRole("listitem").map((one) => one.textContent)).toEqual([
    "Gymnasium in Bayern",
    "Buch: Terra 8",
    "Laute Klasse",
    "Kapitel 1.8 ist fertigbisher „Kapitel 1.7 ist fertig“",
    "Nicht mehr: „Ziel: Orte angeben“",
  ]);
});
