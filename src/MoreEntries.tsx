/** Below a list of which the teacher only sees the first entries. */
export function MoreEntries({ folded, showsAll, onShowAll }: {
  /** So many are not shown at first. */
  folded: number;
  showsAll: boolean;
  onShowAll: (showsAll: boolean) => void;
}) {
  if (folded <= 0) return null;
  return (
    <button
      type="button"
      className="link"
      aria-expanded={showsAll}
      onClick={() => onShowAll(!showsAll)}
    >
      {showsAll
        ? "Weniger anzeigen"
        : folded === 1
        ? "1 weiteren Eintrag anzeigen"
        : `${folded} weitere Einträge anzeigen`}
    </button>
  );
}
