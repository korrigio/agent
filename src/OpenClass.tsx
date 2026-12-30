import { Brain, CalendarRange, GraduationCap, SquarePen } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import {
  type ChatEntry_Serialize as ChatEntry,
  type Class_Serialize as Class,
  commands,
} from "./bindings.ts";
import { BarLink } from "./Bar.tsx";
import type { TalkProps } from "./BeginTalk.tsx";
import { ChatList, latestOf } from "./ChatList.tsx";
import { ClassDot } from "./ClassDot.tsx";
import { WORDS } from "./classKind.ts";
import { EditClass } from "./EditClass.tsx";
import { IconButton } from "./IconButton.tsx";
import { NewChatButton } from "./NewChatButton.tsx";
import { ShareFolder } from "./ShareFolder.tsx";
import { ask, explain } from "./problems.ts";
import type { View } from "./tabs.ts";
import { changeAnd, useAction } from "./useAction.ts";

/** What belongs to the open class or to the chats without one, in the bar. */
export type OpenProps = {
  /** All chats, the newest first. */
  chats: ChatEntry[];
  /** The open one. */
  chat: number | null;
  /** Those that have a tab. */
  inTabs: ReadonlySet<number>;
  onGo: (view: View) => void;
  onOpenChat: (chat: ChatEntry) => void;
  /** The chat is gone, and its tab with it. */
  onDeleted: (chat: number) => void;
};

/** The open class with its chats. Its files are in the panel on the other side, see `FilesPanel`. */
export function OpenClass({ known, others, talk, isNew, page, onChanged, onRemoved, ...props }: {
  /** The class as the list of all classes knows it. */
  known: Class;
  /** All other classes, without the areas: they can be parallel to this one. */
  others: Class[];
  /** What a chat needs that begins here. Nothing without a connected service. */
  talk: TalkProps | null;
  /** It was just made and has only the name of its folder. */
  isNew: boolean;
  /** The page of the class that is open, if it is not one of its chats. */
  page: "notes" | "curriculum" | "year" | null;
  /** Reads the list of the classes again. */
  onChanged: () => Promise<void>;
  onRemoved: () => void;
} & OpenProps) {
  const { id, name, kind, colour, folders } = known;
  const { chats, chat, inTabs, onGo, onOpenChat, onDeleted } = props;
  const [editing, setEditing] = useState(isNew);
  const [naming, setNaming] = useState(isNew);
  const [sharing, setSharing] = useState(false);
  const { busy, problem, run } = useAction();
  const change = changeAnd(run, onChanged);
  const title = useRef<HTMLDivElement>(null);

  // It can lie outside the visible part of the bar when one of its chats was opened elsewhere. The latest chats stand
  // above the classes and mark the open one, so there the bar stays where it is.
  // Only another open chat moves the bar, never news in the list.
  useEffect(() => {
    if (latestOf(chats).some((one) => one.id === chat)) return;
    // Newer browsers return something here, which React would take for the end of the effect.
    title.current?.scrollIntoView({ block: "nearest" });
  }, [chat]);

  const remove = () =>
    run(async () => {
      const result = await ask(commands.removeClass(id), explain);
      if ("message" in result) return result.message;
      onRemoved();
      return null;
    });

  const own = chats.filter((one) => one.class === id);
  const agentWorks = own.some((one) => one.state === "working");
  return (
    <>
      <div className="open-class" aria-busy={busy}>
        <div className="title" ref={title}>
          <ClassDot classId={id} />
          <h1>{name}</h1>
          {!editing && (
            <NewChatButton classId={id} isHere={chat === null && page === null} onGo={onGo} />
          )}
          <IconButton
            icon={SquarePen}
            name={WORDS[kind].edit}
            aria-expanded={editing}
            onClick={() => {
              setEditing(!editing);
              setNaming(false);
            }}
            disabled={busy}
            unavailable={agentWorks ? "Das geht wieder, sobald der Agent fertig ist." : undefined}
          />
        </div>
        {problem && <p role="alert">{problem}</p>}
        {editing
          ? (
            <EditClass
              kind={kind}
              name={name}
              colour={colour}
              folders={folders}
              naming={naming}
              busy={busy || agentWorks}
              onRename={(name) =>
                change(() => commands.renameClass(id, name), () => {
                  setEditing(false);
                  setNaming(false);
                })}
              onColour={(colour) => change(() => commands.colourClass(id, colour))}
              onLink={() => change(() => commands.linkFolder(id))}
              onShare={others.length > 0 ? () => setSharing(true) : null}
              onUnlink={(folder) => change(() => commands.unlinkFolder(id, folder))}
              onRemove={remove}
            />
          )
          : (
            <>
              {own.length > 0 && (
                <section aria-label="Chats">
                  <ChatList
                    chats={own}
                    open={chat}
                    inTabs={inTabs}
                    onOpen={onOpenChat}
                    onDeleted={onDeleted}
                  />
                </section>
              )}
              <div className="bar-links">
                <BarLink
                  icon={<Brain />}
                  name="Gedächtnis"
                  isHere={page === "notes"}
                  onClick={() => onGo({ kind: "notes", classId: id })}
                />
                {kind === "class" && (
                  <>
                    <BarLink
                      icon={<GraduationCap />}
                      name="Lehrplan"
                      isHere={page === "curriculum"}
                      onClick={() => onGo({ kind: "curriculum", classId: id })}
                    />
                    <BarLink
                      icon={<CalendarRange />}
                      name="Mein Schuljahr"
                      isHere={page === "year"}
                      onClick={() => onGo({ kind: "year", classId: id })}
                    />
                  </>
                )}
              </div>
            </>
          )}
      </div>
      {sharing && (
        <ShareFolder
          known={known}
          others={others}
          talk={talk && {
            ...talk,
            onBegun: (chat) => {
              setSharing(false);
              setEditing(false);
              talk.onBegun(chat);
            },
          }}
          onChanged={onChanged}
          onClose={() => setSharing(false)}
        />
      )}
    </>
  );
}
