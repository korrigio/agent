import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test } from "vitest";
import type { YearDifference_Serialize as YearDifference } from "./bindings.ts";
import type { NamesInChat } from "./Items.tsx";
import { SuggestedYear, YearStep } from "./YearStep.tsx";

let answers: Record<string, boolean>;
let calls: [string, unknown][];
beforeEach(() => {
  [answers, calls] = [{ can_undo_year: true, undo_year: true }, []];
  mockIPC((command, input) => {
    calls.push([command, input]);
    return answers[command];
  });
});
afterEach(() => {
  cleanup();
  clearMocks();
});

const details = (title: string, lessons: number) => ({ title, lessons, section: "", note: "" });
const before = (lessons: number, isMoved = false, hasNewWords = false) => ({
  lessons,
  isMoved,
  hasNewWords,
});
const difference: YearDifference = {
  year: "2026-08-01",
  rate: 5,
  sequences: [
    { details: details("Globus", 8), isOver: true, before: before(9) },
    { details: details("Klima", 6), isOver: false, before: before(6) },
    { details: details("Europa", 5), isOver: false, before: before(7, true, true) },
    {
      details: { ...details("Wüsten", 1), section: "2.3 Erde", note: "Kapitel 4" },
      isOver: false,
      before: null,
    },
  ],
  gone: [details("Meere", 4)],
  balance: { coming: 26, needed: 20, isEstimate: false },
};
const first: YearDifference = {
  ...difference,
  sequences: difference.sequences.map((one) => ({ ...one, before: null })),
  gone: [],
};

const show = (difference: YearDifference, names: NamesInChat = null) =>
  render(
    <YearStep kind="changedYear" change={4} class={7} difference={difference} names={names} />,
  );
const heading = () => screen.getByRole("heading").textContent;
const lines = () => screen.getAllByRole("listitem").map((line) => line.textContent);

test("says only what is different in a plan, and what that means for the lessons", async () => {
  show(difference);
  const box = within(screen.getByRole("region", { name: /^Plan geändert/ }));
  expect(heading()).toBe("Plan geändert: Schuljahr 2026/27");
  expect(lines()).toEqual([
    "Globus8 Stundenschon fertig",
    "Europa5 Stundenbisher 7 Stunden, an anderer Stelle, mit anderen Angaben",
    "Wüsten2.3 Erde · Kapitel 41 Stundeneu",
  ]);
  box.getByText("Alles andere bleibt, wie es war.");
  box.getByText("Nicht mehr dabei: „Meere“ (4 Stunden)");
  box.getByText("Gerechnet wird mit 2,5 Stunden in der Woche.");
  box.getByText("6 Stunden bleiben frei für Wiederholung und was ausfällt.");
  fireEvent.click(await screen.findByRole("button", { name: "Rückgängig machen" }));
  await screen.findByText("Rückgängig gemacht.");
  expect(calls).toEqual([["can_undo_year", { change: 4 }], ["undo_year", { change: 4 }]]);
});

test("a first plan is shown as a whole, and nothing in it is called new", () => {
  show({ ...first, rate: null, balance: { coming: 1, needed: 0, isEstimate: true } });
  expect(heading()).toBe("Neuer Plan: Schuljahr 2026/27");
  expect(lines()).toHaveLength(4);
  expect(lines().slice(0, 2)).toEqual(["Globus8 Stundenschon fertig", "Klima6 Stunden"]);
  screen.getByText("Ungefähr 1 Stunde bleibt frei für Wiederholung und was ausfällt.");
  expect(screen.queryByText(/Alles andere|Nicht mehr dabei|Gerechnet wird/)).toBeNull();
});

test("says when lessons are missing, and nothing when the app cannot count", () => {
  show({ ...difference, balance: { coming: 17, needed: 20, isEstimate: false } });
  screen.getByText("3 Stunden fehlen bis zum Ende des Schuljahres.");
  cleanup();
  show({ ...difference, balance: null });
  expect(screen.queryByText(/bleiben frei|fehlen/)).toBeNull();
});

test("a plan that somebody has changed since is not taken back", async () => {
  answers.can_undo_year = false;
  show(difference);
  await screen.findByText("Der Plan ist inzwischen anders.");
  expect(screen.queryByRole("button")).toBeNull();
});

test("without a class it says whose plan it is", () => {
  show(difference, new Map([[7, "8b Geografie"]]));
  expect(heading()).toBe("Plan geändert für 8b Geografie: Schuljahr 2026/27");
});

test("an old chat still shows what was suggested then", () => {
  render(<SuggestedYear suggestion={{ ...difference, balance: null }} />);
  expect(heading()).toBe("Vorschlag für das Schuljahr 2026/27");
  expect(lines()[1]).toBe("Klima6 Stunden");
  expect(screen.queryByRole("button")).toBeNull();
});
