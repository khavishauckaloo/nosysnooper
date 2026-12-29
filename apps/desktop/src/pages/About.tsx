import { isWindows } from "../os";
import { type Status } from "../api";
import { Logo, usePoll, when } from "../ui";

interface Diagnostics { input: { ok: boolean; detail: string }; os: string; desktop: string; session: string; data_dir: string; log: string[] }

export default function About({ status }: { status: Status }) {
  const d = usePoll<Diagnostics>("diagnostics", 5000).data;
  return (
    <>
      <h1>About</h1>
      <p><Logo /></p>
      <p className="tagline">Catches the nosy ones.</p>
      <p className="lead">NosySnooper {status.version}. Built by Khavish Auckaloo. Apache License 2.0.</p>
      <div className="card">
        <dl>
          <div><dt>Input service</dt><dd>{d ? `${d.input.ok ? "Working" : "Problem"}: ${d.input.detail}` : "Checking…"}</dd></div>
          <div><dt>System</dt><dd>{d?.os}</dd></div>
          <div><dt>Desktop</dt><dd>{d?.desktop} ({d?.session})</dd></div>
          <div><dt>Data folder</dt><dd>{d?.data_dir}</dd></div>
        </dl>
      </div>
      <h2>Troubleshooting</h2>
      <ul className="help">
        {isWindows ? <>
          <li>Service not running: open NosySnooper again, or sign out and in.</li>
          <li>Camera not found or refused: in Windows Settings, Privacy and security, Camera, let desktop apps use the camera.</li>
          <li>No notifications: check that Do not disturb is off and NosySnooper is allowed under Settings, System, Notifications.</li>
        </> : <>
          <li>Input permission problem: <code>sudo usermod -aG nosysnooper $USER</code>, then log out and in.</li>
          <li>Input service stopped: <code>sudo systemctl restart nosysnooper-input</code></li>
          <li>Service logs: <code>journalctl --user -u nosysnooperd</code></li>
        </>}
        <li>Camera busy: a video call is using it. Incidents are still recorded and sent without a photo.</li>
      </ul>
      <h2>Recent log</h2>
      <pre className="log">{d?.log.slice(-60).reverse().map((l) => {
        const [t, ...rest] = l.split(" ");
        return `${when(Number(t))}  ${rest.join(" ")}\n`;
      })}</pre>
    </>
  );
}
