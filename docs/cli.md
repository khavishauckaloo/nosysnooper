# Command line

`nosysnooper` controls the same background service as the desktop window. It holds
no security logic of its own, so both always show the same state, and the
service keeps running after a command exits.

On Windows it is `%LOCALAPPDATA%\Programs\NosySnooper\nosysnooper.exe`.

`install.sh` puts it in `/usr/local/bin`, with completions for bash, zsh and
fish. Open a new terminal after installing.

## Commands

| Command | What it does |
|---|---|
| `nosysnooper status` | Protection, service, input, camera, alarm and PIN |
| `nosysnooper arm` / `disarm` | Turn protection on or off |
| `nosysnooper incidents` | List. Filters: `--source`, `--kind`, `--since`, `--until`, `--unreviewed`, `--media photo\|video\|none`, `--limit`. `--phones` lists what happened to your phones |
| `nosysnooper incidents show ID` | One incident |
| `nosysnooper incidents export ID…` | Copy incidents and photos to `~/Downloads` |
| `nosysnooper incidents review ID…` | Mark as reviewed |
| `nosysnooper incidents note -t "text" ID…` | Add a note |
| `nosysnooper incidents delete ID…` | Delete permanently, on paired phones too; `--keep-on-phones` leaves their copies |
| `nosysnooper devices` | Paired phones, and whether each is protected |
| `nosysnooper devices pair` | Show a QR code and pair (`register` also works) |
| `nosysnooper devices remove ID…` | Unpair |
| `nosysnooper devices notify ID on\|off` | Turn sending to one phone on or off |
| `nosysnooper config` | Show settings |
| `nosysnooper config get KEY` / `set KEY VALUE` | Read or change one |
| `nosysnooper alarm test` | Sound the computer alarm; `--phone` sends a test to phones |
| `nosysnooper alarm stop` | Silence it and any phone test; a real alarm also turns protection off |
| `nosysnooper pin set` | Create or change the PIN |
| `nosysnooper service status\|start\|stop\|restart` | The background service |
| `nosysnooper logs` | Diagnostic log; `-n 200`, `--journal` |
| `nosysnooper watch` | Live state changes and incidents |
| `nosysnooper version` | Version and system information |
| `nosysnooper completions SHELL` | Print shell completions |

`export`, `review`, `note` and `delete` accept `--all` instead of ids, as does
`devices remove`. `--help` works on every command.

```sh
nosysnooper config set arm_notice off
nosysnooper incidents --source touchpad --since 2026-12-01
nosysnooper status --json
```

## PIN and confirmation
A PIN is required: `arm` is refused (exit 4) until one is set, and it cannot be
removed.

Commands that weaken protection or touch evidence ask for the PIN. The service
checks it, so the CLI cannot skip it, and five wrong tries lock both interfaces.
The PIN is never accepted as an argument, where other programs and shell history
could see it. In scripts, send it on standard input:

```sh
pass show nosysnooper | nosysnooper --pin-stdin disarm
```

Deleting and removing ask first; `--yes` skips the question. `service stop` and
`restart` are refused unless protection is off.

## Output and exit codes
`--json` prints JSON. `watch --json` prints one object per line. Pairing is
interactive and has no JSON form.

| Code | Meaning |
|---|---|
| 0 | Success |
| 1 | Error |
| 2 | Bad arguments |
| 3 | The service is not running |
| 4 | PIN missing or wrong |
| 5 | Locked after too many wrong PINs |
| 6 | No such incident or device |
| 7 | `status` only: on, but degraded |
| 8 | Cancelled |
