import { useEffect, useRef, useState } from "react";
import { call, type Incident } from "./api";
import { alarmLasted, baseName, evidenceSummary, triggerLabel } from "./labels";
import { Icon, openSaved, when, type Notify } from "./ui";

/** The pictures of one incident in the order they were taken: arrows, swipe or arrow keys. */
export function Slideshow({ incident }: { incident: Incident }) {
  const [at, setAt] = useState(0);
  const [shot, setShot] = useState<{ index: number; data: string | null } | null>(null);
  const start = useRef<number | null>(null);
  const count = incident.files.length;
  const index = Math.min(at, count - 1);
  useEffect(() => {
    let live = true;
    call<string | null>("media", { id: incident.id, index }).then((data) => live && setShot({ index, data })).catch(() => live && setShot({ index, data: null }));
    return () => { live = false; };
  }, [incident.id, index]);
  const step = (by: number) => setAt(Math.max(0, Math.min(count - 1, index + by)));
  const name = baseName(incident.files[index] ?? "");
  return (
    <figure className="slides" tabIndex={0} aria-label="Pictures from this incident"
      onKeyDown={(e) => { if (e.key === "ArrowLeft") step(-1); if (e.key === "ArrowRight") step(1); }}>
      <div className="stage"
        onPointerDown={(e) => { start.current = e.clientX; e.currentTarget.setPointerCapture(e.pointerId); }}
        onPointerUp={(e) => {
          const moved = start.current === null ? 0 : e.clientX - start.current;
          start.current = null;
          if (Math.abs(moved) > 40) step(moved < 0 ? 1 : -1);
        }}>
        {shot?.data ? <img src={`data:image/jpeg;base64,${shot.data}`} alt={`Picture ${index + 1} of ${count}`} draggable={false} />
          : <p className="mut">{shot ? "This picture is no longer in the folder." : "Loading…"}</p>}
      </div>
      {count > 1 && <>
        <button className="arrow prev" aria-label="Previous picture" disabled={index === 0} onClick={() => step(-1)}>‹</button>
        <button className="arrow next" aria-label="Next picture" disabled={index === count - 1} onClick={() => step(1)}>›</button>
      </>}
      <figcaption>{index + 1} of {count}: {name}</figcaption>
    </figure>
  );
}

/** Every file of an incident, in the order saved. */
export function FileNames({ files }: { files: string[] }) {
  if (!files.length) return null;
  return <ol className="names">{files.map((f) => <li key={f}><code>{baseName(f)}</code></li>)}</ol>;
}

/** What one session collected. It stays until the owner dismisses it. */
export function ReportCard({ incident: i, notify, dismiss, lead }: { incident: Incident; notify: Notify; dismiss: () => void; lead?: React.ReactNode }) {
  const lasted = alarmLasted(i);
  return (
    <div className={i.problems.length ? "report problem" : "report"} role={i.problems.length ? "alert" : "status"}>
      {lead}
      <div>
        <p><b>{evidenceSummary(i)}.</b></p>
        <p>{triggerLabel(i)} first detected {when(i.at_ms)}{i.disarmed_at_ms ? `, disarmed ${when(i.disarmed_at_ms)}` : ""}.{lasted && ` The alarm lasted ${lasted}.`}</p>
        {i.folder && i.files.length > 0 && <p className="mut">Saved in <code>{i.folder}</code></p>}
        {i.problems.map((p) => <p key={p} className="bad">{p}</p>)}
        <div className="cta">
          {i.files.length > 0 && <button className="link" onClick={() => openSaved(notify, i.id)}>Open folder</button>}
          <button className="btn" onClick={dismiss}>Dismiss</button>
        </div>
      </div>
    </div>
  );
}

/** Asks what should happen to the saved files before anything is deleted. */
export function DeleteDialog({ count, close, confirm }: { count: number; close: () => void; confirm: (keepFiles: boolean, keepOnPhones: boolean) => void }) {
  const [phones, setPhones] = useState(true);
  useEffect(() => { if (count) setPhones(true); }, [count]);
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => { if (count) ref.current?.showModal(); else ref.current?.close(); }, [count]);
  return (
    <dialog ref={ref} onCancel={close} aria-label="Delete incidents">
      <h3><Icon name="info" />Delete {count === 1 ? "this incident" : `${count} incidents`}?</h3>
      <p>Choose whether the saved pictures and videos go too. This cannot be undone.</p>
      <label className="check"><input type="checkbox" checked={phones} onChange={(e) => setPhones(e.target.checked)} /> Also remove from paired phones</label>
      <div className="cta">
        <button className="btn danger" onClick={() => confirm(false, !phones)}>Delete with files</button>
        <button className="btn" onClick={() => confirm(true, !phones)}>Delete, keep files</button>
        <button className="btn" onClick={close}>Cancel</button>
      </div>
    </dialog>
  );
}
