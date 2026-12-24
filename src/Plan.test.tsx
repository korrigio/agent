import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import type { Plan as TidyPlan } from "./bindings.ts";
import { Items } from "./Items.tsx";
import { carriedOut } from "./Plan.tsx";

afterEach(cleanup);

const plan: TidyPlan = {
  answer: 1,
  moves: [
    { from: "8b/Karte neu2.pdf", to: "8b/Globus/Weltkarte.pdf" },
    { from: "8b/alt/Plan.docx", to: "8b/Globus/Plan.docx" },
    { from: "8b/Test.docx", to: "8b/Prüfung 1.docx" },
  ],
  copies: [{ path: "8b/alt/Karte.pdf", sameAs: "8b/Karte neu2.pdf" }],
  newFolders: ["8b/Globus"],
  unsure: ["Gehört „Blatt.docx“ noch zum Globus?"],
};
const show = (value: TidyPlan) => {
  render(<Items items={[{ kind: "planned", ...value }]} onOpenFile={null} onOpenLink={() => {}} />);
  return screen.getByRole("region", { name: "Vorschlag zum Aufräumen" });
};

test("shows new folders, old names, copies and doubts before anything happens", () => {
  const shown = show(plan);
  expect(shown.textContent).toContain(
    "2 Dateien in einen anderen Ordner · 2 Dateien mit neuem Namen · 1 neuer Ordner · " +
      "1 überzählige Kopie wird entfernt",
  );
  expect(within(shown).getByText("Gehört „Blatt.docx“ noch zum Globus?")).toBeTruthy();
  expect(shown.textContent).toContain("Es ändert sich erst etwas, wenn du zustimmst.");
  const [top, globus, copies] = [...shown.querySelectorAll("details")];
  expect(top.textContent).toBe("8b1 DateiPrüfung 1.docxbisher Test.docx");
  expect(globus.textContent).toBe(
    "Globusneu2 DateienPlan.docxbisher alt/Plan.docxWeltkarte.pdfbisher Karte neu2.pdf",
  );
  expect(copies.textContent).toContain("alt/Karte.pdfgenau gleich wie Karte neu2.pdf");
  // Several hundred files stay readable, because each folder opens on its own.
  expect(globus.open).toBe(false);
  fireEvent.click(globus.querySelector("summary")!);
  expect(globus.open).toBe(true);
});

test("names the linked folders when there are several", () => {
  const moves = [{ from: "8b/a.docx", to: "Material/a.docx" }];
  const shown = show({ ...plan, moves, copies: [], newFolders: [], unsure: [] });
  expect(shown.querySelector("details")!.textContent).toBe("Material1 Dateia.docxbisher 8b/a.docx");
  expect(shown.textContent).not.toMatch(/unsicher|Kopie/);
});

test("says in one line what was done", () => {
  expect(carriedOut({ moved: 380, removed: 5 })).toBe(
    "380 Dateien verschoben oder umbenannt, 5 überzählige Kopien entfernt",
  );
  expect(carriedOut({ moved: 0, removed: 1 })).toBe("1 überzählige Kopie entfernt");
});
