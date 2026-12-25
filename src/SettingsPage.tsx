import {
  Archive,
  Bell,
  Brain,
  CalendarDays,
  KeyRound,
  LayoutTemplate,
  type LucideIcon,
  Mic,
  Plug,
  Scale,
  SlidersHorizontal,
  Type,
} from "lucide-react";
import { type ReactNode, useId, useState } from "react";
import { Accounts, type AccountsProps, NoAccountsYet } from "./Accounts.tsx";
import { BackupPoint } from "./Backup.tsx";
import { BarLink } from "./Bar.tsx";
import type {
  Class_Serialize as Class,
  Settings_Serialize as Settings,
  Wording,
} from "./bindings.ts";
import { Holidays, type HolidaysProps } from "./Holidays.tsx";
import { ModelChoice, Option } from "./ModelMenu.tsx";
import { type Access, startingChoice } from "./models.ts";
import { SpeechModel } from "./Speak.tsx";
import { Templates } from "./Templates.tsx";
import { TimetablePoint } from "./Timetable.tsx";
import type { Backup } from "./useBackup.ts";
import type { Speech } from "./useSpeech.ts";
import type { Timetable } from "./useTimetable.ts";

/** One part of the settings. Only one of them is shown at a time. */
export type Point =
  | "ai"
  | "model"
  | "notes"
  | "wording"
  | "templates"
  | "speech"
  | "messages"
  | "calendar"
  | "backup"
  | "licences";

/** In the order of the menu. */
const POINTS: Record<Point, { name: string; icon: LucideIcon }> = {
  ai: { name: "KI-Zugänge", icon: KeyRound },
  model: { name: "Modell und Gründlichkeit", icon: SlidersHorizontal },
  notes: { name: "Gedächtnis", icon: Brain },
  wording: { name: "Schreibweise", icon: Type },
  templates: { name: "Vorlagen", icon: LayoutTemplate },
  speech: { name: "Sprechen", icon: Mic },
  messages: { name: "Meldungen", icon: Bell },
  calendar: { name: "Kalender", icon: CalendarDays },
  backup: { name: "Sicherung", icon: Archive },
  licences: { name: "Lizenzen", icon: Scale },
};

const WORDINGS: Record<Wording, string> = {
  short: "die Schüler",
  both: "die Schülerinnen und Schüler",
  colon: "die Schüler:innen",
};

