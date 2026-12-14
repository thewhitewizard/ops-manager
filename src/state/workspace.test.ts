import { beforeEach, describe, expect, it } from "vitest";
import { panesOf } from "../model/layout";
import {
  activePane,
  activeTab,
  closePane,
  closeTab,
  activeHost,
  activeStatus,
  cycleTabs,
  duplicateActive,
  moveTab,
  openBroadcast,
  openFile,
  openHost,
  panes,
  runScript,
  setStatus,
  tabs,
  takeScripts,
} from "./workspace";

const titles = () =>
  tabs.value.map((tab) =>
    panesOf(tab.layout).map((id) => panes.value.find((pane) => pane.id === id)!.alias),
  );

beforeEach(() => {
  for (const tab of [...tabs.value]) closeTab(tab.id);
});

describe("workspace", () => {
  it("opens tabs next to the active one", () => {
    openHost("a");
    openHost("b");
    cycleTabs(-1);
    openHost("c");
    expect(titles()).toEqual([["a"], ["c"], ["b"]]);
    expect(activePane.value!.alias).toBe("c");
  });

  it("splits the active tab, or opens one when there is none", () => {
    openHost("a", "row");
    duplicateActive("column");
    expect(titles()).toEqual([["a", "a"]]);
  });

  it("focuses a neighbour when a pane closes, and drops empty tabs", () => {
    openHost("a");
    openHost("b", "row");
    closePane(activePane.value!.id);
    expect(activePane.value!.alias).toBe("a");
    closePane(activePane.value!.id);
    expect(tabs.value).toHaveLength(0);
    expect(panes.value).toHaveLength(0);
    expect(activeTab.value).toBeUndefined();
  });

  it("keeps a broadcast apart from hosts", () => {
    openBroadcast("uptime");
    setStatus(activePane.value!.id, "open");
    expect([activeHost.value, activeStatus.value]).toEqual([undefined, "ended"]);
    duplicateActive("row");
    expect(panes.value).toHaveLength(1);
    runScript("a", "ls", "here");
    expect(titles()).toEqual([["", "a"]]);
  });

  it("wraps around and reorders tabs", () => {
    openHost("a");
    openHost("b");
    cycleTabs(1);
    expect(activePane.value!.alias).toBe("a");
    moveTab(activeTab.value!.id, 1);
    expect(titles()).toEqual([["b"], ["a"]]);
  });

  it("shows a file once, and tells whether its host is still connected", () => {
    openHost("a");
    const shell = activePane.value!.id;
    setStatus(shell, "open");
    openFile("a", "/opt/app/main.py");
    const file = activePane.value!;
    expect(file.title).toBe("main.py");
    expect(activeStatus.value).toBe("open");
    cycleTabs(-1);
    openFile("a", "/opt/app/main.py");
    expect(activePane.value!.id).toBe(file.id);
    openFile("a", "/opt/app/main.py", "row");
    expect(panes.value).toHaveLength(3);
    closePane(shell);
    expect(activeStatus.value).toBe("ended");
  });

  it("types scripts in the active shell of the right host", () => {
    openHost("a");
    const shell = activePane.value!.id;
    runScript("a", "uptime", "here");
    expect(panes.value).toHaveLength(1);
    expect(takeScripts(shell)).toEqual(["uptime"]);
    expect(takeScripts(shell)).toEqual([]);
  });

  it("opens a shell for a script when the active one cannot take it", () => {
    runScript("a", "uptime", "here");
    expect(titles()).toEqual([["a"]]);
    setStatus(activePane.value!.id, "ended");
    runScript("a", "df", "here");
    expect(titles()).toEqual([["a", "a"]]);
    expect(activePane.value!.scripts).toEqual(["df"]);
    runScript("b", "df", "tab");
    expect(titles()).toEqual([["a", "a"], ["b"]]);
  });
});
