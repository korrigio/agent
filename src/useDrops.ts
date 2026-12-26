import { Channel } from "@tauri-apps/api/core";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { commands, type Drag } from "./bindings.ts";
import { ask, explain } from "./problems.ts";

/** What is shown and wants to learn about files, the uppermost one last. The app tells only the last one that has asked. */
const watching: (() => void)[] = [];

/**
 * Files that somebody drags over the window. The app keeps them, and `onDrop` can ask for them. Only one page at a time can do
 * this, and a dialog over it takes its place until it is closed.
 */
export function useDrops(takesDrops: boolean, onDrop: () => void) {
  const [isOver, setIsOver] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const now = useRef({ takesDrops, onDrop });
  // At once, so that a file cannot be dropped just before the page notices that it takes none now.
  useLayoutEffect(() => {
    now.current = { takesDrops, onDrop };
  }, [takesDrops, onDrop]);

  useEffect(() => {
    let isShown = true;
    const drag = new Channel<Drag>((drag) => {
      if (!isShown) return;
      setIsOver(drag === "over");
      if (drag === "dropped" && now.current.takesDrops) now.current.onDrop();
    });
    const watch = () =>
      void ask(commands.watchDrops(drag), explain).then((result) => {
        if (isShown && "message" in result) setProblem(result.message);
      });
    watching.push(watch);
    watch();
    return () => {
      isShown = false;
      const isUppermost = watching.at(-1) === watch;
      watching.splice(watching.indexOf(watch), 1);
      if (isUppermost) watching.at(-1)?.();
    };
  }, []);

  return { isOver: isOver && takesDrops, problem };
}
