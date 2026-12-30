// The screens, driven as a person would, against replies captured from the service.
import { act, cleanup, fireEvent, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import replies from "./replies.json";

// The app mounts itself, so its roots are kept here to be taken down again.
const roots = vi.hoisted(() => [] as { unmount: () => void }[]);
vi.mock("react-dom/client", async (original) => {
  const real = await original<typeof import("react-dom/client")>();
  return { ...real, createRoot: (...args: Parameters<typeof real.createRoot>) => { const root = real.createRoot(...args); roots.push(root); return root; } };
});

type Reply = Record<string, unknown>;
let data: Record<string, any>;
let sent: Reply[];
let fail: Record<string, string>;

beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  data = structuredClone(replies) as Record<string, any>;
  sent = [];
  fail = {};
  location.hash = "";
  localStorage.clear();
  document.body.innerHTML = '<div id="root"></div>';
  window.scrollTo = () => {};
  Element.prototype.scrollIntoView = () => {};
  // jsdom has the dialog element but not its methods.
  HTMLDialogElement.prototype.showModal = function () { this.open = true; };
  HTMLDialogElement.prototype.close = function () { this.open = false; };
  vi.stubGlobal("fetch", async (_: string, init: { body: string }) => {
    const request = JSON.parse(init.body) as Reply;
    sent.push(request);
    const cmd = request.cmd as string;
    if (fail[cmd]) return Response.json({ ok: false, error: fail[cmd], code: "error" });
    if (cmd === "set_config") data.get_config = request.config;
    return Response.json({ ok: true, data: data[cmd] ?? (cmd === "set_pin" ? { recovery_code: "AAAA-BBBB" } : null) });
  });
});

afterEach(async () => {
  await act(async () => { roots.splice(0).forEach((root) => root.unmount()); });
  cleanup();
  vi.resetModules();
  vi.unstubAllGlobals();
});

const start = () => act(async () => { await import("../src/main"); });
const type = (label: string | RegExp, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } });
const press = (name: string | RegExp) => act(async () => { fireEvent.click(screen.getByRole("button", { name })); });
const sentCmd = (cmd: string) => sent.filter((r) => r.cmd === cmd);

async function signIn() {
  await start();
  await screen.findByText("NosySnooper is locked");
  type("PIN", "4821");
  await press("Unlock");
  await screen.findByText("Recent incidents");
}

async function open(page: string) {
  const link = document.querySelector(`.rail button[aria-label^="${page}"]`);
  if (!link) throw new Error(`no link to ${page}; showing: ${document.body.textContent!.slice(0, 200)}`);
  await act(async () => { fireEvent.click(link); });
}

const row = (name: string) => [...document.querySelectorAll("dl.response div")].find((d) => d.querySelector("dt")?.textContent === name)?.querySelector("dd")?.textContent;

test("first run creates a PIN and shows the recovery code once", async () => {
  data.status.pin_set = false;
  await start();
  await screen.findByText("Create your PIN");
  type("New PIN", "4821");
  type("New PIN again", "1111");
  await press("Create PIN");
  screen.getByText("The two PINs do not match.");
  type("New PIN again", "4821");
  await press("Create PIN");
  await screen.findByText("AAAA-BBBB");
  fireEvent.click(screen.getByRole("checkbox"));
  await press("Continue");
});

test("a wrong PIN stays locked, and a forgotten one can be reset", async () => {
  fail.verify_pin = "Wrong PIN.";
  await start();
  await screen.findByText("NosySnooper is locked");
  type("PIN", "0000");
  await press("Unlock");
  screen.getByText("Wrong PIN.");
  await press("Forgot PIN?");
  type("Recovery code", "AAAA-BBBB");
  type("New PIN", "12");
  type("New PIN again", "12");
  await press("Reset PIN");
  screen.getByText("Use at least 4 characters.");
  type("New PIN", "9999");
  type("New PIN again", "9999");
  await press("Reset PIN");
  expect(sentCmd("set_pin")[0]).toMatchObject({ new: "9999", recovery: "AAAA-BBBB" });
});

