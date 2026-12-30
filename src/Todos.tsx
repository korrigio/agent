import { ListTodo, MessageSquarePlus, Plus } from "lucide-react";
import { useMemo, useState } from "react";
import {
  type ChatEntry_Serialize as ChatEntry,
  type Class_Serialize as Class,
  commands,
  type LessonOfTodo,
  type ListedTodo_Serialize as ListedTodo,
  type TodoDetails_Serialize as TodoDetails,
} from "./bindings.ts";
import { ClassDot } from "./ClassDot.tsx";
import { plusDays, shortDay } from "./days.ts";
import { IconButton } from "./IconButton.tsx";
import { explain } from "./problems.ts";
import { TodoForm } from "./TodoForm.tsx";
import { useAction, useChanges, useReading } from "./useAction.ts";
import { useMinute } from "./useMinute.ts";

/** So many days after today still stand under "Nächste Tage". */
const NEAR = 7;

/** What the teacher reads about the lesson of a to-do that does not take place. */
export const WITHOUT_LESSON: Record<Exclude<LessonOfTodo, "takesPlace">, string> = {
  cancelled: "Stunde fällt aus",
  gone: "Stunde nicht mehr im Stundenplan",
};

/** What is wrong with the lesson of a to-do that is still open, or nothing. */
export const problemOfLesson = ({ lesson, details }: ListedTodo) =>
  lesson !== null && lesson !== "takesPlace" && details.done === null
    ? WITHOUT_LESSON[lesson]
    : null;

/** Begins a chat about this. */
export type OnAboutTodo = (details: TodoDetails) => void;

/** What the form is about: one that is there, or a new one. */
type Draft = { replaces: number | null; details: TodoDetails };

/** Dates and lessons come from the same store, so this reason already stands above the list. */
const BROKEN = explain({ kind: "calendarUnavailable" });

const NOTHING: ListedTodo[] = [];

/** Everything that the teacher has to do. A page has it once, wherever it shows some of it. */
export function useTodos(news: unknown) {
  const { answer, problem: listProblem, renew } = useReading(commands.readTodos);
  const action = useAction();
  const { busy, problem, setProblem } = action;
  const change = useChanges(action, renew, news);
  const [draft, setDraft] = useState<Draft | null>(null);
  const open = (next: Draft | null) => {
    setProblem(null);
    setDraft(next);
  };
  return {
    /** Nothing before the first answer. */
    today: answer?.today ?? null,
    all: answer?.all ?? NOTHING,
    listProblem,
    problem,
    busy,
    change,
    renew,
    draft,
    onEdit: ({ id, details }: ListedTodo) => open({ replaces: id, details }),
    onNew: (classId: number | null) =>
      open({ replaces: null, details: { class: classId, text: "", due: null, done: null } }),
    onClose: () => open(null),
  };
}

/** What has to be done until this day. */
export const todosOn = (day: string, { all }: ReturnType<typeof useTodos>) =>
  all.filter(({ details }) => details.due?.day === day);

type Group = "Überfällig" | "Heute" | "Nächste Tage" | "Später" | "Ohne Tag" | "Erledigt";
/** These stand behind a button. */
const FOLDED: Group[] = ["Später", "Ohne Tag", "Erledigt"];
const GROUPS: Group[] = ["Überfällig", "Heute", "Nächste Tage", ...FOLDED];

/** What was ticked today stays where it was, so that a wrong click is easily taken back. */
function groupOf({ due, done }: TodoDetails, today: string): Group {
  if (done !== null && done !== today) return "Erledigt";
  if (due === null) return "Ohne Tag";
  if (due.day < today) return "Überfällig";
  if (due.day === today) return "Heute";
  return due.day <= plusDays(today, NEAR) ? "Nächste Tage" : "Später";
}

