export type PortTrigger = "plugged_in" | "unplugged";
export interface PortState { id: string; supported: boolean; connected: string[] }
import { invoke, isTauri } from "@tauri-apps/api/core";

export type State =
  | { name: "disarmed" | "arming" | "armed" | "triggered" | "alerting" }
  | { name: "degraded"; reason: string };

export interface Status {
  state: State; armed_at: number | null; grace_remaining_ms: number; devices_watched: number;
  warnings: string[]; open_shortcut: string; alarm_active: boolean; pin_set: boolean; version: string;
  recording: boolean; taking_pictures: boolean; testing: string | null; save_dir: string; test_alarm: boolean; phone_test: string | null; sound_problem: string | null;
}

export interface Config {
  device_name: string; profile: "standard" | "sensitive" | "custom";
  custom: { keys: boolean; clicks: boolean; motion: boolean; scroll: boolean; touch: boolean; device_changes: boolean };
  grace_secs: number; ready_sound: boolean; motion_threshold: number; ignore_synthetic: boolean;
  count_wake_input: boolean; auto_lock: boolean; lock_after_grace: boolean; lid_alert: boolean; lid_awake_mins: number; power_alert: boolean; usb_alert: boolean; usb_trigger: PortTrigger; display_alert: boolean; display_trigger: PortTrigger; headphone_alert: boolean; headphone_trigger: PortTrigger; cable_alert: boolean; cable_trigger: PortTrigger; sdcard_alert: boolean; sdcard_trigger: PortTrigger; typec_alert: boolean; typec_trigger: PortTrigger; network_alert: boolean; lock_after_detect: boolean; lock_delay_secs: number; arm_on_lock: boolean; arm_on_idle_lock: boolean; battery_alert: boolean; keep_unmuted: boolean; photo_enabled: boolean; capture_mode: "photo" | "video"; photo_interval_secs: number; photo_count: number; live_media: boolean; storage_limit_mb: number;
  camera_path: string | null;
  quality: "low" | "medium" | "high"; retention_days: number; pc_alarm: boolean; phone_alarm: boolean;
  remote_notify: boolean; phone_watch: boolean; sound: "siren" | "beep" | "chime"; custom_sound: string; volume: number; alarm_start_delay_secs: number;
  start_on_login: boolean;
  lan_enabled: boolean; open_shortcut: string; arm_shortcut: string; arm_notice: boolean; block_alert: boolean; lan_port: number; relay_url: string | null; relay_secret: string | null;
}

export interface Camera { path: string; name: string; busy: boolean }

export interface Delivery { device_id: string; status: "pending" | "relayed" | "acked"; attempts: number; last_error: string | null }

export interface Incident {
  id: string; kind: "interaction" | "diagnostic"; at_ms: number; device_name: string; trigger: string; source: string; detail: string;
  media: "" | "photo" | "video"; files: string[];
  capture: { status: "pending" | "captured" | "recording" | "disabled" } | { status: "failed"; reason: string };
  alarm: "disabled" | "pending" | "sounded" | "cancelled" | "failed";
  phone_alarm: boolean; repeats: number; notes: string; acknowledged: boolean; deliveries: Delivery[];
  folder: string; done_files: number; media_secs: number; alarm_at_ms: number; disarmed_at_ms: number; problems: string[];
  /** The phone it happened to, or empty for this computer. */
  phone: string; expected_files: number;
}

export interface Device { id: string; name: string; added_ms: number; last_seen_ms: number; notify: boolean; ip: string; mac: string; guard?: Guard | null }
/** A phone's own protection, as it last said. */
export interface Guard {
  state: "off" | "starting" | "on" | "alarm" | "private"; since_ms: number; starts_in_ms: number; battery: number | null; charging: boolean;
  trigger: string; rows: [string, string][]; heard_ms: number; lost: boolean;
}
export interface Devices { devices: Device[]; port: number | null; error: string | null }

interface Reply { ok: boolean; data?: unknown; error?: string; code?: string }

export class ApiError extends Error {
  constructor(message: string, readonly code: string) { super(message); }
}

async function send(request: Record<string, unknown>): Promise<Reply> {
  if (isTauri()) return invoke<Reply>("ipc", { request });
  const r = await fetch("/__ipc", { method: "POST", headers: { "x-nosysnooper": "dev" }, body: JSON.stringify(request) });
  if (!r.ok) throw new ApiError("The NosySnooper service is not running.", "offline");
  return r.json();
}

// The PIN given at sign-in, held in memory only and forgotten on lock.
let sessionPin: string | null = null;
let onRefused: () => void = () => {};
export const signIn = (pin: string) => { sessionPin = pin; };
export const signOut = () => { sessionPin = null; };
/** Called if the service stops accepting the PIN, for instance after it was changed elsewhere. */
export const setRefusedHandler = (f: () => void) => { onRefused = f; };

/** Runs a command with the signed-in PIN. A `pin` argument overrides it. */
export async function call<T = unknown>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  let reply: Reply;
  try {
    reply = await send({ cmd, ...(sessionPin ? { pin: sessionPin } : {}), ...args });
  } catch (e) {
    throw e instanceof ApiError ? e : new ApiError(String(e), "offline");
  }
  if (reply.ok) return reply.data as T;
  if (cmd !== "verify_pin" && cmd !== "set_pin" && sessionPin && (reply.code === "pin_wrong" || reply.code === "pin_required")) {
    signOut();
    onRefused();
  }
  throw new ApiError(reply.error ?? "Something went wrong", reply.code ?? "error");
}
