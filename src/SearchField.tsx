import { Search } from "lucide-react";

/** A field that finds something while the teacher writes. */
export function SearchField({ label, placeholder, words, onSearch }: {
  /** What is searched, for screen readers. */
  label: string;
  placeholder: string;
  words: string;
  onSearch: (words: string) => void;
}) {
  return (
    <label className="search">
      <Search />
      <input
        type="search"
        aria-label={label}
        placeholder={placeholder}
        value={words}
        onChange={(event) => onSearch(event.target.value)}
        onKeyDown={(event) => event.key === "Escape" && onSearch("")}
      />
    </label>
  );
}
