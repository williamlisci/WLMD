import {
  StateEffect,
  StateField,
  type EditorState,
} from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  EditorView,
} from "@codemirror/view";
import {
  defaultSearchOptions,
  findSearchMatches,
  type SearchMatch,
  type SearchOptions,
} from "../search/search.ts";

interface SearchHighlightConfig {
  query: string;
  options: SearchOptions;
}

interface SearchHighlightState extends SearchHighlightConfig {
  matches: SearchMatch[];
  decorations: DecorationSet;
}

const setSearchHighlightConfig =
  StateEffect.define<SearchHighlightConfig>();

export function searchHighlightConfigEffect(
  query: string,
  options: SearchOptions,
): StateEffect<SearchHighlightConfig> {
  return setSearchHighlightConfig.of({ query, options });
}

function createSearchHighlightState(
  state: EditorState,
  query: string,
  options: SearchOptions,
): SearchHighlightState {
  const matches = findSearchMatches(state.doc.toString(), query, options);
  const selection = state.selection.main;
  const decorations = Decoration.set(
    matches.map((match) => {
      const active =
        selection.from === match.start && selection.to === match.end;
      return Decoration.mark({
        class: active
          ? "cm-search-match cm-search-match-active"
          : "cm-search-match",
      }).range(match.start, match.end);
    }),
    true,
  );
  return { query, options, matches, decorations };
}

export const searchHighlightField = StateField.define<SearchHighlightState>({
  create: (state) =>
    createSearchHighlightState(state, "", defaultSearchOptions),
  update(value, transaction) {
    let query = value.query;
    let options = value.options;
    let configChanged = false;
    const selectionChanged =
      transaction.selection !== transaction.startState.selection;

    for (const effect of transaction.effects) {
      if (effect.is(setSearchHighlightConfig)) {
        query = effect.value.query;
        options = effect.value.options;
        configChanged = true;
      }
    }

    if (!configChanged && !transaction.docChanged && !selectionChanged) {
      return value;
    }
    if (
      query === value.query &&
      options.caseSensitive === value.options.caseSensitive &&
      options.useRegex === value.options.useRegex &&
      options.wholeWord === value.options.wholeWord &&
      !transaction.docChanged &&
      !selectionChanged
    ) {
      return value;
    }
    return createSearchHighlightState(transaction.state, query, options);
  },
  provide: (field) =>
    EditorView.decorations.from(field, (value) => value.decorations),
});

export function updateSearchHighlights(
  view: EditorView,
  query: string,
  options: SearchOptions,
): void {
  view.dispatch({
    effects: searchHighlightConfigEffect(query, options),
  });
}

export function getSearchHighlights(view: EditorView): readonly SearchMatch[] {
  return view.state.field(searchHighlightField).matches;
}
