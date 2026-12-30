import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { call, type Devices, type Incident } from "../api";
import { SOURCES, guardLine, alarmLasted, captureLabel, deliveryLabel, evidenceSummary, sourceLabel, triggerLabel } from "../labels";
import { DeleteDialog, FileNames, Slideshow } from "../evidence";
import { Check, Icon, attempt, openSaved, usePoll, useSelection, useView, when, type Notify } from "../ui";

const PAGE = 40;
const NONE = { kind: "all", source: "all", time: "all", from: "", to: "", media: "all", text: "", order: "new" };
type Filters = typeof NONE;

/** Local midnight at the start of a yyyy-mm-dd date. */
const day = (d: string) => new Date(`${d}T00:00:00`).getTime();

function matches(i: Incident, f: Filters) {
  const today = new Date().setHours(0, 0, 0, 0);
  const since = f.time === "today" ? today : f.time === "7" || f.time === "30" ? today - (Number(f.time) - 1) * 86_400_000
    : f.time === "custom" && f.from ? day(f.from) : 0;
  const until = f.time === "custom" && f.to ? day(f.to) + 86_400_000 : Infinity;
  return (f.kind === "all" || (f.kind === "unreviewed" ? !i.acknowledged : i.kind === f.kind))
    && (f.source === "all" || i.source === f.source)
    && i.at_ms >= since && i.at_ms < until
    && (f.media === "all" || (f.media === "none" ? !i.media : i.media === f.media))
    && (!f.text || `${triggerLabel(i)} ${i.detail} ${i.notes}`.toLowerCase().includes(f.text.toLowerCase()));
}

function Photo({ incident, big }: { incident: Incident; big?: boolean }) {
  const [src, setSrc] = useState<string | null>(null);
  // A video is shown by its first frame.
  const has = incident.media !== "" || incident.capture.status === "captured";
  useEffect(() => {
    if (!has) return;
    let live = true;
    call<string | null>("photo", { id: incident.id }).then((b) => live && b && setSrc(`data:image/jpeg;base64,${b}`)).catch(() => {});
    return () => { live = false; };
  }, [incident.id, has]);
  const cls = big ? "photo big" : "photo";
  return src ? <img className={cls} src={src} alt={`${incident.media === "video" ? "First frame of the video" : "Photo taken"} ${when(incident.at_ms)}`} /> : <span className={cls}><Icon name="camera" /></span>;
}

/** Which phones are protected now, above what happened to them. */
function Phones() {
  const list = (usePoll<Devices>("devices", 1500).data?.devices ?? []).filter((d) => d.guard);
  if (!list.length) return <p className="lead">What happened to a paired phone while it was protected. Turn it on in the phone app, under Phone protection.</p>;
  return (
    <dl className="phones guards">
      {list.map((d) => {
        const line = guardLine(d.guard)!;
        return <div key={d.id}><dt>{d.name}</dt><dd className={`state ${line.tone}`} role="status">{line.text}{d.guard!.battery !== null && `, battery ${d.guard!.battery}%${d.guard!.charging ? " and charging" : ""}`}</dd></div>;
      })}
    </dl>
  );
}

