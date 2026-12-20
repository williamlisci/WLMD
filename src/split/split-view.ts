export type ViewMode = "split" | "editor" | "preview";

export class SplitView {
  private mode: ViewMode = "split";

  constructor(
    private readonly root: HTMLElement,
    private readonly editor: HTMLElement,
    private readonly preview: HTMLElement,
    private readonly onModeChange: (mode: ViewMode) => void,
  ) {
    this.applyMode();
  }

  setMode(mode: ViewMode): void {
    if (this.mode === mode) {
      return;
    }
    this.mode = mode;
    this.applyMode();
    this.onModeChange(mode);
  }

  cycleMode(): ViewMode {
    const modes: ViewMode[] = ["split", "editor", "preview"];
    this.setMode(modes[(modes.indexOf(this.mode) + 1) % modes.length]);
    return this.mode;
  }

  private applyMode(): void {
    this.root.dataset.viewMode = this.mode;
    this.editor.hidden = this.mode === "preview";
    this.preview.hidden = this.mode === "editor";
  }
}
