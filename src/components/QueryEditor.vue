<script setup lang="ts">
import {
  autocompletion,
  type CompletionContext,
  type CompletionResult,
  closeBrackets,
  closeBracketsKeymap,
  completionKeymap,
} from "@codemirror/autocomplete";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { javascriptLanguage } from "@codemirror/lang-javascript";
import { PostgreSQL, sql, type SQLNamespace } from "@codemirror/lang-sql";
import { bracketMatching, HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { Compartment, EditorState, Prec, StateEffect, StateField } from "@codemirror/state";
import {
  Decoration,
  drawSelection,
  EditorView,
  highlightActiveLine,
  highlightSpecialChars,
  keymap,
  lineNumbers,
  placeholder,
  type DecorationSet,
} from "@codemirror/view";
import { tags } from "@lezer/highlight";
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import type { DatabaseKind } from "../ipc";
import { suggest } from "../model/mongo";

/** SQL for Postgres, the language of its shell for MongoDB. */
const props = defineProps<{
  kind: DatabaseKind;
  initial: string;
  /** Postgres: tables and their columns, by schema. */
  names: SQLNamespace;
  /** MongoDB: collections of the database `db` stands for. */
  collections: readonly string[];
  fontSize: number;
}>();
const emit = defineEmits<{ run: [] }>();
const host = ref<HTMLElement>();
let view: EditorView | undefined;

const language = new Compartment();
const size = new Compartment();

/** Underlines where the server found an error. */
const markError = StateEffect.define<{ from: number; to: number } | null>();
const errorField = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(marks, transaction) {
    for (const effect of transaction.effects) {
      if (effect.is(markError)) {
        marks = effect.value
          ? Decoration.set([
              Decoration.mark({ class: "cm-sql-error" }).range(effect.value.from, effect.value.to),
            ])
          : Decoration.none;
      }
    }
    // Typing makes the old position meaningless.
    return transaction.docChanged ? Decoration.none : marks;
  },
  provide: (field) => EditorView.decorations.from(field),
});

const highlight = HighlightStyle.define([
  { tag: tags.keyword, color: "var(--accent)" },
  { tag: [tags.string, tags.special(tags.string)], color: "var(--good)" },
  { tag: [tags.number, tags.bool, tags.null], color: "var(--warn)" },
  { tag: [tags.lineComment, tags.blockComment], color: "var(--text-faint)", fontStyle: "italic" },
  { tag: [tags.typeName, tags.standard(tags.name)], color: "var(--volumes)" },
  { tag: [tags.operator, tags.punctuation, tags.bracket], color: "var(--text-muted)" },
  { tag: tags.special(tags.name), color: "var(--build-cache)" },
]);

const theme = EditorView.theme({
  "&": { height: "100%", color: "var(--text)", backgroundColor: "transparent" },
  "&.cm-focused": { outline: "none" },
  ".cm-scroller": { fontFamily: "var(--font-mono)", lineHeight: "1.55", overflow: "auto" },
  ".cm-content": { padding: "8px 0", caretColor: "var(--text)", fontVariantLigatures: "none" },
  ".cm-line": { padding: "0 14px 0 8px" },
  ".cm-gutters": {
    backgroundColor: "transparent",
    color: "var(--text-faint)",
    border: "none",
    paddingLeft: "6px",
  },
  ".cm-activeLine": { backgroundColor: "var(--hover)" },
  ".cm-activeLineGutter": { backgroundColor: "transparent", color: "var(--text-muted)" },
  ".cm-cursor": { borderLeftColor: "var(--text)" },
  "&.cm-focused .cm-selectionBackground, .cm-selectionBackground, ::selection": {
    backgroundColor: "var(--line-strong) !important",
  },
  ".cm-matchingBracket": {
    backgroundColor: "var(--selected)",
    outline: "1px solid var(--line-strong)",
  },
  ".cm-placeholder": { color: "var(--text-faint)" },
  ".cm-sql-error": { textDecoration: "underline wavy var(--bad)", textUnderlineOffset: "3px" },
  ".cm-tooltip": {
    border: "1px solid var(--line-strong)",
    borderRadius: "var(--radius)",
    backgroundColor: "var(--surface-overlay)",
    boxShadow: "var(--shadow-overlay)",
    overflow: "hidden",
  },
  ".cm-tooltip.cm-tooltip-autocomplete > ul": { fontFamily: "var(--font-mono)", maxHeight: "16em" },
  ".cm-tooltip.cm-tooltip-autocomplete > ul > li": { padding: "2px 8px" },
  ".cm-tooltip.cm-tooltip-autocomplete > ul > li[aria-selected]": {
    backgroundColor: "var(--selected)",
    color: "var(--text)",
  },
  ".cm-completionMatchedText": { textDecoration: "none", color: "var(--accent)" },
  ".cm-completionDetail": { color: "var(--text-faint)", fontStyle: "normal", marginLeft: "8px" },
});

