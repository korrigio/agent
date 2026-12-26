import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import type { Item_Serialize as Item } from "./bindings.ts";
import { Items } from "./Items.tsx";

afterEach(cleanup);

test("says what the agent has looked up in the curriculum", () => {
  const read = (first: number, last: number, isPaged: boolean): Item => ({
    kind: "readCurriculum",
    title: "Physik",
    first,
    last,
    isPaged,
  });
  const items: Item[] = [
    { kind: "searchedCurriculum", title: "Physik", words: "" },
    { kind: "searchedCurriculum", title: "Physik", words: "Kraft Druck" },
    read(3, 3, true),
    read(3, 5, true),
    read(2, 2, false),
  ];
  render(<Items items={items} onOpenFile={null} onOpenLink={() => {}} />);
  expect(screen.getAllByRole("listitem").map((step) => step.textContent)).toEqual([
    "Inhaltsverzeichnis des Lehrplans „Physik“ angesehen",
    "Im Lehrplan „Physik“ gesucht: Kraft Druck",
    "Im Lehrplan „Physik“ gelesen: Seite 3",
    "Im Lehrplan „Physik“ gelesen: Seite 3 bis 5",
    "Im Lehrplan „Physik“ gelesen: Teil 2",
  ]);
});
