import { NotchProvider } from "./app/model";
import { DesktopRequests } from "./agent-requests/DesktopRequests";
import Notch from "./notch/Notch";

export default function App() {
  return (
    <NotchProvider>
      <DesktopRequests>
        <Notch />
      </DesktopRequests>
    </NotchProvider>
  );
}
