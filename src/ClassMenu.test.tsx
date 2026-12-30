import { cleanup, createEvent, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, expect, test } from "vitest";
import { ClassMenu } from "./ClassMenu.tsx";

const NAMES = ["8a", "8b Geografie", "8b Mathe", "10c", "11", "12"];
const classes = NAMES.map((name, id) => ({
  id,
  name,
  kind: "class" as const,
  colour: "blue" as const,
  folders: [],
}));

beforeEach(() => {
  // jsdom has no layout to scroll in. Newer browsers return a promise here.
  Element.prototype.scrollIntoView = () => Promise.resolve();
});
afterEach(cleanup);

/** The start page has "Ohne Klasse" as a choice. */
function Start({ first = null }: { first?: number | null }) {
  const [classId, choose] = useState(first);
  return (
    <>
      <ClassMenu
        label="Klasse:"
        classes={classes}
        classId={classId}
        none="Ohne Klasse"
        canBeNone
        onChoose={choose}
      />
      <input aria-label="Nachricht" />
    </>
  );
}

const button = () => screen.getByRole<HTMLButtonElement>("combobox");
const options = () => screen.queryAllByRole("option");
/** The line where the keyboard is, as a screen reader finds it. */
const active = () =>
  document.getElementById(button().getAttribute("aria-activedescendant") ?? "")?.textContent;
let now = 10_000;
/** Presses a key, a moment after the last one. Returns whether the system may still do what it does with it. */
function press(key: string, after = 100, rest: KeyboardEventInit = {}) {
  const event = createEvent.keyDown(button(), { key, ...rest });
  Object.defineProperty(event, "timeStamp", { value: now += after });
  return fireEvent(button(), event);
}

test("chooses a class with the mouse", () => {
  render(<Start />);
  expect(button().ariaLabel).toBe("Klasse: Ohne Klasse");
  expect(options()).toEqual([]);
  fireEvent.click(button());
  expect(options().map((one) => one.textContent)).toEqual(["Ohne Klasse", ...NAMES]);
  expect(options().filter((one) => one.ariaSelected === "true")).toEqual([options()[0]]);
  // Otherwise the button would lose the focus, and with it the keys.
  expect(fireEvent.mouseDown(options()[2])).toBe(false);
  fireEvent.click(options()[2]);
  expect(options()).toEqual([]);
  expect(button().ariaLabel).toBe("Klasse: 8b Geografie");
  expect(button().textContent).toBe("8b Geografie");

  fireEvent.click(button());
  expect(options().filter((one) => one.ariaSelected === "true")).toEqual([options()[2]]);
  fireEvent.click(options()[0]);
  expect(button().textContent).toBe("Ohne Klasse");
});

test("chooses a class with the arrows and Enter", () => {
  render(<Start first={1} />);
  press("ArrowDown");
  expect(button().ariaExpanded).toBe("true");
  expect(document.activeElement).toBe(button());
  expect(active()).toBe("8b Geografie");
  press("ArrowDown");
  expect(active()).toBe("8b Mathe");
  press("Home");
  press("ArrowUp");
  expect(active()).toBe("Ohne Klasse");
  press("End");
  press("ArrowDown");
  expect(active()).toBe("12");
  // Nothing is chosen until then.
  expect(button().textContent).toBe("8b Geografie");
  press("Enter");
  expect(options()).toEqual([]);
  expect(button().textContent).toBe("12");
  press("ArrowUp");
  press("ArrowUp");
  press(" ");
  expect(button().textContent).toBe("11");
});

test("finds a class by the first letters of its name", () => {
  render(<Start />);
  press("8");
  expect(active()).toBe("8a");
  press("Shift");
  press("B");
  expect(active()).toBe("8b Geografie");
  // Within a name the space bar is a letter.
  press(" ");
  expect(active()).toBe("8b Geografie");
  press("m");
  expect(active()).toBe("8b Mathe");
  // Later a new name begins, and the same letter goes on to the next one.
  press("1", 2000);
  expect(active()).toBe("10c");
  press("1");
  expect(active()).toBe("11");
  press("8", 2000);
  press("8");
  expect(active()).toBe("8b Geografie");
  press("x", 2000);
  expect(active()).toBe("8b Geografie");
  press(" ", 2000);
  expect(button().textContent).toBe("8b Geografie");
});

