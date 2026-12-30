import { useCallback, useEffect, useRef, useState } from "react";
import { type Incident } from "./api";
import { Icon, Logo, usePoll, type IconName } from "./ui";

// What happened first, then setting up, testing and help.
const GROUPS: [string, [string, string, IconName][]][] = [
  ["Monitor", [["overview", "Overview", "home"], ["incidents", "Incidents", "clock"], ["phone-incidents", "Phone incidents", "phone"], ["messages", "Messages", "message"]]],
  ["Configure", [["protection", "Protection", "shield"], ["devices", "Devices", "link"], ["settings", "Settings", "sliders"]]],
  ["Test", [["checkup", "Check my setup", "check"], ["simulate", "Simulate Intruder", "target"]]],
  ["Help", [["manual", "Manual", "book"], ["about", "About", "info"]]],
];

/**
 * A narrow strip of icons that switches sections, and a menu that slides over
 * the page. Only the menu button opens the menu.
 */
export default function Sidebar({ page, go, lock, version }: { page: string; go: (p: string) => void; lock: () => void; version: string }) {
  const reports = usePoll<Incident[]>("reports", 1500).data ?? [];
  const faulty = reports.some((i) => i.problems.length);
  const [open, setOpen] = useState(false);
  const opener = useRef<HTMLButtonElement>(null);
  const closer = useRef<HTMLButtonElement>(null);
  const close = useCallback(() => { setOpen(false); opener.current?.focus(); }, []);

  useEffect(() => {
    if (!open) return;
    // The page behind cannot be used or tabbed into while the menu is open.
    const main = document.querySelector("main");
    main?.setAttribute("inert", "");
    main?.classList.add("behind");
    closer.current?.focus();
    const key = (e: KeyboardEvent) => e.key === "Escape" && close();
    window.addEventListener("keydown", key);
    return () => {
      main?.removeAttribute("inert");
      main?.classList.remove("behind");
      window.removeEventListener("keydown", key);
    };
  }, [open, close]);

  const items = (full: boolean) => GROUPS.map(([group, list]) => (
    <div key={group} className="group" role="group" aria-label={group}>
      {full && <span className="heading" aria-hidden="true">{group}</span>}
      {list.map(([id, label, icon]) => {
        const unread = id === "messages" ? reports.length : 0;
        return (
          <button key={id} aria-current={page === id ? "page" : undefined} title={full ? undefined : label}
            aria-label={unread ? `${label}, ${unread} unread${faulty ? ", with a problem" : ""}` : label}
            onClick={() => { go(id); if (full) close(); }}>
            <Icon name={icon} />{full && <span className="lb">{label}</span>}
            {unread > 0 && <em className={faulty ? "badge problem" : "badge"} aria-hidden="true">{unread}</em>}
          </button>
        );
      })}
    </div>
  ));

  const foot = (full: boolean) => (
    <footer>
      <nav aria-label="Session"><button onClick={lock} title={full ? undefined : "Lock"} aria-label="Lock"><Icon name="lock" />{full && <span className="lb">Lock</span>}</button></nav>
      <small>v{version}</small>
    </footer>
  );

  return (
    <>
      <aside className="rail">
        <button ref={opener} className="burger" aria-label="Open menu" aria-expanded={open} aria-controls="menu" title="Menu" onClick={() => setOpen(true)}><Icon name="menu" /></button>
        <nav aria-label="Sections">{items(false)}</nav>
        {foot(false)}
      </aside>
      <div className={open ? "scrim open" : "scrim"} onClick={close} aria-hidden="true" />
      <aside id="menu" className={open ? "drawer open" : "drawer"} aria-label="Menu">
        <div className="top">
          <span className="n"><Logo />NosySnooper</span>
          <button ref={closer} className="burger" aria-label="Close menu" onClick={close}><Icon name="close" /></button>
        </div>
        <nav aria-label="Main">{items(true)}</nav>
        {foot(true)}
      </aside>
    </>
  );
}
