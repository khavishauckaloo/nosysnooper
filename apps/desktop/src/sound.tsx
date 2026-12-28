import { useEffect, useId, useState } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { call, type Config, type Status } from "./api";
import { Field, attempt, usePoll, type Notify } from "./ui";

const BUILT_IN = [["siren", "Siren"], ["beep", "Beep"], ["chime", "Chime"]] as const;

/** A list that can be searched by typing, then picked by click or Enter. */
function Search({ options, value, onPick }: { options: { id: string; label: string }[]; value: string; onPick: (id: string) => void }) {
  const list = useId();
  const [query, setQuery] = useState<string | null>(null);
  const [at, setAt] = useState(0);
  const open = query !== null;
  const found = options.filter((o) => o.label.toLowerCase().includes((query ?? "").toLowerCase()));
  const chosen = options.find((o) => o.id === value)?.label ?? "";
  const pick = (id: string) => { onPick(id); setQuery(null); };
  return (
    <span className="combo">
      <input type="text" role="combobox" aria-label="Alarm sound" aria-expanded={open} aria-controls={list} autoComplete="off"
        value={query ?? chosen} placeholder={chosen}
        onFocus={() => { setQuery(""); setAt(0); }} onClick={() => !open && setQuery("")} onBlur={() => setQuery(null)}
        onChange={(e) => { setQuery(e.target.value); setAt(0); }}
        onKeyDown={(e) => {
          if (e.key === "ArrowDown") { e.preventDefault(); setQuery(query ?? ""); setAt(Math.min(found.length - 1, at + 1)); }
          else if (e.key === "ArrowUp") { e.preventDefault(); setAt(Math.max(0, at - 1)); }
          else if (e.key === "Enter") { e.preventDefault(); if (open && found[at]) pick(found[at].id); }
          else if (e.key === "Escape") setQuery(null);
        }} />
      {open && (
        <ul id={list} role="listbox">
          {found.map((o, n) => (
            <li key={o.id} role="option" aria-selected={o.id === value} className={n === at ? "at" : ""}
              onMouseDown={(e) => e.preventDefault()} onMouseEnter={() => setAt(n)} onClick={() => pick(o.id)}>{o.label}</li>
          ))}
          {!found.length && <li className="mut">No sound matches.</li>}
        </ul>
      )}
    </span>
  );
}

export function SoundSettings({ config, status, set, refresh, notify }: {
  config: Config; status: Status; notify: Notify; refresh: () => void; set: (patch: Partial<Config>) => void;
}) {
  // Read often, so files removed or added in the folder show up here.
  const files = usePoll<{ files: string[] }>("sounds", 1500).data?.files;
  const mine = config.custom_sound;
  const missing = !!mine && !!files && !files.includes(mine);
  const value = mine && !missing ? `custom:${mine}` : config.sound;
  const options = [...BUILT_IN.map(([id, label]) => ({ id: id as string, label })), ...(files ?? []).map((f) => ({ id: `custom:${f}`, label: f }))];

  useEffect(() => { if (status.sound_problem) notify(status.sound_problem, "error"); }, [status.sound_problem, notify]);

  const choose = (id: string) => set(id.startsWith("custom:") ? { custom_sound: id.slice(7) } : { custom_sound: "", sound: id as Config["sound"] });
  const add = () => attempt(notify, async () => {
    if (!isTauri()) throw new Error("Adding a sound works in the desktop app only.");
    const path = await invoke<string | null>("pick_sound");
    if (!path) return;
    const { name } = await call<{ name: string }>("add_sound", { path });
    set({ custom_sound: name });
    notify(`${name} was added.`);
  });
  const play = () => attempt(notify, async () => {
    const stop = status.test_alarm;
    await call(stop ? "stop_alarm" : "test_alarm", stop ? {} : { sound: value });
    notify(stop ? "Sound stopped." : "Playing the sound. Press Stop sound to end it.");
    refresh();
  });
  const remove = () => attempt(notify, async () => {
    if (status.test_alarm) await call("stop_alarm");
    await call("remove_sound", { name: mine });
    set({ custom_sound: "" });
    notify(`${mine} was removed.`);
  });

  return (
    <>
      <Field label="Sound" hint="Type to search. Your own sounds are kept in NosySnooper/Custom Alarms.">
        <Search options={options} value={value} onPick={choose} />
      </Field>
      {missing && <p className="note warn" role="status">{mine} is no longer in Custom Alarms. A built-in sound is used.</p>}
      <div className="cta">
        <button className={status.test_alarm ? "btn danger" : "btn"} onClick={play}>{status.test_alarm ? "Stop sound" : "Play sound"}</button>
        {mine && !missing && <button className="btn" onClick={remove}>Remove this sound</button>}
        <button className="btn" onClick={add}>Add your own sound…</button>
        <button className="btn" onClick={() => attempt(notify, () => isTauri() ? invoke("open_sounds") : Promise.reject(new Error("Opening folders works in the desktop app only.")))}>Open sounds folder</button>
      </div>
      <p className="mut">MP3, WAV, OGG or FLAC, up to 20 MB.</p>
    </>
  );
}
