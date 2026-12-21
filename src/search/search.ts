export interface SearchMatch {
  readonly start: number;
  readonly end: number;
  readonly text: string;
}

export interface SearchOptions {
  readonly caseSensitive: boolean;
  readonly useRegex: boolean;
  readonly wholeWord: boolean;
}

export const defaultSearchOptions: SearchOptions = {
  caseSensitive: false,
  useRegex: false,
  wholeWord: false,
};

function escapeRegex(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

export function findSearchMatches(
  text: string,
  query: string,
  options: SearchOptions = defaultSearchOptions,
): SearchMatch[] {
  if (!query) {
    return [];
  }

  let pattern: RegExp;
  if (options.useRegex) {
    try {
      pattern = new RegExp(query, options.caseSensitive ? "g" : "gi");
    } catch {
      return [];
    }
  } else {
    let escaped = escapeRegex(query);
    if (options.wholeWord) {
      escaped = `\\b${escaped}\\b`;
    }
    pattern = new RegExp(
      escaped,
      options.caseSensitive ? "g" : "gi",
    );
  }

  const matches: SearchMatch[] = [];
  for (const match of text.matchAll(pattern)) {
    const start = match.index;
    if (typeof start !== "number") {
      continue;
    }
    const matchedText = match[0];
    if (matchedText.length === 0) {
      continue;
    }
    matches.push({
      start,
      end: start + matchedText.length,
      text: matchedText,
    });
  }
  return matches;
}
