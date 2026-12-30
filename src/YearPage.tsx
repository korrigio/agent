import {
  ArrowDown,
  ArrowUp,
  CalendarCheck,
  CalendarRange,
  Check,
  CopyPlus,
  FileText,
  GraduationCap,
  Pencil,
  Plus,
  Trash2,
} from "lucide-react";
import { type FormEvent, useCallback, useMemo, useState } from "react";
import { ActionMenu } from "./ActionMenu.tsx";
import { BeginChat, type TalkProps } from "./BeginTalk.tsx";
import {
  type Balance,
  type ChatEntry_Serialize as ChatEntry,
  commands,
  type Occasion_Serialize as Occasion,
  type PlannedSequence_Serialize as PlannedSequence,
  type SequenceDetails,
  type YearChange_Serialize as YearChange,
  type YearPlan_Serialize as YearPlan,
} from "./bindings.ts";
import {
  dayAndMonth,
  inWords,
  lessonsInWords,
  lessonsPerWeek,
  nameOfYear,
  shortDay,
  today,
} from "./days.ts";
import { DeleteQuestion } from "./DeleteQuestion.tsx";
import { Wrong } from "./Dialog.tsx";
import { nameOf } from "./Files.tsx";
import { IconButton } from "./IconButton.tsx";
import { ask, explain, openFile } from "./problems.ts";
import { ReplaceQuestion } from "./ReplaceQuestion.tsx";
import { lessonsFrom, MAX_SEQUENCES, SequenceForm } from "./SequenceForm.tsx";
import { useAction, useChanges, useReading } from "./useAction.ts";
import { useMinute } from "./useMinute.ts";
import { useUnfinished } from "./useUnfinished.ts";
import { YearBand } from "./YearBand.tsx";

/** Lessons in two weeks, see `src-tauri/src/calendar/year.rs`. */
const MAX_RATE = 40;

/** Lessons in two weeks for what the teacher wrote about one. Nothing if it is no whole or half number. */
function rateFrom(text: string): number | null {
  const rate = Number(text.trim().replace(",", ".")) * 2;
  return Number.isInteger(rate) && rate >= 1 && rate <= MAX_RATE ? rate : null;
}

/** Whether everything fits, in one line. */
function BalanceLine({ balance, untilSummer }: {
  balance: Balance;
  untilSummer: boolean;
}) {
  const { coming, needed, isEstimate } = balance;
  const free = coming - needed;
  const until = untilSummer ? "bis zu den Sommerferien" : "bis Ende Juli";
  const about = isEstimate ? "ungefähr " : "";
  const line = free < 0
    ? `${about}${lessonsInWords(-free)} zu wenig ${until}`
    : `Alles passt: ${about}${lessonsInWords(free)} ${
      free === 1 ? "bleibt" : "bleiben"
    } ${until} frei`;
  return (
    <p className={free < 0 ? "balance short" : "balance"}>
      {line[0].toUpperCase() + line.slice(1)}
    </p>
  );
}

/** What the teacher does in several steps belongs to the plan as it was at the first one, because a later one can have other places. */
type Begun = { position: number; seen: number | null };

