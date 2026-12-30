import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import type { Item_Serialize as Item } from "./bindings.ts";
import { Items } from "./Items.tsx";
import { agent } from "./testChat.ts";

afterEach(cleanup);

test("says what the agent has looked up", () => {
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
    { kind: "searchedFiles", words: "Integral Fläche" },
    { kind: "searchedChats", words: "Einstieg Wahrscheinlichkeit" },
    { kind: "readChat", name: "Bedingte Wahrscheinlichkeit" },
  ];
  render(<Items items={items} onOpenFile={null} onOpenLink={() => {}} />);
  expect(screen.getAllByRole("listitem").map((step) => step.textContent)).toEqual([
    "Inhaltsverzeichnis des Lehrplans „Physik“ angesehen",
    "Im Lehrplan „Physik“ gesucht: Kraft Druck",
    "Im Lehrplan „Physik“ gelesen: Seite 3",
    "Im Lehrplan „Physik“ gelesen: Seite 3 bis 5",
    "Im Lehrplan „Physik“ gelesen: Teil 2",
    "In deinen Dateien gesucht: Integral Fläche",
    "In früheren Chats gesucht: Einstieg Wahrscheinlichkeit",
    "Früheren Chat gelesen: „Bedingte Wahrscheinlichkeit“",
  ]);
});

test("keeps short cells of a table in one line, and only those", () => {
  const table = [
    "| Zeit | Inhalt und Arbeitsform |",
    "| --- | ---: |",
    "| **10 bis 15** Min. | **Aufgaben im Heft lösen** |",
    "| [a](https://a.de) | ![Bild eines Marktplatzes](a.png) |",
  ].join("\n");
  render(<Items items={[agent(table)]} onOpenFile={null} onOpenLink={() => {}} />);
  const isShort = (role: string, name: string) =>
    screen.getByRole(role, { name }).classList.contains("short");
  expect(isShort("columnheader", "Zeit")).toBe(true);
  expect(isShort("cell", "10 bis 15 Min.")).toBe(true);
  expect(isShort("columnheader", "Inhalt und Arbeitsform")).toBe(false);
  expect(isShort("cell", "Aufgaben im Heft lösen")).toBe(false);
  expect(isShort("cell", "a (https://a.de)")).toBe(false);
  expect(isShort("cell", "Bild eines Marktplatzes")).toBe(false);
  for (const cell of [/Arbeitsform/, /Aufgaben/].map((name) => screen.getByText(name))) {
    expect(cell.closest<HTMLElement>("th, td")!.style.textAlign).toBe("right");
  }
});
