import { expect, test } from "vitest";
import {
  beginOn,
  daysBetween,
  daysFrom,
  inFull,
  isDay,
  mondayOf,
  monthOf,
  nameOfMonth,
  nameOfWeek,
  numberOfWeek,
  plusDays,
  plusMonths,
  today,
  weeksOf,
  whenOf,
} from "./days.ts";

const exam = {
  class: null,
  kind: "exam" as const,
  title: "Globus",
  first: "2027-01-18",
  last: "2027-01-18",
  begins: null,
  ends: null,
  note: "",
};

test("the weeks of a month go from Monday to Sunday", () => {
  const january = weeksOf("2027-01");
  expect(january.length).toBe(5);
  expect(january[0]).toEqual([
    "2026-12-28",
    "2026-12-29",
    "2026-12-30",
    "2026-12-31",
    "2027-01-01",
    "2027-01-02",
    "2027-01-03",
  ]);
  expect(january.at(-1)?.at(-1)).toBe("2027-01-31");
  // February 2027 is exactly four weeks long, August 2027 needs six, and December ends in the next year.
  expect(weeksOf("2027-02").map(([monday]) => monday))
    .toEqual(["2027-02-01", "2027-02-08", "2027-02-15", "2027-02-22"]);
  expect(weeksOf("2027-08").length).toBe(6);
  expect(weeksOf("2026-12").at(-1)?.at(-1)).toBe("2027-01-03");
});

test("no day is missing or double when the clocks change", () => {
  for (const month of ["2026-10", "2027-03"]) {
    const days = weeksOf(month).flat();
    expect(new Set(days).size).toBe(days.length);
    for (const [index, day] of days.entries()) expect(day).toBe(plusDays(days[0], index));
  }
  expect(plusDays("2026-10-24", 2)).toBe("2026-10-26");
  expect(plusDays("2027-03-28", 1)).toBe("2027-03-29");
  expect(daysBetween("2026-10-24", "2026-10-26")).toBe(2);
  expect(daysBetween("2027-03-29", "2027-03-28")).toBe(-1);
});

test("goes over the turn of the year and knows leap years", () => {
  expect(plusMonths("2026-12", 1)).toBe("2027-01");
  expect(plusMonths("2027-01", -1)).toBe("2026-12");
  expect(plusDays("2026-12-31", 1)).toBe("2027-01-01");
  expect(plusDays("2028-02-28", 1)).toBe("2028-02-29");
  expect(monthOf("2027-01-18")).toBe("2027-01");
  // Late in the evening it is already the next day in UTC in some countries, but not for the teacher.
  expect(today(new Date(2026, 11, 31, 23, 59))).toBe("2026-12-31");
  expect(today(new Date(2027, 0, 1, 0, 1))).toBe("2027-01-01");
});

test("a week goes from Monday to Sunday and has its number and its name", () => {
  for (const day of ["2027-01-11", "2027-01-13", "2027-01-17"]) {
    expect(mondayOf(day)).toBe("2027-01-11");
  }
  expect(daysFrom("2026-12-28").at(-1)).toBe("2027-01-03");
  // The first week is that with the first Thursday, and some years have 53.
  for (
    const [monday, number] of [
      ["2026-12-21", 52],
      ["2026-12-28", 53],
      ["2027-01-04", 1],
      ["2027-03-29", 13],
      ["2024-12-30", 1],
      ["2025-12-29", 1],
    ] as const
  ) expect(numberOfWeek(monday), monday).toBe(number);
  expect(nameOfWeek("2027-01-11")).toBe("11. bis 17. Januar 2027");
  expect(nameOfWeek("2026-12-28")).toBe("28. Dez. bis 3. Januar 2027");
});

test("accepts only days that exist", () => {
  for (const day of ["2027-01-18", "2028-02-29"]) expect(isDay(day)).toBe(true);
  for (const text of ["", "18.01.2027", "2027-02-29", "2027-13-01", "2027-1-8", "1999-01-01"]) {
    expect(isDay(text), text).toBe(false);
  }
});

test("says in German when a date is", () => {
  expect(inFull("2027-01-18")).toBe("Montag, 18. Januar 2027");
  expect(nameOfMonth("2027-03")).toBe("März 2027");
  const day = "Mo., 18. Jan. 2027";
  expect(whenOf(exam)).toBe(day);
  expect(whenOf({ ...exam, begins: "08:00" })).toBe(`${day}, 8:00 Uhr`);
  expect(whenOf({ ...exam, begins: "08:00", ends: "10:30" })).toBe(`${day}, 8:00 bis 10:30 Uhr`);
  const trip = { ...exam, last: "2027-01-20" };
  expect(whenOf(trip)).toBe(`${day} bis Mi., 20. Jan. 2027`);
  expect(whenOf({ ...trip, begins: "08:00", ends: "00:30" }))
    .toBe(`${day}, 8:00 Uhr bis Mi., 20. Jan. 2027, 0:30 Uhr`);
  expect(beginOn("2027-01-18", { ...trip, begins: "08:00" })).toBe("8:00");
  expect(beginOn("2027-01-19", { ...trip, begins: "08:00" })).toBe(null);
});
