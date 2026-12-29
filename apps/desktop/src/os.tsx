/** The two systems differ in a few words and steps. */
export const isWindows = navigator.userAgent.includes("Windows");

/** What the Windows key is called. */
export const superKey = isWindows ? "Windows" : "Super";

/** How to clear a forgotten PIN without the recovery code. */
export const PinReset = () => isWindows
  ? <>run <code>reset-pin.ps1</code> from the NosySnooper program folder in PowerShell opened as administrator</>
  : <>run <code>sudo nosysnooper-reset-pin $USER</code> in a terminal</>;