/** "Mein Schuljahr": the teaching sequences of a class over a school year, and whether they fit into the lessons that are left. */
export function YearPage(
  {
    classId,
    year: wanted,
    onYear,
    classNames,
    chats,
    news,
    talk,
    onPrepare,
    onSequence,
    onSettings,
  }: {
    classId: number;
    /** The first day of the school year that is shown. Nothing for the present one. */
    year: string | null;
    onYear: (year: string) => void;
    classNames: Map<number, string>;
    /** A new list can mean that the agent has stored a plan. */
    chats: ChatEntry[] | null;
    /** Another one means that lessons or holidays can be different. */
    news: unknown;
    /** Nothing without a connected AI. */
    talk: TalkProps | null;
    /** Begins a chat for the next lesson. */
    onPrepare: (occasion: Occasion) => void;
    /** Begins a chat for the sequence with this title. */
    onSequence: (title: string) => void;
    /** Leads to the choice of the state. */
    onSettings: () => void;
  },
) {
  const question = useCallback(() => commands.readYear(classId, wanted), [classId, wanted]);
  const { answer, problem: readProblem, renew } = useReading(question);
  const action = useAction();
  const { busy, problem, setProblem, run } = action;
  const minute = useMinute();
  const all = useMemo(() => ({ chats, news, minute }), [chats, news, minute]);
  const changeAndRead = useChanges(action, renew, all);
  /** The sequence that the teacher changes, as it was when they began, or a new one. */
  const [draft, setDraft] = useState<(Begun & { details: SequenceDetails }) | "new" | null>(null);
  /** The sequence that needs more time. */
  const [longer, setLonger] = useState<Begun | null>(null);
  /** The number of the plan that the teacher wants to delete. */
  const [discarded, setDiscarded] = useState<number | null>(null);
  /** A file that has the name of the plan. The teacher decides whether it is replaced. */
  const [taken, setTaken] = useState<{ path: string; version: string } | null>(null);
  /** The Word file that was just saved. */
  const [saved, setSaved] = useState<string | null>(null);
  useUnfinished(taken !== null);
  /** What was said about one school year does not stand under another one, wherever the teacher has chosen it. */
  const [before, setBefore] = useState(wanted);
  if (before !== wanted) {
    setBefore(wanted);
    setProblem(null);
    setSaved(null);
    setLonger(null);
    setDiscarded(null);
  }

  if (!answer) return <Wrong message={readProblem} />;
  const { plan, years, others, next } = answer;
  const { year, sequences } = plan;
  const change = (change: YearChange, onDone = () => {}) => {
    setSaved(null);
    return changeAndRead(
      () => commands.changeYear(classId, year, plan.number, change),
      () => {
        setLonger(null);
        onDone();
      },
    );
  };
  const open = (draft: (Begun & { details: SequenceDetails }) | "new") => {
    setProblem(null);
    setDraft(draft);
  };
  /** What the form changes. A new sequence comes to the end, whatever the plan is like meanwhile. */
  const changeDraft = (made: YearChange) => {
    if (draft !== "new" && draft?.seen !== plan.number) {
      return setProblem(
        "Der Plan wurde inzwischen geändert, zum Beispiel in einem Chat. Schließe das Fenster und sieh nach.",
      );
    }
    void change(made, () => setDraft(null));
  };
  const save = (replaces: string | null) =>
    run(async () => {
      setTaken(null);
      setSaved(null);
      const result = await ask(commands.saveYear(classId, year, replaces), explain);
      if ("message" in result) return result.message;
      if (result.data.kind === "taken") setTaken(result.data);
      else setSaved(result.data.path);
      return null;
    });

  const isEmpty = sequences.length === 0;
  /** The agent only plans the present and the next school year. */
  const isOver = plan.last < today();
  const begin = (name: string, text: string) =>
    talk && !isOver && (
      <BeginChat
        key={`${year} ${name}`}
        place={`year ${classId} ${year}`}
        classId={classId}
        icon={CalendarRange}
        name={name}
        text={text}
        {...talk}
      />
    );
  return (
    <div className="notes year" aria-busy={busy}>
      <h2>Mein Schuljahr</h2>
      <div className="spans" role="group" aria-label="Schuljahr">
        {years.map((one) => (
          <button
            type="button"
            key={one}
            aria-pressed={one === year}
            disabled={busy}
            onClick={() => {
              onYear(one);
            }}
          >
            {nameOfYear(one)}
          </button>
        ))}
      </div>
      <Wrong message={draft ? readProblem : problem ?? readProblem} />
      {isEmpty
        ? (
          <>
            <p>
              Hier siehst du, ob alle Themen in die Stunden passen, die noch bleiben. Du legst die
              Unterrichtssequenzen fest, und die App zählt: ohne Ferien, Prüfungen und Stunden, die
              ausfallen. Ein Plan ist freiwillig.
            </p>
            {begin(
              "Mit dem Agenten planen",
              `Plane mit mir das Schuljahr ${nameOfYear(year)} für diese Klasse.`,
            )}
            <div className="actions">
              <button type="button" onClick={() => open("new")}>
                <Plus />Selbst anlegen
              </button>
              {others.length > 0 && (
                <ActionMenu
                  label="Plan einer anderen Klasse übernehmen"
                  className="take-over"
                  entries={others.map((id) => ({
                    key: id,
                    icon: CopyPlus,
                    name: classNames.get(id) ?? "Klasse",
                    onChoose: () => void change({ kind: "takeOver", class: id }),
                  }))}
                >
                  <CopyPlus />Von einer anderen Klasse übernehmen …
                </ActionMenu>
              )}
            </div>
          </>
        )
        : (
          <>
            {plan.balance && <BalanceLine balance={plan.balance} untilSummer={plan.untilSummer} />}
            <YearBand
              plan={plan}
              today={today()}
              onChoose={(position) => onSequence(sequences[position].details.title)}
            />
          </>
        )}
      {(!isEmpty || plan.rate !== null) && (
        <Basis
          key={`${year} ${plan.usual}`}
          plan={plan}
          busy={busy}
          onRate={(rate) => void change({ kind: "rate", rate })}
          onSettings={onSettings}
        />
      )}
      {!isEmpty && (
        <>
          <ExamsBefore plan={plan} />
          <ol className="sequences">
            {sequences.map((one, position) => (
              <Sequence
                key={position}
                one={one}
                position={position}
                exams={examsOf(plan, position)}
                next={one.state === "current" ? next : null}
                isLastFinished={one.state === "finished" &&
                  sequences[position + 1]?.state !== "finished"}
                canGoUp={one.state !== "finished" && position > 0 &&
                  sequences[position - 1].state !== "finished"}
                canGoDown={one.state !== "finished" && position < sequences.length - 1}
                isLonger={longer?.position === position && longer.seen === plan.number}
                busy={busy}
                onLonger={(isLonger) => {
                  setProblem(null);
                  setLonger(isLonger ? { position, seen: plan.number } : null);
                }}
                onChange={change}
                onEdit={() => open({ position, seen: plan.number, details: one.details })}
                onPrepare={onPrepare}
                onSequence={() => onSequence(one.details.title)}
              />
            ))}
          </ol>
          <div className="actions">
            <button
              type="button"
              disabled={busy || sequences.length >= MAX_SEQUENCES}
              onClick={() => open("new")}
            >
              <Plus />Unterrichtssequenz hinzufügen
            </button>
            <button type="button" disabled={busy} onClick={() => void save(null)}>
              <FileText />Als Word-Datei speichern
            </button>
          </div>
          {saved && (
            <p role="status">
              Im Ordner der Klasse liegt jetzt „{nameOf(saved)}“.{" "}
              <button
                type="button"
                className="link"
                onClick={() => void run(() => openFile(classId, saved))}
              >
                Öffnen
              </button>
            </p>
          )}
          {begin(
            "Plan überarbeiten lassen",
            `Überarbeite meinen Plan für das Schuljahr ${
              nameOfYear(year)
            }, damit alles in die Stunden passt.`,
          )}
          <p className="hint">
            Der Agent kennt diesen Plan in jedem Chat der Klasse und in jedem Chat ohne Klasse. Sag
            ihm dort, was anders sein soll, und er ändert ihn sofort. Im Chat kannst du das
            rückgängig machen.
          </p>
          {discarded === plan.number
            ? (
              <DeleteQuestion
                name="Plan löschen"
                busy={busy}
                onDelete={() => void change({ kind: "discard" }, () => setDiscarded(null))}
                onKeep={() => setDiscarded(null)}
              >
                Der Plan für das Schuljahr {nameOfYear(year)}{" "}
                kommt nicht zurück. Deine Chats und Dateien bleiben.
              </DeleteQuestion>
            )
            : (
              <button type="button" className="discard" onClick={() => setDiscarded(plan.number)}>
                <Trash2 />Plan löschen …
              </button>
            )}
        </>
      )}
      {draft && (
        <SequenceForm
          details={draft === "new" ? null : draft.details}
          busy={busy}
          problem={problem}
          onSave={(details) =>
            changeDraft(
              draft === "new"
                ? { kind: "add", details }
                : { kind: "edit", position: draft.position, details },
            )}
          onDelete={() => {
            if (draft !== "new") changeDraft({ kind: "remove", position: draft.position });
          }}
          onClose={() => {
            setProblem(null);
            setDraft(null);
          }}
        />
      )}
      {taken && (
        <ReplaceQuestion
          title="Vorhandene Datei ersetzen?"
          onReplace={() => void save(taken.version)}
          onKeep={() => setTaken(null)}
        >
          Im Ordner der Klasse liegt schon die Datei „{nameOf(taken.path)}“. Vielleicht hast du sie
          geändert.
        </ReplaceQuestion>
      )}
    </div>
  );
}