test("no service is shown as not protected", async () => {
  vi.stubGlobal("fetch", async () => new Response("", { status: 502 }));
  await start();
  await screen.findByText("Not protected");
});

test.each([
  [false, false, 10, "Off"],
  [false, true, 10, "Off"],
  [true, false, 10, "Immediately"],
  [true, true, 10, "After grace period"],
  [true, true, 0, "Immediately"],
])("the overview says when the screen locks: lock %s, after grace %s, grace %i", async (lock, later, grace, shown) => {
  Object.assign(data.get_config, { auto_lock: lock, lock_after_grace: later, grace_secs: grace });
  await signIn();
  await waitFor(() => expect(row("Lock screen")).toBe(shown));
});

test("the lock timing is offered with locking, and needs a grace period", async () => {
  Object.assign(data.get_config, { auto_lock: true, lock_after_grace: false, grace_secs: 10 });
  await signIn();
  await open("Protection");
  const choice = () => screen.queryByRole("combobox", { name: /When to lock/ }) as HTMLSelectElement | null;
  await waitFor(() => expect(choice()).not.toBeNull());
  expect(choice()!.disabled).toBe(false);
  await act(async () => { fireEvent.change(choice()!, { target: { value: "grace" } }); });
  expect((sentCmd("set_config").at(-1)!.config as Reply).lock_after_grace).toBe(true);
});

test("with no grace period the lock timing is greyed out", async () => {
  Object.assign(data.get_config, { auto_lock: true, lock_after_grace: true, grace_secs: 0 });
  await signIn();
  await open("Protection");
  const choice = await screen.findByRole("combobox", { name: /When to lock/ }) as HTMLSelectElement;
  expect([choice.disabled, choice.value]).toEqual([true, "now"]);
});

test("with locking off there is no lock timing", async () => {
  data.get_config.auto_lock = false;
  await signIn();
  await open("Protection");
  await screen.findByText("Lock the screen when arming");
  expect(screen.queryByRole("combobox", { name: /When to lock/ })).toBeNull();
});

test("arming locks the app, and a test does not", async () => {
  await signIn();
  data.status = { ...data.status, state: { name: "armed" }, testing: "sim-key" };
  await new Promise((r) => setTimeout(r, 700));
  screen.getByText("Recent incidents");
  data.status = { ...data.status, state: { name: "disarmed" }, testing: null };
  await new Promise((r) => setTimeout(r, 700));
  data.status = { ...data.status, state: { name: "armed" } };
  await screen.findByText("NosySnooper is locked", {}, { timeout: 3000 });
});

test("every page opens, and every control on it can be used", async () => {
  await signIn();
  for (const page of ["Incidents", "Phone incidents", "Messages", "Protection", "Devices", "Settings", "Check my setup", "Simulate Intruder", "Manual", "About", "Overview"]) {
    await open(page);
    await act(async () => { await new Promise((r) => setTimeout(r, 30)); });
    for (const box of [...document.querySelectorAll<HTMLInputElement>("main input[type=checkbox]:not(:disabled)")]) {
      await act(async () => { fireEvent.click(box); });
    }
    for (const list of [...document.querySelectorAll<HTMLSelectElement>("main select:not(:disabled)")]) {
      for (const option of [...list.options]) await act(async () => { fireEvent.change(list, { target: { value: option.value } }); });
    }
    for (const box of [...document.querySelectorAll<HTMLInputElement>('main input[type=text], main input[type=search], main input[type=range]')]) {
      await act(async () => { fireEvent.change(box, { target: { value: "7" } }); fireEvent.blur(box); });
    }
    for (const button of [...document.querySelectorAll<HTMLButtonElement>("main button:not(:disabled)")]) {
      if (button.isConnected) await act(async () => { fireEvent.click(button); });
    }
    expect(document.getElementById("root")!.textContent!.length).toBeGreaterThan(20);
  }
}, 60_000);

