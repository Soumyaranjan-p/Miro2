import { NotchProvider } from "./app/model";
import Notch from "./notch/Notch";
import { LayoutChooser } from "./layout/LayoutChooser";
import { SorterReview } from "./sorter/SorterReview";
import { ErrorBoundary } from "./sorter/ErrorBoundary";
import { useUpdater } from "./hooks/useUpdater";

function MiroApp() {
  useUpdater();

  return (
    <NotchProvider>
      <Notch />
    </NotchProvider>
  );
}

export default function App() {
  const params = new URLSearchParams(window.location.search);

  if (params.get("view") === "layout") {
    return <LayoutChooser />;
  }

  if (params.get("view") === "sorter-review") {
    return (
      <ErrorBoundary>
        <SorterReview />
      </ErrorBoundary>
    );
  }

  return <MiroApp />;
}