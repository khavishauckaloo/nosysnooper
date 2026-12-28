import { useEffect, useRef, useState } from "react";
import { call } from "./api";
import { Check, attempt, type Notify } from "./ui";

const SECTIONS: [string, string, string][] = [
  ["detection", "Detection", "Profile, mouse threshold and grace period"],
  ["locking", "Screen locking", "Lock and arm options"],
  ["sensors", "Lid, charger and connection", "Alerts and the low battery warning"],
  ["ports", "Ports and cables", "Turns every port alert off"],
  ["evidence", "Evidence and notification", "Camera, pictures, video, phone alerts and storage limit"],
  ["alarms", "Alarms", "Turns the alarms off, default sound, 100% volume. Your own sounds are kept."],
  ["computer", "This computer", "Start on login and how long incidents are kept"],
  ["shortcuts", "Keyboard shortcuts", "The two default shortcuts"],
  ["network", "Network", "Port, local access and relay. Relay details are cleared."],
];

/** A list of what can go back to how a new install has it. */
export default function ResetDefaults({ notify, done }: { notify: Notify; done: () => void }) {
  const [open, setOpen] = useState(false);
  const [picked, setPicked] = useState<string[]>([]);
  const panel = useRef<HTMLDivElement>(null);
  useEffect(() => { if (open) panel.current?.scrollIntoView({ block: "nearest" }); }, [open]);
  const close = () => { setOpen(false); setPicked([]); };
  const confirm = () => attempt(notify, async () => {
    if (!picked.length) throw new Error("Choose at least one section to reset.");
    const r = await call<{ warnings: string[] }>("reset_defaults", { sections: picked });
    const names = SECTIONS.filter(([id]) => picked.includes(id)).map(([, name]) => name).join(", ");
    close();
    done();
    if (r.warnings.length) notify(`Reset to defaults: ${names}. ${r.warnings.join(" ")}`, "warn");
    else notify(`Reset to defaults: ${names}.`);
  });
  return (
    <div className="card">
      <p>Puts settings back to how a new install has them. Your PIN, paired phones, incidents and saved files are kept.</p>
      <button className="btn" aria-expanded={open} onClick={() => (open ? close() : setOpen(true))}>Reset to defaults {open ? "▴" : "▾"}</button>
      {open && (
        <div className="dropdown" ref={panel} role="group" aria-label="Sections to reset">
          <label className="pickrow"><Check label="Select all sections" checked={picked.length === SECTIONS.length} onChange={(on) => setPicked(on ? SECTIONS.map(([id]) => id) : [])} /><span><b>Select all</b></span></label>
          {SECTIONS.map(([id, name, about], n) => (
            <label key={id} className="pickrow">
              <Check label={name} checked={picked.includes(id)} onChange={(on) => setPicked((p) => (on ? [...p, id] : p.filter((x) => x !== id)))} />
              <span><b>{n + 1}. {name}</b><small>{about}</small></span>
            </label>
          ))}
          <div className="cta">
            <button className="btn danger" onClick={confirm}>Confirm{picked.length ? ` (${picked.length})` : ""}</button>
            <button className="btn" onClick={() => { close(); notify("Nothing was reset."); }}>Cancel</button>
          </div>
        </div>
      )}
    </div>
  );
}
