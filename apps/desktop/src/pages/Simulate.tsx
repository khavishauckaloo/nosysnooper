import { useCallback, useEffect, useRef, useState } from "react";
import { call } from "../api";
import { Icon, attempt, usePoll, type Notify } from "../ui";

interface Drill { id: string; title: string; how: "simulated" | "act"; steps: string; last: { passed: boolean; at: number } | null }
interface Running { id: string; passed: boolean | null; problems: string[]; checks: { label: string; passed: boolean | null; ask: boolean }[] }

const HOW = { simulated: "Simulated", act: "Act it out" };
const last = (d: Drill) => (d.last ? (d.last.passed ? "Working" : "Failed") : "Not run");

export default function Simulate({ notify }: { notify: Notify }) {
  const { data, refresh } = usePoll<Drill[]>("drills", 2000);
  const [open, setOpen] = useState<string | null>(null);
  const [f, setF] = useState({ text: "", how: "all" });
  const all = (data ?? []).map((d, n) => ({ ...d, number: n + 1 }));
  const word = f.text.trim().toLowerCase();
  const shown = all
    .filter((d) => f.how === "all" || d.how === f.how)
    .filter((d) => !word || `${d.number} ${d.title} ${d.steps}`.toLowerCase().includes(word));
  const picked = all.find((d) => d.id === open);
  if (picked) return <Test drill={picked} notify={notify} back={() => { setOpen(null); refresh(); }} />;

  return (
    <div className="fill">
      <h1>Simulate Intruder</h1>
      <p className="lead">Try every part of protection and see whether it works. Tests use fixed settings; yours are restored afterwards.</p>
      <div className="filters">
        <input type="search" aria-label="Search tests" placeholder="Search tests by name or number" value={f.text} onChange={(e) => setF({ ...f, text: e.target.value })} />
        <select aria-label="Kind" value={f.how} onChange={(e) => setF({ ...f, how: e.target.value })}>
          <option value="all">All tests</option><option value="simulated">Simulated</option><option value="act">Act it out</option>
        </select>
      </div>
      <p className="mut" role="status">
        {shown.length === all.length ? `${all.length} tests` : `${shown.length} of ${all.length} tests`}
        . {all.filter((d) => d.last?.passed).length} working, {all.filter((d) => d.last && !d.last.passed).length} failed, {all.filter((d) => !d.last).length} not run.
      </p>
      <div className="scroll">
        <ul className="list">
          {shown.map((d) => (
            <li key={d.id}>
              <button onClick={() => setOpen(d.id)}>
                <b>{d.number}. {d.title}<em className="tag">{HOW[d.how]}</em></b>
                <em className={d.last ? (d.last.passed ? "result ok" : "result bad") : "result"}>{last(d)}</em>
              </button>
            </li>
          ))}
          {data && !shown.length && <li className="mut">No tests match.</li>}
        </ul>
      </div>
    </div>
  );
}

/** One test on its own screen. */
function Test({ drill, notify, back }: { drill: Drill & { number: number }; notify: Notify; back: () => void }) {
  const [running, setRunning] = useState(false);
  const [state, setState] = useState<Running | null>(null);
  const told = useRef(false);
  const live = useRef(false);

  const stop = useCallback(async () => {
    if (!live.current) return;
    live.current = false;
    await call("drill_stop");
  }, []);
  // Leaving the screen ends the test, and its alarm with it.
  useEffect(() => () => { stop().catch(() => {}); }, [stop]);

  useEffect(() => {
    if (!running) return;
    const t = setInterval(async () => {
      try {
        const now = await call<Running | null>("drill_status");
        if (!live.current) return;
        if (!now || now.id !== drill.id) {
          live.current = false;
          setRunning(false);
          notify("The test has ended.", "warn");
          return;
        }
        setState(now);
        if (now.passed !== null && !told.current) {
          told.current = true;
          if (now.passed) notify(`Test ${drill.number} passed: it is working.`);
          else notify(`Test ${drill.number} failed.`, "error");
        }
      } catch (e) {
        notify((e as Error).message, "error");
      }
    }, 700);
    return () => clearInterval(t);
    // By its number and name, not the object, which is new on every redraw and would restart the timer.
  }, [running, drill.id, drill.number, notify]);

  const start = () => attempt(notify, async () => {
    setRunning(false);
    setState(null);
    told.current = false;
    live.current = false;
    await call("drill_start", { id: drill.id });
    live.current = true;
    setRunning(true);
    notify(`Test ${drill.number} started.`);
  });
  const complete = () => attempt(notify, async () => {
    await stop();
    setRunning(false);
    notify(`Test ${drill.number} completed. Your settings are restored.`);
    back();
  });

  return (
    <>
      <p className="back"><button className="btn" onClick={back}>← Back to all tests</button></p>
      <h1>{drill.number}. {drill.title}</h1>
      <p className="lead"><em className="tag">{HOW[drill.how]}</em> {drill.steps}</p>
      {drill.how === "simulated" && <p className="mut">Your own keyboard and mouse are ignored while this test runs.</p>}
      <div className="cta">
        <button className="btn pri" onClick={start}>{running ? "Start again" : "Start"}</button>
        <button className="btn" onClick={complete} disabled={!running}>Complete test</button>
      </div>
      <h2><Icon name="target" />Result</h2>
      <div className="card" aria-live="polite">
        {!state && <p className="mut">{running ? "Starting…" : `Press Start. Last result: ${last(drill).toLowerCase()}.`}</p>}
        {state && <>
          <p><b className={state.passed === false ? "bad" : state.passed ? "good" : ""}>
            {state.passed === null ? "Testing…" : state.passed ? "Passed: it is working." : "Failed: this did not work."}
          </b></p>
          <ul className="checks">
            {state.checks.map((c) => (
              <li key={c.label}>
                <span className={c.passed === null ? "mut" : c.passed ? "good" : "bad"}>{c.passed === null ? "…" : c.passed ? "✓" : "✗"}</span> {c.label}
                {c.ask && c.passed === null && running && <span className="answers">
                  <button className="btn" onClick={() => attempt(notify, () => call("drill_answer", { yes: true }))}>Yes</button>
                  <button className="btn" onClick={() => attempt(notify, () => call("drill_answer", { yes: false }))}>No</button>
                </span>}
              </li>
            ))}
          </ul>
          {state.problems.map((p) => <p key={p} className="bad">{p}</p>)}
          {state.passed !== null && running && <p className="mut">Press Complete test to finish, or Start again to repeat it.</p>}
        </>}
      </div>
    </>
  );
}
