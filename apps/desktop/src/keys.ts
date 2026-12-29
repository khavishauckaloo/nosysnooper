import { superKey } from "./os";

/** `<Control><Alt>v` as people read it. */
export const readable = (shortcut: string) =>
  shortcut.replace(/<(\w+)>/g, (_, m: string) => `${m === "Control" ? "Ctrl" : m === "Super" ? superKey : m} + `).replace(/.$/, (k) => k.toUpperCase());

/** The shortcut for a key press, or null while only modifiers are held or the key cannot be used. */
export function fromKeys(e: { code: string; ctrlKey: boolean; altKey: boolean; shiftKey: boolean; metaKey: boolean }): string | null {
  const key = /^Key([A-Z])$/.exec(e.code)?.[1].toLowerCase() ?? /^Digit(\d)$/.exec(e.code)?.[1] ?? /^F([1-9]|1[0-2])$/.exec(e.code)?.[0];
  if (!key || !(e.ctrlKey || e.altKey || e.metaKey)) return null;
  return `${e.ctrlKey ? "<Control>" : ""}${e.altKey ? "<Alt>" : ""}${e.shiftKey ? "<Shift>" : ""}${e.metaKey ? "<Super>" : ""}${key}`;
}
