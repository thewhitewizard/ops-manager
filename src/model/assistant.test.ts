import { expect, it } from "vitest";
import { askAbout, describeRun, excerptOf, originOf, readReply, withContext } from "./assistant";

const run = (script: string) => `\`\`\`run\n${script}\n\`\`\``;

it("separates the suggested command from the text", () => {
  const reply = readReply(
    `Look at the **logs** of \`web\`:\n\n${run("docker logs --tail 50 web")}\n`,
  );
  expect(reply.suggestion).toBe("docker logs --tail 50 web");
  expect(reply.blocks).toEqual([
    {
      type: "paragraph",
      spans: [
        { type: "text", text: "Look at the " },
        { type: "strong", text: "logs" },
        { type: "text", text: " of " },
        { type: "code", text: "web" },
        { type: "text", text: ":" },
      ],
    },
  ]);
});

it("offers a command only once it is whole", () => {
  const reply = readReply("Clean up:\n```run\nrm -rf /tmp");
  expect(reply.suggestion).toBeNull();
  expect(reply.blocks).toHaveLength(1);
});

it("offers only the last command of a reply, and only at its end", () => {
  const two = readReply(`${run("one")}\n${run("two")}`);
  expect(two.suggestion).toBe("two");
  expect(two.blocks).toEqual([{ type: "code", text: "one" }]);

  const middle = readReply(`${run("one")}\nThen tell me.`);
  expect(middle.suggestion).toBeNull();
  expect(middle.blocks[0]).toEqual({ type: "code", text: "one" });
});

it("never offers other code", () => {
  const reply = readReply("```yaml\nports: []\n```");
  expect(reply).toEqual({ blocks: [{ type: "code", text: "ports: []" }], suggestion: null });
});

it("shows hidden characters in a command", () => {
  const [reversed, invisible] = [0x202e, 0x200b].map((code) => String.fromCodePoint(code));
  expect(readReply(run(`ls ${reversed}/${invisible}`)).suggestion).toBe("ls �/�");
  expect(readReply(run("a\n\tb")).suggestion).toBe("a\n\tb");
});

it("reads lists", () => {
  const { blocks } = readReply("Causes:\n- a port\n- a `volume`\n1. first\n2. second");
  expect(blocks.map(({ type }) => type)).toEqual([
    "paragraph",
    "item",
    "item",
    "paragraph",
    "paragraph",
  ]);
});

it("tells how a command went", () => {
  expect(describeRun("df -h", 0, "10%\n")).toContain("Exit status: 0\nIts output:\n<output>\n10%");
  expect(describeRun("true", 0, "\n")).toContain("It printed nothing.");
  expect(describeRun("top", null, "")).toContain("stopped waiting");
});

it("cleans what is selected in a terminal", () => {
  const invisible = String.fromCodePoint(0x200b);
  expect(excerptOf(`\r\n  one ${invisible}  \r\n\r\n\ttwo\x1b  \n\n`)).toBe("  one\n\n\ttwo");
  expect(excerptOf(" \n  \n")).toBe("");
});

it("keeps both ends of a long selection", () => {
  const long = excerptOf(`start${"x".repeat(40_000)}end`);
  expect(long).toMatch(/^start[^]*\[7240 characters left out\][^]*end$/);
});

it("asks about a selection", () => {
  const origin = originOf({ type: "containerLogs", container: "1a2b" }, "web");
  const excerpt = { text: "panic", origin };
  const about = "This comes from the logs of web:\n<output>\npanic\n</output>";
  expect(askAbout(excerpt, "Is it bad?", "French")).toBe(`Is it bad?\n\n${about}`);
  expect(askAbout(excerpt, "", "French")).toMatch(/^Explain this. Answer in French/);
});

it("tells what happened to the last suggestion", () => {
  expect(withContext("why?", null)).toBe("why?");
  expect(withContext("why?", "ignored")).toMatch(/did not run[^]*why\?$/);
  expect(withContext("why?", "unsent")).toMatch(/not sending[^]*why\?$/);
});
