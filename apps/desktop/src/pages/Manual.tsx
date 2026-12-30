import { isWindows, PinReset, superKey } from "../os";
import { Icon } from "../ui";
import overview from "../../../../docs/screenshots/overview.png";
import incidents from "../../../../docs/screenshots/incidents.png";
import evidence from "../../../../docs/screenshots/evidence.png";
import setup from "../../../../docs/screenshots/setup.png";
import locked from "../../../../docs/screenshots/locked.png";
import alarms from "../../../../docs/screenshots/alarms.png";
import phoneIncidents from "../../../../docs/screenshots/phone-incidents.png";
import devices from "../../../../docs/screenshots/devices.png";
import summary from "../../../../docs/screenshots/summary.png";
import checkup from "../../../../docs/screenshots/checkup.png";
import simulate from "../../../../docs/screenshots/simulate.png";
import drill from "../../../../docs/screenshots/drill.png";
import reset from "../../../../docs/screenshots/reset.png";
import ports from "../../../../docs/screenshots/ports.png";
import shortcuts from "../../../../docs/screenshots/shortcuts.png";
import arming from "../../../../docs/screenshots/arming.png";

const Shot = ({ src, alt }: { src: string; alt: string }) => <img src={src} alt={alt} loading="lazy" />;

export default function Manual({ go }: { go: (p: string) => void }) {
  const to = (page: string, label: string) => <button className="link" onClick={() => go(page)}>{label}</button>;
  return (
    <div className="manual">
      <h1>Manual</h1>
      <p className="lead">Pictures show sample data.</p>

      <p>The icons down the left switch sections. The menu button above them opens the sidebar with their names; click outside it or press Esc to close it.</p>

      <h2><Icon name="lock" />PIN and sign-in</h2>
      <p>The first screen asks you to create a PIN. It shows a recovery code once: keep it somewhere away from this computer. After that, the app opens on the sign-in screen.</p>
      <Shot src={setup} alt="Creating the PIN" />
      <ul>
        <li>Arming protection locks the app at once. So does the <b>Lock</b> button at the foot of the sidebar, and closing the window while protection is on.</li>
        <li>Five wrong tries lock sign-in for a minute.</li>
        <li><b>Forgot PIN?</b> takes the recovery code and a new PIN. Without the code, <PinReset />, then create a new PIN.</li>
        <li>Change the PIN in {to("settings", "Settings")}. It cannot be removed.</li>
      </ul>
      <Shot src={locked} alt="The locked app" />

      <h2><Icon name="sliders" />Choose the response</h2>
      <p>In {to("protection", "Protection")}, choose what counts as activity, whether the camera takes pictures or records video, and whether an alarm sounds. Changes here and in Settings are saved as you make them. Number boxes take whole numbers of 0 or more; a value that is not possible is not saved, and a message says why.</p>
      <Shot src={evidence} alt="Evidence and notification settings" />

      <h2><Icon name="shield" />Arm protection</h2>
      <p>Press <b>Arm protection</b> on the {to("overview", "Overview")}. The window and tray icon disappear and stay hidden until you disarm; open the app again to do that. A message says how long is left, then <b>Done</b> once protection is on. The first activity starts one incident, which lasts until you disarm. <b>Disarm protection</b> also stops the alarm, pictures and video.</p>
      <Shot src={overview} alt="Overview while protection is active" />
      <table>
        <thead><tr><th>Setting</th><th>What happens</th></tr></thead>
        <tbody>
          <tr><td>Grace period</td><td>Time to step away. The sign-in screen counts it down. 0 means at once.</td></tr>
          <tr><td>Show “Done”</td><td>On at first. Covers the time left, “Done” and any warning.</td></tr>
          <tr><td>Sound when protection becomes active</td><td>A short alarm on this computer. Off at first. The phone app has its own switch.</td></tr>
          <tr><td>Lock the screen when arming</td><td>On at first. <b>When to lock</b> is immediately, or after the grace period. The second leaves the computer unlocked until then.</td></tr>
        </tbody>
      </table>
      <p>Protection is never turned back on after a restart. <b>Start in the background when I log in</b> starts the program only.</p>

      <h2><Icon name="shield" />Keyboard shortcuts and closing</h2>
      <table>
        <thead><tr><th>You do this</th><th>NosySnooper does this</th></tr></thead>
        <tbody>
          <tr><td><b>Ctrl + Alt + V</b></td><td>Opens at the PIN screen</td></tr>
          <tr><td><b>Ctrl + Alt + A</b></td><td>Arms and closes the app. Silent. Never disarms. Allows at least 2 seconds to let go of the keys.</td></tr>
          <tr><td>Close the window while disarmed</td><td>Asks: <b>Keep running</b> or <b>Quit completely</b></td></tr>
          <tr><td>Close the window while armed</td><td>Keeps running. The tray icon is already hidden while armed. Disarm to quit.</td></tr>
        </tbody>
      </table>
      <p>Change the shortcuts in {to("settings", "Settings")}. Uninstalling removes them.</p>
      <Shot src={shortcuts} alt="Keyboard shortcut settings" />

      <h2><Icon name="lock" />Arm when the screen locks</h2>
      <p>In {to("protection", "Protection")}, turn on <b>Arm when I lock the screen</b> ({superKey}+L or the lock button), or <b>Arm when the screen locks by itself</b>. Both are off at first. No “Done” is shown.</p>
      <p>Unlocking does not disarm, and typing your password counts as activity. To return quietly, disarm from your phone first.</p>
      <Shot src={arming} alt="Arming when the screen locks" />

      <h2><Icon name="camera" />Camera view blocked</h2>
      <p>Turn on <b>Alert when the camera view is blocked</b> under the camera options. It is off at first.</p>
      <table>
        <thead><tr><th>Good to know</th><th></th></tr></thead>
        <tbody>
          <tr><td>How it works</td><td>While armed, a picture is checked every 3 seconds. The camera light blinks and the battery drains a little faster. The pictures are not kept.</td></tr>
          <tr><td>Alert</td><td>After the view is black or featureless twice in a row, or the camera stops answering</td></tr>
          <tr><td>Can raise it too</td><td>Switching the room lights off</td></tr>
          <tr><td>May be missed</td><td>A half-covered lens, or a camera turned away</td></tr>
          <tr><td>Too dark at the start</td><td>A warning says it cannot tell yet</td></tr>
        </tbody>
      </table>

      <h2><Icon name="camera" />Photos and videos</h2>
      <p>Files go to a <code>NosySnooper</code> folder in your home folder, sorted into <code>Photos</code>, <code>Videos</code> and, for copies from your phones, <code>Phones</code>. A series of pictures gets its own folder, named after the date and time activity began. A single picture goes straight into <code>Photos</code>. A video in several parts gets its own folder too.</p>
      <ul>
        <li><b>Take pictures</b> takes one straight away, then one at each interval, until the chosen number is reached or you disarm.</li>
        <li><b>Record video</b> runs until you disarm. No sound is recorded. Long videos are split into parts.</li>
        <li>With the camera off, paired phones still get a text alert.</li>
        <li><b>Storage limit</b> stops capture once photos and videos reach the size chosen. Nothing already saved is deleted.</li>
        <li>These are ordinary files. Anyone using your account can open or delete them.</li>
      </ul>

      <h2><Icon name="shield" />Lid, charger and connection</h2>
      <p>In <b>Protection</b>, choose which of these count as activity while armed. With the lid alert the computer stays awake when the lid is closed, until you disarm or the number of minutes you set has passed. In a bag it can get hot and drain the battery.</p>
      <p>The connection alert covers Wi-Fi and internet. Your phone may not be reachable then, so the photos, alarm and lock happen on this computer, and the phone is told when the connection returns.</p>
      <p><b>Lock the screen after activity is detected</b> locks at once or after a delay. Disarming first cancels it.</p>
      <p><b>Warn me when the battery is low</b> tells paired phones at 20% and again at 10%, while armed and not charging.</p>

      <h2><Icon name="sliders" />Ports and cables</h2>
      <p>In <b>Protection</b>, switch on the sockets you want watched: USB, screen cables such as HDMI or DisplayPort, headphones, the network cable, SD cards and Type-C. For each one choose <b>Plugged in</b> or <b>Unplugged</b>; the other is ignored.</p>
      <p>Whatever is already in when you arm is not reported. A dock that changes several at once gives one alert, and the rest are noted in the summary. A socket this computer cannot sense is marked <b>Not detected on this computer</b>. Some screens look unplugged when they sleep.</p>
      <p>Picking up or moving the computer is not detected.</p>
      <Shot src={ports} alt="Ports and cables settings" />
      <p>On the Overview, press any line in the Response, Camera or Devices boxes to go straight to that option.</p>

      <h2><Icon name="info" />Session summaries</h2>
      <p>After you disarm, a summary shows what was collected, when activity was first detected, when protection was turned off, how long the alarm lasted and anything that went wrong. It stays, even after the app is closed, until you press <b>Dismiss</b>. <b>Open folder</b> leaves it on screen. The Overview shows the newest one; <b>Show more summary messages</b> opens <b>Messages</b>, where you can tick some and dismiss them, or use <b>Dismiss all</b>. The number beside <b>Messages</b> in the sidebar is how many are unread.</p>
      <Shot src={summary} alt="A session summary after disarming" />

      <h2><Icon name="bell" />Alarms</h2>
      <p>An alarm sounds until you disarm. <b>Play sound</b> plays the selected one; the same button stops it.</p>
      <p><b>Send a test to phones</b> rings your paired phones. While it runs, the button reads <b>Stop phone test</b> and silences them; a phone can also stop it. It ends by itself after 30 seconds. With <b>Alarm on paired phones</b> off, only a notification is sent.</p>
      <ul>
        <li>While an alarm sounds, the computer is set to the chosen volume, 100% to begin with, unmuted and switched from headphones to its speakers. Everything is put back when the alarm stops. <b>Keep the alarm unmuted</b> undoes any change made while it sounds.</li>
        <li><b>Add your own sound…</b> takes an MP3, WAV, OGG or FLAC file up to 20 MB and keeps a copy in <code>NosySnooper/Custom Alarms</code>.</li>
        <li>Type in the Sound box to find a sound, then click it or press Enter.</li>
        <li><b>Open sounds folder</b> shows your own sounds. Anything removed there leaves the list. The built-in sounds are not stored in that folder.</li>
        <li>If a sound of yours cannot be played, a built-in one sounds instead and you are told.</li>
      </ul>
      <Shot src={alarms} alt="Alarm settings" />

      <h2><Icon name="clock" />Incidents</h2>
      <p>Click an incident to open it, and use <b>Back to all incidents</b> to return to where you were. {to("incidents", "Incidents")} lists what happened. Filter by source, time or photo and video, then open, export, mark or delete. Switch between a list and a grid. A series of pictures shows its first picture and the count. Then move through them with the arrows, the arrow keys or a swipe. <b>Open folder</b> shows the files in your file manager. Deleting asks whether to delete the saved files too.</p>
      <Shot src={incidents} alt="Incident list with a video incident open" />

      <h2><Icon name="phone" />Phone</h2>
      <p>In {to("devices", "Devices")}, press <b>Pair a phone</b>, scan the code with the NosySnooper app, compare the six digits and approve. The phone shows the computer's state and settings, and can arm or disarm with your PIN. With <b>Send media live to phones</b> on, it also receives pictures and video over your local network. Search, sort and filter your devices, as a list or a grid. Each phone shows its IP and MAC address, and the phone shows the computer's IP address and port. Two phones may share a name. Pairing a phone that is already paired updates its entry instead of adding a second one. A MAC address is shown only when the phone is on the same local network; Android phones usually give each network a different, random one.</p>
      <p>The phone also warns you when protection is stopped on the computer while armed (including a shut down or restart), and when an armed computer is not heard from for two minutes. Its <b>Sound when protection starts</b> switch is separate from this computer's.</p>
      <p>The phone app has <b>Home</b>, <b>Computer incidents</b>, <b>Phone incidents</b>, <b>Phone protection</b>, <b>Settings</b>, <b>Help</b> and <b>About</b> in its sidebar. It shows this computer’s incidents but cannot delete them. When you delete incidents here, <b>Also remove from paired phones</b> is ticked, and phones delete their copies when they next connect. The phone alarm uses the sound chosen here, at full volume, and restores the previous volume afterwards. Turning <b>Alarm on paired phones</b> off here also stops a ringing phone. <b>App lock</b>, in the app's Settings, asks for the phone's screen lock to open it.</p>
      <Shot src={devices} alt="Paired phones" />

      <h2><Icon name="phone" />Protecting the phone itself</h2>
      <p>In the phone app, press <b>Protect this phone</b> and put it down. It sounds its own alarm and uses its front camera. It has its own PIN, can also be turned off with a fingerprint if you choose, and works without this computer. Everything about it is chosen on the phone, under <b>Phone protection</b>.</p>
      <table>
        <thead><tr><th>On this computer</th><th>What it shows</th></tr></thead>
        <tbody>
          <tr><td>{to("phone-incidents", "Phone incidents")}</td><td>What happened to each phone, with copies of its pictures and video. Kept apart from this computer’s incidents.</td></tr>
          <tr><td>{to("devices", "Devices")}</td><td>Whether each phone is protected, its battery and its choices</td></tr>
          <tr><td>{to("overview", "Overview")}</td><td>A warning while a phone’s alarm is on, or contact is lost</td></tr>
        </tbody>
      </table>
      <ul>
        <li>A protected phone that is not heard from for three minutes is reported. It may be switched off, out of battery, in flight mode or out of range.</li>
        <li>Alerts also arrive through a relay. Pictures and video wait for the local network, apart from one small picture.</li>
        <li><b>Tell me about my phones</b>, in {to("protection", "Protection")}, turns the notifications here on or off. None are shown while this computer is armed.</li>
        <li>A phone cannot turn this computer’s protection on or off this way, and this computer cannot turn the phone’s off.</li>
        <li>Deleting a phone incident here also removes it from the phone, unless you untick that. Deleting it on the phone keeps the copy here.</li>
      </ul>
      <Shot src={phoneIncidents} alt="Phone incidents" />

      <h2><Icon name="check" />Check my setup</h2>
      <p>{to("checkup", "Check my setup")} tests the camera, alarm, phone, charger, ports and cables, lid, keyboard and mouse, connection and free space. Each shows <b>Working</b> or <b>Failed</b>, with what to do. The test picture is shown to you and not saved.</p>
      <Shot src={checkup} alt="Check my setup" />

      <h2><Icon name="target" />Simulate Intruder</h2>
      <p>{to("simulate", "Simulate Intruder")} lists numbered tests you can search. Open one, press <b>Start</b>, and press <b>Complete test</b> when you have seen the result. Starting again repeats it.</p>
      <Shot src={simulate} alt="The list of tests" />
      <ul>
        <li><b>Simulated</b> tests send the event to the background service. They show that the response works, not that your hardware notices the event.</li>
        <li><b>Act it out</b> tests wait for you to do it, such as closing the lid. They show that it is noticed on this computer.</li>
        <li>Tests use fixed settings. Yours come back afterwards, and nothing is added to Incidents or Messages. A test that sends to your phone leaves an entry on the phone, marked as a test.</li>
        <li>Leaving the screen, locking the app or waiting ten minutes also ends a test.</li>
      </ul>
      <Shot src={drill} alt="A test that has passed" />

      <h2><Icon name="sliders" />Reset to defaults</h2>
      <p>In {to("settings", "Settings")}, open <b>Reset to defaults</b>, tick the sections and press <b>Confirm</b>. Your PIN, paired phones, incidents and your own sounds are kept. Resetting <b>Network</b> clears the relay details.</p>
      <Shot src={reset} alt="Choosing what to reset" />

      <h2><Icon name="info" />Troubleshooting</h2>
      <ul>
        <li><b>Degraded:</b> the input service is not running, so nothing is detected.</li>
        <li><b>Camera view alert with nothing covering it:</b> the room became much darker.</li>
        <li><b>No photo:</b> another app may be using the camera. The incident is still recorded.</li>
        {isWindows && <li><b>Closing the lid:</b> set it to “Do nothing” in Windows power settings, or the computer sleeps.</li>}
        {isWindows && <li><b>At the Windows lock screen:</b> typing and mouse use are detected, without saying which of the two.</li>}
        <li><b>Forgotten PIN:</b> use the recovery code, or <PinReset />.</li>
      </ul>
    </div>
  );
}
