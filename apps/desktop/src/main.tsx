import { isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { StrictMode, useCallback, useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { call, setRefusedHandler, signOut, type Status } from "./api";
import { Logo, usePoll, type Notify } from "./ui";
import { Login, RecoveryCode, Setup } from "./lock";
import Overview from "./pages/Overview";
import Incidents from "./pages/Incidents";
import Devices from "./pages/Devices";
import { Protection, Settings } from "./pages/Config";
import About from "./pages/About";
import Manual from "./pages/Manual";
import { CloseDialog, UninstallDialog } from "./dialogs";
import Messages from "./pages/Messages";
import Sidebar from "./sidebar";
import Simulate from "./pages/Simulate";
import Checkup from "./pages/Checkup";
import { ProtectionState } from "./protection";
import "./style.css";

function App() {
  const [page, setPage] = useState(() => location.hash.slice(1) || "overview");
  const [uninstalling, setUninstalling] = useState(false);
  const [toast, setToast] = useState<{ text: string; kind: "ok" | "warn" | "error" } | null>(null);
  const [unlocked, setUnlocked] = useState(false);
  const [code, setCode] = useState<string | null>(null);
  const { data: status, error, refresh } = usePoll<Status>("status", 500);
  const notify = useCallback<Notify>((text, kind = "ok") => setToast({ text, kind }), []);

  /** The setting to bring into view once its page has drawn it. */
  const [target, setTarget] = useState("");
  const jump = useCallback((to: string, setting: string) => { setPage(to); setTarget(setting); }, []);
  useEffect(() => {
    if (!target) return;
    let tries = 0;
    const t = setInterval(() => {
      const el = [...document.querySelectorAll<HTMLElement>("[data-setting]")].find((e) => e.dataset.setting === target);
      if (!el && ++tries < 50) return;
      clearInterval(t);
      setTarget("");
      if (!el) return;
      const show = () => el.scrollIntoView({ block: "center" });
      show();
      // Again once the rest of the page has filled in above it.
      setTimeout(show, 500);
      el.querySelector<HTMLElement>("select, input:not(:disabled)")?.focus({ preventScroll: true });
      el.classList.add("flash");
      setTimeout(() => el.classList.remove("flash"), 3000);
    }, 100);
    return () => clearInterval(t);
  }, [target]);

  const lock = useCallback(() => {
    // A running test ends first, while the PIN is still known.
    call("drill_stop").catch(() => {});
    signOut();
    setUnlocked(false);
    setUninstalling(false);
    setPage("overview");
  }, []);
  useEffect(() => setRefusedHandler(lock), [lock]);

  // The keyboard shortcuts bring the app up, or put it away, locked.
  useEffect(() => {
    if (!isTauri()) return;
    const stop = listen("lock", lock);
    return () => { stop.then((f) => f()); };
  }, [lock]);

  // Turning protection on locks the app, so nobody else can use it.
  // A test arms protection too, and must not lock its own screen away.
  const watching = status ? status.state.name !== "disarmed" && !status.testing : null;
  const before = useRef<boolean | null>(null);
  useEffect(() => {
    if (watching === null) return;
    if (watching && before.current === false) lock();
    before.current = watching;
  }, [watching, lock]);

  useEffect(() => { location.hash = page; window.scrollTo(0, 0); }, [page]);
  useEffect(() => {
    if (!toast) return;
    const t = setTimeout(() => setToast(null), toast.kind === "ok" ? 4000 : 8000);
    return () => clearTimeout(t);
  }, [toast]);

  const enter = () => { setUnlocked(true); setPage("overview"); refresh(); };

  let screen;
  if (!status) {
    screen = (
      <main className="lockscreen">
        <Logo />
        <h1>{error ? "Not protected" : "NosySnooper"}</h1>
        <p className="lead" role="status">{error ? "The NosySnooper service is not answering, so this computer is not protected." : "Connecting…"}</p>
        {error && <p className="note">Start it with <code>nosysnooper service start</code></p>}
      </main>
    );
  } else if (code) {
    screen = <RecoveryCode code={code} done={() => { setCode(null); enter(); }} />;
  } else if (!status.pin_set) {
    screen = <Setup notify={notify} created={setCode} />;
  } else if (!unlocked) {
    screen = <Login status={status} notify={notify} unlocked={enter} reset={setCode} />;
  } else {
    screen = (
      <div className="shell">
        <Sidebar page={page} go={setPage} version={status.version} lock={() => { lock(); notify("Locked."); }} />
        <main className="w">
          {page !== "overview" && <ProtectionState status={status} />}
          {page === "messages" ? <Messages notify={notify} />
            : page === "incidents" ? <Incidents key="computer" notify={notify} />
            : page === "phone-incidents" ? <Incidents key="phones" phones notify={notify} />
            : page === "devices" ? <Devices notify={notify} />
            : page === "protection" ? <Protection notify={notify} status={status} refresh={refresh} />
            : page === "settings" ? <Settings notify={notify} onUninstall={() => setUninstalling(true)} />
            : page === "checkup" ? <Checkup notify={notify} />
            : page === "simulate" ? <Simulate notify={notify} />
            : page === "manual" ? <Manual go={setPage} />
            : page === "about" ? <About status={status} />
            : <Overview status={status} refresh={refresh} notify={notify} go={setPage} jump={jump} />}
        </main>
      </div>
    );
  }

  return (
    <>
      {screen}
      {toast && <div className={`toast ${toast.kind}`} role={toast.kind === "ok" ? "status" : "alert"} onClick={() => setToast(null)}>{toast.text}</div>}
      <CloseDialog onHide={lock} shortcut={status?.open_shortcut ?? ""} />
      {unlocked && <UninstallDialog open={uninstalling} close={() => setUninstalling(false)} />}
    </>
  );
}

createRoot(document.getElementById("root")!).render(<StrictMode><App /></StrictMode>);
