export interface SourceLineSelection {
  start: number;
  end: number;
}

export function highlightPreviewSelection(
  container: ParentNode,
  selection: SourceLineSelection | null,
): void {
  const validSelection =
    selection !== null &&
    Number.isInteger(selection.start) &&
    selection.start >= 1 &&
    Number.isInteger(selection.end) &&
    selection.end >= selection.start;

  for (const block of container.querySelectorAll<HTMLElement>(
    "[data-source-line]",
  )) {
    const sourceLine = Number(block.dataset.sourceLine);
    const sourceEnd = Number(block.dataset.sourceEnd ?? sourceLine);
    const hasValidSourceRange =
      Number.isInteger(sourceLine) &&
      sourceLine >= 1 &&
      Number.isInteger(sourceEnd) &&
      sourceEnd >= sourceLine;
    const overlapsSelection =
      validSelection &&
      hasValidSourceRange &&
      selection.start <= sourceEnd &&
      selection.end >= sourceLine;

    block.classList.toggle("source-selection-highlight", overlapsSelection);
  }
}
