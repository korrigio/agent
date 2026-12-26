/**
 * Notes at the root of the page whether the teacher has used the mouse last. WebKit takes a button that gets the focus after a click,
 * for example in a dialog that has just opened, for one that the keyboard has reached. The variable `--ring` in `style.css` then
 * hides its frame, and `IconButton` does not show its name. The element with the focus does not say it: on macOS a click on a
 * button leaves the focus where it was.
 */
export function watchMouse() {
  const { dataset } = document.documentElement;
  // Before the page itself, which can already move the focus.
  globalThis.addEventListener("pointerdown", () => dataset.mouse = "", true);
  globalThis.addEventListener("keydown", () => delete dataset.mouse, true);
}
