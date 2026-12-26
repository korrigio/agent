import { useCallback, useEffect, useState } from "react";
import { commands, type Listing_Serialize as Listing } from "./bindings.ts";
import { ask, explain } from "./problems.ts";
import { useLatest } from "./useAction.ts";

/** The files of a class to choose from, and why some may be missing. Without a class there are none. */
export function useClassFiles(classId: number | null) {
  const [listing, setListing] = useState<Listing | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const begin = useLatest();
  const renew = useCallback(async () => {
    if (classId === null) return;
    const isLast = begin();
    const result = await ask(commands.listFiles(classId), explain);
    if (!isLast()) return;
    if ("message" in result) return setProblem(result.message);
    const { missing } = result.data;
    setProblem(missing.length > 0 ? explain({ kind: "folderUnreadable", files: missing }) : null);
    setListing(result.data);
  }, [classId, begin]);
  useEffect(() => void renew(), [renew]);
  return { listing, problem, renew };
}
