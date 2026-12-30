import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { ApiError, call } from "./api";
import logo from "../src-tauri/icons/nosysnooper.svg";

// Same stroke icons as khavishauckaloo.github.io.
const PATHS = {
  menu: "M4 6h16M4 12h16M4 18h16",
  close: "M6 6l12 12M18 6 6 18",
  message: "M4 4h16v12H8l-4 4zM8 9h8M8 12h5",
  check: "M9 11l3 3 9-9M21 12v7a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11",
  target: "M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM12 7a5 5 0 1 0 0 10 5 5 0 0 0 0-10zM12 12h.01",
  home: "M3 10.5 12 3l9 7.5M5 9.500V21h14V9.500",
  clock: "M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM12 6v6l4 2",
  phone: "M7 2h10a2 2 0 0 1 2 2v16a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2zM11 18h2",
  link: "M9 15l6-6M11 6l1-1a5 5 0 0 1 7 7l-1 1M13 18l-1 1a5 5 0 0 1-7-7l1-1",
  shield: "M12 22s8-3.500 8-10V5l-8-3-8 3v7c0 6.500 8 10 8 10z",
  sliders: "M4 6h10M18 6h2M4 12h4M12 12h8M4 18h12M20 18h0M16 4v4M10 10v4M18 16v4",
  info: "M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM12 11v5M12 8h.01",
  camera: "M14.500 4h-5L7 7H4a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V9a2 2 0 0 0-2-2h-3zM12 10a3 3 0 1 0 0 6 3 3 0 0 0 0-6z",
  lock: "M5 11h14a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-7a2 2 0 0 1 2-2zM7 11V7a5 5 0 0 1 10 0v4",
  bell: "M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9M10 21h4",
  book: "M4 19.500A2.500 2.500 0 0 1 6.500 17H20V3H6.500A2.500 2.500 0 0 0 4 5.500zM4 19.500A2.500 2.500 0 0 0 6.500 22H20v-5",
  keyboard: "M4 6h16a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2zM6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10",
};
export type IconName = keyof typeof PATHS;
export const Logo = () => <img className="logo" src={logo} alt="" />;

export const Icon = ({ name }: { name: IconName }) => (
  <svg className="i" viewBox="0 0 24 24" aria-hidden="true"><path d={PATHS[name]} /></svg>
);

export function Toggle({ label, hint, checked, disabled, onChange }: { label: string; hint?: string; checked: boolean; disabled?: boolean; onChange: (v: boolean) => void }) {
  return (
    <label className="row" data-setting={label}>
      <span><b>{label}</b>{hint && <small>{hint}</small>}</span>
      <input type="checkbox" role="switch" checked={checked} disabled={disabled} onChange={(e) => onChange(e.target.checked)} />
    </label>
  );
}

export function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <label className="row" data-setting={label}>
      <span><b>{label}</b>{hint && <small>{hint}</small>}</span>
      {children}
    </label>
  );
}

/** Waits for a pause in typing before saving. Also saves on Enter, on leaving the box and on leaving the page. */
function useCommit(commit: () => void, typed: string) {
  const latest = useRef(commit);
  latest.current = commit;
  useEffect(() => {
    const t = setTimeout(() => latest.current(), 900);
    return () => clearTimeout(t);
  }, [typed]);
  useEffect(() => () => latest.current(), []);
  return () => latest.current();
}

/**
 * A whole number, 0 or more, within limits. Nothing but digits can be typed,
 * a value that is not possible is never saved, and the message says why.
 */
export function Num({ value, min, max, onChange }: { value: number; min: number; max: number; onChange: (v: number) => void }) {
  const [text, setText] = useState(String(value));
  const [refused, setRefused] = useState(false);
  const sent = useRef(value);
  useEffect(() => { setText(String(value)); sent.current = value; }, [value]);
  const n = Number(text);
  const bad = !text || n < min || n > max;
  const now = useCommit(() => { if (!bad && n !== sent.current) { sent.current = n; onChange(n); } }, text);
  return (
    <span className="whole">
      <input type="text" inputMode="numeric" value={text} aria-invalid={bad || refused} maxLength={8}
        onChange={(e) => {
          const next = e.target.value;
          const digits = /^[0-9]*$/.test(next);
          setRefused(!digits);
          if (digits) setText(next);
        }}
        onBlur={() => { setRefused(false); now(); }} onKeyDown={(e) => e.key === "Enter" && now()} />
      {refused && <small className="bad" role="alert">Only whole numbers, 0 or more. No minus signs, decimals or letters.</small>}
      {bad && <small className="bad" role="alert">{text ? `${text} is not possible.` : "This is empty."} Enter a whole number from {min} to {max}. The saved value, {value}, is still in use.</small>}
    </span>
  );
}

