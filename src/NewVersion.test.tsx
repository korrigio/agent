import type { Channel } from "@tauri-apps/api/core";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { NewVersion } from "./NewVersion.tsx";
import { explain, explainUpdate } from "./problems.ts";
import { useUpdate } from "./useUpdate.ts";

/** Undefined if GitHub cannot be reached. */
let version: string | null | undefined;
let notes: string | null;
let asked: number;
let tell: (percent: number) => void;
let fail: (problem: unknown) => void;

beforeEach(() => {
  [version, notes, asked] = ["1.1.0", null, 0];
  // jsdom has no dialogs and no scrolling.
  HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  HTMLDialogElement.prototype.close = function () {
    this.open = false;
  };
  Element.prototype.scrollIntoView = () => {};
  vi.spyOn(console, "error").mockImplementation(() => {});
  mockIPC((command, input) => {
    if (command === "find_update") {
      asked++;
      if (version === undefined) return Promise.reject({ kind: "offline" });
      return version && { version, notes };
    }
    const { done } = input as { done: Channel<number> };
    tell = (percent) => done.onmessage(percent);
    return new Promise((_, reject) => fail = reject);
  });
});

afterEach(() => {
  cleanup();
  clearMocks();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

function Shown() {
  return <NewVersion update={useUpdate()} />;
}

const button = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });

test("says nothing without a newer version and asks again later", async () => {
  vi.useFakeTimers();
  version = null;
  render(<Shown />);
  await act(() => vi.advanceTimersByTimeAsync(1000));
  expect([asked, screen.queryByRole("button")]).toEqual([1, null]);
  version = "1.1.0";
  await act(() => vi.advanceTimersByTimeAsync(12 * 60 * 60 * 1000));
  expect(asked).toBe(2);
  button("Neue Version verfügbar");
});

test("installs only after a click, shows how far it is and why it did not work", async () => {
  render(<Shown />);
  fireEvent.click(await screen.findByRole("button", { name: "Neue Version verfügbar" }));
  screen.getByRole("heading", { name: "Version 1.1.0 installieren" });
  expect(screen.queryByRole("progressbar")).toBeNull();

  fireEvent.click(button("Jetzt installieren"));
  await screen.findByRole("progressbar");
  expect(button("Jetzt installieren").disabled).toBe(true);
  act(() => tell(40));
  screen.getByText("Die neue Version wird geladen: 40 %");
  act(() => tell(100));
  screen.getByText("Die neue Version wird installiert.");

  const problem = { kind: "app" as const, detail: { kind: "agentWorks" as const } };
  await act(async () => {
    fail(problem);
    await Promise.resolve();
  });
  const alert = await screen.findByRole("alert");
  expect(alert.textContent).toMatch(/^Der Agent arbeitet gerade in einem Chat\./);
  expect(button("Jetzt installieren").disabled).toBe(false);
  expect(screen.queryByRole("progressbar")).toBeNull();

  // Neither the problem nor the progress is still there the next time.
  fireEvent.click(button("Später"));
  fireEvent.click(button("Neue Version verfügbar"));
  expect(screen.queryByRole("alert")).toBeNull();
  fireEvent.click(button("Jetzt installieren"));
  await screen.findByText("Die neue Version wird geladen.");
});

test("says what is new, without a link that could be opened", async () => {
  notes = "- **Mein Schuljahr:** Der Plan\n- Mehr auf [dieser Seite](https://example.org)";
  render(<Shown />);
  fireEvent.click(await screen.findByRole("button", { name: "Neue Version verfügbar" }));
  const news = screen.getByRole("region", { name: "Das ist neu" });
  expect([...news.querySelectorAll("li")].map((point) => point.textContent)).toEqual([
    "Mein Schuljahr: Der Plan",
    "Mehr auf dieser Seite (https://example.org)",
  ]);
  // What can be opened in a chat is a button.
  expect(news.querySelector("a, button")).toBeNull();
});

test("leaves out what is new when the release does not say it", async () => {
  render(<Shown />);
  fireEvent.click(await screen.findByRole("button", { name: "Neue Version verfügbar" }));
  button("Jetzt installieren");
  expect(screen.queryByRole("region")).toBeNull();
});

test("a failed question says nothing, and none is asked during the installation", async () => {
  vi.useFakeTimers();
  const later = () => act(() => vi.advanceTimersByTimeAsync(12 * 60 * 60 * 1000));
  render(<Shown />);
  await act(() => vi.advanceTimersByTimeAsync(1000));
  version = undefined;
  await later();
  expect(asked).toBe(2);
  expect(screen.queryByRole("alert")).toBeNull();

  fireEvent.click(button("Neue Version verfügbar"));
  fireEvent.click(button("Jetzt installieren"));
  version = null;
  await later();
  expect(asked).toBe(2);
  screen.getByRole("heading", { name: "Version 1.1.0 installieren" });
});

test("says for each problem what the teacher can do", () => {
  expect(explainUpdate({ kind: "offline" })).toMatch(/Internetverbindung/);
  expect(explainUpdate({ kind: "damaged" })).toMatch(/nicht die echte neue Version/);
  expect(explainUpdate({ kind: "notInstalled" })).toMatch(/weiterarbeiten/);
  expect(explainUpdate({ kind: "app", detail: { kind: "unfinished" } }))
    .toBe(explain({ kind: "unfinished" }));
  // What Tauri itself refuses is only a text.
  expect(explainUpdate("no" as never)).not.toBe("");
  expect(explainUpdate("no" as never)).toBeTypeOf("string");
});
