import { isWindows, superKey } from "../os";
import { Fragment, useRef, useState } from "react";
import { PORTS } from "../ports";
import Shortcuts from "../shortcuts";
import { call, signIn, type Camera, type Config, type PortState, type PortTrigger, type Status } from "../api";
import { SoundSettings } from "../sound";
import ResetDefaults from "../reset";
import { Field, Icon, Num, Text, Toggle, attempt, openSaved, usePoll, type Notify } from "../ui";

/** Settings apply as soon as they are changed. */
function useLive(notify: Notify) {
  const { data, refresh } = usePoll<Config>("get_config", 1500);
  const [pending, setPending] = useState<Partial<Config>>({});
  const queue = useRef(Promise.resolve());
  const patch = (changes: Partial<Config>) => {
    setPending((p) => ({ ...p, ...changes }));
    // One change at a time, each on top of what the service holds.
    queue.current = queue.current.then(() => attempt(notify, async () => {
      const config = { ...(await call<Config>("get_config")), ...changes };
      const r = await call<{ warnings: string[] }>("set_config", { config });
      if (r.warnings.length) notify(`Saved. ${r.warnings.join(" ")}`, "warn");
      else notify("Saved.");
    })).then(async () => {
      await refresh();
      setPending((p) => {
        const next = { ...p };
        for (const k of Object.keys(changes) as (keyof Config)[]) if (next[k] === changes[k]) delete next[k];
        return next;
      });
    });
  };
  const set = <K extends keyof Config>(k: K, v: Config[K]) => patch({ [k]: v });
  return { config: data && { ...data, ...pending }, set, patch, refresh };
}

const EVENTS = [["keys", "Key presses"], ["clicks", "Mouse clicks"], ["motion", "Mouse movement"], ["scroll", "Scrolling"],
  ["touch", "Touchscreen and touchpad"], ["device_changes", "Devices plugged in or removed"]] as const;