/** Everything that the teacher can set, in one place, with a menu of its points. */
export function SettingsPage(
  {
    hidden,
    point,
    onPoint,
    accounts,
    accountsProblem,
    access,
    settings,
    isUnreadable,
    onChange,
    speech,
    notes,
    holidays,
    timetable,
    classes,
    onNewClass,
    backup,
    busy,
    onOpenLicences,
  }: {
    /** Something else stands in its place for a moment. */
    hidden: boolean;
    /** The open one. */
    point: Point;
    onPoint: (point: Point) => void;
    /** Nothing until they are loaded. */
    accounts: AccountsProps | null;
    /** Why they cannot be loaded. */
    accountsProblem: string | null;
    access: Access;
    /** Nothing until they are read. */
    settings: Settings | null;
    /** They cannot be read. */
    isUnreadable: boolean;
    /** Stores what the teacher changes. Returns why it was not stored. */
    onChange: (changed: Partial<Settings>) => Promise<string | null>;
    speech: Speech;
    /** Everything that the agent remembers. */
    notes: ReactNode;
    holidays: HolidaysProps;
    timetable: Timetable;
    /** For the lessons of the timetable. */
    classes: Class[];
    /** Lets the teacher make a class without leaving this page. */
    onNewClass: () => Promise<{ data: number | null } | { message: string }>;
    backup: Backup;
    busy: boolean;
    onOpenLicences: () => void;
  },
) {
  const group = useId();
  /** Why the last change of a setting was not stored. */
  const [problems, setProblems] = useState<Partial<Record<keyof Settings, string | null>>>({});
  const change = async (of: keyof Settings, changed: Partial<Settings>) => {
    const text = await onChange(changed);
    setProblems((known) => ({ ...known, [of]: text }));
  };
  const problemOf = (of: keyof Settings) => problems[of] && <p role="alert">{problems[of]}</p>;
  const unreadable = isUnreadable && (
    <p>Deine Einstellungen lassen sich nicht lesen. Deshalb kannst du hier gerade nichts ändern.</p>
  );
  const noAccounts = <NoAccountsYet problem={accountsProblem} />;

  // The others are only hidden, so that a sign-in or a text that has begun in one of them goes on.
  const section = (of: Point, contents: ReactNode) => {
    const { name, icon: Icon } = POINTS[of];
    return (
      <section hidden={of !== point} aria-labelledby={`settings-${of}`}>
        <h2 id={`settings-${of}`}>
          <Icon />
          {name}
        </h2>
        {contents}
      </section>
    );
  };
  return (
    <div className="settings" hidden={hidden}>
      <h1>Einstellungen</h1>
      <nav aria-label="Bereiche der Einstellungen">
        {(Object.keys(POINTS) as Point[]).map((one) => (
          <BarLink
            key={one}
            {...POINTS[one]}
            isHere={one === point}
            onClick={() => onPoint(one)}
          />
        ))}
      </nav>
      {section("ai", accounts ? <Accounts {...accounts} /> : noAccounts)}
      {section(
        "model",
        !accounts ? noAccounts : access.connected.length === 0
          ? (
            <>
              <p>
                Verbinde zuerst eine KI. Danach wählst du hier, womit ein neuer Chat beginnt.
              </p>
              <button type="button" onClick={() => onPoint("ai")}>
                <Plug />Zu den KI-Zugängen
              </button>
            </>
          )
          : settings
          ? (
            <>
              <p>
                Damit beginnt ein neuer Chat. In jedem Chat kannst du beides beim Nachrichtenfeld
                ändern.
              </p>
              <ModelChoice
                choice={startingChoice(settings.newChats, access)}
                access={access}
                onChoose={(choice) => void change("newChats", { newChats: choice })}
              />
              {problemOf("newChats")}
            </>
          )
          : unreadable,
      )}
      {section("notes", notes)}
      {section(
        "wording",
        settings
          ? (
            <>
              <p>
                So nennt der Agent Gruppen von Personen, im Chat und in neuen Texten. Eine Änderung
                gilt ab deiner nächsten Nachricht.
              </p>
              <div className="options">
                <fieldset aria-labelledby="settings-wording">
                  {(Object.keys(WORDINGS) as Wording[]).map((wording) => (
                    <Option
                      key={wording}
                      group={group}
                      name={WORDINGS[wording]}
                      isChosen={wording === settings.wording}
                      onChoose={() => void change("wording", { wording })}
                    />
                  ))}
                </fieldset>
              </div>
              {problemOf("wording")}
            </>
          )
          : unreadable,
      )}
      {section("templates", <Templates />)}
      {section("speech", <SpeechModel speech={speech} />)}
      {section(
        "messages",
        settings
          ? (
            <>
              <p>
                Wenn du gerade etwas anderes machst, sagt dir dein Computer, dass der Agent fertig
                ist, eine Frage hat oder nicht weiterkommt. Die Meldung nennt nur den Namen des
                Chats.
              </p>
              <div className="options">
                <label>
                  <input
                    type="checkbox"
                    checked={!settings.silent}
                    onChange={() => void change("silent", { silent: !settings.silent })}
                  />
                  <span>Meldungen zeigen</span>
                </label>
              </div>
              {problemOf("silent")}
            </>
          )
          : unreadable,
      )}
      {section(
        "calendar",
        <>
          <h3>Ferien und Feiertage</h3>
          <Holidays {...holidays} />
          <TimetablePoint timetable={timetable} classes={classes} onNewClass={onNewClass} />
        </>,
      )}
      {section(
        "backup",
        <BackupPoint backup={backup} isShown={!hidden && point === "backup"} />,
      )}
      {section(
        "licences",
        <>
          <p>
            Korrigio Agent ist freie Software. Die Liste nennt alle Programme, die darin stecken,
            mit ihren Lizenzen.
          </p>
          <button type="button" onClick={onOpenLicences} disabled={busy}>
            <Scale />Lizenzen ansehen
          </button>
        </>,
      )}
    </div>
  );
}