/** The exams that come while this sequence is on, up to the beginning of the next one. */
function examsOf({ sequences, exams }: YearPlan, position: number) {
  const { first } = sequences[position];
  if (first === null) return [];
  const next = sequences.slice(position + 1).find((one) => one.first !== null)?.first;
  return exams.filter(({ details }) =>
    details.first >= first && (next == null || details.first < next)
  );
}

/** Those before the first sequence, for example when the plan was begun in the middle of the year. */
function ExamsBefore({ plan: { sequences, exams } }: { plan: YearPlan }) {
  const first = sequences.find((one) => one.first !== null)?.first;
  const before = exams.filter(({ details }) => first == null || details.first < first);
  if (before.length === 0) return null;
  return (
    <p className="hint">
      Vor diesen Unterrichtssequenzen:{" "}
      {before.map(({ details }) => `${details.title}, ${shortDay(details.first)}`).join("; ")}
    </p>
  );
}

/** With what the app calculates, where the timetable or the holidays are not known. */
function Basis({ plan, busy, onRate, onSettings }: {
  plan: YearPlan;
  busy: boolean;
  onRate: (rate: number | null) => void;
  onSettings: () => void;
}) {
  const { hasGap, knownUntil, usual, rate, counted, knowsHolidays } = plan;
  const known = usual === null ? "" : lessonsPerWeek(usual);
  const [text, setText] = useState(known);
  const [isWrong, setIsWrong] = useState(false);
  const isWriting = text.trim() !== known;
  useUnfinished(hasGap && isWriting);
  const save = (event: FormEvent) => {
    event.preventDefault();
    const rate = rateFrom(text);
    setIsWrong(rate === null);
    if (rate !== null) onRate(rate);
  };
  if (!hasGap && knowsHolidays) return null;
  return (
    <div className="basis">
      {hasGap && (
        <form onSubmit={save}>
          <label>
            <span>
              {knownUntil
                ? `Dein Stundenplan ist bis zum ${
                  inWords(knownUntil)
                } bekannt. Danach rechnet die App mit so vielen Stunden pro Woche:`
                : usual === null
                ? "Die App kennt keinen Stundenplan dieser Klasse. Wie viele Stunden hat sie pro Woche?"
                : "Wo die App keinen Stundenplan dieser Klasse kennt, rechnet sie mit so vielen Stunden pro Woche:"}
            </span>
            <input
              value={text}
              inputMode="decimal"
              maxLength={4}
              onChange={(event) => setText(event.target.value)}
            />
          </label>
          {isWriting && (
            <button type="submit" className="primary" disabled={busy}>
              <Check />Speichern
            </button>
          )}
          {rate !== null && counted !== null && (
            <button
              type="button"
              className="link"
              disabled={busy}
              onClick={() => onRate(null)}
            >
              Wieder aus dem Stundenplan
            </button>
          )}
          {isWrong && (
            <p role="alert">Schreib eine Zahl bis {MAX_RATE / 2}, zum Beispiel 3 oder 2,5.</p>
          )}
        </form>
      )}
      {!knowsHolidays && (
        <p>
          Die Ferien sind nicht bekannt, deshalb zählen Stunden in den Ferien mit.{" "}
          <button type="button" className="link" onClick={onSettings}>Bundesland wählen</button>
        </p>
      )}
    </div>
  );
}

