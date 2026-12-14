import { reactive } from "vue";
import {
  askAssistant,
  forgetAssistant,
  runSuggestion,
  stopAssistant,
  toCommandError,
} from "../ipc";
import { askAbout, describeRun, readReply, withContext, type Excerpt } from "../model/assistant";
import { preferences } from "./preferences";

/** A command Claude suggested, from the suggestion to what came of it. */
export interface Suggestion {
  /** The user may edit it before running it. */
  script: string;
  state: "suggested" | "running" | "ran" | "sent" | "dropped";
  /** The user may edit it before sending it. */
  output: string;
  /** Null when the user stopped waiting. */
  status: number | null;
  error: string;
}

export type Entry =
  | { type: "question"; text: string; excerpt: string }
  | { type: "reply"; text: string; suggestion: Suggestion | null }
  | { type: "failure"; text: string };

export interface Conversation {
  entries: Entry[];
  /** What the user is writing. */
  draft: string;
  /** What goes with the next question. The user may edit it before sending it. */
  excerpt: Excerpt | null;
  activity: "none" | "replying" | "running";
}

const conversations = reactive(new Map<string, Conversation>());

export function conversationOf(alias: string): Conversation {
  if (!conversations.has(alias)) {
    conversations.set(alias, { entries: [], draft: "", excerpt: null, activity: "none" });
  }
  return conversations.get(alias)!;
}

export function newConversation(alias: string) {
  conversations.delete(alias);
  void stopAssistant(alias).catch(() => {});
  void forgetAssistant(alias);
}

/** Gets a question about part of a terminal ready. Nothing is sent yet. */
export function attachExcerpt(alias: string, excerpt: Excerpt) {
  conversationOf(alias).excerpt = excerpt;
  preferences.assistantVisible = true;
}

/** Whether there is something to send. */
export function isReady({ draft, excerpt }: Conversation): boolean {
  return Boolean(draft.trim() || excerpt?.text.trim());
}

/** Sends what the user wrote, with the excerpt they left. */
export async function sendDraft(alias: string) {
  const conversation = conversationOf(alias);
  const text = conversation.draft.trim();
  if (!isReady(conversation) || conversation.activity !== "none") return;
  const excerpt = conversation.excerpt?.text.trim() ? conversation.excerpt : null;
  const pending = pendingSuggestion(conversation);
  const context = pending && (pending.state === "ran" ? "unsent" : "ignored");
  if (pending) pending.state = "dropped";
  const fresh = conversation.entries.length === 0;
  conversation.entries.push({
    type: "question",
    text: text || "Explain this",
    excerpt: excerpt?.text ?? "",
  });
  conversation.draft = "";
  conversation.excerpt = null;
  const message = excerpt ? askAbout(excerpt, text, userLanguage()) : text;
  await ask(alias, conversation, withContext(message, context), fresh);
}

/** Runs a suggestion the user agrees with. Claude is told nothing yet. */
export async function approve(alias: string, suggestion: Suggestion) {
  const conversation = conversationOf(alias);
  if (conversation.activity !== "none" || !suggestion.script.trim()) return;
  conversation.activity = "running";
  suggestion.state = "running";
  suggestion.error = "";
  try {
    Object.assign(suggestion, await runSuggestion(alias, suggestion.script), { state: "ran" });
  } catch (error) {
    suggestion.error = toCommandError(error).message;
    suggestion.state = "suggested";
  }
  conversation.activity = "none";
}

/** Sends the output of a command, as the user left it. */
export async function sendOutput(alias: string, suggestion: Suggestion) {
  const conversation = conversationOf(alias);
  if (conversation.activity !== "none" || suggestion.state !== "ran") return;
  suggestion.state = "sent";
  const { script, status, output } = suggestion;
  await ask(alias, conversation, describeRun(script, status, output), false);
}

export function stop(alias: string) {
  void stopAssistant(alias).catch(() => {});
}

/** The last suggestion, while the user has not decided about it. */
export function pendingSuggestion({ entries }: Conversation): Suggestion | null {
  const last = entries.findLast((entry) => entry.type === "reply");
  const suggestion = last?.type === "reply" ? last.suggestion : null;
  return suggestion && ["suggested", "ran"].includes(suggestion.state) ? suggestion : null;
}

function userLanguage(): string {
  return new Intl.DisplayNames(["en"], { type: "language" }).of(navigator.language) ?? "English";
}

async function ask(alias: string, conversation: Conversation, message: string, fresh: boolean) {
  conversation.activity = "replying";
  conversation.entries.push({ type: "reply", text: "", suggestion: null });
  const reply = conversation.entries.at(-1) as Entry & { type: "reply" };
  let writing = true;
  try {
    const whole = await askAssistant(alias, message, fresh, (text) => {
      // The last pieces may come after the whole reply.
      if (writing) reply.text += text;
    });
    writing = false;
    reply.text = whole;
    const script = readReply(whole).suggestion;
    if (script) {
      reply.suggestion = { script, state: "suggested", output: "", status: null, error: "" };
    }
  } catch (error) {
    writing = false;
    conversation.entries.push({ type: "failure", text: toCommandError(error).message });
  }
  conversation.activity = "none";
}
