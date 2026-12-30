import { type KeyboardEvent } from "react";
import { PORTS } from "../ports";
import { call, type Camera, type Config, type Devices, type Incident, type Status } from "../api";
import { ReportCard } from "../evidence";
import { protectionLine, useCountdown } from "../protection";
import { alarming, captureLabel, guardLine, triggerLabel } from "../labels";
import { Icon, attempt, usePoll, when, type Notify } from "../ui";

const COPY = {
  disarmed: ["Inactive", "Protection is inactive", ""],
  arming: ["Starting…", "Protection is starting", "Checking the input service and camera."],
  armed: ["Active", "Protection is active", "Keyboard, mouse and touch activity will be recorded."],
  triggered: ["Activity", "Activity detected", "Collecting evidence."],
  alerting: ["Activity", "Activity detected", "Recorded. Disarm protection to stop."],
  degraded: ["Problem", "Not fully protected", ""],
} as const;

type Jump = (page: string, setting: string) => void;

/** Makes a line of a summary box lead to where it is changed. */
const link = (jump: Jump, page: string, setting: string) => ({
  className: "jump", role: "link", tabIndex: 0, title: "Go to this option",
  onClick: () => jump(page, setting),
  onKeyDown: (e: KeyboardEvent) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); jump(page, setting); } },
});

