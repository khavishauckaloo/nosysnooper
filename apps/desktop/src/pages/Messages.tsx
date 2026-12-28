import { useState } from "react";
import { call, type Incident } from "../api";
import { Confirm } from "../dialogs";
import { ReportCard } from "../evidence";
import { triggerLabel } from "../labels";
import { Check, usePoll, useSelection, when, type Notify } from "../ui";

/** Every summary that has not been dismissed, newest first. */
export default function Messages({ notify }: { notify: Notify }) {
  const { data, error, refresh } = usePoll<Incident[]>("reports", 1500);
  const list = data ?? [];
  const sel = useSelection(list.map((i) => i.id));
  const [ask, setAsk] = useState<Parameters<typeof Confirm>[0]["ask"]>(null);

  // Only the ids listed when the button was pressed: a summary arriving meanwhile stays.
  const dismiss = async (ids: string[]) => {
    try {
      for (const id of ids) await call("dismiss_report", { id });
      notify(ids.length === 1 ? "Message dismissed." : `${ids.length} messages dismissed.`);
    } catch (e) {
      notify((e as Error).message, "error");
    }
    refresh();
  };
  const confirm = (ids: string[], yes: string) => {
    if (ids.length === 1) return void dismiss(ids);
    setAsk({ question: `Dismiss ${ids.length} messages? The incidents and their files are kept.`, yes, run: () => void dismiss(ids) });
  };

  return (
    <div className="fill">
      <h1>Messages</h1>
      <p className="lead">Session summaries stay here until you dismiss them.</p>
      {error && <p className="note error" role="alert">{error.message}</p>}
      {list.length > 0 && (
        <div className="bulk">
          <label><Check label="Select all" checked={sel.allOn} onChange={sel.all} /> Select all ({list.length})</label>
          {sel.selected.length > 0 && <button className="btn" onClick={() => confirm(sel.selected, "Dismiss selected")}>Dismiss selected ({sel.selected.length})</button>}
          <button className="btn danger end" onClick={() => confirm(list.map((i) => i.id), "Dismiss all")}>Dismiss all</button>
        </div>
      )}
      <div className="scroll">
        <ol className="list messages">
          {list.map((i, n) => (
            <li key={i.id}>
              <ReportCard incident={i} notify={notify} dismiss={() => dismiss([i.id])} lead={
                <span className="pickbox">
                  <Check label={`Select message ${n + 1}, ${triggerLabel(i)} at ${when(i.at_ms)}`} checked={sel.has(i.id)} onChange={(v) => sel.toggle(i.id, v)} />
                  <b>{n + 1}.</b>
                </span>
              } />
            </li>
          ))}
          {data && !list.length && <li className="mut">No unread messages.</li>}
        </ol>
      </div>
      <Confirm ask={ask} close={() => setAsk(null)} />
    </div>
  );
}
