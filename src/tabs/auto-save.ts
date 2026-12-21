export const AUTO_SAVE_DELAY_MS = 5_000;

export type AutoSaveCallback = () => void | Promise<void>;

export class AutoSaveTimer {
  private timeout: ReturnType<typeof setTimeout> | null = null;
  private callback: AutoSaveCallback | null = null;

  constructor(private readonly delayMs = AUTO_SAVE_DELAY_MS) {}

  schedule(callback: AutoSaveCallback): void {
    this.cancel();
    this.callback = callback;
    this.timeout = setTimeout(() => {
      this.timeout = null;
      const pendingCallback = this.callback;
      this.callback = null;
      if (pendingCallback) {
        void pendingCallback();
      }
    }, this.delayMs);
  }

  cancel(): void {
    if (this.timeout !== null) {
      clearTimeout(this.timeout);
      this.timeout = null;
    }
    this.callback = null;
  }

  get pending(): boolean {
    return this.timeout !== null;
  }
}