export function Protection({ notify, status, refresh }: { notify: Notify; status: Status; refresh: () => void }) {
  const { config: c, set, patch } = useLive(notify);
  const space = usePoll<{ used: number; free: number | null }>("storage", 5000).data;
  const size = (b: number) => b >= 1e9 ? `${(b / 1e9).toFixed(1)} GB` : `${Math.round(b / 1e6)} MB`;
  const cameras = usePoll<Camera[]>("cameras", 3000).data;
  const ports = usePoll<PortState[]>("ports", 3000).data;
  if (!c) return <p className="mut">Loading…</p>;
  return (
    <>
      <h1>Protection</h1>
      <p className="lead">Changes are saved as you make them.</p>

      <h2><Icon name="keyboard" />Detection</h2>
      <div className="card">
        <Field label="Profile" hint={{ standard: "Keys, clicks, touch and deliberate mouse movement.", sensitive: "Any physical input, however small.", custom: "Choose what counts." }[c.profile]}>
          <select value={c.profile} onChange={(e) => set("profile", e.target.value as Config["profile"])}>
            <option value="standard">Standard</option><option value="sensitive">Sensitive</option><option value="custom">Custom</option>
          </select>
        </Field>
        {c.profile === "custom" && EVENTS.map(([k, label]) => (
          <Toggle key={k} label={label} checked={c.custom[k]} onChange={(v) => set("custom", { ...c.custom, [k]: v })} />
        ))}
        {c.profile !== "sensitive" && (
          <Field label="Mouse movement threshold" hint="Distance within one second. Higher ignores more bumps.">
            <Num value={c.motion_threshold} min={1} max={2000} onChange={(v) => set("motion_threshold", v)} />
          </Field>
        )}
        <Field label="Grace period (seconds)" hint="Time to step away after arming. 0 makes protection active at once."><Num value={c.grace_secs} min={0} max={600} onChange={(v) => set("grace_secs", v)} /></Field>
        <Toggle label="Sound when protection becomes active" hint="A short alarm on this computer. Anyone nearby hears it. Arming by shortcut stays silent." checked={c.ready_sound} onChange={(v) => set("ready_sound", v)} />
        <Toggle label="Show “Done” when protection becomes active" hint="Short notifications: the time left, “Done”, and any warning. Not shown when the screen lock arms." checked={c.arm_notice} onChange={(v) => set("arm_notice", v)} />
        <Toggle label="Ignore software-generated input" hint="Skips virtual (uinput) devices such as automation tools." checked={c.ignore_synthetic} onChange={(v) => set("ignore_synthetic", v)} />
        <Toggle label="Count input that wakes the screen" hint={isWindows ? "Turning this off relies on Windows reporting the display." : "Turning this off relies on GNOME."} checked={c.count_wake_input} onChange={(v) => set("count_wake_input", v)} />
        <Toggle label="Lock the screen when arming" hint="Locks every time protection is turned on." checked={c.auto_lock} onChange={(v) => set("auto_lock", v)} />
        {c.auto_lock && <div className="sub">
          <Field label="When to lock" hint={c.grace_secs === 0 ? "With no grace period it locks immediately." : c.lock_after_grace ? "The screen stays unlocked during the grace period." : "Safer: nobody can use the computer during the grace period."}>
            <select value={c.grace_secs > 0 && c.lock_after_grace ? "grace" : "now"} disabled={c.grace_secs === 0} onChange={(e) => set("lock_after_grace", e.target.value === "grace")}>
              <option value="now">Immediately</option>
              <option value="grace">After the grace period</option>
            </select>
          </Field>
        </div>}
        <Toggle label="Lock the screen after activity is detected" hint={c.auto_lock ? "Already locked when arming, so this changes nothing while that is on." : "Disarming before the delay ends cancels it."} checked={c.lock_after_detect} onChange={(v) => set("lock_after_detect", v)} />
        {c.lock_after_detect && <div className="sub">
          <Field label="Delay before locking (seconds)" hint="0 locks at once."><Num value={c.lock_delay_secs} min={0} max={3600} onChange={(v) => set("lock_delay_secs", v)} /></Field>
        </div>}
      </div>

      <h2><Icon name="lock" />Arm when the screen locks</h2>
      <div className="card">
        <p className="mut">Protection turns on after the grace period. Unlocking does not turn it off: typing your password counts as activity, so disarm from your phone before you touch the computer if you want to return quietly.</p>
        <Toggle label="Arm when I lock the screen" hint={`${superKey}+L or the lock button.`} checked={c.arm_on_lock} onChange={(v) => set("arm_on_lock", v)} />
        <Toggle label="Arm when the screen locks by itself" hint="After being idle. If you are still sitting there, your next movement sets off the alarm." checked={c.arm_on_idle_lock} onChange={(v) => set("arm_on_idle_lock", v)} />
      </div>

      <h2><Icon name="shield" />Lid, charger and connection</h2>
      <div className="card">
        <Toggle label="Alert when the lid is closed" hint="The computer stays awake while armed. Closed in a bag it can get hot and drain the battery." checked={c.lid_alert} onChange={(v) => set("lid_alert", v)} />
        {c.lid_alert && <div className="sub">
          <Field label="Minutes to stay awake with the lid closed" hint="0 stays awake until you disarm."><Num value={c.lid_awake_mins} min={0} max={10080} onChange={(v) => set("lid_awake_mins", v)} /></Field>
        </div>}
        <Toggle label="Alert when the charger is unplugged" checked={c.power_alert} onChange={(v) => set("power_alert", v)} />
        <Toggle label="Alert when the connection is lost" hint="Wi-Fi or internet. Your phone may not be reachable then: photos, alarm and lock still happen on this computer, and the phone is told when the connection returns." checked={c.network_alert} onChange={(v) => set("network_alert", v)} />
        <Toggle label="Warn me when the battery is low" hint="Your phone is told at 20% and at 10% while armed and not charging." checked={c.battery_alert} onChange={(v) => set("battery_alert", v)} />
      </div>

      <h2 data-setting="Ports and cables"><Icon name="sliders" />Ports and cables</h2>
      <div className="card">
        <p className="mut">For each one you switch on, choose plugged in or unplugged: only that one raises an alert. Whatever is already in when you arm is not reported, and several changes at once give one alert.</p>
        {PORTS.map(([id, key, name, label, about]) => {
          const on = c[`${key}_alert`];
          const missing = ports?.find((p) => p.id === id)?.supported === false;
          const alsoInput = id === "usb" && (c.profile === "sensitive" || (c.profile === "custom" && c.custom.device_changes));
          return (
            <Fragment key={id}>
              <Toggle label={label} hint={missing ? `${about} Not detected on this computer.` : about} checked={on} disabled={missing && !on}
                onChange={(v) => set(`${key}_alert`, v)} />
              {on && <div className="sub">
                <Field label={`${name}: raise an alert when`} hint={alsoInput ? "Your Detection profile also reacts to keyboards, mice and touchpads being connected or removed, whichever you choose here." : undefined}>
                  <select value={c[`${key}_trigger`]} onChange={(e) => set(`${key}_trigger`, e.target.value as PortTrigger)}>
                    <option value="plugged_in">Plugged in</option><option value="unplugged">Unplugged</option>
                  </select>
                </Field>
              </div>}
            </Fragment>
          );
        })}
      </div>

      <h2><Icon name="camera" />Evidence and notification</h2>
      <div className="card">
        <Toggle label="Use the camera" hint="Only while armed, after activity. No sound is recorded. With it off, phones still get a text alert." checked={c.photo_enabled} onChange={(v) => set("photo_enabled", v)} />
        {c.photo_enabled && <div className="sub">
          <Field label="Capture" hint={c.capture_mode === "video" ? "Records from the first activity until you disarm." : "Still pictures from the first activity, until you disarm."}>
            <select value={c.capture_mode} onChange={(e) => set("capture_mode", e.target.value as Config["capture_mode"])}>
              <option value="photo">Take pictures</option><option value="video">Record video</option>
            </select>
          </Field>
          {c.capture_mode === "photo" && <div className="sub">
            <Field label="Number of pictures">
              <select value={c.photo_count} onChange={(e) => set("photo_count", Number(e.target.value))}>
                {[...new Set([0, 1, 3, 5, 10, 20, 50, 100, c.photo_count])].sort((x, y) => x - y).map((n) => <option key={n} value={n}>{n === 0 ? "Until disarmed" : n}</option>)}
              </select>
            </Field>
            {c.photo_count !== 1 && <Field label="Time between pictures (seconds)" hint="2 to 3600.">
              <Num value={c.photo_interval_secs} min={2} max={3600} onChange={(v) => set("photo_interval_secs", v)} />
            </Field>}
          </div>}
          <Field label="Camera">
            <select value={c.camera_path ?? ""} onChange={(e) => set("camera_path", e.target.value || null)}>
              <option value="">Automatic</option>
              {cameras?.map((x) => <option key={x.path} value={x.path}>{x.name} ({x.path}){x.busy ? ", in use" : ""}</option>)}
            </select>
          </Field>
          <Field label="Quality">
            <select value={c.quality} onChange={(e) => set("quality", e.target.value as Config["quality"])}>
              <option value="low">640 × 480</option><option value="medium">1280 × 720</option><option value="high">1920 × 1080</option>
            </select>
          </Field>
          <Toggle label="Alert when the camera view is blocked" hint="While armed, a picture is checked every few seconds, so the camera light blinks. Turning the lights off can also raise it." checked={c.block_alert} onChange={(v) => set("block_alert", v)} />
          <Toggle label="Send media live to phones" hint={!c.remote_notify ? "Nothing is sent while “Notify paired phones” is off." : "Over your local network only. Pictures are sent as they are taken; video arrives in 30 second parts."} checked={c.live_media} onChange={(v) => set("live_media", v)} />
        </div>}
        <Toggle label="Tell me about my phones" hint="A notification here when something happens to a phone that is protecting itself, or it goes quiet. Not shown while this computer is armed." checked={c.phone_watch} onChange={(v) => set("phone_watch", v)} />
        <Toggle label="Notify paired phones" checked={c.remote_notify} onChange={(v) => set("remote_notify", v)} />
      </div>

      <h2><Icon name="camera" />Save folder</h2>
      <div className="card">
        <p>Photos and videos are saved in <code>your home folder</code>, inside <code>NosySnooper/Photos</code> and <code>NosySnooper/Videos</code>. Copies from your phones go to <code>NosySnooper/Phones</code>. A series of pictures gets its own folder, named after the date and time activity began.</p>
        <p className="mut">These are ordinary files. Anyone using your account can open or delete them.</p>
        <Field label="Storage limit" hint={space ? `Used: ${size(space.used)}${space.free === null ? "" : `. Free on disk: ${size(space.free)}`}. Capture stops at the limit; nothing old is deleted.` : "Capture stops at the limit; nothing old is deleted."}>
          <select value={c.storage_limit_mb} onChange={(e) => set("storage_limit_mb", Number(e.target.value))}>
            {[...new Set([0, 500, 1000, 2000, 5000, 10000, 20000, c.storage_limit_mb])].sort((x, y) => x - y).map((n) => <option key={n} value={n}>{n === 0 ? "No limit" : n < 1000 ? `${n} MB` : `${n / 1000} GB`}</option>)}
          </select>
        </Field>
        <button className="btn" onClick={() => openSaved(notify)}>Open folder</button>
      </div>

      <h2><Icon name="bell" />Alarms</h2>
      <p className="mut">An alarm sounds until you disarm protection.</p>
      <div className="card">
        <Toggle label="Alarm on this computer" checked={c.pc_alarm} onChange={(v) => set("pc_alarm", v)} />
        <Toggle label="Alarm on paired phones" hint={c.phone_alarm && !c.remote_notify ? "Phones will not ring while “Notify paired phones” is off." : undefined} checked={c.phone_alarm} onChange={(v) => set("phone_alarm", v)} />
        <SoundSettings config={c} status={status} set={patch} refresh={refresh} notify={notify} />
        <Field label={`Volume (${c.volume}%)`} hint="The computer is set to this while the alarm sounds, then put back.">
          <input type="range" min={0} max={100} value={c.volume} onChange={(e) => set("volume", Number(e.target.value))} />
        </Field>
        <Toggle label="Keep the alarm unmuted" hint="Undoes mute, lower volume and headphones while the alarm sounds, also when locked or with the lid closed." checked={c.keep_unmuted} onChange={(v) => set("keep_unmuted", v)} />
        <Field label="Delay before sounding (seconds)" hint="For the alarm on this computer. 0 sounds immediately."><Num value={c.alarm_start_delay_secs} min={0} max={60} onChange={(v) => set("alarm_start_delay_secs", v)} /></Field>
        <div className="cta">
          <button className={status.phone_test ? "btn danger on" : "btn"} onClick={() => attempt(notify, async () => {
            if (status.phone_test) {
              await call("stop_phone_test");
              notify("Phone test stopped.");
            } else {
              const { ringing } = await call<{ ringing: boolean }>("test_remote");
              notify(ringing ? "Test alarm sent to your phones." : "Test notification sent. Check your phone.");
            }
            refresh();
          })}>{status.phone_test ? "Stop phone test" : "Send a test to phones"}</button>
        </div>
        {status.phone_test && <p className="mut" role="status">Phones ring for this test. It stops by itself after 30 seconds.</p>}
      </div>
    </>
  );
}

