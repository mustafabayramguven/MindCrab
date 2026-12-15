// Re-exports the parts of CodeMirror that web/editor.js uses, as one ES module.
export { EditorState, StateField, StateEffect, RangeSetBuilder, RangeSet, Compartment, Transaction, EditorSelection, Annotation, Prec, Text } from "@codemirror/state";
export { EditorView, Decoration, WidgetType, ViewPlugin, keymap, drawSelection, highlightActiveLine, placeholder, dropCursor, rectangularSelection, crosshairCursor, highlightSpecialChars } from "@codemirror/view";
export { defaultKeymap, history, historyKeymap, indentWithTab, undo, redo } from "@codemirror/commands";
export { markdown, markdownLanguage, markdownKeymap, insertNewlineContinueMarkup, deleteMarkupBackward } from "@codemirror/lang-markdown";
export { syntaxTree, ensureSyntaxTree, HighlightStyle, syntaxHighlighting, indentUnit, bracketMatching } from "@codemirror/language";
export { search, searchKeymap, openSearchPanel, highlightSelectionMatches } from "@codemirror/search";
export { closeBrackets, closeBracketsKeymap } from "@codemirror/autocomplete";
export { tags } from "@lezer/highlight";
export { GFM, Subscript, Superscript } from "@lezer/markdown";