/** What happened to this computer or, separately, to paired phones. */
export default function Incidents({ notify, phones = false }: { notify: Notify; phones?: boolean }) {
  const { data: every, error, refresh } = usePoll<Incident[]>("incidents", phones ? 1500 : 3000, { limit: 1000 });
  const data = every?.filter((i) => !!i.phone === phones);
  const [f, setF] = useState<Filters>(NONE);
  const [limit, setLimit] = useState(PAGE);
  const [open, setOpen] = useState<string | null>(null);
  const [note, setNote] = useState("");
  const { view, toggle } = useView(phones ? "phone-incidents" : "incidents");
  const [doomed, setDoomed] = useState<string[]>([]);
  const shown = (data ?? []).filter((i) => matches(i, f));
  if (f.order === "old") shown.reverse();
  // From everything, so marking it reviewed under "Unreviewed" does not close it.
  const current = data?.find((i) => i.id === open);
  const number = shown.findIndex((i) => i.id === open) + 1;
  // Coming back puts the list where it was left.
  const list = useRef<HTMLDivElement>(null);
  // The list scrolls in a tall window, the whole page in a short one.
  const left = useRef({ list: 0, page: 0 });
  useLayoutEffect(() => {
    if (open) { window.scrollTo(0, 0); return; }
    if (list.current) list.current.scrollTop = left.current.list;
    window.scrollTo(0, left.current.page);
  }, [open]);
  const show = (id: string) => { left.current = { list: list.current?.scrollTop ?? 0, page: window.scrollY }; setOpen(id); };
  const sel = useSelection(shown.map((i) => i.id));
  const set = (k: keyof Filters, v: string) => { setF({ ...f, [k]: v }); setLimit(PAGE); };

  const run = (cmd: string, args: Record<string, unknown>) => attempt(notify, async () => {
    const r = await call<{ path?: string; paths?: string[]; count?: number } | null>(cmd, args);
    if (r?.path) notify(`Exported to ${r.path}`);
    if (r?.paths) notify(`Exported ${r.count} to your Downloads folder.`);
    if (cmd === "note_incidents") { setNote(""); notify(`Note added to ${r?.count}.`); }
    if (cmd === "set_notes") notify("Note saved.");
    if (cmd === "acknowledge" || cmd === "acknowledge_incidents") notify("Marked as reviewed.");
    if (cmd === "delete_incident" || cmd === "delete_incidents") notify("Deleted.");
    await refresh();
  });

  const pick = (label: string, k: keyof Filters, options: [string, string][]) => (
    <select aria-label={label} value={f[k]} onChange={(e) => set(k, e.target.value)}>
      {options.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
    </select>
  );

  const dialog = <DeleteDialog count={doomed.length} close={() => setDoomed([])} confirm={(keep_files, keep_on_phones) => { run("delete_incidents", { ids: doomed, keep_files, keep_on_phones }); setDoomed([]); }} />;

  if (current) return (
    <>
      <p className="back"><button className="btn" onClick={() => setOpen(null)}>← Back to {phones ? "phone" : "all"} incidents</button></p>
      <h1>{number ? `${number}. ` : ""}{triggerLabel(current)}</h1>
      <p className="lead">{when(current.at_ms)}</p>
      {current.kind === "interaction" && <p className="mut">This records {phones ? "that something happened" : "an interaction"}. It does not identify who caused it.</p>}
      <article className="detail">
        <div className="card media">
          {current.kind === "interaction" && (current.media === "photo" && current.files.length
            ? <Slideshow key={current.id} incident={current} />
            : <Photo key={`photo-${current.id}-${current.media}`} incident={current} big />)}
          {current.files.length > 0 && (
            <div className="cta files">
              <button className="btn" onClick={() => openSaved(notify, current.id)}>Open folder</button>
              {current.media === "video" && <button className="btn" onClick={() => openSaved(notify, current.id, true)}>Play video</button>}
            </div>
          )}
          <FileNames files={current.files} />
        </div>
        <div className="card">
            <dl>
              <div><dt>{current.kind === "interaction" ? "First detected" : "Time"}</dt><dd>{when(current.at_ms)}</dd></div>
              {current.kind === "interaction" && current.disarmed_at_ms > 0 && <div><dt>Disarmed</dt><dd>{when(current.disarmed_at_ms)}</dd></div>}
              {alarmLasted(current) && <div><dt>Alarm lasted</dt><dd>{alarmLasted(current)}</dd></div>}
              {current.kind === "interaction" && !phones && <div><dt>Source</dt><dd>{sourceLabel(current.source)}</dd></div>}
              <div><dt>{current.kind === "interaction" && !phones ? "Input device" : "Details"}</dt><dd>{current.detail}</dd></div>
              <div><dt>{phones ? "Phone" : "Computer"}</dt><dd>{current.device_name}</dd></div>
              <div><dt>Evidence</dt><dd>{current.files.length ? evidenceSummary(current) : captureLabel(current)}</dd></div>
              <div><dt>{phones ? "Phone alarm" : "PC alarm"}</dt><dd>{current.alarm}</dd></div>
              {phones ? <div><dt>Copied here</dt><dd>{current.expected_files ? `${current.done_files} of ${current.expected_files} files` : "Nothing to copy"}</dd></div>
                : <div><dt>Delivery</dt><dd>{deliveryLabel(current)}</dd></div>}
              <div><dt>{phones ? "Further events" : "Further input"}</dt><dd>{current.repeats}</dd></div>
              <div><dt>ID</dt><dd>{current.id}</dd></div>
            </dl>
            {current.problems.map((p) => <p key={p} className="bad">{p}</p>)}
            <textarea key={`notes-${current.id}-${current.notes}`} defaultValue={current.notes} placeholder="Notes" maxLength={2000}
              onBlur={(e) => e.target.value !== current.notes && run("set_notes", { id: current.id, notes: e.target.value })} />
            <div className="cta">
              {!current.acknowledged && <button className="btn pri" onClick={() => run("acknowledge", { id: current.id })}>Mark reviewed</button>}
              <button className="btn" onClick={() => run("export", { id: current.id })}>Export</button>
              <button className="btn danger" onClick={() => setDoomed([current.id])}>Delete</button>
            </div>
        </div>
      </article>
      {dialog}
    </>
  );

  return (
    <div className="fill">
      <h1>{phones ? "Phone incidents" : "Incidents"}</h1>
      {phones && <Phones />}
      {error && <p className="note error" role="alert">{error.message}</p>}
      <div className="filters" role="group" aria-label="Kind of incident">
        {([["all", "Everything"], ["interaction", phones ? "Alerts" : "Interactions"], ["diagnostic", "System"], ["unreviewed", "Unreviewed"]] as const).map(([v, l]) => (
          <button key={v} className={v === f.kind ? "fchip on" : "fchip"} onClick={() => set("kind", v)}>{l}</button>
        ))}
      </div>
      <div className="filters">
        {!phones && pick("Input source", "source", [["all", "All sources"], ...SOURCES])}
        {pick("Time", "time", [["all", "Any time"], ["today", "Today"], ["7", "Last 7 days"], ["30", "Last 30 days"], ["custom", "Between dates"]])}
        {f.time === "custom" && <>
          <input type="date" aria-label="From date" value={f.from} onChange={(e) => set("from", e.target.value)} />
          <input type="date" aria-label="To date" value={f.to} onChange={(e) => set("to", e.target.value)} />
        </>}
        {pick("Photos and videos", "media", [["all", "All evidence"], ["photo", "Photos"], ["video", "Videos"], ["none", "No photo or video"]])}
        {pick("Order", "order", [["new", "Newest first"], ["old", "Oldest first"]])}
        <input type="search" aria-label="Search" placeholder="Search details and notes" value={f.text} onChange={(e) => set("text", e.target.value)} />
        {JSON.stringify(f) !== JSON.stringify(NONE) && <button className="link" onClick={() => { setF(NONE); setLimit(PAGE); }}>Clear filters</button>}
      </div>

      <div className="bulk">
        <label><Check label="Select all" checked={sel.allOn} onChange={sel.all} /> Select all ({shown.length})</label>
        {toggle}
        {sel.selected.length > 0 && <>
          <b>{sel.selected.length} selected</b>
          <button className="btn" onClick={() => run("acknowledge_incidents", { ids: sel.selected })}>Mark reviewed</button>
          <button className="btn" onClick={() => run("export_incidents", { ids: sel.selected })}>Export</button>
          <button className="btn danger" onClick={() => setDoomed(sel.selected)}>Delete</button>
          <form onSubmit={(e) => { e.preventDefault(); run("note_incidents", { ids: sel.selected, notes: note }); }}>
            <input aria-label="Note for selected" placeholder="One note for all selected" maxLength={2000} value={note} onChange={(e) => setNote(e.target.value)} />
            <button className="btn" disabled={!note.trim()}>Add note</button>
          </form>
        </>}
      </div>

      <div className="split">
        <div className="scroll" ref={list}>
          <ul className={view === "grid" ? "list tiles" : "list"}>
            {shown.slice(0, limit).map((i, n) => (
              <li key={i.id} className="pick">
                <Check label={`Select ${triggerLabel(i)} at ${when(i.at_ms)}`} checked={sel.has(i.id)} onChange={(v) => sel.toggle(i.id, v)} />
                <button onClick={() => show(i.id)}>
                  <span className="thumb"><Photo incident={i} />{i.media === "photo" && i.files.length > 1 && <em className="count">{i.files.length}</em>}</span>
                  <div>
                    <b>{n + 1}. {triggerLabel(i)}{i.media === "video" && <em className="tag">Video</em>}{!i.acknowledged && <em className="dot" title="Unreviewed" />}</b>
                    <span>{when(i.at_ms)}{phones ? ` · ${i.device_name}` : i.kind === "interaction" && ` · ${sourceLabel(i.source)}`}</span>
                  </div>
                </button>
              </li>
            ))}
            {data && !shown.length && <li className="mut">{phones && !data.length ? "Nothing has happened to a phone." : "No incidents match."}</li>}
          </ul>
          {shown.length > limit && <button className="btn" onClick={() => setLimit(limit + PAGE)}>Show more</button>}
        </div>
      </div>
      {dialog}
    </div>
  );
}