export function Settings({ notify, onUninstall }: { notify: Notify; onUninstall: () => void }) {
  const { config: c, set, refresh } = useLive(notify);
  if (!c) return <p className="mut">Loading…</p>;
  return (
    <>
      <h1>Settings</h1>
      <p className="lead">Changes are saved as you make them.</p>

      <h2>Change PIN</h2>
      <PinForm notify={notify} />

      <h2>This computer</h2>
      <div className="card">
        <Field label="Name shown on your phone"><Text value={c.device_name} maxLength={64} onChange={(v) => set("device_name", v)} problem={(v) => (v ? "" : "Enter a name.")} /></Field>
        <Toggle label="Start in the background when I log in" hint="Starts the background service and its tray icon. Protection stays inactive until you arm it." checked={c.start_on_login} onChange={(v) => set("start_on_login", v)} />
        <Field label="Keep incidents for (days)" hint="0 keeps them until you delete them. Incidents with an unread summary are kept."><Num value={c.retention_days} min={0} max={3650} onChange={(v) => set("retention_days", v)} /></Field>
      </div>

      <h2>Keyboard shortcuts</h2>
      <Shortcuts config={c} saved={refresh} notify={notify} />

      <h2>Network</h2>
      <div className="card">
        <Toggle label="Local network access" hint="Encrypted, and only paired phones are answered." checked={c.lan_enabled} onChange={(v) => set("lan_enabled", v)} />
        <Field label="Port" hint="1024 to 65535."><Num value={c.lan_port} min={1024} max={65535} onChange={(v) => set("lan_port", v)} /></Field>
        <Field label="Relay address" hint="For phones away from home. Set it before pairing."><Text value={c.relay_url ?? ""} placeholder="https://relay.example.com" onChange={(v) => set("relay_url", v || null)}
          problem={(v) => (!v || /^(https:\/\/|http:\/\/(127\.0\.0\.1|localhost))/.test(v) ? "" : "The address must start with https://")} /></Field>
        <Field label="Relay secret"><Text type="password" value={c.relay_secret ?? ""} onChange={(v) => set("relay_secret", v || null)} /></Field>
      </div>

      <h2>Reset to defaults</h2>
      <ResetDefaults notify={notify} done={refresh} />

      <h2>Uninstall</h2>
      <div className="card">
        <p>Removes NosySnooper from this computer. Needs your PIN{isWindows ? "" : " and an administrator password"}.</p>
        <button className="btn danger" onClick={onUninstall}>Uninstall NosySnooper…</button>
      </div>
    </>
  );
}

