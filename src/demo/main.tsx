import React from "react";
import ReactDOM from "react-dom/client";

import { AgentRequestsDemo } from "./AgentRequestsDemo";
import "../styles/tokens.css";
import "../agent-requests/agent-requests.css";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <AgentRequestsDemo />
  </React.StrictMode>,
);
