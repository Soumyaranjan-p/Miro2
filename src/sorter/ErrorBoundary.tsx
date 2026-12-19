import { Component, type ReactNode } from "react";

/**
 * Last-resort surface for standalone windows (Sorter review): a render
 * crash shows this message instead of a blank page. Reason: a white
 * window gives the user nothing to act on; a sentence plus Reload does.
 */
export class ErrorBoundary extends Component<
  { children: ReactNode },
  { error: string | null }
> {
  state = { error: null as string | null };

  static getDerivedStateFromError(error: unknown): { error: string } {
    return { error: error instanceof Error ? error.message : String(error) };
  }

  componentDidCatch(error: unknown) {
    console.error("[miro] sorter review crashed", error);
  }

  render() {
    if (!this.state.error) return this.props.children;
    return (
      <div className="sr-root">
        <div className="sr-empty" role="alert">
          <p className="sr-empty-title">The review window hit a problem</p>
          <p className="sr-empty-hint">
            {this.state.error}
          </p>
          <button
            type="button"
            className="sr-btn sr-btn-primary"
            onClick={() => window.location.reload()}
          >
            Reload
          </button>
        </div>
      </div>
    );
  }
}
