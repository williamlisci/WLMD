import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
import { markdown } from "@codemirror/lang-markdown";
import { EditorState } from "@codemirror/state";
import { EditorView, keymap, lineNumbers } from "@codemirror/view";
import type { DocumentState } from "../tabs/document-state.ts";

export interface MarkdownEditor {
  view: EditorView;
  destroy(): void;
}

export function createMarkdownEditor(
  parent: HTMLElement,
  document: DocumentState,
  onChange: (content: string) => void,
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
        EditorView.updateListener.of((update) => {
          if (update.docChanged) {
            onChange(update.state.doc.toString());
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
