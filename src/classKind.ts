import { BriefcaseBusiness, FolderKanban, ListOrdered, type LucideIcon, Users } from "lucide-react";
import type { Class_Serialize as Class, ClassKind } from "./bindings.ts";

/** The app cuts off a longer name, see `MAX_NAME` in `src-tauri/src/files/classes.rs`. */
export const MAX_NAME = 100;

/** What the teacher reads about a class, and about an area beside their classes. Everywhere else in the code a class can be both. */
type Words = {
  /** Stands beside its name in a list. */
  icon: LucideIcon;
  /** The heading above all of them. */
  all: string;
  /** The button that makes one. */
  create: string;
  edit: string;
  /** The question for the name of a new one, and an example. */
  whichName: string;
  example: string;
  /** At the beginning of a sentence or as a heading. */
  this: string;
  ofThis: string;
  /** What has notes of its own in it. */
  part: { icon: LucideIcon; one: string; many: string };
};

export const WORDS: Record<ClassKind, Words> = {
  class: {
    icon: Users,
    all: "Klassen",
    create: "Neue Klasse",
    edit: "Klasse bearbeiten",
    whichName: "Wie heißt die Klasse?",
    example: "8b Geografie",
    this: "Diese Klasse",
    ofThis: "dieser Klasse",
    part: { icon: ListOrdered, one: "Unterrichtssequenz", many: "Unterrichtssequenzen" },
  },
  area: {
    icon: BriefcaseBusiness,
    all: "Bereiche",
    create: "Neuer Bereich",
    edit: "Bereich bearbeiten",
    whichName: "Wie heißt der Bereich?",
    example: "Oberstufenkoordination",
    this: "Dieser Bereich",
    ofThis: "dieses Bereichs",
    part: { icon: FolderKanban, one: "Projekt", many: "Projekte" },
  },
};

export const isArea = ({ kind }: { kind: ClassKind }) => kind === "area";

/** Those of this kind, in their order. */
export const ofKind = (kind: ClassKind, all: Class[]) => all.filter((one) => one.kind === kind);
