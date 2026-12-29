import { PinReset } from "./os";
import { useState, type ReactNode } from "react";
import { call, signIn, type ApiError, type Status } from "./api";
import { Logo, type Notify } from "./ui";
import { ProtectionState } from "./protection";

/** The first screens: nothing else is shown until the PIN is given. */
function Frame({ title, lead, children }: { title: string; lead: string; children: ReactNode }) {
  return (
    <main className="lockscreen">
      <Logo />
      <p className="tagline">Catches the nosy ones.</p>
      <h1>{title}</h1>
      <p className="lead">{lead}</p>
      {children}
    </main>
  );
}

const Pin = ({ label, value, onChange, focus, text }: { label: string; value: string; onChange: (v: string) => void; focus?: boolean; text?: boolean }) => (
  <label><span>{label}</span><input type={text ? "text" : "password"} autoComplete="off" autoFocus={focus} value={value} maxLength={64} onChange={(e) => onChange(e.target.value)} /></label>
);

function checkNew(next: string, again: string) {
  if (next.length < 4) return "Use at least 4 characters.";
  if (next !== again) return "The two PINs do not match.";
  return "";
}

/** Shown once, after a PIN is created or reset. */
export function RecoveryCode({ code, done }: { code: string; done: () => void }) {
  const [kept, setKept] = useState(false);
  return (
    <Frame title="Your recovery code" lead="Write it down and keep it away from this computer. It resets a forgotten PIN and is not shown again.">
      <p className="digits">{code}</p>
      <label className="agree"><input type="checkbox" className="check" checked={kept} onChange={(e) => setKept(e.target.checked)} /> I have saved this code</label>
      <button className="btn pri" disabled={!kept} onClick={done}>Continue</button>
    </Frame>
  );
}

export function Setup({ notify, created }: { notify: Notify; created: (code: string) => void }) {
  const [next, setNext] = useState("");
  const [again, setAgain] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const submit = async () => {
    const problem = checkNew(next, again);
    if (problem) return setError(problem);
    setBusy(true);
    try {
      const r = await call<{ recovery_code: string }>("set_pin", { new: next });
      signIn(next);
      notify("PIN created.");
      created(r.recovery_code);
    } catch (e) {
      setError((e as ApiError).message);
      setBusy(false);
    }
  };
  return (
    <Frame title="Create your PIN" lead="NosySnooper needs a PIN before it can be used. You will enter it to open the app and to disarm protection.">
      <form onSubmit={(e) => { e.preventDefault(); submit(); }}>
        <Pin label="New PIN" value={next} onChange={setNext} focus />
        <Pin label="New PIN again" value={again} onChange={setAgain} />
        {error && <p className="note error" role="alert">{error}</p>}
        <button className="btn pri" disabled={busy || !next || !again}>Create PIN</button>
      </form>
    </Frame>
  );
}

export function Login({ status, notify, unlocked, reset }: { status: Status; notify: Notify; unlocked: () => void; reset: (code: string) => void }) {
  const [forgot, setForgot] = useState(false);
  const [pin, setPin] = useState("");
  const [f, setF] = useState({ recovery: "", next: "", again: "" });
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const protecting = status.state.name !== "disarmed";

  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    setError("");
    try {
      await action();
    } catch (e) {
      setError((e as ApiError).message);
      setPin("");
      setBusy(false);
    }
  };
  const login = () => run(async () => {
    await call("verify_pin", { pin });
    signIn(pin);
    notify("Unlocked.");
    unlocked();
  });
  const recover = () => {
    const problem = checkNew(f.next, f.again);
    if (problem) return setError(problem);
    run(async () => {
      const r = await call<{ recovery_code: string }>("set_pin", { new: f.next, recovery: f.recovery });
      signIn(f.next);
      notify("PIN reset.");
      reset(r.recovery_code);
    });
  };

  return (
    <Frame title={forgot ? "Reset your PIN" : "NosySnooper is locked"}
      lead={forgot ? "Enter your recovery code and choose a new PIN." : "Enter your PIN to continue."}>
      <ProtectionState status={status} />
      {protecting && <p className="note">Enter your PIN, then disarm protection to stop monitoring.</p>}
      {forgot ? (
        <form onSubmit={(e) => { e.preventDefault(); recover(); }}>
          <Pin label="Recovery code" value={f.recovery} onChange={(v) => setF({ ...f, recovery: v })} focus text />
          <Pin label="New PIN" value={f.next} onChange={(v) => setF({ ...f, next: v })} />
          <Pin label="New PIN again" value={f.again} onChange={(v) => setF({ ...f, again: v })} />
          {error && <p className="note error" role="alert">{error}</p>}
          <button className="btn pri" disabled={busy || !f.recovery || !f.next || !f.again}>Reset PIN</button>
          <p className="mut">No recovery code? To clear the PIN, <PinReset />, then create a new PIN here.</p>
        </form>
      ) : (
        <form onSubmit={(e) => { e.preventDefault(); login(); }}>
          <Pin label="PIN" value={pin} onChange={setPin} focus />
          {error && <p className="note error" role="alert">{error}</p>}
          <button className="btn pri" disabled={busy || !pin}>Unlock</button>
        </form>
      )}
      <button className="link" onClick={() => { setForgot(!forgot); setError(""); setBusy(false); }}>{forgot ? "Back to sign in" : "Forgot PIN?"}</button>
    </Frame>
  );
}
