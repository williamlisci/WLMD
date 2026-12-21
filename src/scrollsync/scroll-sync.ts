export interface ScrollAnchor {
  sourceLine: number;
  previewTop: number;
}

export interface EditorScrollPort {
  scrollElement: HTMLElement;
  getSourcePosition(): number;
  scrollToSourcePosition(sourcePosition: number): void;
}

interface ScrollSyncState {
  anchorTable: ScrollAnchor[];
  resizeObserver: ResizeObserver | null;
}

function blockTopWithin(container: HTMLElement, block: HTMLElement): number {
  let current: HTMLElement | null = block;
  let top = 0;
  while (current && current !== container) {
    top += current.offsetTop;
    current = current.offsetParent as HTMLElement | null;
  }
  if (current === container) {
    return top;
  }
  return (
    block.getBoundingClientRect().top -
    container.getBoundingClientRect().top +
    container.scrollTop
  );
}

export function buildAnchorTable(container: HTMLElement): ScrollAnchor[] {
  const anchors: ScrollAnchor[] = [];
  for (const block of container.querySelectorAll<HTMLElement>(
    "[data-source-line]",
  )) {
    const sourceLine = Number(block.dataset.sourceLine);
    const sourceEnd = Number(block.dataset.sourceEnd ?? sourceLine);
    if (
      !Number.isInteger(sourceLine) ||
      sourceLine < 1 ||
      !Number.isInteger(sourceEnd) ||
      sourceEnd < sourceLine
    ) {
      continue;
    }

    const top = blockTopWithin(container, block);
    anchors.push({ sourceLine, previewTop: top });
    if (sourceEnd > sourceLine) {
      anchors.push({
        sourceLine: sourceEnd,
        previewTop: top + block.offsetHeight,
      });
    }
  }

  anchors.sort(
    (left, right) =>
      left.sourceLine - right.sourceLine ||
      left.previewTop - right.previewTop,
  );

  const unique: ScrollAnchor[] = [];
  for (const anchor of anchors) {
    const previous = unique[unique.length - 1];
    if (previous?.sourceLine === anchor.sourceLine) {
      unique[unique.length - 1] = anchor;
    } else {
      unique.push(anchor);
    }
  }
  return unique;
}

function interpolate(
  anchors: readonly ScrollAnchor[],
  position: number,
  input: "sourceLine" | "previewTop",
  output: "sourceLine" | "previewTop",
): number {
  if (anchors.length === 0) {
    return 1;
  }
  const first = anchors[0];
  const last = anchors[anchors.length - 1];
  if (!first || !last) {
    return 1;
  }
  if (position <= first[input]) {
    return first[output];
  }
  if (position >= last[input]) {
    return last[output];
  }

  for (let index = 1; index < anchors.length; index += 1) {
    const right = anchors[index];
    const left = anchors[index - 1];
    if (!right || !left || position > right[input]) {
      continue;
    }
    const distance = right[input] - left[input];
    if (distance <= 0) {
      return right[output];
    }
    const progress = (position - left[input]) / distance;
    return left[output] + progress * (right[output] - left[output]);
  }
  return last[output];
}

export function previewTopAtSourcePosition(
  anchors: readonly ScrollAnchor[],
  sourcePosition: number,
): number {
  return interpolate(anchors, sourcePosition, "sourceLine", "previewTop");
}

export function sourcePositionAtPreviewTop(
  anchors: readonly ScrollAnchor[],
  previewTop: number,
): number {
  return interpolate(anchors, previewTop, "previewTop", "sourceLine");
}

export class ScrollSync {
  private readonly editor: EditorScrollPort;
  private readonly preview: HTMLElement;
  private readonly state: ScrollSyncState;
  private observer: ResizeObserver | null = null;
  private listenersAttached = false;

  private readonly onEditorScroll = (): void => {
    const target = previewTopAtSourcePosition(
      this.anchors,
      this.editor.getSourcePosition(),
    );
    if (Math.abs(target - this.preview.scrollTop) > 1) {
      this.preview.scrollTop = target;
    }
  };

  private readonly onPreviewScroll = (): void => {
    const sourcePosition = sourcePositionAtPreviewTop(
      this.anchors,
      this.preview.scrollTop,
    );
    if (Math.abs(sourcePosition - this.editor.getSourcePosition()) > 0.01) {
      this.editor.scrollToSourcePosition(sourcePosition);
    }
  };

  private readonly onResize = (): void => {
    const sourcePosition = sourcePositionAtPreviewTop(
      this.anchors,
      this.preview.scrollTop,
    );
    this.rebuildAnchors();
    const target = previewTopAtSourcePosition(this.anchors, sourcePosition);
    if (Math.abs(target - this.preview.scrollTop) > 1) {
      this.preview.scrollTop = target;
    }
  };

  constructor(
    editor: EditorScrollPort,
    preview: HTMLElement,
    state?: ScrollSyncState,
  ) {
    this.editor = editor;
    this.preview = preview;
    this.state = state ?? { anchorTable: [], resizeObserver: null };
    this.refresh();
  }

  get anchors(): readonly ScrollAnchor[] {
    return this.state.anchorTable;
  }

  getPreviewSourcePosition(): number {
    return sourcePositionAtPreviewTop(
      this.anchors,
      this.preview.scrollTop,
    );
  }

  refresh(): void {
    const sourcePosition =
      this.anchors.length > 0
        ? this.getPreviewSourcePosition()
        : null;
    this.detachListeners();
    this.observer?.disconnect();
    this.observer = null;
    this.state.resizeObserver = null;

    this.rebuildAnchors();
    if (sourcePosition !== null) {
      const target = previewTopAtSourcePosition(this.anchors, sourcePosition);
      if (Math.abs(target - this.preview.scrollTop) > 1) {
        this.preview.scrollTop = target;
      }
    }
    this.editor.scrollElement.addEventListener("scroll", this.onEditorScroll, {
      passive: true,
    });
    this.preview.addEventListener("scroll", this.onPreviewScroll, {
      passive: true,
    });
    this.listenersAttached = true;

    if (typeof ResizeObserver !== "undefined") {
      this.observer = new ResizeObserver(this.onResize);
      this.state.resizeObserver = this.observer;
      this.observer.observe(this.preview);
      for (const block of this.preview.querySelectorAll<HTMLElement>(
        "[data-source-line]",
      )) {
        this.observer.observe(block);
      }
    }
  }

  dispose(): void {
    this.detachListeners();
    this.observer?.disconnect();
    this.observer = null;
    this.state.anchorTable = [];
    this.state.resizeObserver = null;
  }

  private rebuildAnchors(): void {
    this.state.anchorTable = buildAnchorTable(this.preview);
  }

  private detachListeners(): void {
    if (!this.listenersAttached) {
      return;
    }
    this.editor.scrollElement.removeEventListener(
      "scroll",
      this.onEditorScroll,
    );
    this.preview.removeEventListener("scroll", this.onPreviewScroll);
    this.listenersAttached = false;
  }
}