function PinForm({ notify }: { notify: Notify }) {
  const [f, setF] = useState({ current: "", next: "", again: "" });
  const [code, setCode] = useState<string | null>(null);
  const input = (k: keyof typeof f, label: string) => (
    <Field label={label}><input type="password" value={f[k]} autoComplete="off" maxLength={64} onChange={(e) => setF({ ...f, [k]: e.target.value })} /></Field>
  );
  const submit = () => attempt(notify, async () => {
    if (!f.current) throw new Error("Enter your current PIN.");
    if (f.next.length < 4) throw new Error("The new PIN needs at least 4 characters.");
    if (f.next !== f.again) throw new Error("The two new PINs do not match.");
    const r = await call<{ recovery_code: string }>("set_pin", { new: f.next, current: f.current });
    signIn(f.next);
    setCode(r.recovery_code);
    setF({ current: "", next: "", again: "" });
    notify("PIN changed.");
  });
  return (
    <form className="card" onSubmit={(e) => { e.preventDefault(); submit(); }}>
      {input("current", "Current PIN")}
      {input("next", "New PIN")}
      {input("again", "New PIN again")}
      <div className="cta"><button className="btn pri">Change PIN</button></div>
      {code && <div className="note warn">Write down your new recovery code now. The old one no longer works.<p className="digits">{code}</p>
        <button type="button" className="link" onClick={() => setCode(null)}>I have saved it</button></div>}
    </form>
  );
}
