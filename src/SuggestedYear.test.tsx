import { cleanup, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import type { YearSuggestion_Serialize as YearSuggestion } from "./bindings.ts";
import { SuggestedYear } from "./SuggestedYear.tsx";

afterEach(cleanup);

const details = (title: string, lessons: number) => ({ title, lessons, section: "", note: "" });
const suggestion: YearSuggestion = {
  year: "2026-08-01",
  replaces: 3,
  rate: null,
  sequences: [
    { details: details("Globus", 8), isOver: true, before: { lessons: 9, isMoved: false } },
    { details: details("Klima", 6), isOver: false, before: { lessons: 6, isMoved: false } },
    { details: details("Europa", 5), isOver: false, before: { lessons: 7, isMoved: true } },
    {
      details: { ...details("Wüsten", 1), section: "2.3 Erde", note: "Kapitel 4" },
      isOver: false,
      before: null,
    },
  ],
  gone: [details("Meere", 4)],
  free: 6,
  isEstimate: false,
};

const lines = () => screen.getAllByRole("listitem").map((line) => line.textContent);

test("says what would be different from the present plan", () => {
  render(<SuggestedYear suggestion={suggestion} />);
  const box = within(screen.getByRole("region", { name: "Vorschlag für das Schuljahr" }));
  expect(box.getByRole("heading").textContent).toBe("Neuer Vorschlag für das Schuljahr 2026/27");
  expect(lines()).toEqual([
    "Globus8 Stundenschon fertig",
    "Klima6 Stunden",
    "Europa5 Stundenbisher 7 Stunden, an anderer Stelle",
    "Wüsten2.3 Erde · Kapitel 41 Stundeneu",
  ]);
  expect(box.getByText("Nicht mehr dabei: „Meere“ (4 Stunden)")).toBeTruthy();
  expect(box.getByText(/^6 Stunden bleiben frei .* wenn du zustimmst/)).toBeTruthy();
});

test("in a first plan nothing is called new", () => {
  const sequences = suggestion.sequences.map((one) => ({ ...one, before: null }));
  const first = { ...suggestion, replaces: null, sequences, gone: [], free: 1, isEstimate: true };
  render(<SuggestedYear suggestion={first} />);
  expect(screen.getByRole("heading").textContent).toBe("Vorschlag für das Schuljahr 2026/27");
  expect(lines().slice(0, 2)).toEqual(["Globus8 Stundenschon fertig", "Klima6 Stunden"]);
  expect(screen.queryByText(/Nicht mehr dabei/)).toBeNull();
  expect(screen.getByText(/^Ungefähr 1 Stunde bleibt frei/)).toBeTruthy();

  // Neither in one that shares nothing with the present plan.
  cleanup();
  render(<SuggestedYear suggestion={{ ...suggestion, sequences }} />);
  expect(lines()[1]).toBe("Klima6 Stunden");
});
