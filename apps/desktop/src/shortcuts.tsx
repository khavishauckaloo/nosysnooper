import { isWindows, superKey } from "./os";
import { useState } from "react";
import { call, type Config } from "./api";
import { attempt, usePoll, type Notify } from "./ui";
import { fromKeys, readable } from "./keys";

const DEFAULTS = { open_shortcut: "<Control><Alt>v", arm_shortcut: "<Control><Alt>a" };
const ROWS = [
  ["open_shortcut", "open_taken", "Open NosySnooper", "Opens at the PIN screen, armed or not."],
  ["arm_shortcut", "arm_taken", "Arm protection", "Arms and closes the app. It never disarms."],
] as const;

type Keys = typeof DEFAULTS;

export default function Shortcuts({ config, saved, notify }: { config: Config; saved: () => void; notify: Notify }) {
  const [draft, setDraft] = useState<Partial<Keys>>({});
  const { data: desktop } = usePoll<{ available: boolean; open_taken: string | null; arm_taken: string | null }>("shortcuts", 5000);
  const value = (k: keyof Keys) => draft[k] ?? config[k];
  const changed = ROWS.some(([k]) => value(k) !== config[k]);

  const save = (keys: Keys, done: string) => attempt(notify, async () => {
    const now = await call<Config>("get_config");
    await call("set_config", { config: { ...now, ...keys } });
    setDraft({});
    saved();
    notify(done);
  });

  return (
    <div className="card">
      {desktop?.available === false && <p className="note warn">{isWindows ? "Windows did not accept shortcuts from NosySnooper." : "This desktop does not accept shortcuts from NosySnooper. They work on GNOME."}</p>}
      {ROWS.map(([k, taken, label, about]) => (
        <label className="row" key={k} data-setting={label}>
          <span><b>{label}</b><small>{about}{desktop?.[taken] && value(k) === config[k] ? ` Not working: already used by ${desktop[taken]}.` : ""}</small></span>
          <input type="text" readOnly value={readable(value(k))} aria-label={`${label} shortcut`} placeholder="Press the keys"
            onKeyDown={(e) => {
              if (e.key === "Tab") return;
              e.preventDefault();
              const keys = fromKeys(e.nativeEvent);
              if (keys) setDraft((d) => ({ ...d, [k]: keys }));
            }} />
        </label>
      ))}
      <p className="mut">Click a box and press the keys: Ctrl, Alt or {superKey} with a letter, a number or F1 to F12.</p>
      <div className="cta">
        <button className="btn pri" disabled={!changed} onClick={() => save({ open_shortcut: value("open_shortcut"), arm_shortcut: value("arm_shortcut") }, "Shortcuts saved.")}>Save</button>
        <button className="btn" disabled={!changed} onClick={() => setDraft({})}>Cancel</button>
        <button className="btn" onClick={() => save(DEFAULTS, "Shortcuts reset.")}>Reset</button>
      </div>
    </div>
  );
}
