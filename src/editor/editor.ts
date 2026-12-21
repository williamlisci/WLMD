import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
import { markdown } from "@codemirror/lang-markdown";
import { EditorState } from "@codemirror/state";
import { EditorView, keymap, lineNumbers } from "@codemirror/view";
import { searchHighlightField } from "./search-highlight.ts";
import type { SourceLineSelection } from "../preview/selection-highlight.ts";
import type { DocumentState } from "../tabs/document-state.ts";

export interface MarkdownEditor {
  view: EditorView;
  destroy(): void;
}

export function createMarkdownEditor(
  parent: HTMLElement,
  document: DocumentState,
  onChange: (content: string) => void,
  onSelectionChange: (selection: SourceLineSelection | null) => void,
): MarkdownEditor {
  const view = new EditorView({
    parent,
    state: EditorState.create({
      doc: document.content,
      extensions: [
        markdown(),
        lineNumbers(),
        history(),
        keymap.of([...defaultKeymap, ...historyKeymap]),
        EditorView.lineWrapping,
        searchHighlightField,
        EditorView.updateListener.of((update) => {
          if (update.docChanged) {
            onChange(update.state.doc.toString());
          }
          if (update.docChanged || update.selectionSet) {
            const selection = update.state.selection.main;
            if (selection.empty) {
              onSelectionChange(null);
              return;
            }
            const lastSelectedPosition = selection.to - 1;
            onSelectionChange({
              start: update.state.doc.lineAt(selection.from).number,
              end: update.state.doc.lineAt(lastSelectedPosition).number,
            });
          }
        }),
      ],
    }),
  });

  return {
    view,
    destroy: () => view.destroy(),
  };
}
