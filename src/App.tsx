import { NotchProvider } from "./app/model";
import Notch from "./notch/Notch";
import { LayoutChooser } from "./layout/LayoutChooser";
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

  return <MiroApp />;
}