/** Collections, methods and operators, as the shell proposes them. */
function mongoCompletion(collections: readonly string[]) {
  return (context: CompletionContext): CompletionResult | null => {
    const line = context.state.doc.lineAt(context.pos);
    const before = line.text.slice(0, context.pos - line.from);
    const found = suggest(before, collections);
    if (!found) return null;
    return { from: line.from + found.from, options: found.options, validFor: /^[\w$]*$/ };
  };
}

function languageOf() {
  if (props.kind === "mongo") {
    return [
      javascriptLanguage,
      javascriptLanguage.data.of({ autocomplete: mongoCompletion(props.collections) }),
    ];
  }
  return sql({ dialect: PostgreSQL, schema: props.names, defaultSchema: "public" });
}

const PLACEHOLDERS: Record<DatabaseKind, string> = {
  postgres: "SQL to run. Ctrl+Enter runs the selection, or everything.",
  mongo: "db.collection.find({ field: value }), as in mongosh. Ctrl+Enter runs it.",
};

function sizeOf(pixels: number) {
  return EditorView.theme({ "&": { fontSize: `${pixels}px` } });
}

onMounted(() => {
  view = new EditorView({
    parent: host.value!,
    state: EditorState.create({
      doc: props.initial,
      extensions: [
        lineNumbers(),
        highlightSpecialChars(),
        history(),
        drawSelection(),
        highlightActiveLine(),
        bracketMatching(),
        closeBrackets(),
        autocompletion({ icons: false }),
        placeholder(PLACEHOLDERS[props.kind]),
        Prec.highest(keymap.of([{ key: "Mod-Enter", run: () => (emit("run"), true) }])),
        keymap.of([
          ...closeBracketsKeymap,
          ...defaultKeymap,
          ...historyKeymap,
          ...completionKeymap,
          indentWithTab,
        ]),
        language.of(languageOf()),
        size.of(sizeOf(props.fontSize)),
        syntaxHighlighting(highlight),
        errorField,
        theme,
        EditorView.contentAttributes.of({
          "aria-label": props.kind === "mongo" ? "Query" : "SQL",
          spellcheck: "false",
        }),
      ],
    }),
  });
});

onBeforeUnmount(() => view?.destroy());

watch([() => props.names, () => props.collections], () =>
  view?.dispatch({ effects: language.reconfigure(languageOf()) }),
);
watch(
  () => props.fontSize,
  (pixels) => view?.dispatch({ effects: size.reconfigure(sizeOf(pixels)) }),
);

defineExpose({
  text: () => view?.state.doc.toString() ?? "",
  selection: () => view?.state.selection.main ?? { from: 0, to: 0 },
  focus: () => view?.focus(),
  replace(text: string) {
    view?.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text } });
  },
  /** Underlines a word from \`at\`, and puts the cursor there. */
  showError(at: number | null) {
    if (!view) return;
    if (at === null) {
      view.dispatch({ effects: markError.of(null) });
      return;
    }
    const doc = view.state.doc;
    const from = Math.min(at, doc.length);
    const word = /^[\w$."]+/.exec(doc.sliceString(from, from + 200))?.[0].length ?? 1;
    const to = Math.min(from + Math.max(word, 1), doc.length);
    view.dispatch({
      effects: [
        markError.of(from < to ? { from, to } : null),
        EditorView.scrollIntoView(from, { y: "center" }),
      ],
      selection: { anchor: from },
    });
  },
});
</script>

<template>
  <div ref="host" class="query-editor" />
</template>

<style scoped>
.query-editor {
  height: 100%;
  min-height: 0;
}
</style>
