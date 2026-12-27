import { createRoot } from "react-dom/client";
import { App, applyTheme, savedTheme } from "./app";
import { takeToken } from "./lib/api";
import "./styles.css";

takeToken();
// A fresh link opened in the same tab changes only the fragment.
addEventListener("hashchange", () => { if (location.hash.startsWith("#t=")) { takeToken(); location.reload(); } });
applyTheme(savedTheme());
createRoot(document.getElementById("root")!).render(<App />);