const WHERE: Record<PlannedSequence["state"], string | null> = {
  finished: "fertig",
  past: "vorbei",
  current: "jetzt",
  coming: null,
};

function Sequence(
  { one, position, exams, next, isLastFinished, canGoUp, canGoDown, isLonger, busy, ...ways }: {
    one: PlannedSequence;
    position: number;
    exams: YearPlan["exams"];
    /** The next lesson of the class, if it belongs to this sequence. */
    next: Occasion | null;
    /** Only this one can be taken back. */
    isLastFinished: boolean;
    canGoUp: boolean;
    canGoDown: boolean;
    /** The teacher says how many lessons it still needs. */
    isLonger: boolean;
    busy: boolean;
    onLonger: (isLonger: boolean) => void;
    onChange: (change: YearChange) => void;
    onEdit: () => void;
    onPrepare: (occasion: Occasion) => void;
    onSequence: () => void;
  },
) {
  const { onLonger, onChange, onEdit, onPrepare, onSequence } = ways;
  const { details, state, had, first, last, missing, isEstimate } = one;
  const { title, lessons, section, note } = details;
  const amount = state === "current" && had > 0
    ? `${had} von ${lessonsInWords(lessons)}`
    : lessonsInWords(lessons);
  const days = first === null || last === null ? null : (isEstimate ? "ungefähr " : "") +
    (first === last ? dayAndMonth(first) : `${dayAndMonth(first)} bis ${dayAndMonth(last)}`);
  const hasBegun = state === "current" || state === "past";
  return (
    <li
      className={state}
      aria-label={title}
      aria-current={state === "current" ? "step" : undefined}
    >
      <b aria-hidden>{position + 1}</b>
      <div>
        <div className="head">
          <button
            type="button"
            className="link"
            title="Einen Chat zu dieser Unterrichtssequenz beginnen"
            onClick={onSequence}
          >
            {title}
          </button>
          {WHERE[state] && <strong className="where">{WHERE[state]}</strong>}
        </div>
        <small>{[amount, days].filter(Boolean).join(" · ")}</small>
        {section && <small>Lehrplan: {section}</small>}
        {note && <small>{note}</small>}
        {exams.map(({ id, details }) => (
          <small key={id} className="exam">
            <GraduationCap />
            <span>{details.title}, {shortDay(details.first)}</span>
          </small>
        ))}
        {missing > 0 && (
          <small className="missing">
            Für {lessonsInWords(missing)} davon ist in diesem Schuljahr kein Platz.
          </small>
        )}
        {(hasBegun || isLastFinished) && !isLonger && (
          <div className="actions">
            {next && (
              <button type="button" className="primary" onClick={() => onPrepare(next)}>
                <CalendarCheck />Nächste Stunde vorbereiten
              </button>
            )}
            {hasBegun && (
              <>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => onChange({ kind: "finish", position })}
                >
                  <Check />Fertig
                </button>
                <button type="button" onClick={() => onLonger(true)}>Dauert länger …</button>
              </>
            )}
            {isLastFinished && (
              <button
                type="button"
                disabled={busy}
                onClick={() => onChange({ kind: "reopen" })}
              >
                Doch nicht fertig
              </button>
            )}
          </div>
        )}
        {isLonger && (
          <Longer
            left={lessons - had}
            busy={busy}
            onSave={(lessons) => onChange({ kind: "stillNeeds", position, lessons })}
            onCancel={() => onLonger(false)}
          />
        )}
      </div>
      {canGoUp && (
        <IconButton
          icon={ArrowUp}
          name="Nach oben"
          label={`Nach oben: ${title}`}
          disabled={busy}
          onClick={() => onChange({ kind: "move", position, to: position - 1 })}
        />
      )}
      {canGoDown && (
        <IconButton
          icon={ArrowDown}
          name="Nach unten"
          label={`Nach unten: ${title}`}
          disabled={busy}
          onClick={() => onChange({ kind: "move", position, to: position + 1 })}
        />
      )}
      <IconButton icon={Pencil} name="Ändern" label={`Ändern: ${title}`} onClick={onEdit} />
    </li>
  );
}

/** How many lessons a sequence still needs from now on. */
function Longer({ left, busy, onSave, onCancel }: {
  /** So many would come by the plan. */
  left: number;
  busy: boolean;
  onSave: (lessons: number) => void;
  onCancel: () => void;
}) {
  const [text, setText] = useState(`${left + 1}`);
  const count = lessonsFrom(text);
  useUnfinished(true);
  return (
    <form
      className="longer"
      onSubmit={(event) => {
        event.preventDefault();
        if (count !== null) onSave(count);
      }}
    >
      <label>
        So viele Stunden braucht ihr noch:
        <input
          value={text}
          inputMode="numeric"
          maxLength={3}
          autoFocus
          onChange={(event) => setText(event.target.value)}
        />
      </label>
      <button type="submit" className="primary" disabled={busy || count === null}>
        <Check />Speichern
      </button>
      <button type="button" onClick={onCancel}>Abbrechen</button>
    </form>
  );
}
