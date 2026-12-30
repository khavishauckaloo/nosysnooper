import { useEffect, useState } from "react";
import QRCode from "qrcode";
import { call, type Devices as List } from "../api";
import { Confirm } from "../dialogs";
import { guardLine } from "../labels";
import { Check, Icon, Toggle, attempt, usePoll, useSelection, useView, when, type Notify } from "../ui";

interface Pairing { stage: "idle" | "waiting" | "confirm" | "approved"; name?: string; confirm?: string; ip?: string; mac?: string; replaces?: string | null }

export default function Devices({ notify }: { notify: Notify }) {
  const { data, error, refresh } = usePoll<List>("devices", 1000);
  const [f, setF] = useState({ text: "", order: "new", show: "all" });
  const { view, toggle } = useView("devices");
  const all = data?.devices ?? [];
  const online = (d: { last_seen_ms: number }) => Date.now() - d.last_seen_ms < 40000;
  const shown = all
    .filter((d) => d.name.toLowerCase().includes(f.text.trim().toLowerCase()))
    .filter((d) => f.show === "all" || (f.show === "connected" ? online(d) : f.show === "offline" ? !online(d) : f.show === "on" ? d.notify : !d.notify))
    .sort((a, b) => f.order === "new" ? b.added_ms - a.added_ms : f.order === "old" ? a.added_ms - b.added_ms : a.name.localeCompare(b.name));
  const sel = useSelection(shown.map((d) => d.id));
  const [ask, setAsk] = useState<{ question: string; yes: string; run: () => void } | null>(null);
  const [qr, setQr] = useState<{ image: string; uri: string } | null>(null);

  const start = () => attempt(notify, async () => {
    const { uri } = await call<{ uri: string }>("pair_start");
    setQr({ uri, image: await QRCode.toDataURL(uri, { margin: 2, width: 260 }) });
  });

  return (
    <div className="fill">
      <h1>Devices</h1>
      <p className="lead">Phones that receive incidents from this computer, and can protect themselves.</p>
      {error && <p className="note error" role="alert">{error.message}</p>}
      {data?.error && <p className="note error" role="alert">{data.error}</p>}
      {data && !data.port && !data.error && <p className="note warn">Local network access is off, so phones cannot pair. Turn it on in Settings.</p>}
      <div className="filters">
        {!qr && <button className="btn pri" onClick={start} disabled={!data?.port}><Icon name="phone" />Pair a phone</button>}
        <input type="search" aria-label="Search devices" placeholder="Search devices by name" value={f.text} onChange={(e) => setF({ ...f, text: e.target.value })} />
        <select aria-label="Order" value={f.order} onChange={(e) => setF({ ...f, order: e.target.value })}>
          <option value="new">Newest added first</option><option value="old">Oldest added first</option><option value="name">Name, A to Z</option>
        </select>
        <select aria-label="Show" value={f.show} onChange={(e) => setF({ ...f, show: e.target.value })}>
          <option value="all">All devices</option><option value="connected">Connected</option><option value="offline">Not connected</option>
          <option value="on">Receiving incidents</option><option value="off">Not receiving</option>
        </select>
      </div>
      {!!all.length && (
        <div className="bulk">
          <label><Check label="Select all" checked={sel.allOn} onChange={sel.all} /> Select all ({shown.length})</label>
          {toggle}
          {sel.selected.length > 0 && (
            <button className="btn danger" onClick={() => setAsk({ question: `Remove ${sel.selected.length} device(s)? They will stop receiving incidents.`, yes: "Remove",
              run: () => attempt(notify, async () => { await call("remove_devices", { ids: sel.selected }); notify("Devices removed."); sel.all(false); await refresh(); }) })}>
              Remove {sel.selected.length} selected
            </button>
          )}
        </div>
      )}
      <div className="scroll">
        {qr && <PairPanel qr={qr} notify={notify} close={() => { setQr(null); refresh(); }} />}
        <ul className={view === "grid" ? "list tiles" : "list"}>
          {shown.map((d, n) => (
            <li key={d.id} className="card" data-setting={`device-${d.id}`}>
              <h3><Check label={`Select ${d.name}`} checked={sel.has(d.id)} onChange={(v) => sel.toggle(d.id, v)} />{n + 1}. <Icon name="phone" />{d.name}</h3>
              <p className="mut">Paired {when(d.added_ms)}. {online(d) ? "Connected." : d.last_seen_ms ? `Last seen ${when(d.last_seen_ms)}.` : "Not seen yet."}</p>
              <dl className="addresses">
                <div><dt>IP address</dt><dd>{d.ip || "Not available"}</dd></div>
                <div><dt>MAC address</dt><dd>{d.mac || "Not available"}</dd></div>
              </dl>
              {d.guard && <>
                <p className={`state ${guardLine(d.guard)!.tone}`} role="status">Phone protection: {guardLine(d.guard)!.text}</p>
                {d.guard.battery !== null && <p className="mut">Battery {d.guard.battery}%{d.guard.charging && ", charging"}. Last heard {when(d.guard.heard_ms)}.</p>}
                {d.guard.rows.length > 0 && <details><summary>Choices on this phone</summary>
                  <dl className="response">{d.guard.rows.map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>
                  <p className="mut">Change them in the phone app.</p></details>}
              </>}
              <Toggle label="Send incidents to this phone" checked={d.notify}
                onChange={(v) => attempt(notify, async () => { await call("set_device_notify", { id: d.id, notify: v }); notify(v ? `${d.name} will receive incidents.` : `${d.name} will no longer receive incidents.`); await refresh(); })} />
              <button className="btn danger" onClick={() => setAsk({ question: `Remove ${d.name}? It will stop receiving incidents.`, yes: "Remove",
                run: () => attempt(notify, async () => { await call("remove_device", { id: d.id }); notify(`${d.name} removed.`); await refresh(); }) })}>Remove device</button>
            </li>
          ))}
          {data && !shown.length && !qr && <li className="mut">{all.length ? "No devices match." : "No phone paired yet."}</li>}
        </ul>
      </div>
      <Confirm ask={ask} close={() => setAsk(null)} />
    </div>
  );
}

function PairPanel({ qr, notify, close }: { qr: { image: string; uri: string }; notify: Notify; close: () => void }) {
  const p = usePoll<Pairing>("pair_status", 1000).data;
  useEffect(() => {
    if (p?.stage === "approved" || p?.stage === "idle") close();
  }, [p?.stage]); // eslint-disable-line react-hooks/exhaustive-deps

  const decide = (approve: boolean) => attempt(notify, async () => {
    const r = await call<{ name: string | null; replaced: boolean }>("pair_decide", { approve });
    if (!approve) notify("Pairing rejected. Nothing was added.");
    else if (r.replaced) notify(`${r.name} was already paired. Its entry was updated, not added twice.`);
    else notify(`${r.name} was paired.`);
  });
  const cancel = () => attempt(notify, async () => { await call("pair_cancel"); notify("Pairing cancelled."); close(); });

  return (
    <div className="card pair">
      {p?.stage === "confirm" ? (
        <>
          <h3>Is this your phone?</h3>
          <p><b>{p.name}</b> wants to receive your incidents. Check that it shows the same number.</p>
          <p className="digits">{p.confirm}</p>
          <p className="mut">IP address: {p.ip || "Not available"}<br />MAC address: {p.mac || "Not available"}</p>
          {p.replaces && <p className="note warn" role="status">This phone is already paired as {p.replaces}. Approving updates that entry.</p>}
          <div className="cta">
            <button className="btn pri" onClick={() => decide(true)}>Numbers match, pair</button>
            <button className="btn danger" onClick={() => decide(false)}>Reject</button>
          </div>
        </>
      ) : (
        <>
          <img src={qr.image} alt="Pairing QR code" width={260} height={260} />
          <div>
            <h3>Scan with your phone</h3>
            <p>Install the NosySnooper app, tap Scan code in it and point the phone at this code. Both must be on the same network. The code expires in 5 minutes.</p>
            <details><summary>Cannot scan? Paste this link into the app</summary><code>{qr.uri}</code></details>
            <button className="btn" onClick={cancel}>Cancel</button>
          </div>
        </>
      )}
    </div>
  );
}
