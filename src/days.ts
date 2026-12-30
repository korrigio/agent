/**
 * Days as the calendar shows them. A day is a text like 2027-01-18, so days can be compared as they are. Everything is
 * calculated in UTC, which has no change of the clocks that could move a day.
 *
 * `weeksOf` is based on `src/utils/coach/calendar.ts` of ChessRiddle Studio, Copyright (C) 2026 Felix Beck, GPL-3.0. Changed
 * on 2026-12-25: weeks always begin on Monday, and a month is named by its first letters.
 */

import type { CalendarEvent_Serialize as CalendarEvent } from "./bindings.ts";

const DAY = 24 * 60 * 60 * 1000;

/** The first and the last day that the app accepts, see `src-tauri/src/calendar/day.rs`. */
export const YEARS = { min: "2000-01-01", max: "2099-12-31" };

export const WEEKDAYS = [
  "Montag",
  "Dienstag",
  "Mittwoch",
  "Donnerstag",
  "Freitag",
  "Samstag",
  "Sonntag",
];

const dateOf = (day: string) => new Date(`${day}T00:00:00Z`);
const dayOf = (date: Date) => date.toISOString().slice(0, 10);

/** The day where the teacher is. */
export function today(now = new Date()): string {
  const two = (number: number) => `${number}`.padStart(2, "0");
  return `${now.getFullYear()}-${two(now.getMonth() + 1)}-${two(now.getDate())}`;
}

/** Whether there is such a day, in the years of `src-tauri/src/calendar/day.rs`. A field that the system shows as text can contain anything. */
export function isDay(text: string): boolean {
  if (!/^20\d\d-\d\d-\d\d$/.test(text)) return false;
  const date = dateOf(text);
  return !Number.isNaN(date.getTime()) && dayOf(date) === text;
}

export const plusDays = (day: string, days: number) =>
  dayOf(new Date(dateOf(day).getTime() + days * DAY));

/** So many days later the second one is. Below zero if it is earlier. */
export const daysBetween = (first: string, later: string) =>
  (dateOf(later).getTime() - dateOf(first).getTime()) / DAY;

/** 2027-01 for a day in January 2027. */
export const monthOf = (day: string) => day.slice(0, 7);

export function plusMonths(month: string, months: number): string {
  const [year, number] = month.split("-").map(Number);
  return monthOf(dayOf(new Date(Date.UTC(year, number - 1 + months, 1))));
}

// Sunday is 0 there.
export const mondayOf = (day: string) => plusDays(day, 1 - (dateOf(day).getUTCDay() || 7));

/** Whether something that goes on for some days is there on this one. */
export const isOn = (day: string, { first, last }: { first: string; last: string }) =>
  first <= day && day <= last;

/** The days from a Monday to its Sunday. */
export const daysFrom = (monday: string) =>
  Array.from({ length: 7 }, (_, days) => plusDays(monday, days));

/** The number of a week as calendars count it: the first one is that with the first Thursday of the year. */
export function numberOfWeek(monday: string): number {
  const thursday = dateOf(plusDays(monday, 3));
  return Math.floor((thursday.getTime() - Date.UTC(thursday.getUTCFullYear(), 0, 1)) / DAY / 7) + 1;
}

/** All weeks with a day in this month, each from Monday to Sunday. */
export function weeksOf(month: string): string[][] {
  let day = mondayOf(`${month}-01`);
  const weeks: string[][] = [];
  while (monthOf(day) <= month) {
    weeks.push(daysFrom(day));
    day = plusDays(day, 7);
  }
  return weeks;
}

const form = (options: Intl.DateTimeFormatOptions) => {
  const format = new Intl.DateTimeFormat("de", { ...options, timeZone: "UTC" });
  return (day: string) => format.format(dateOf(day));
};

/** Montag, 18. Januar 2027 */
export const inFull = form({ weekday: "long", day: "numeric", month: "long", year: "numeric" });
/** 18. Januar 2027 */
export const inWords = form({ day: "numeric", month: "long", year: "numeric" });
/** Mo., 18. Jan. 2027 */
export const inShort = form({ weekday: "short", day: "numeric", month: "short", year: "numeric" });
/** Montag, 18. Januar */
export const weekdayAndDay = form({ weekday: "long", day: "numeric", month: "long" });
/** Mo., 18. Jan. */
export const shortDay = form({ weekday: "short", day: "numeric", month: "short" });
/** 11. Jan. */
export const dayAndMonth = form({ day: "numeric", month: "short" });
const monthInWords = form({ month: "long", year: "numeric" });
/** Januar 2027 */
export const nameOfMonth = (month: string) => monthInWords(`${month}-01`);

const monthInShort = form({ month: "short" });
/** Jan. */
export const shortMonth = (month: string) => monthInShort(`${month}-01`);

/** 11. bis 17. Januar 2027, or with both months */
export function nameOfWeek(monday: string): string {
  const sunday = plusDays(monday, 6);
  const isOneMonth = monthOf(monday) === monthOf(sunday);
  return `${isOneMonth ? `${Number(monday.slice(8))}.` : dayAndMonth(monday)} bis ${
    inWords(sunday)
  }`;
}

/** 2026/27 for a school year, which is named by its first day. */
export function nameOfYear(year: string): string {
  const begin = Number(year.slice(0, 4));
  return `${begin}/${`${(begin + 1) % 100}`.padStart(2, "0")}`;
}

/** From the lessons in two weeks. */
export const lessonsPerWeek = (rate: number) => `${rate / 2}`.replace(".", ",");
export const lessonsInWords = (count: number) => count === 1 ? "1 Stunde" : `${count} Stunden`;

/** 8:00 */
export const clock = (time: string) => time.replace(/^0/, "");

/** When a date is, in one line: "Mo., 18. Jan. 2027, 8:00 bis 8:45 Uhr". */
export function whenOf(
  { first, last, begins, ends }: Pick<
    CalendarEvent["details"],
    "first" | "last" | "begins" | "ends"
  >,
): string {
  if (first === last) {
    const times = [begins, ends].filter((time) => time !== null).map(clock).join(" bis ");
    return inShort(first) + (times && `, ${times} Uhr`);
  }
  const at = (day: string, time: string | null) =>
    inShort(day) + (time === null ? "" : `, ${clock(time)} Uhr`);
  return `${at(first, begins)} bis ${at(last, ends)}`;
}

/** What it says beside a date in the month: when it begins on this day, or nothing. */
export const beginOn = (day: string, { first, begins }: CalendarEvent["details"]) =>
  begins !== null && day === first ? clock(begins) : null;
