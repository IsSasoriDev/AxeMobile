import { createRoot } from "react-dom/client";
import App from "./App";
import "./styles/app.css";
import "./styles/dtv.css";
import "./styles/intro.css";

createRoot(document.getElementById("root")!).render(<App />);

// installable app: the service worker needs HTTPS (or localhost)
if ("serviceWorker" in navigator && window.isSecureContext) {
  window.addEventListener("load", () => navigator.serviceWorker.register("./sw.js").catch(() => {}));
}
