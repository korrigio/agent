import { Channel } from "@tauri-apps/api/core";
import { useCallback, useState } from "react";
import {
  type BackupProblem_Serialize as BackupProblem,
  type BackupSize,
  commands,
  type FoundBackup_Serialize as FoundBackup,
  type SavedBackup,
} from "./bindings.ts";
import { ask, explainBackup } from "./problems.ts";

type Task = "save" | "open" | "close" | "restore";

export type Backup = ReturnType<typeof useBackup>;

/** A backup and its way back. Both go on while the teacher looks at something else. */
export function useBackup() {
  /** Nothing until it is known. */
  const [size, setSize] = useState<BackupSize | null>(null);
  /** What is going on, and how much of it is done in percent. Without a number, the teacher is still choosing a place. */
  const [task, setTask] = useState<{ kind: Task; done: number | null } | null>(null);
  const [saved, setSaved] = useState<SavedBackup | null>(null);
  /** It was checked and waits for the teacher to agree. */
  const [found, setFound] = useState<FoundBackup | null>(null);
  /** What did not work. */
  const [problem, setProblem] = useState<{ kind: Task; text: string } | null>(null);

  const look = useCallback(async () => {
    const result = await ask(commands.backupSize(), explainBackup);
    // Without a size the teacher can save all the same, and learns then what is wrong.
    setSize("data" in result ? result.data : null);
  }, []);

  const run = async <T>(
    kind: Task,
    command: (done: Channel<number>) => Promise<
      { status: "ok"; data: T } | { status: "error"; error: BackupProblem }
    >,
  ): Promise<T | null> => {
    setTask({ kind, done: null });
    setProblem(null);
    const result = await ask(
      command(new Channel((done) => setTask({ kind, done }))),
      explainBackup,
    );
    setTask(null);
    if ("data" in result) return result.data;
    setProblem({ kind, text: result.message });
    return null;
  };

  const save = async (withVersions: boolean) => {
    setSaved(null);
    setSaved(await run("save", (done) => commands.saveBackup(withVersions, done)));
  };
  const open = async () => {
    setFound(await run("open", (done) => commands.openBackup(done)));
  };
  const close = async () => {
    setFound(null);
    await run("close", () => commands.closeBackup());
  };
  /** When this works, the app starts again and nothing comes back. */
  const restore = () => run("restore", () => commands.restoreBackup());

  return { size, look, task, saved, found, problem, save, open, close, restore };
}
