import { Channel } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import { commands, type Drag } from "./bindings.ts";
import { ask, explain } from "./problems.ts";

/**
 * Files that somebody drags over the window. The app keeps them, and `onDrop` can ask for them. Only one page at a time can do
 * this, because the app tells it only to the last one.
 */
export function useDrops(takesDrops: boolean, onDrop: () => void) {
  const [isOver, setIsOver] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const now = useRef({ takesDrops, onDrop });
  useEffect(() => {
    now.current = { takesDrops, onDrop };
  }, [takesDrops, onDrop]);

  useEffect(() => {
    let isShown = true;
    const drag = new Channel<Drag>((drag) => {
      if (!isShown) return;
      setIsOver(drag === "over");
      if (drag === "dropped" && now.current.takesDrops) now.current.onDrop();
    });
    void ask(commands.watchDrops(drag), explain).then((result) => {
      if (isShown && "message" in result) setProblem(result.message);
    });
    return () => {
      isShown = false;
    };
  }, []);

  return { isOver: isOver && takesDrops, problem };
}
