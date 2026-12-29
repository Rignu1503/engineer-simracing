import { AlertTriangle, RotateCcw } from "lucide-react";
import { Component, type ErrorInfo, type ReactNode } from "react";

interface ErrorBoundaryProps {
  children: ReactNode;
}

interface ErrorBoundaryState {
  errorMessage: string | null;
}

export class ErrorBoundary extends Component<ErrorBoundaryProps, ErrorBoundaryState> {
  state: ErrorBoundaryState = { errorMessage: null };

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return { errorMessage: error.message || "Error inesperado al renderizar la interfaz." };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error("FDA UI ErrorBoundary:", error, info.componentStack);
  }

  render() {
    if (this.state.errorMessage) {
      return (
        <main className="flex min-h-screen items-center justify-center bg-[var(--bg-canvas)] p-6 text-[var(--text-primary)]">
          <div className="fda-panel w-full max-w-lg p-6" role="alert">
            <div className="flex items-center gap-2.5">
              <AlertTriangle
                className="h-5 w-5 shrink-0 text-[var(--accent-primary)]"
                strokeWidth={1.75}
              />
              <h1 className="text-base font-semibold text-[var(--text-primary)]">
                Error al iniciar FDA Race Engineer
              </h1>
            </div>
            <p className="mt-3 rounded-[var(--radius-control)] border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3 py-2.5 font-mono text-xs leading-relaxed text-[var(--text-secondary)]">
              {this.state.errorMessage}
            </p>
            <div className="mt-4 flex items-center justify-between gap-3">
              <span className="text-xs text-[var(--text-muted)]">
                La telemetría local se reanudará automáticamente al recargar.
              </span>
              <button
                type="button"
                onClick={() => window.location.reload()}
                className="btn-base btn-primary shrink-0 px-4 py-2"
              >
                <RotateCcw className="h-3.5 w-3.5" strokeWidth={1.75} />
                Reintentar
              </button>
            </div>
          </div>
        </main>
      );
    }

    return this.props.children;
  }
}
