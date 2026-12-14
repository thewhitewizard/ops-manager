/** What Claude writes, and what it is told about commands and terminals. */

import type { Program } from "../ipc";

/** Part of a terminal, to ask about. */
export interface Excerpt {
  text: string;
  /** Where it comes from, such as "the logs of web". */
  origin: string;
}

/** What is kept of a long excerpt: its start, and more of its end. */
const EXCERPT_HEAD = 8 * 1024;
const EXCERPT_TAIL = 24 * 1024;

export interface Span {
  type: "text" | "strong" | "code";
  text: string;
}

export type Block = { type: "paragraph" | "item"; spans: Span[] } | { type: "code"; text: string };

export interface Reply {
  blocks: Block[];
  /** Command to offer, once completely written. */
  suggestion: string | null;
}

/** Language of the code block holding a suggested command. */
const SUGGESTION = "run";

/** Reads the little Markdown Claude is asked to keep to. */
export function readReply(text: string): Reply {
  const blocks: (Block & { suggested?: boolean })[] = [];
  let code: { fence: string; language: string; lines: string[] } | null = null;
  let paragraph: string[] = [];

  function endParagraph() {
    if (paragraph.length)
      blocks.push({ type: "paragraph", spans: readSpans(paragraph.join("\n")) });
    paragraph = [];
  }
  function endCode(complete: boolean) {
    if (!code) return;
    const suggested = code.language === SUGGESTION;
    // A command is shown once whole: its start alone may do something else.
    if (complete || !suggested) {
      blocks.push({ type: "code", text: code.lines.join("\n"), suggested });
    }
    code = null;
  }

  for (const line of text.split(/\r?\n/)) {
    const fence = /^\s*(`{3,})\s*(\w*)\s*$/.exec(line);
    if (code) {
      if (fence && !fence[2] && fence[1]!.length >= code.fence.length) endCode(true);
      else code.lines.push(line);
    } else if (fence) {
      endParagraph();
      code = { fence: fence[1]!, language: fence[2]!, lines: [] };
    } else if (!line.trim()) {
      endParagraph();
    } else {
      const item = /^\s*(?:[-*]|(\d+\.))\s+(.*)$/.exec(line);
      const heading = /^#{1,6}\s+(.*)$/.exec(line);
      if (!item && !heading) {
        paragraph.push(line.trim());
        continue;
      }
      endParagraph();
      if (heading)
        blocks.push({ type: "paragraph", spans: [{ type: "strong", text: heading[1]! }] });
      else if (item![1]) paragraph.push(`${item![1]} ${item![2]}`);
      else blocks.push({ type: "item", spans: readSpans(item![2]!) });
    }
  }
  endParagraph();
  endCode(false);

  const last = blocks.at(-1);
  let suggestion: string | null = null;
  if (last?.type === "code" && last.suggested) {
    suggestion = showHidden(last.text.trim()) || null;
    blocks.pop();
  }
  return { blocks: blocks.map(({ suggested: _, ...block }) => block), suggestion };
}

function readSpans(text: string): Span[] {
  const spans: Span[] = [];
  for (const part of text.split(/(`[^`]+`|\*\*[^*]+\*\*)/)) {
    if (!part) continue;
    if (part.length > 2 && part.startsWith("`") && part.endsWith("`")) {
      spans.push({ type: "code", text: part.slice(1, -1) });
    } else if (part.length > 4 && part.startsWith("**") && part.endsWith("**")) {
      spans.push({ type: "strong", text: part.slice(2, -2) });
    } else {
      spans.push({ type: "text", text: part });
    }
  }
  return spans;
}

/**
 * Makes characters that do not show, or reorder the others, stand out: the
 * user approves what they read.
 */
function showHidden(script: string): string {
  return script.replace(/[\p{Cf}\p{Zl}\p{Zp}]|(?![\n\t])\p{Cc}/gu, "�");
}

/** Tells Claude how a command it suggested went. */
export function describeRun(script: string, status: number | null, output: string): string {
  const end =
    status === null ? "I stopped waiting for it before it ended." : `Exit status: ${status}`;
  return [
    "I ran this command:",
    script,
    "",
    end,
    output.trim() ? `Its output:\n<output>\n${output}\n</output>` : "It printed nothing.",
  ].join("\n");
}

/** Where the text of a terminal comes from. */
export function originOf(program: Program, title: string): string {
  switch (program.type) {
    case "containerLogs":
      return `the logs of ${title}`;
    case "containerShell":
      return `a shell in ${title}`;
    case "tmuxWindow":
      return `the tmux window ${title}`;
    default:
      return "a shell on the host";
  }
}

/** Text as the user will see it before sending it: nothing hidden, nor endless. */
export function excerptOf(selection: string): string {
  const text = selection
    .replace(/\r\n?/g, "\n")
    .replace(/[\p{Cf}\p{Zl}\p{Zp}]|(?![\n\t])\p{Cc}/gu, "")
    .replace(/[^\S\n]+$/gm, "")
    .replace(/^\n+|\n+$/g, "");
  const dropped = text.length - EXCERPT_HEAD - EXCERPT_TAIL;
  if (dropped <= 0) return text;
  const [head, tail] = [text.slice(0, EXCERPT_HEAD), text.slice(-EXCERPT_TAIL)];
  return `${head}\n[${dropped} characters left out]\n${tail}`;
}

/** Asks about an excerpt. Without a question, `language` is the one to answer in. */
export function askAbout({ text, origin }: Excerpt, question: string, language: string): string {
  const asked =
    question ||
    `Explain this. Answer in ${language}, unless I have been writing to you in another language.`;
  return `${asked}\n\nThis comes from ${origin}:\n<output>\n${text}\n</output>`;
}

/** Adds to a message what Claude cannot know about its last suggestion. */
export function withContext(message: string, suggestion: "ignored" | "unsent" | null): string {
  if (suggestion === "ignored") return `(I did not run the command you suggested.)\n\n${message}`;
  if (suggestion === "unsent") {
    return `(I ran the command you suggested, but I am not sending you its output.)\n\n${message}`;
  }
  return message;
}
