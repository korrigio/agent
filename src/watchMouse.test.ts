import { fireEvent } from "@testing-library/react";
import { expect, test } from "vitest";
import { watchMouse } from "./watchMouse.ts";

test("knows whether the mouse or the keyboard was used last", () => {
  watchMouse();
  // The page hears of it only when it is noted already.
  const heard: boolean[] = [];
  const note = () => heard.push(document.documentElement.matches("[data-mouse]"));
  document.body.addEventListener("pointerdown", note);
  document.body.addEventListener("keydown", note);
  expect(document.documentElement.matches("[data-mouse]")).toBe(false);
  fireEvent.pointerDown(document.body);
  fireEvent.keyDown(document.body, { key: "Tab" });
  fireEvent.pointerDown(document.body);
  expect(heard).toEqual([true, false, true]);
});
