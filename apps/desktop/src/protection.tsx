import { useEffect, useState } from "react";
import { type Status } from "./api";

/** Whole seconds left of the grace period, counted down smoothly between readings. */
export function useCountdown(status: Status | null) {
  const left = status?.grace_remaining_ms ?? 0;
  const [now, setNow] = useState(() => performance.now());
  const [end, setEnd] = useState(0);
  // A new reading moves the end, even when it repeats the last number.
  useEffect(() => { setEnd(performance.now() + left); setNow(performance.now()); }, [status, left]);
  const running = left > 0;
  useEffect(() => {
    if (!running) return;
    const t = setInterval(() => setNow(performance.now()), 100);
    return () => clearInterval(t);
  }, [running]);
  return running ? Math.max(0, Math.ceil((end - now) / 1000)) : 0;
}

/** The one wording of where protection stands, used on every screen. */
export function protectionLine(status: Status, seconds: number): { tone: "off" | "wait" | "on"; text: string } {
  const name = status.state.name;
  if (name === "disarmed") return { tone: "off", text: "Protection is inactive" };
  if (name === "arming") return { tone: "wait", text: "Protection is starting" };
  if (status.grace_remaining_ms > 0 && seconds > 0) {
    return { tone: "wait", text: `Protection starting in ${seconds} ${seconds === 1 ? "second" : "seconds"}` };
  }
  if (name === "degraded") return { tone: "wait", text: "Protection is not fully active" };
  return { tone: "on", text: "Protection is active" };
}

export function ProtectionState({ status }: { status: Status }) {
  const { tone, text } = protectionLine(status, useCountdown(status));
  // A countdown is not read out every second.
  return <p className={`state ${tone}`} role="status" aria-live={tone === "wait" ? "off" : "polite"}>{text}</p>;
}
