import { useEffect, useRef, useState } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Toggle } from "./ui";
import { readable } from "./keys";

/** Asked every time the window is closed, or Quit is chosen from the tray. */
export function CloseDialog({ onHide, shortcut }: { onHide: () => void; shortcut: string }) {
  const ref = useRef<HTMLDialogElement>(null);
  const [error, setError] = useState("");
  const [armed, setArmed] = useState(false);
  useEffect(() => {
    if (!isTauri()) return;
    const stop = listen<boolean>("close-requested", (e) => { setArmed(e.payload); setError(""); if (!ref.current?.open) ref.current?.showModal(); });
    return () => { stop.then((f) => f()); };
  }, []);
  // A window brought back later asks for the PIN again.
  const choose = (quit: boolean) => invoke("close_choice", { quit }).then(() => { ref.current?.close(); if (!quit) onHide(); }).catch((e) => setError(String(e)));
  return (
    <dialog ref={ref} aria-label="Close NosySnooper">
      {armed ? (
        <>
          <h3>NosySnooper will keep running</h3>
          <p>Protection is on, so the app does not quit. It carries on in the background with its tray icon hidden.</p>
          <p>Open it again with <b>{readable(shortcut)}</b>. To quit completely, disarm first and then close it.</p>
        </>
      ) : (
        <>
          <h3>Close NosySnooper?</h3>
          <p><b>Quit completely</b> stops the background service and removes the tray icon. Phones cannot reach this computer until you open NosySnooper again.</p>
          <p><b>Keep running</b> leaves the service on, with the tray icon.</p>
        </>
      )}
      {error && <p className="note warn">{error}</p>}
      <div className="cta">
        <button className="btn pri" onClick={() => choose(false)}>{armed ? "Acknowledge" : "Keep running"}</button>
        {!armed && <button className="btn danger" onClick={() => choose(true)}>Quit completely</button>}
        <button className="btn" onClick={() => ref.current?.close()}>Cancel</button>
      </div>
    </dialog>
  );
}

export function UninstallDialog({ open, close }: { open: boolean; close: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  const [pin, setPin] = useState("");
  const [wipe, setWipe] = useState(false);
  const [stage, setStage] = useState<"ask" | "running" | "done">("ask");
  const [lines, setLines] = useState<string[]>([]);
  const [error, setError] = useState("");
  useEffect(() => {
    if (open) { setPin(""); setWipe(false); setStage("ask"); setLines([]); setError(""); ref.current?.showModal(); }
    else ref.current?.close();
  }, [open]);

  const start = async () => {
    if (!isTauri()) return setError("Uninstalling works in the desktop app only.");
    setStage("running");
    setLines([]);
    setError("");
    const stop = await listen<string>("uninstall-line", (e) => setLines((l) => [...l, e.payload]));
    try {
      await invoke("uninstall", { pin, deleteData: wipe });
      setStage("done");
    } catch (e) {
      setError(String(e));
      setStage("ask");
    }
    stop();
  };

  return (
    <dialog ref={ref} className="wide" onCancel={(e) => { if (stage === "ask") close(); else e.preventDefault(); }} aria-label="Uninstall NosySnooper">
      <h3>{stage === "done" ? "NosySnooper has been removed" : stage === "running" ? "Uninstalling…" : "Uninstall NosySnooper"}</h3>
      {lines.length > 0 && <pre className="log" aria-live="polite">{lines.join("\n")}</pre>}
      {error && <p className="note warn">{error}</p>}
      {stage === "ask" && (
        <form onSubmit={(e) => { e.preventDefault(); start(); }}>
          <Toggle label="Also delete incidents and settings" hint="Saved photos and videos are kept. Cannot be undone." checked={wipe} onChange={setWipe} />
          <input type="password" value={pin} placeholder="Your PIN" aria-label="PIN" onChange={(e) => setPin(e.target.value)} />
          <div className="cta">
            <button className="btn danger" type="submit" disabled={!pin}>Uninstall</button>
            <button className="btn" type="button" onClick={close}>Cancel</button>
          </div>
        </form>
      )}
      {stage === "done" && <div className="cta"><button className="btn pri" onClick={() => invoke("exit")}>Close</button></div>}
    </dialog>
  );
}

/** A yes or no question. The webview's own confirm() cannot be relied on to wait for the answer. */
export function Confirm({ ask, close }: { ask: { question: string; yes: string; run: () => void } | null; close: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => { if (ask) ref.current?.showModal(); else ref.current?.close(); }, [ask]);
  return (
    <dialog ref={ref} onCancel={close} aria-label="Please confirm">
      <p>{ask?.question}</p>
      <div className="cta">
        <button className="btn danger" onClick={() => { ask?.run(); close(); }}>{ask?.yes}</button>
        <button className="btn" onClick={close}>Cancel</button>
      </div>
    </dialog>
  );
}
