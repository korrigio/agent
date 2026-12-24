import { useCallback, useEffect, useState } from "react";
import { type Class_Serialize as Class, commands } from "./bindings.ts";
import { ClassPage } from "./ClassPage.tsx";
import { Overview } from "./Overview.tsx";
import { ask, explain } from "./problems.ts";
import { useAction } from "./useAction.ts";

/** The overview of all classes, or the class that is open. */
export function App() {
  const [classes, setClasses] = useState<Class[] | null>(null);
  const [open, setOpen] = useState<{ known: Class; isNew: boolean } | null>(null);
  /** Why the classes cannot be shown. */
  const [listProblem, setListProblem] = useState<string | null>(null);
  const { busy, problem, setProblem, run } = useAction();

  const renew = useCallback(async () => {
    const result = await ask(commands.listClasses(), explain);
    if ("message" in result) return setListProblem(result.message);
    setListProblem(null);
    setClasses(result.data);
  }, []);

  // Also when the teacher comes back, for example after closing another window of the app.
  useEffect(() => {
    if (open) return;
    void renew();
    const onFocus = () => void renew();
    globalThis.addEventListener("focus", onFocus);
    return () => globalThis.removeEventListener("focus", onFocus);
  }, [open, renew]);

  const create = () =>
    run(async () => {
      const result = await ask(commands.createClass(), explain);
      if ("message" in result) return result.message;
      if (result.data) setOpen({ known: result.data, isNew: true });
      return null;
    });

  const openLicences = () =>
    run(async () => {
      const result = await ask(commands.openLicences(), explain);
      return "message" in result ? result.message : null;
    });

  if (open) return <ClassPage key={open.known.id} {...open} onClose={() => setOpen(null)} />;
  return (
    <Overview
      classes={classes}
      problem={problem ?? listProblem}
      busy={busy}
      onOpen={(known) => {
        setProblem(null);
        setOpen({ known, isNew: false });
      }}
      onCreate={create}
      onOpenLicences={openLicences}
    />
  );
}
