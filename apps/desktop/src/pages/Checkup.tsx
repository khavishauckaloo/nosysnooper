import { useCallback, useEffect, useRef, useState } from "react";
import { call, type Incident } from "../api";
import { Icon, attempt, type IconName, type Notify } from "../ui";

interface Answer { ok: boolean; detail: string; image?: string; plugged?: boolean }
type Result = { stage: "busy" | "ask" | "ok" | "fail"; detail: string; image?: string };

const ITEMS: [string, string, IconName, string][] = [
  ["camera", "Camera", "camera", "Takes a test picture and shows it to you."],
  ["alarm", "Alarm", "bell", "Plays the alarm until you say whether you heard it."],
  ["phone", "Phone", "phone", "Sends a test alert and waits for your phone to confirm it."],
  ["charger", "Charger", "sliders", "Asks you to unplug the charger and plug it back in."],
  ["ports", "Ports and cables", "sliders", "Lists which sockets can be watched here and what is in them."],
  ["lid", "Lid", "lock", "Checks the lid sensor and that the computer can stay awake."],
  ["input", "Keyboard and mouse", "keyboard", "Checks that input can be watched."],
  ["connection", "Connection", "info", "Checks Wi-Fi or network access."],
  ["disk", "Free space", "clock", "Checks there is room for photos and videos."],
];

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

export default function Checkup({ notify }: { notify: Notify }) {
  const [results, setResults] = useState<Record<string, Result>>({});
  const here = useRef(true);
  const ringing = useRef(false);
  const show = useCallback((id: string, r: Result) => { if (here.current) setResults((all) => ({ ...all, [id]: r })); }, []);
  useEffect(() => {
    here.current = true;
    return () => {
      here.current = false;
      if (ringing.current) call("stop_alarm").catch(() => {});
    };
  }, []);

  const finish = (id: string, name: string, ok: boolean, detail: string, image?: string) => {
    show(id, { stage: ok ? "ok" : "fail", detail, image });
    if (ok) notify(`${name}: working.`);
    else notify(`${name}: failed. ${detail}`, "error");
  };

  const run = async (id: string, name: string) => {
    show(id, { stage: "busy", detail: "Checking…" });
    try {
      if (id === "alarm") {
        await call("test_alarm");
        ringing.current = true;
        show(id, { stage: "ask", detail: "The alarm is playing. Can you hear it clearly?" });
      } else if (id === "phone") {
        const { id: sent } = await call<{ id: string }>("test_remote");
        show(id, { stage: "busy", detail: "Sent. Waiting for your phone…" });
        for (let i = 0; i < 30 && here.current; i++) {
          await sleep(1000);
          const incident = await call<Incident>("incident", { id: sent });
          if (incident.deliveries.some((d) => d.status === "acked")) return finish(id, name, true, "Your phone confirmed the test alert.");
        }
        finish(id, name, false, "No phone confirmed within 30 seconds. Open the phone app and check both are on the same network.");
      } else if (id === "charger") {
        let a = await call<Answer>("check", { item: id });
        if (!a.ok) return finish(id, name, false, a.detail);
        for (const [wanted, ask] of (a.plugged ? [[false, "Unplug the charger now."], [true, "Now plug it back in."]] : [[true, "Plug in the charger now."]]) as [boolean, string][]) {
          show(id, { stage: "busy", detail: ask });
          for (let i = 0; i < 30 && here.current && a.plugged !== wanted; i++) {
            await sleep(1000);
            a = await call<Answer>("check", { item: id });
          }
          if (a.plugged !== wanted) return finish(id, name, false, "No change was seen within 30 seconds, so unplugging may not be detected.");
        }
        finish(id, name, true, "Unplugging and plugging in are both detected.");
      } else {
        const a = await call<Answer>("check", { item: id });
        finish(id, name, a.ok, a.detail, a.image);
      }
    } catch (e) {
      finish(id, name, false, (e as Error).message);
    }
  };

  const heard = (yes: boolean) => attempt(notify, async () => {
    await call("stop_alarm");
    ringing.current = false;
    finish("alarm", "Alarm", yes, yes ? "You heard the alarm." : "Check the speakers, and that the sound file plays in Protection.");
  });

  // The ones that need you are left for their own buttons.
  const runAll = async () => {
    for (const [id, name] of ITEMS) if (here.current && id !== "alarm" && id !== "charger") await run(id, name);
  };

  const done = Object.values(results);
  return (
    <>
      <h1>Check my setup</h1>
      <p className="lead">Confirm that this computer and your phone are ready before you rely on them.</p>
      <div className="cta">
        <button className="btn pri" onClick={runAll} disabled={done.some((r) => r.stage === "busy")}>Run the automatic checks</button>
        <span className="mut">{done.filter((r) => r.stage === "ok").length} working, {done.filter((r) => r.stage === "fail").length} failed, {ITEMS.length} checks. Alarm and charger need you, so run them one at a time.</span>
      </div>
      <ul className="list setup">
        {ITEMS.map(([id, name, icon, about], n) => {
          const r = results[id];
          return (
            <li key={id} className="card">
              <h3>{n + 1}. <Icon name={icon} />{name}
                {r && (r.stage === "ok" || r.stage === "fail") && <em className={r.stage === "ok" ? "result ok" : "result bad"}>{r.stage === "ok" ? "Working" : "Failed"}</em>}
              </h3>
              <p className={r?.stage === "fail" ? "bad" : "mut"} aria-live="polite">{r ? r.detail : about}</p>
              {r?.image && <img className="shot" src={`data:image/jpeg;base64,${r.image}`} alt="Test picture from the camera" />}
              {r?.stage === "ask"
                ? <div className="cta"><button className="btn pri" onClick={() => heard(true)}>Yes, I hear it</button><button className="btn danger" onClick={() => heard(false)}>No</button></div>
                : <button className="btn" onClick={() => run(id, name)} disabled={r?.stage === "busy"} aria-label={`Check ${name}`}>{r ? "Check again" : "Check"}</button>}
            </li>
          );
        })}
      </ul>
    </>
  );
}
