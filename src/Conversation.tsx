import { Channel } from "@tauri-apps/api/core";
import { ArrowLeftRight, LoaderCircle, Pencil, Play, Plug, SendHorizontal, X } from "lucide-react";
import { useEffect, useEffectEvent, useLayoutEffect, useRef, useState } from "react";
import { NAMES, WITH } from "./Accounts.tsx";
import { type AllAttached, forget } from "./Attached.tsx";
import {
  type Choice,
  type ClassKind,
  commands,
  type Conversation_Serialize as Talk,
  type Item_Serialize as Item,
  type NextMessage_Serialize as NextMessage,
  type Progress_Serialize as Progress,
  type Service,
  type Waiting,
} from "./bindings.ts";
import { IconButton } from "./IconButton.tsx";
import { Items, Markdown, type OpenFile, Said } from "./Items.tsx";
import {
  MessageField,
  type MessageFieldHandle,
  type NewMessage,
  PlanInUse,
  UsageLink,
} from "./MessageField.tsx";
import { ModelMenu, useChosen } from "./ModelMenu.tsx";
import {
  type Access,
  EFFORTS,
  isSame,
  MODELS,
  otherService,
  serviceOf,
  waysOut,
} from "./models.ts";
import type { Marked } from "./places.ts";
import { ask, explain, explainAi, explainPause, openFile } from "./problems.ts";
import { ReadingBar, useSpokenMark } from "./Reading.tsx";
import { positionIn, type ReadingPosition } from "./readingPosition.ts";
import { sentencesOf } from "./speakAnswer.ts";
import type { FeedbackOfChat } from "./SuggestedFeedback.tsx";
import { Transcript, type TranscriptHandle } from "./Transcript.tsx";
import { type Noticed, useNotice } from "./useNotice.tsx";
import type { Reading } from "./useReading.ts";
import type { Speech } from "./useSpeech.ts";
import type { Unsent } from "./useUnsent.ts";

/** The chat after the next thing that happened in it. */
function after(talk: Talk | null, step: Progress): Talk | null {
  if (step.kind === "now") return step.value;
  if (!talk) return null;
  const live = talk.live ?? { text: "", waiting: null };
  switch (step.kind) {
    case "text":
      return { ...talk, live: { text: live.text + step.value, waiting: null } };
    case "textLost":
      return { ...talk, live: { text: "", waiting: null } };
    case "next":
      return { ...talk, next: step.value };
    case "waiting":
      return { ...talk, live: { ...live, waiting: step.value } };
    case "item":
      return {
        ...talk,
        choice: step.value.kind === "changed"
          ? { model: step.value.model, effort: step.value.effort }
          : talk.choice,
        items: [...talk.items, step.value],
        live: { text: "", waiting: null },
      };
  }
}

const WAITING: Record<Waiting, string> = {
  service: "Der KI-Dienst antwortet gerade nicht. Der Agent versucht es gleich noch einmal.",
  turn:
    "Ein anderer Chat rechnet gerade. Der Agent macht hier weiter, sobald dein Computer genug " +
    "Speicher frei hat.",
  reading:
    "Der Agent liest deine Dateien, um darin zu suchen. Beim ersten Mal dauert das etwas länger.",
};

/** What every place needs where the teacher talks with the agent. */
export type Talking = {
  access: Access;
  /** Messages that were not sent yet, by place. */
  drafts: Map<string, string>;
  /** Files that were not sent yet, by place. */
  attached: AllAttached;
  speech: Speech;
  /** Models and levels that were chosen for them. */
  choices: Map<string, Choice>;
  noticed: Noticed;
  unsent: Unsent;
  /** The places in documents that the teacher has marked for the next message. */
  marked?: Marked;
  /** Goes to where a service can be connected. */
  onConnect: () => void;
};

/** What a chat would go on with, as part of a sentence. */
function nameOfWay(way: Choice, now: Choice): string {
  if (serviceOf(way) !== serviceOf(now)) return WITH[serviceOf(way)];
  return way.model === now.model ? `„${EFFORTS[way.effort].full}“` : MODELS[way.model].name;
}

