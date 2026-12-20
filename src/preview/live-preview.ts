import {
  updateDocumentContent,
  type DocumentState,
} from "../tabs/document-state.ts";

export interface RenderRequest {
  tab_id: string;
  request_id: number;
  doc_version: number;
  content: string;
}

export interface RenderResponse {
  request_id: number;
  doc_version: number;
  html: string;
}

export type RenderMarkdown = (
  request: RenderRequest,
  signal: AbortSignal,
) => Promise<RenderResponse>;

export class LivePreview {
  private timeout: ReturnType<typeof setTimeout> | null = null;
  private disposed = false;
  private readonly state: DocumentState;
  private readonly render: RenderMarkdown;
  private readonly applyHtml: (
    response: RenderResponse,
    isCurrent: () => boolean,
  ) => Promise<void>;
  private readonly options: {
    debounceMs?: number;
    onError?: (error: unknown) => void;
  };

  constructor(
    state: DocumentState,
    render: RenderMarkdown,
    applyHtml: (
      response: RenderResponse,
      isCurrent: () => boolean,
    ) => Promise<void>,
    options: {
      debounceMs?: number;
      onError?: (error: unknown) => void;
    } = {},
  ) {
    this.state = state;
    this.render = render;
    this.applyHtml = applyHtml;
    this.options = options;
  }

  update(content: string): void {
    if (this.disposed) {
      return;
    }

    if (this.timeout !== null) {
      clearTimeout(this.timeout);
      this.timeout = null;
    }
    this.state.renderController?.abort();
    this.state.renderController = null;

    updateDocumentContent(this.state, content);

    this.timeout = setTimeout(
      () => {
        this.timeout = null;
        void this.renderCurrentDocument();
      },
      this.options.debounceMs ?? 250,
    );
  }

  dispose(): void {
    this.disposed = true;
    if (this.timeout !== null) {
      clearTimeout(this.timeout);
      this.timeout = null;
    }
    this.state.renderController?.abort();
    this.state.renderController = null;
  }

  private async renderCurrentDocument(): Promise<void> {
    if (this.disposed) {
      return;
    }

    const requestId = ++this.state.nextRequestId;
    const docVersion = this.state.docVersion;
    const controller = new AbortController();
    this.state.renderController = controller;

    try {
      const response = await this.render(
        {
          tab_id: this.state.tabId,
          request_id: requestId,
          doc_version: docVersion,
          content: this.state.content,
        },
        controller.signal,
      );
      if (!this.isCurrent(response, controller)) {
        return;
      }

      await this.applyHtml(response, () => this.isCurrent(response, controller));
      if (this.isCurrent(response, controller)) {
        this.state.lastAppliedRequestId = response.request_id;
        this.state.cachedHtml = response.html;
      }
    } catch (error) {
      if (!controller.signal.aborted && !this.disposed) {
        (this.options.onError ?? console.error)(error);
      }
    } finally {
      if (this.state.renderController === controller) {
        this.state.renderController = null;
      }
    }
  }

  private isCurrent(
    response: RenderResponse,
    controller: AbortController,
  ): boolean {
    return (
      !this.disposed &&
      !controller.signal.aborted &&
      response.request_id > this.state.lastAppliedRequestId &&
      response.doc_version === this.state.docVersion
    );
  }
}

export function invokeWithAbort<T>(
  invokeCommand: () => Promise<T>,
  signal: AbortSignal,
): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    if (signal.aborted) {
      reject(new DOMException("The operation was aborted", "AbortError"));
      return;
    }

    const abort = () =>
      reject(new DOMException("The operation was aborted", "AbortError"));
    signal.addEventListener("abort", abort, { once: true });

    invokeCommand().then(resolve, reject).finally(() => {
      signal.removeEventListener("abort", abort);
    });
  });
}
