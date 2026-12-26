import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { Pencil, Trash2 } from "lucide-react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { IconButton } from "./IconButton.tsx";

beforeEach(() => void vi.useFakeTimers());

afterEach(() => {
  cleanup();
  delete document.documentElement.dataset.mouse;
  vi.useRealTimers();
  vi.restoreAllMocks();
});

const tip = () => document.querySelector<HTMLElement>(".tip");
const button = (name: string) => screen.getByRole("button", { name });
const wait = (time: number) => act(() => vi.advanceTimersByTime(time));

test("the name comes when the mouse stays, and from one icon to the next at once", () => {
  const onClick = vi.fn();
  render(
    <>
      <IconButton icon={Pencil} name="Umbenennen" onClick={onClick} />
      <IconButton icon={Trash2} name="Löschen" />
    </>,
  );
  const [rename, remove] = [button("Umbenennen"), button("Löschen")];
  // The mouse only passes over both.
  fireEvent.mouseEnter(rename);
  wait(399);
  expect(tip()).toBeNull();
  fireEvent.mouseLeave(rename);
  fireEvent.mouseEnter(remove);
  expect(tip()).toBeNull();
  fireEvent.mouseLeave(remove);
  wait(1000);
  expect(tip()).toBeNull();

  fireEvent.mouseEnter(rename);
  wait(400);
  expect(tip()!.textContent).toBe("Umbenennen");
  fireEvent.mouseLeave(rename);
  expect(tip()).toBeNull();
  wait(199);
  fireEvent.mouseEnter(remove);
  expect(tip()!.textContent).toBe("Löschen");
  fireEvent.mouseLeave(remove);
  wait(200);
  fireEvent.mouseEnter(rename);
  expect(tip()).toBeNull();

  // Who clicks knows it already.
  fireEvent.click(rename);
  wait(1000);
  expect(tip()).toBeNull();
  expect(onClick).toHaveBeenCalledOnce();
});

test("a click that moves the focus to an icon does not show its name", () => {
  render(<IconButton icon={Pencil} name="Umbenennen" />);
  document.documentElement.dataset.mouse = "";
  act(() => button("Umbenennen").focus());
  expect(tip()).toBeNull();
  act(() => button("Umbenennen").blur());
  delete document.documentElement.dataset.mouse;
  act(() => button("Umbenennen").focus());
  expect(tip()!.textContent).toBe("Umbenennen");
});

test("the name stands below the icon, and above only when there is no room", () => {
  // The window of the tests.
  const { innerWidth, innerHeight } = globalThis;
  // Without its place, the name could have less room beside it and would be higher.
  let height = 28;
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(function (
    this: HTMLElement,
  ) {
    return this.style.left && this.style.right ? height : 90;
  });
  const placeOf = (bottom: number, left = 100) => {
    render(<IconButton icon={Pencil} name="Umbenennen" />);
    const rename = button("Umbenennen");
    rename.getBoundingClientRect = () => new DOMRect(left, bottom - 28, 28, 28);
    // As with the keyboard.
    act(() => rename.focus());
    const { top, bottom: below, left: from, right } = tip()!.style;
    cleanup();
    return { top, bottom: below, left: from, right };
  };
  expect(placeOf(100)).toEqual({ top: "104px", bottom: "auto", left: "100px", right: "auto" });
  // The message field stands above such an icon, so the name rather touches the edge of the button.
  expect(placeOf(innerHeight - 27).top).toBe(`${innerHeight - 30}px`);
  expect(placeOf(innerHeight - 25).top).toBe(`${innerHeight - 30}px`);
  expect(placeOf(innerHeight - 24)).toMatchObject({ top: "auto", bottom: "56px" });
  expect(placeOf(100, innerWidth - 40)).toMatchObject({ left: "auto", right: "12px" });

  const { rerender } = render(<IconButton icon={Pencil} name="Umbenennen" />);
  const rename = button("Umbenennen");
  rename.getBoundingClientRect = () => new DOMRect(100, innerHeight - 55, 28, 28);
  act(() => rename.focus());
  expect(tip()!.style.bottom).toBe("auto");
  // A longer text takes its place meanwhile.
  height = 46;
  rerender(<IconButton icon={Pencil} name="Umbenennen" unavailable="Halte den Agenten an." />);
  expect(tip()!.style.bottom).toBe("59px");
});