export default function Overview({ status, refresh, notify, go, jump }: { status: Status; refresh: () => void; notify: Notify; go: (p: string) => void; jump: Jump }) {
  const config = usePoll<Config>("get_config", 1500).data;
  const devices = usePoll<Devices>("devices", 1000).data;
  const incidents = usePoll<Incident[]>("incidents", 2000).data?.filter((i) => !i.phone);
  const reports = usePoll<Incident[]>("reports", 1500);
  const latest = reports.data?.[0];
  const older = (reports.data?.length ?? 1) - 1;
  const faulty = reports.data?.slice(1).filter((i) => i.problems.length).length ?? 0;
  const dismiss = (id: string) => attempt(notify, async () => { await call("dismiss_report", { id }); await reports.refresh(); notify("Message dismissed."); });
  const s = status.state;
  const armed = s.name !== "disarmed" && s.name !== "arming";
  const seconds = useCountdown(status);
  const starting = armed && status.grace_remaining_ms > 0 && seconds > 0;
  const [badge, title, body] = starting
    ? ["Starting", protectionLine(status, seconds).text, "Step away now. Activity during the countdown is ignored."]
    : COPY[s.name];
  // Follows the camera setting, so it never claims something that is not so.
  const offText = !config ? "" : config.photo_enabled
    ? "Nothing is being recorded. The camera is turned on and will be used once you arm."
    : "Nothing is being recorded. The camera is turned off in Protection.";

  const act = (cmd: string, done: string) => attempt(notify, async () => {
    const r = await call<{ warnings?: string[] } | null>(cmd);
    if (r?.warnings?.length) notify(r.warnings.join(" "), "warn");
    else if (cmd === "arm") notify((config?.grace_secs ?? 0) > 0 ? "Protection is starting." : "Protection is active.");
    else notify(done);
    refresh();
  });
  const toggle = () => act(armed ? "disarm" : "arm", "Protection is inactive.");

  // Name, value, and the label of the option it comes from.
  const watched = config ? PORTS.filter(([, key]) => config[`${key}_alert`]) : [];
  const summary: [string, string, string][] = config ? [
    ["Detection", `${config.profile[0].toUpperCase()}${config.profile.slice(1)} profile`, "Profile"],
    ["Grace period", config.grace_secs ? `${config.grace_secs} s` : "None", "Grace period (seconds)"],
    ["Active sound", config.ready_sound ? "On" : "Off", "Sound when protection becomes active"],
    ["Camera", !config.photo_enabled ? "Off" : config.capture_mode === "video" ? "Video"
      : config.photo_count === 1 ? "One photo" : `Photo every ${config.photo_interval_secs} s${config.photo_count ? `, ${config.photo_count} in total` : ""}`, config.photo_enabled ? "Capture" : "Use the camera"],
    ["View blocked alert", config.block_alert && config.photo_enabled ? "On" : "Off", config.photo_enabled ? "Alert when the camera view is blocked" : "Use the camera"],
    ["Lock screen", !config.auto_lock ? "Off" : config.lock_after_grace && config.grace_secs > 0 ? "After grace period" : "Immediately", "Lock the screen when arming"],
    ["Lock on activity", !config.lock_after_detect ? "Off" : config.lock_delay_secs === 0 ? "At once" : `After ${config.lock_delay_secs} s`, "Lock the screen after activity is detected"],
    ["Arm on lock", config.arm_on_lock ? (config.arm_on_idle_lock ? "On any lock" : "When you lock") : config.arm_on_idle_lock ? "On idle lock" : "Off", config.arm_on_idle_lock && !config.arm_on_lock ? "Arm when the screen locks by itself" : "Arm when I lock the screen"],
    ["Lid alert", !config.lid_alert ? "Off" : config.lid_awake_mins === 0 ? "On, stays awake" : `On, awake ${config.lid_awake_mins} min`, "Alert when the lid is closed"],
    ["Charger alert", config.power_alert ? "On" : "Off", "Alert when the charger is unplugged"],
    ["Ports", watched.length ? watched.map(([, key, name]) => `${name} ${config[`${key}_trigger`] === "unplugged" ? "out" : "in"}`).join(", ") : "Off", watched[0]?.[3] ?? "Ports and cables"],
    ["Connection alert", config.network_alert ? "On" : "Off", "Alert when the connection is lost"],
    ["Battery warning", config.battery_alert ? "On" : "Off", "Warn me when the battery is low"],
    ["Keep unmuted", config.keep_unmuted ? "On" : "Off", "Keep the alarm unmuted"],
    ["Notify phone", config.remote_notify ? "On" : "Off", "Notify paired phones"],
    ["PC alarm", config.pc_alarm ? "On" : "Off", "Alarm on this computer"],
    ["Phone alarm", !config.phone_alarm ? "Off" : config.remote_notify ? "On" : "Off: notify is off", "Alarm on paired phones"],
    ["Media to phone", !config.live_media ? "Off" : config.remote_notify ? "On" : "Off: notify is off", config.photo_enabled ? "Send media live to phones" : "Use the camera"],
  ] : [];

  return (
    <>
      {devices?.devices.filter(alarming).map((d) => (
        <p key={d.id} className="note error" role="alert">{d.name}: {guardLine(d.guard)!.text}. <button className="link" onClick={() => go("phone-incidents")}>See phone incidents</button></p>
      ))}
      {latest && (
        <section className="latest" aria-label="Latest summary">
          <ReportCard incident={latest} notify={notify} dismiss={() => dismiss(latest.id)} />
          {older > 0 && (
            <button className="link" onClick={() => go("messages")}>
              Show more summary messages ({older}{faulty > 0 && `, ${faulty} with a problem`})
            </button>
          )}
        </section>
      )}
      <section className={`hero ${starting ? "arming" : s.name}`}>
        <p className="live">{badge}</p>
        <h1 role="status" aria-live={starting ? "off" : "polite"}>{title}</h1>
        <p className="lead">{s.name === "degraded" ? s.reason : s.name === "disarmed" ? offText : body}</p>
        {status.recording && <p className="note warn" role="status">Recording video. It stops when you disarm.</p>}
        {status.taking_pictures && <p className="note warn" role="status">Taking pictures at regular intervals.</p>}
        {status.warnings.map((w) => <p className="note warn" key={w}>{w}</p>)}
        <div className="cta">
          <button className={armed ? "btn" : "btn pri"} onClick={toggle} disabled={s.name === "arming"}>
            <Icon name={armed ? "lock" : "shield"} />{armed ? "Disarm protection" : "Arm protection"}
          </button>
        </div>
        {status.phone_test && (
          <p className="note warn" role="status">A phone test is running. <button className="link" onClick={() => act("stop_phone_test", "Phone test stopped.")}>Click here to stop it</button></p>
        )}
        {status.test_alarm && (
          <p className="note warn" role="status">A test alarm is playing. <button className="link" onClick={() => act("stop_alarm", "Test alarm stopped.")}>Click here to stop it</button></p>
        )}
      </section>

      <div className="grid">
        <div className="card">
          <h3><Icon name="sliders" />Response</h3>
          <dl className="response">{summary.map(([k, v, setting]) => <div key={k} {...link(jump, "protection", setting)}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>
          <button className="link" onClick={() => go("protection")}>Change</button>
        </div>
        <CameraCard config={config} notify={notify} jump={jump} />
        <div className="card">
          <h3><Icon name="phone" />Devices</h3>
          <DeviceSummary devices={devices} notifying={config?.remote_notify ?? true} jump={jump} />
          <button className="link" onClick={() => go("devices")}>Manage</button>
        </div>
      </div>

      <h2><Icon name="clock" />Recent incidents</h2>
      {incidents?.length ? (
        <ul className="list">{incidents.slice(0, 5).map((i, n) => (
          <li key={i.id}>
            <button onClick={() => go("incidents")}>
              <b>{n + 1}. {triggerLabel(i)}</b><span>{when(i.at_ms)} · {i.kind === "diagnostic" ? i.detail : captureLabel(i)}</span>
            </button>
          </li>
        ))}</ul>
      ) : <p className="mut">Nothing recorded yet.</p>}
    </>
  );
}

/** A long list would stretch the card, so past three it becomes a count. */
function DeviceSummary({ devices, notifying, jump }: { devices: Devices | null; notifying: boolean; jump: Jump }) {
  const list = devices?.devices ?? [];
  const connected = (d: { last_seen_ms: number }) => Date.now() - d.last_seen_ms < 40000;
  if (!list.length) return <p {...link(jump, "devices", "")}>No phone paired yet.</p>;
  const told = (d: { notify: boolean }) => notifying && d.notify;
  if (list.length > 3) return <p {...link(jump, "devices", "")}>{list.length} phones paired, {list.filter(connected).length} connected, {list.filter(told).length} notified.</p>;
  return <dl className="phones">{list.map((d) => <div key={d.id} {...link(jump, "devices", `device-${d.id}`)}><dt>{d.name}</dt><dd>{connected(d) ? "Connected" : "Not connected"}{told(d) ? "" : ", not notified"}{d.guard && <><br /><span className={`state ${guardLine(d.guard)!.tone}`}>{guardLine(d.guard)!.text}</span></>}</dd></div>)}</dl>;
}

function CameraCard({ config, notify, jump }: { config: Config | null; notify: Notify; jump: Jump }) {
  const cameras = usePoll<Camera[]>("cameras", 2000).data;
  const test = () => attempt(notify, async () => {
    const r = await call<{ available: boolean; detail: string }>("test_camera");
    notify(r.available ? `Camera is available (${r.detail}).` : r.detail, r.available ? "ok" : "error");
  });
  const path = config?.camera_path;
  const chosen = path ? cameras?.find((c) => c.path === path) : cameras?.[0];
  const off = config && !config.photo_enabled;
  return (
    <div className="card">
      <h3><Icon name="camera" />Camera</h3>
      {off ? <p {...link(jump, "protection", "Use the camera")}>Turned off in Protection.</p> : (
        <>
          <p {...link(jump, "protection", "Camera")}>{!cameras || !config ? "Checking…" : chosen ? `${path ? "Selected" : "Automatic"}: ${chosen.name}` : path ? `Selected camera ${path} was not found` : "No camera found"}</p>
          {chosen?.busy && <p className="note warn" role="status" onClick={() => jump("protection", "Camera")}>Another app is using the camera. Activity is still recorded, but without a photo or video until it is free.</p>}
          <button className="link" onClick={test}>Test now (the light will blink)</button>
        </>
      )}
    </div>
  );
}
