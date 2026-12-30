import type { Device, Guard, Incident } from "./api";

const TRIGGERS: Record<string, string> = {
  key: "Key press", click: "Mouse click", motion: "Mouse movement", scroll: "Scrolling", touch: "Touch",
  device_added: "Device connected", device_removed: "Device disconnected",
  input_lost: "Input detection stopped", input_restored: "Input detection restored", suspended: "Computer suspended",
  interrupted: "Protection interrupted", service_stopped: "Service stopped", rearm_failed: "Could not arm",
  pin_reset: "PIN reset", test: "Test alert",
  lid_closed: "Lid closed", charger_unplugged: "Charger unplugged", camera_blocked: "Camera view blocked", usb_plugged: "USB device plugged in", usb_unplugged: "USB device unplugged",
  display_plugged: "Screen cable plugged in", display_unplugged: "Screen cable unplugged",
  headphones_plugged: "Headphones plugged in",
  cable_plugged: "Network cable plugged in", cable_unplugged: "Network cable unplugged",
  sd_card_plugged: "SD card inserted", sd_card_unplugged: "SD card removed",
  type_c_plugged: "Type-C device plugged in", type_c_unplugged: "Type-C device unplugged",
  connection_lost: "Connection lost", battery_low: "Battery low",
  volume_button: "Volume button pressed", screen_on: "Screen turned on", phone_unlocked: "Phone unlocked", phone_touched: "Screen touched",
  phone_moved: "Phone moved", out_of_pocket: "Taken out of a pocket or bag", wrong_unlock: "Wrong screen lock attempt",
  headphones_unplugged: "Headphones unplugged", sim_removed: "SIM card removed", flight_mode: "Flight mode turned on",
  wifi_lost: "Wi-Fi lost", bluetooth_lost: "Bluetooth lost", phone_restarted: "Phone restarted while protected",
  phone_interrupted: "Phone protection interrupted", phone_lost: "Lost contact with the phone",
};
export const SOURCES: [string, string][] = [
  ["keyboard", "Keyboard"], ["mouse", "Mouse"], ["touchpad", "Touchpad / trackpad"], ["touchscreen", "Touchscreen"],
  ["tablet", "Pen tablet"], ["other", "Other"],
];
export const sourceLabel = (s: string) => SOURCES.find(([v]) => v === s)?.[1] ?? "Other";
export const triggerLabel = (i: Incident) => TRIGGERS[i.trigger] ?? i.trigger;

export function captureLabel(i: Incident) {
  switch (i.capture.status) {
    case "captured": return i.media === "video" ? "Video recorded" : i.files.length > 1 ? `${i.files.length} photos captured` : "Photo captured";
    case "recording": return "Recording video…";
    case "pending": return "Using the camera…";
    case "disabled": return i.kind === "diagnostic" ? "No photo or video" : "Camera off";
    case "failed": return `No photo or video: ${i.capture.reason}`;
  }
}

export function deliveryLabel(i: Incident) {
  const d = i.deliveries;
  if (!d.length) return "No phone notified";
  const got = d.filter((x) => x.status === "acked").length;
  if (got === d.length) return "Received by phone";
  if (got) return `Received by ${got} of ${d.length}`;
  if (d.some((x) => x.last_error)) return "Delivery failed, retrying";
  return d.some((x) => x.status === "relayed") ? "Sent to relay, not yet received" : "Waiting for phone";
}

/** One line on a phone's own protection, or null if it never said. */
export function guardLine(g: Guard | null | undefined): { tone: "idle" | "wait" | "on" | "bad"; text: string } | null {
  if (!g) return null;
  if (g.lost) return { tone: "bad", text: "Lost contact while protected" };
  switch (g.state) {
    case "starting": return { tone: "wait", text: `Protection starting in ${Math.ceil(g.starts_in_ms / 1000)} s` };
    case "on": return { tone: "on", text: "Protected" };
    case "alarm": return { tone: "bad", text: `Intruder alert${g.trigger ? `: ${TRIGGERS[g.trigger] ?? g.trigger}` : ""}` };
    case "private": return { tone: "idle", text: "Protection not shared" };
    default: return { tone: "idle", text: "Not protected" };
  }
}
/** Phones that need looking at now. */
export const alarming = (d: Device) => !!d.guard && (d.guard.lost || d.guard.state === "alarm");

export const baseName = (path: string) => path.slice(Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\")) + 1);

export function duration(secs: number) {
  if (secs < 120) return `${secs} second${secs === 1 ? "" : "s"}`;
  return `${Math.floor(secs / 60)} min ${secs % 60} s`;
}

/** What the camera collected, in one sentence. */
export function evidenceSummary(i: Incident) {
  const n = i.files.length;
  if (i.media === "photo" && n) return n === 1 ? "1 picture taken" : `${n} pictures taken in ${duration(i.media_secs)}`;
  if (i.media === "video" && n) {
    if (i.capture.status === "recording") return "Video is being recorded";
    return `Video recorded, ${duration(i.media_secs)}${n > 1 ? `, in ${n} parts` : ""}`;
  }
  if (i.capture.status === "disabled") return "Camera off: no picture or video";
  if (i.capture.status === "pending") return "Saving…";
  return "No picture or video was saved";
}

/** How long the alarm on this computer sounded, if it did. */
export function alarmLasted(i: Incident) {
  if (!i.alarm_at_ms || !i.disarmed_at_ms) return null;
  return duration(Math.max(0, Math.round((i.disarmed_at_ms - i.alarm_at_ms) / 1000)));
}