/** The message that waits until the agent has finished, below everything that was said. */
function WaitingMessage({ message, onOpenFile, onSendNow, onEdit, onRemove }: {
  message: NextMessage;
  onOpenFile: OpenFile;
  /** Not while the agent already stops for it. */
  onSendNow?: () => void;
  onEdit: () => void;
  onRemove: () => void;
}) {
  const files = message.files.map(({ name, preview }) => ({ path: name, preview }));
  return (
    <div className="waiting" role="group" aria-label="Wartende Nachricht">
      <div className="teacher">
        <Said {...message} files={files} onOpenFile={onOpenFile} />
      </div>
      <div className="until-sent">
        <small>
          Wird gesendet, wenn der Agent fertig ist{onSendNow && " · Enter: jetzt senden"}
        </small>
        {onSendNow && (
          <IconButton icon={SendHorizontal} name="Jetzt senden (Enter)" onClick={onSendNow} />
        )}
        <IconButton icon={Pencil} name="Bearbeiten (↑)" onClick={onEdit} />
        <IconButton icon={X} name="Entfernen" onClick={onRemove} />
      </div>
    </div>
  );
}

/** One chat. The agent works on when the teacher leaves it. */
export function Conversation(
  {
    chat,
    access,
    drafts,
    attached,
    speech,
    reading,
    choices,
    noticed,
    unsent,
    marked,
    onConnect,
    place,
    positions,
    onItems,
    classId,
    classNames,
    kind,
    onOpenFile,
    feedback,
  }: {
    chat: number;
    reading: Reading;
    /** The message to begin with, as its place among all items. Another object means that it is wanted again. */
    place?: { item?: number | null };
    /** Where the teacher was in each chat. */
    positions: Map<number, ReadingPosition>;
    /** Everything said and done in the chat, now and after every step. */
    onItems: (chat: number, items: Item[]) => void;
    /** The class whose files these are. */
    classId: number | null;
    /** Those of all classes and areas. */
    classNames: ReadonlyMap<number, string>;
    /** What this class is. */
    kind?: ClassKind;
    onOpenFile: OpenFile;
    feedback: Omit<FeedbackOfChat, "chat">;
  } & Talking,
) {
  const [talk, setTalk] = useState<Talk | null>(null);
  const [ownProblem, setProblem] = useState<string | null>(null);
  const problem = ownProblem ?? unsent.problems.get(`${chat}`);
  const transcript = useRef<TranscriptHandle>(null);
  const field = useRef<MessageFieldHandle>(null);
  /** The teacher has stopped the agent, and it has not ended yet. */
  const [isStopping, setStopping] = useState(false);

  useEffect(() => {
    let isShown = true;
    // Behind another window the teacher does not see how the work ended.
    const see = () => {
      if (document.hasFocus()) void ask(commands.seeChat(chat), explain);
    };
    const progress = new Channel<Progress>((step) => {
      if (!isShown) return;
      setTalk((talk) => after(talk, step));
      // Then it is not new in the list, and the computer shows no message about it.
      if (step.kind === "now") {
        see();
        setStopping(false);
      }
    });
    void ask(commands.openChat(chat, progress), explain).then((result) => {
      if (isShown && "message" in result) setProblem(result.message);
    });
    globalThis.addEventListener("focus", see);
    return () => {
      isShown = false;
      globalThis.removeEventListener("focus", see);
    };
  }, [chat]);

  const items = talk?.items;
  const isLoaded = items !== undefined;
  useEffect(() => {
    if (!isLoaded || typeof place?.item !== "number") return;
    const message = transcript.current?.toItem(place.item);
    if (!message) return;
    message.classList.add("sought");
    return () => message.classList.remove("sought");
  }, [isLoaded, place]);
  useEffect(() => {
    if (items) onItems(chat, items);
  }, [chat, items, onItems]);

  const [chosen, choose] = useChosen(`${chat}`, choices);
  const { mayGoTo, notice } = useNotice(noticed, access);
  const isConnected = (choice: Choice) => access.connected.includes(serviceOf(choice));
  /** The message that waits until the agent has finished. */
  const waiting = talk?.next && !talk.next.isReturned ? talk.next : null;
  /** What the nextChoice message goes to. */
  const nextChoice = chosen && isConnected(chosen) ? chosen : talk?.next?.choice ?? talk?.choice;
  const service = nextChoice && serviceOf(nextChoice);
  const lost = nextChoice !== undefined && !isConnected(nextChoice);
  const live = talk?.live;

  /** Does something from which on the agent works with this choice. Says whether it was done. */
  const goOn = async (choice: Choice, command: () => ReturnType<typeof commands.sendMessage>) => {
    setProblem(null);
    unsent.tell(`${chat}`, null);
    if (!await mayGoTo(serviceOf(choice))) return false;
    reading.stop();
    transcript.current?.toEnd();
    const result = await ask(command(), explain);
    if ("message" in result) {
      unsent.tell(`${chat}`, result.message);
      return false;
    }
    choose(null);
    return true;
  };
  const send = async ({ text, places, files }: NewMessage) =>
    nextChoice !== undefined &&
    await goOn(nextChoice, () => commands.sendMessage(chat, nextChoice, text, places, files));
  const resume = (choice: Choice) => goOn(choice, () => commands.continueChat(chat, choice));

  const heard = reading.now?.chat === chat ? reading.now : null;
  const answerAt = (item: number) =>
    transcript.current?.find(item)?.querySelector(".markdown") ?? null;
  const read = (item: number) => {
    const answer = answerAt(item);
    if (!answer) return;
    const sentences = sentencesOf(answer);
    reading.begin({ chat, item }, sentences.map(({ place: _, ...sentence }) => sentence));
  };
  useSpokenMark(heard?.sentence ?? null, () => heard && answerAt(heard.item));
  // Nothing is heard whose buttons nobody sees.
  const { stop: stopReading } = reading;
  useEffect(() => stopReading, [chat, stopReading]);

  // The microphone would hear it, and the app ends it as well. What was still wanted is not wanted any more.
  const isDictating = speech.speaking !== null;
  useEffect(() => {
    if (isDictating) stopReading();
  }, [isDictating, stopReading]);

  const isDone = talk !== null && !talk.live && !talk.pause;
  /** The agent has worked here while the teacher has seen it. */
  const hasWorked = useRef(false);
  const readLast = useEffectEvent(() => {
    const last = (items?.length ?? 0) - 1;
    if (reading.isAutomatic && !speech.speaking && items?.[last]?.kind === "agent") read(last);
  });
  useEffect(() => {
    if (talk?.live) hasWorked.current = true;
    else if (talk) {
      if (isDone && hasWorked.current) readLast();
      hasWorked.current = false;
    }
  }, [talk, isDone]);

  /** Whatever waits goes out as soon as the agent has stopped, so this is also "Jetzt senden". */
  const stop = async () => {
    if (isStopping) return;
    setStopping(true);
    const result = waiting
      ? await ask(commands.sendNextNow(chat), explain)
      : await ask(commands.stopChat(chat), explain);
    setProblem("message" in result ? result.message : null);
    // It was taken back in the same moment, so the agent works on.
    if ("message" in result || result.data === false) setStopping(false);
  };
  const stopByKey = useEffectEvent((event: KeyboardEvent) => {
    if (event.key !== "Escape" || event.repeat || event.isComposing || event.defaultPrevented) {
      return;
    }
    // Everywhere else and in a dialog the key has another meaning, and nobody loses what they are just saying.
    const { target } = event;
    const isHere = target === document.body ||
      target instanceof Element && target.closest(".conversation, .reading, .composer") !== null;
    if (!isHere || document.querySelector("dialog[open]") || speech.speaking) return;
    event.preventDefault();
    if (heard) reading.stop();
    else void stop();
  });
  const canStop = Boolean(live || heard);
  // Before the window is drawn: a key that comes right after the end must not stop anything any more.
  useLayoutEffect(() => {
    if (!canStop) return;
    const onKey = (event: KeyboardEvent) => stopByKey(event);
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [canStop]);

  /** The message that waits, unless it has gone out just now. */
  const takeNext = async () => {
    const result = await ask(commands.takeNext(chat), explain);
    setProblem("message" in result ? result.message : null);
    return "message" in result ? null : result.data;
  };
  const takeBack = async (isUnwanted = (_: NextMessage) => false) => {
    // Kept for the case that the teacher goes to another tab before the message is here.
    const { current } = field;
    const message = await takeNext();
    if (!message) return;
    if (isUnwanted(message)) return forget(message.files);
    current?.giveBack(message);
    if (!choices.has(`${chat}`)) choose(message.choice);
    if (message.problem) unsent.tell(`${chat}`, explain(message.problem));
  };
  const edit = async () => {
    await takeBack();
    field.current?.focus();
  };
  const remove = async () => {
    field.current?.focus();
    // One that was sent in the same moment has become a part of it, and the teacher did not mean that one.
    await takeBack((message) => message.text === waiting?.text);
  };
  // The agent has ended without it, for example because of a limit.
  const returned = talk?.next?.isReturned ? talk.next : null;
  const takeReturned = useEffectEvent(takeBack);
  useEffect(() => {
    if (returned) void takeReturned();
  }, [returned]);

  const openOutside = classId === null ? null : async (path: string) => {
    setProblem(null);
    const reason = await openFile(classId, path);
    if (reason) setProblem(reason);
  };

  const openLink = async (address: string) => {
    const result = await ask(commands.openLink(address), explainAi);
    setProblem("message" in result ? result.message : null);
  };

  const ways = talk?.pause?.kind === "ai" ? waysOut(talk.pause.problem, talk.choice, access) : null;
  const connect = (service: Service) => (
    <button type="button" onClick={onConnect}>
      <Plug />
      {NAMES[service]} verbinden
    </button>
  );

  return (
    <>
      <Transcript position={positionIn(positions, chat)} ref={transcript}>
        <Items
          items={items ?? []}
          isWorking={Boolean(live)}
          kind={kind}
          names={classId === null ? classNames : null}
          feedback={{ chat, ...feedback }}
          readsAloud={{
            item: heard?.item ?? null,
            unavailable: speech.speaking ? "Beende zuerst deine Aufnahme." : undefined,
            onRead: read,
            onStop: reading.stop,
          }}
          onOpenFile={onOpenFile}
          onOpenOutside={openOutside}
          onOpenLink={openLink}
        />
        {live?.text && (
          // The place that the finished answer will have, so that the teacher's line is found in it again.
          <div data-item={talk?.items.length}>
            <Markdown text={live.text} sources={[]} onOpenLink={openLink} />
          </div>
        )}
        {live && !live.text && (
          <p role="status" className="status">
            <LoaderCircle />
            {live.waiting ? WAITING[live.waiting] : "Der Agent arbeitet …"}
          </p>
        )}
        {waiting && (
          <WaitingMessage
            message={waiting}
            onOpenFile={onOpenFile}
            onSendNow={isStopping ? undefined : stop}
            onEdit={edit}
            onRemove={remove}
          />
        )}
        {talk?.pause && (
          <div role="alert" className="pause">
            <p>
              {explainPause(talk.pause)}{" "}
              {talk.pause.kind === "ai" && talk.pause.problem === "limitReached" && (
                <UsageLink service={serviceOf(talk.choice)} onProblem={setProblem} />
              )}
            </p>
            <div className="actions">
              <button
                type="button"
                className="primary"
                disabled={lost || notice !== null}
                onClick={() => nextChoice && resume(nextChoice)}
              >
                <Play />Weiter
              </button>
              {ways?.choices.map((way) => (
                <button
                  type="button"
                  key={`${way.model} ${way.effort}`}
                  disabled={notice !== null}
                  onClick={() => resume(way)}
                >
                  <ArrowLeftRight />
                  Mit {nameOfWay(way, talk.choice)} weitermachen
                </button>
              ))}
              {ways?.connect && connect(ways.connect)}
            </div>
          </div>
        )}
      </Transcript>
      {notice}
      <ReadingBar chat={chat} reading={reading} />
      <MessageField
        ref={field}
        hidden={notice !== null}
        place={`${chat}`}
        drafts={drafts}
        attached={attached}
        speech={speech}
        unsent={unsent}
        marked={marked}
        placeholder="Antworte dem Agenten"
        disabled={!talk || lost}
        work={live
          ? {
            isStopping,
            onStop: stop,
            onSendNow: waiting && !isStopping ? stop : undefined,
            onTakeBack: waiting ? edit : undefined,
          }
          : undefined}
        below={nextChoice && service && (
          <>
            <ModelMenu
              choice={nextChoice}
              access={access}
              onChoose={choose}
              note="Eine Änderung gilt ab deiner nächsten Nachricht."
            />
            {!lost && (
              <PlanInUse
                service={service}
                freeGemini={access.freeGemini}
                isNext={talk !== null && !isSame(nextChoice, talk.choice)}
                onProblem={setProblem}
              />
            )}
          </>
        )}
        onSend={send}
      >
        {problem && <p role="alert">{problem}</p>}
        {nextChoice && lost && (
          <div role="alert">
            <p>
              Dieser Chat läuft mit {WITH[serviceOf(nextChoice)]}, und das ist nicht mehr verbunden.
            </p>
            <div className="actions">
              {otherService(nextChoice, access).map((way) => (
                <button
                  type="button"
                  key={way.model}
                  onClick={() => choose(way)}
                >
                  <ArrowLeftRight />
                  Mit {nameOfWay(way, nextChoice)} weitermachen
                </button>
              ))}
              {connect(serviceOf(nextChoice))}
            </div>
          </div>
        )}
      </MessageField>
    </>
  );
}
