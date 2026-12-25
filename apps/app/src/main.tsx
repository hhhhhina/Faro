import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./index.css";

function App() {
  return (
    <main className="flex h-screen w-screen items-center justify-center bg-white/75 text-slate-900 backdrop-blur-xl">
      <div className="rounded-2xl border border-white/50 bg-white/80 px-8 py-6 shadow-sm">
        <h1 className="text-xl font-semibold tracking-tight">DidaLike</h1>
        <p className="mt-1 text-sm text-slate-600">
          M1 Windows shell ready.
        </p>
      </div>
    </main>
  );
}

const rootEl = document.getElementById("root");
if (rootEl) {
  createRoot(rootEl).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
}
