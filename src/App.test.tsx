import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { App } from "./App.tsx";
import type { Folder } from "./bindings.ts";

const TRUNCATED = /Du siehst nur einen Teil/;
const UNREADABLE_PARTS = /lassen sich nicht öffnen und fehlen/;

const folder: Folder = {
  name: "8b Geografie",
  files: [
    { folder: "Globus", name: "1.10 Zeitzonen.pptx" },
    { folder: "Globus", name: "1.9 Längengrade.pptx" },
    { folder: "", name: "Plan.docx" },
  ],
  truncated: false,
  unreadable: false,
};

afterEach(() => {
  cleanup();
  clearMocks();
  vi.restoreAllMocks();
});

/** Renders the window; each click on the button gets the next answer. */
function open(...answers: (() => unknown)[]) {
  mockIPC((command) => {
    expect(command).toBe("choose_folder");
    return answers.shift()!();
  });
  render(<App />);
}

async function choose() {
  fireEvent.click(await screen.findByRole("button", { name: /auswählen/ }));
  await vi.waitFor(() =>
    expect(screen.getByRole<HTMLButtonElement>("button").disabled).toBe(false)
  );
}

const listed = () =>
  [...document.querySelectorAll(".files section")].map((section) => [
    section.querySelector("h2")?.textContent,
    ...[...section.querySelectorAll("li")].map((file) => file.textContent),
  ]);

const allFiles = [
  [undefined, "Plan.docx"],
  ["Globus", "1.9 Längengrade.pptx", "1.10 Zeitzonen.pptx"],
];

test("groups the files by subfolder and sorts them like a teacher", async () => {
  open(() => folder);
  await choose();
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("8b Geografie");
  expect(listed()).toEqual(allFiles);
  expect(screen.queryByText(TRUNCATED)).toBeNull();
  expect(screen.queryByText(UNREADABLE_PARTS)).toBeNull();
});

test("says why files are missing", async () => {
  open(() => ({ ...folder, truncated: true }), () => ({ ...folder, unreadable: true }));
  await choose();
  expect(screen.queryByText(TRUNCATED)).not.toBeNull();
  expect(screen.queryByText(UNREADABLE_PARTS)).toBeNull();
  await choose();
  expect(screen.queryByText(TRUNCATED)).toBeNull();
  expect(screen.queryByText(UNREADABLE_PARTS)).not.toBeNull();
});

test("says when a folder is empty", async () => {
  open(() => ({ ...folder, files: [] }));
  await choose();
  expect(screen.queryByText("In diesem Ordner sind keine Dateien.")).not.toBeNull();
});

test("keeps the list when the teacher cancels", async () => {
  open(() => folder, () => null);
  await choose();
  await choose();
  expect(listed()).toEqual(allFiles);
  expect(screen.queryByRole("alert")).toBeNull();
});

test("shows what went wrong and keeps the list", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  open(
    () => folder,
    () => Promise.reject("unreadable"),
    () => Promise.reject("interrupted"),
    () => Promise.reject(new Error("no such command")),
    () => folder,
  );
  await choose();
  await choose();
  expect(screen.getByRole("alert").textContent).toMatch(/lässt sich nicht öffnen/);
  expect(listed()).toEqual(allFiles);
  for (const _ of ["interrupted", "no such command"]) {
    await choose();
    expect(screen.getByRole("alert").textContent).toMatch(/konnte nicht geladen werden/);
    expect(listed()).toEqual(allFiles);
  }
  await choose();
  expect(screen.queryByRole("alert")).toBeNull();
});

test("explains why nothing can be written yet", () => {
  open();
  const input = screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Nachricht" });
  expect(input.disabled).toBe(true);
  const reason = document.getElementById(input.getAttribute("aria-describedby")!);
  expect(reason?.textContent).toMatch(/sobald eine KI verbunden ist/);
});
