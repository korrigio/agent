/** What tests of a chat share. */

import type { ReactNode } from "react";
import { vi } from "vitest";
import type { Conversation_Serialize as Talk, Item_Serialize as Item, Pause } from "./bindings.ts";
import type { Download } from "./useDownload.ts";
import type { Reading } from "./useReading.ts";
import type { Speech } from "./useSpeech.ts";
import { type Unsent, useUnsent } from "./useUnsent.ts";

export const agent = (
  text: string,
  rest: Partial<Extract<Item, { kind: "agent" }>> = {},
): Item => ({
  kind: "agent",
  text,
  sources: [],
  searchSuggestions: null,
  ...rest,
});

export const talk = (items: Item[], pause: Pause | null = null): Talk => ({
  choice: { model: "astra", effort: "balanced" },
  items,
  live: null,
  pause,
  next: null,
});

/** Keeps which messages are on their way and why others could not be sent, as the app does. */
export const WithUnsent = ({ children }: { children: (unsent: Unsent) => ReactNode }) =>
  children(useUnsent());

const NO_DOWNLOAD: Download = {
  state: null,
  loaded: null,
  problem: null,
  look: vi.fn(),
  load: vi.fn(),
  stopLoading: vi.fn(),
  remove: vi.fn(),
};

/** Nobody speaks here, see Speak.test.tsx. */
export const SILENT: Speech = {
  recogniser: NO_DOWNLOAD,
  speaking: null,
  offeredIn: null,
  problems: new Map(),
  field: { current: null },
  closeOffer: vi.fn(),
  begin: vi.fn(),
  end: vi.fn(),
};

/** Nothing is read here, see Reading.test.tsx. */
export const UNREAD: Reading = {
  voice: NO_DOWNLOAD,
  now: null,
  offeredIn: null,
  closeOffer: vi.fn(),
  problem: null,
  begin: vi.fn(),
  stop: vi.fn(),
  setPaused: vi.fn(),
  nextParagraph: vi.fn(),
  speed: 100,
  setSpeed: vi.fn(),
  isAutomatic: false,
};