test("the phone test button stops the test while it runs", async () => {
  data.test_remote = { id: "t1", ringing: true };
  await signIn();
  await open("Protection");
  await press("Send a test to phones");
  expect(sentCmd("test_remote")).toHaveLength(1);
  await screen.findByText("Test alarm sent to your phones.");

  data.status = { ...data.status, phone_test: "t1" };
  const stop = await screen.findByRole("button", { name: "Stop phone test" }, { timeout: 3000 });
  expect(stop.className).toBe("btn danger on");
  screen.getByText(/stops by itself after 30 seconds/);
  await press("Stop phone test");
  expect(sentCmd("stop_phone_test")).toHaveLength(1);
  expect(sentCmd("test_remote")).toHaveLength(1);

  data.status = { ...data.status, phone_test: null };
  await screen.findByRole("button", { name: "Send a test to phones" }, { timeout: 3000 });
});

test("with phone alarms off only a notification is reported", async () => {
  data.test_remote = { id: "t2", ringing: false };
  await signIn();
  await open("Protection");
  await press("Send a test to phones");
  await screen.findByText("Test notification sent. Check your phone.");
});

test("a running phone test can be stopped from the overview", async () => {
  data.status = { ...data.status, phone_test: "t3" };
  await signIn();
  await screen.findByText(/A phone test is running/);
  await press("Click here to stop it");
  expect(sentCmd("stop_phone_test")).toHaveLength(1);
});

test("phone incidents have a section of their own", async () => {
  await signIn();
  await open("Incidents");
  expect(screen.queryByText(/Volume button pressed/)).toBeNull();
  await open("Phone incidents");
  screen.getByRole("heading", { name: "Phone incidents" });
  await screen.findByText(/Intruder alert: Volume button pressed, battery 71%/);
  expect(document.querySelectorAll("li.pick")).toHaveLength(1);
  await press(/^1?\.? ?.*Volume button pressed.*Test phone/);
  screen.getByText("2 of 3 files");
  screen.getByText("Phone alarm");
  expect(screen.queryByText("Input device")).toBeNull();
});

test("a phone's protection is shown and followed live", async () => {
  await signIn();
  await screen.findByText(/Test phone: Intruder alert: Volume button pressed/);
  const device = data.devices.devices[0];
  data.devices = { ...data.devices, devices: [{ ...device, guard: { ...device.guard, state: "on", trigger: "" } }] };
  await waitFor(() => expect(screen.queryByText(/Intruder alert/)).toBeNull(), { timeout: 3000 });
  await open("Devices");
  await screen.findByText("Phone protection: Protected");
  for (const [guard, text] of [
    [{ state: "starting", starts_in_ms: 4200 }, "Phone protection: Protection starting in 5 s"],
    [{ state: "off" }, "Phone protection: Not protected"],
    [{ state: "private", battery: null }, "Phone protection: Protection not shared"],
    [{ state: "on", lost: true }, "Phone protection: Lost contact while protected"],
  ] as const) {
    data.devices = { ...data.devices, devices: [{ ...device, guard: { ...device.guard, ...guard } }] };
    await screen.findByText(text, {}, { timeout: 3000 });
  }
  data.devices = { ...data.devices, devices: [{ ...device, guard: null }] };
  await waitFor(() => expect(screen.queryByText(/Phone protection:/)).toBeNull(), { timeout: 3000 });
}, 30_000);

test("messages about phones can be turned off", async () => {
  await signIn();
  await open("Protection");
  await act(async () => { fireEvent.click(screen.getByRole("switch", { name: /Tell me about my phones/ })); });
  await waitFor(() => expect(sentCmd("set_config")).toHaveLength(1));
  expect((sentCmd("set_config")[0].config as Reply).phone_watch).toBe(false);
});
