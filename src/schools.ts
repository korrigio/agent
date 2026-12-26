import type { FederalState } from "./bindings.ts";

/** Every state has these. Special schools have many official names, and this one everybody understands. */
const EVERYWHERE = ["Gymnasium", "Förderschule"];

/**
 * The other types of general secondary schools, as the states name them. From the pages of the states and of the KMK, 2026-12-26.
 */
const OTHERS: Record<FederalState, string[]> = {
  BW: ["Gemeinschaftsschule", "Realschule", "Werkrealschule oder Hauptschule"],
  BY: ["Mittelschule", "Realschule"],
  BE: ["Gemeinschaftsschule", "Integrierte Sekundarschule"],
  BB: ["Gesamtschule", "Oberschule"],
  HB: ["Oberschule"],
  HH: ["Stadtteilschule"],
  HE: ["Gesamtschule", "Hauptschule", "Mittelstufenschule", "Realschule"],
  MV: ["Gesamtschule", "Regionale Schule"],
  NI: ["Gesamtschule", "Hauptschule", "Oberschule", "Realschule"],
  NW: ["Gesamtschule", "Hauptschule", "Realschule", "Sekundarschule"],
  RP: ["Integrierte Gesamtschule", "Realschule plus"],
  SL: ["Gemeinschaftsschule"],
  SN: ["Gemeinschaftsschule", "Oberschule"],
  ST: ["Gemeinschaftsschule", "Gesamtschule", "Sekundarschule"],
  SH: ["Gemeinschaftsschule"],
  TH: ["Gemeinschaftsschule", "Gesamtschule", "Regelschule"],
};

/** The types of schools in this state, or in all of them. */
export function schoolsIn(state: FederalState | null): string[] {
  const others = state === null ? Object.values(OTHERS).flat() : OTHERS[state];
  return [...new Set([...EVERYWHERE, ...others])].sort((a, b) => a.localeCompare(b, "de"));
}