/** "Zu erledigen", with the form for one of them over the page. */
export function Todos({ todos, classes, onAbout }: {
  todos: ReturnType<typeof useTodos>;
  classes: Class[];
  onAbout: OnAboutTodo;
}) {
  const [showsAll, setShowsAll] = useState(false);
  const { today, all, listProblem, problem, busy, change, draft, onEdit, onNew, onClose } = todos;
  if (today === null && !listProblem) return null;

  const inGroup = (group: Group) =>
    today === null ? NOTHING : all.filter(({ details }) => groupOf(details, today) === group);
  const folded = FOLDED.flatMap(inGroup).length;
  const tick = ({ id, details }: ListedTodo, isDone: boolean) =>
    void change(() => commands.writeTodo(id, { ...details, done: isDone ? today : null }));
  const save = (details: TodoDetails) => {
    if (!draft) return;
    void change(() => commands.writeTodo(draft.replaces, details), () => {
      onClose();
      // The teacher sees where it is now.
      if (today !== null && FOLDED.includes(groupOf(details, today))) setShowsAll(true);
    });
  };
  return (
    <section className="todos" aria-labelledby="todos">
      <div className="head">
        <h2 id="todos">Zu erledigen</h2>
        {today !== null && (
          <button
            type="button"
            onClick={() => onNew(classes.length === 1 ? classes[0].id : null)}
          >
            <Plus />Eintragen
          </button>
        )}
      </div>
      {listProblem === BROKEN
        ? <p className="hint">Diese Liste lässt sich gerade nicht lesen.</p>
        : listProblem && <p role="alert">{listProblem}</p>}
      {problem && !draft && <p role="alert">{problem}</p>}
      {GROUPS.filter((group) => showsAll || !FOLDED.includes(group)).map((group) => {
        const own = inGroup(group);
        return own.length > 0 && (
          <section key={group} aria-label={group}>
            <h3 className={group === "Überfällig" ? "overdue" : undefined}>{group}</h3>
            <ul>
              {own.map((todo) => (
                <Row
                  key={todo.id}
                  todo={todo}
                  className={classes.find(({ id }) => id === todo.details.class)?.name ?? null}
                  hasDay={group !== "Heute"}
                  busy={busy}
                  onTick={(isDone) => tick(todo, isDone)}
                  onEdit={() => onEdit(todo)}
                  onAbout={() => onAbout(todo.details)}
                />
              ))}
            </ul>
          </section>
        );
      })}
      {folded > 0 && (
        <button
          type="button"
          className="link"
          aria-expanded={showsAll}
          onClick={() => setShowsAll(!showsAll)}
        >
          {showsAll
            ? "Weniger anzeigen"
            : folded === 1
            ? "1 weiteren Eintrag anzeigen"
            : `${folded} weitere Einträge anzeigen`}
        </button>
      )}
      {draft && today !== null && (
        <TodoForm
          isNew={draft.replaces === null}
          details={draft.details}
          today={today}
          classes={classes}
          problem={problem}
          busy={busy}
          onSave={save}
          onDelete={() => void change(() => commands.deleteTodo(draft.replaces!), onClose)}
          onAbout={() => {
            onClose();
            onAbout(draft.details);
          }}
          onClose={onClose}
        />
      )}
    </section>
  );
}

function Row({ todo, className, hasDay, busy, onTick, onEdit, onAbout }: {
  todo: ListedTodo;
  /** Nothing if it belongs to no class. */
  className: string | null;
  /** The heading does not say it. */
  hasDay: boolean;
  busy: boolean;
  onTick: (isDone: boolean) => void;
  onEdit: () => void;
  onAbout: () => void;
}) {
  const { text, due, done } = todo.details;
  const isDone = done !== null;
  const wrong = problemOfLesson(todo);
  const about = [
    className,
    hasDay && due && shortDay(due.day),
    due?.lesson && !wrong && "mit der Stunde",
  ].filter(Boolean).join(", ");
  return (
    <li className={isDone ? "done" : undefined}>
      <input
        type="checkbox"
        checked={isDone}
        disabled={busy}
        aria-label={`Erledigt: ${text}`}
        onChange={({ target }) => onTick(target.checked)}
      />
      <button type="button" className="plain" aria-label={`Ändern: ${text}`} onClick={onEdit}>
        <span>{text}</span>
        {(about || wrong) && (
          <small>
            <ClassDot classId={todo.details.class} />
            {about}
            {about && wrong && ", "}
            {wrong && <strong>{wrong}</strong>}
          </small>
        )}
      </button>
      {!isDone && (
        <IconButton
          icon={MessageSquarePlus}
          name="Chat dazu beginnen"
          label={`Chat beginnen: ${text}`}
          onClick={onAbout}
        />
      )}
    </li>
  );
}

/** The same on the start page, where it is read again whenever something about chats or lessons is new, and every minute. */
export function TodosOfStart({ classes, chats, news, onAbout }: {
  classes: Class[];
  /** A new list can mean that the agent has changed something. */
  chats: ChatEntry[] | null;
  /** Another one means that there can be other lessons. */
  news: unknown;
  onAbout: OnAboutTodo;
}) {
  const minute = useMinute();
  const all = useMemo(() => ({ classes, chats, news, minute }), [classes, chats, news, minute]);
  return <Todos todos={useTodos(all)} classes={classes} onAbout={onAbout} />;
}

/** One of them on its day in the calendar. A click changes it. */
export function TodoButton({ todo, className, onEdit }: {
  todo: ListedTodo;
  /** The class to which it belongs, or that it has none. */
  className: string;
  onEdit: (todo: ListedTodo) => void;
}) {
  const { text, done, class: classId } = todo.details;
  const about = [
    text,
    className,
    done === null ? "zu erledigen" : "erledigt",
    problemOfLesson(todo),
  ]
    .filter(Boolean).join(", ");
  return (
    <button
      type="button"
      className={`event todo ${done === null ? "" : "done"}`}
      aria-label={`Ändern: ${about}`}
      title={about}
      onClick={() => onEdit(todo)}
    >
      <ClassDot classId={classId} />
      <ListTodo />
      {text}
    </button>
  );
}
