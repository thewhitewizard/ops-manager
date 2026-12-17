import "@fontsource-variable/jetbrains-mono";
import "@xterm/xterm/css/xterm.css";
import "./styles/base.css";
import { createApp } from "vue";
import App from "./App.vue";
import { installShortcuts } from "./shortcuts";
import { refreshCommands } from "./state/commands";
import { refreshDatabases } from "./state/databases";
import { loadComputer, refreshHosts } from "./state/hosts";
import { listenForQuestions } from "./state/questions";
import { followChecks } from "./state/checks";
import { followRoutines } from "./state/routines";
import { followTheme } from "./state/theme";
import { FONT_NAME } from "./terminal/theme";

followTheme();
installShortcuts();
void listenForQuestions();
void loadComputer();
void refreshHosts();
void refreshCommands();
void refreshDatabases();
void followRoutines();
void followChecks();
window.addEventListener("focus", () => void refreshHosts());

// Terminals measure their cells once: the font has to be there first.
await document.fonts.load(`13px "${FONT_NAME}"`).catch(() => {});
createApp(App).mount("#app");