/** A line of text saved the same way. `problem` explains why a value cannot be saved. */
export function Text({ value, onChange, problem, ...rest }: {
  value: string; onChange: (v: string) => void; problem?: (v: string) => string;
  type?: string; placeholder?: string; maxLength?: number;
}) {
  const [text, setText] = useState(value);
  const sent = useRef(value);
  useEffect(() => { setText(value); sent.current = value; }, [value]);
  const wrong = problem?.(text.trim()) ?? "";
  const now = useCommit(() => {
    const next = text.trim();
    if (!wrong && next !== sent.current) { sent.current = next; onChange(next); }
  }, text);
  return (
    <span className="whole">
      <input {...rest} value={text} aria-invalid={!!wrong} onChange={(e) => setText(e.target.value)} onBlur={now} onKeyDown={(e) => e.key === "Enter" && now()} />
      {wrong && <small className="bad" role="alert">{wrong}</small>}
    </span>
  );
}

/** A choice between a list and a grid, remembered for each page. */
export function useView(page: string) {
  const [view, setView] = useState<"list" | "grid">(() => { try { return localStorage.getItem(`view-${page}`) === "grid" ? "grid" : "list"; } catch { return "list"; } });
  const toggle = (
    <span className="views" role="group" aria-label="Layout">
      {(["list", "grid"] as const).map((v) => (
        <button key={v} className={v === view ? "fchip on" : "fchip"} aria-pressed={v === view}
          onClick={() => { setView(v); try { localStorage.setItem(`view-${page}`, v); } catch { /* this visit only */ } }}>
          {v === "list" ? "List" : "Grid"}
        </button>
      ))}
    </span>
  );
  return { view, toggle };
}

/** Fetches a command repeatedly while the window is visible. */
export function usePoll<T>(cmd: string, ms: number, args?: Record<string, unknown>) {
  const key = JSON.stringify(args ?? {});
  const [data, setData] = useState<T | null>(null);
  const [error, setError] = useState<ApiError | null>(null);
  const alive = useRef(true);
  const refresh = useCallback(async () => {
    try {
      const d = await call<T>(cmd, JSON.parse(key));
      if (alive.current) { setData(d); setError(null); }
    } catch (e) {
      // Never keep showing an old "Armed" once the service stops answering.
      if (alive.current) { setData(null); setError(e as ApiError); }
    }
  }, [cmd, key]);
  useEffect(() => {
    alive.current = true;
    refresh();
    const t = setInterval(() => document.visibilityState === "visible" && refresh(), ms);
    return () => { alive.current = false; clearInterval(t); };
  }, [refresh, ms]);
  return { data, error, refresh };
}

export function Check({ label, checked, onChange }: { label: string; checked: boolean; onChange: (v: boolean) => void }) {
  return <input type="checkbox" className="check" aria-label={label} checked={checked} onChange={(e) => onChange(e.target.checked)} />;
}

/** A selection limited to what is currently listed. */
export function useSelection(ids: string[]) {
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const selected = ids.filter((id) => picked.has(id));
  const toggle = (id: string, on: boolean) => setPicked((p) => {
    const n = new Set(p);
    if (on) n.add(id); else n.delete(id);
    return n;
  });
  const all = (on: boolean) => setPicked(new Set(on ? ids : []));
  return { selected, has: (id: string) => picked.has(id), toggle, all, allOn: !!ids.length && selected.length === ids.length };
}

/** Shows an incident's folder, or the save folder, in the file manager. */
export async function openSaved(notify: Notify, id?: string, play = false) {
  if (!isTauri()) return notify("Opening files works in the desktop app only.", "error");
  await attempt(notify, () => invoke("open_saved", { id: id ?? null, play }));
}

export type Notify = (message: string, kind?: "ok" | "warn" | "error") => void;

/** Wraps an action so failures are always shown. */
export async function attempt(notify: Notify, action: () => Promise<unknown>) {
  try {
    await action();
  } catch (e) {
    notify((e as Error).message ?? String(e), "error");
  }
}

export const when = (ms: number) =>
  new Date(ms).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "medium" });