test("after an arrow or a new opening, the letters begin a new name", () => {
  render(<Start />);
  press("8");
  press("ArrowDown");
  // The space bar chooses again.
  press(" ");
  expect(options()).toEqual([]);
  expect(button().textContent).toBe("8b Geografie");
  press("8");
  fireEvent.pointerDown(document.body);
  press("1");
  expect(active()).toBe("10c");
  // On a closed list it is left to the button, which opens it.
  fireEvent.pointerDown(document.body);
  expect(press(" ")).toBe(true);
  expect(options()).toEqual([]);
});

test("leaves shortcuts to the system", () => {
  render(<Start />);
  for (const rest of [{ ctrlKey: true }, { metaKey: true }, { altKey: true }]) {
    press("8", 100, rest);
  }
  expect(options()).toEqual([]);
});

test("stays open while the teacher uses the list, and closes when its place changes", () => {
  render(<Start />);
  const isOpen = () => options().length > 0;
  fireEvent.click(button());
  fireEvent.pointerDown(options()[3]);
  fireEvent.scroll(screen.getByRole("listbox"));
  fireEvent.pointerMove(options()[3]);
  expect(active()).toBe("8b Mathe");
  fireEvent.scroll(document.body);
  expect(isOpen()).toBe(false);
  fireEvent.click(button());
  fireEvent(window, new Event("resize"));
  expect(isOpen()).toBe(false);
  fireEvent.click(button());
  expect(isOpen()).toBe(true);
  fireEvent.click(button());
  expect(isOpen()).toBe(false);
});

test("opens where the window has more room", () => {
  render(<Start />);
  const at = (top: number) => {
    button().getBoundingClientRect = () => new DOMRect(40, top, 100, 30);
    fireEvent.click(button());
    const { top: below, bottom: above, maxHeight } = screen.getByRole("listbox").style;
    press("Escape");
    return { below, above, maxHeight };
  };
  // The button is 30 high, and 6 stay free beside it and at the edge of the window.
  const height = globalThis.innerHeight;
  expect(at(100)).toEqual({
    below: `${100 + 30 + 6}px`,
    above: "",
    maxHeight: `${height - 130 - 2 * 6}px`,
  });
  expect(at(height - 50)).toEqual({
    below: "",
    above: `${50 + 6}px`,
    maxHeight: `${height - 50 - 2 * 6}px`,
  });
});

test("Escape, a click outside and another field close the list and choose nothing", () => {
  render(<Start first={3} />);
  const open = () => {
    fireEvent.click(button());
    press("ArrowDown");
    expect(active()).toBe("11");
  };
  open();
  // Otherwise a dialog around it would close as well.
  expect(press("Escape")).toBe(false);
  expect(options()).toEqual([]);
  expect(press("Escape")).toBe(true);
  expect(document.activeElement).toBe(button());
  open();
  fireEvent.pointerDown(document.body);
  expect(options()).toEqual([]);
  open();
  screen.getByLabelText("Nachricht").focus();
  return expect.poll(options).toEqual([]).then(() => expect(button().textContent).toBe("10c"));
});

test("without a chosen class, the list begins with the first one", () => {
  render(
    <ClassMenu
      label="Welche?"
      classes={classes}
      classId={null}
      none="Klasse wählen"
      onChoose={() => {}}
    />,
  );
  expect(button().ariaLabel).toBe("Welche? Klasse wählen");
  press("8");
  expect(active()).toBe("8a");
  expect(options().map((one) => one.textContent)).toEqual(NAMES);
  expect(options().some((one) => one.ariaSelected === "true")).toBe(false);
});
