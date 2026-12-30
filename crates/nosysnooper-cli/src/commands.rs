use crate::platform;
use crate::client::{exit, Client, Fail};
use crate::fmt::{clean, day_start, table, time};
use crate::*;
use nosysnooper_core::{now_ms, Config};
use serde_json::{json, Value};
use std::io::{IsTerminal, Write};
use std::time::Duration;

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// Prints the result: JSON for scripts, or the text the closure produces.
fn done(cli: &Cli, data: Value, text: impl FnOnce(&Value)) -> Result<u8, Fail> {
    if cli.json {
        println!("{}", json!({ "ok": true, "data": data }));
    } else {
        text(&data);
    }
    Ok(0)
}

fn confirm(cli: &Cli, question: &str) -> Result<(), Fail> {
    if cli.yes {
        return Ok(());
    }
    if !std::io::stdin().is_terminal() || cli.pin_stdin {
        return Err(Fail::new("cancelled", "This needs confirmation. Add --yes to go ahead."));
    }
    eprint!("{} [y/N] ", clean(question));
    let mut a = String::new();
    std::io::stdin().read_line(&mut a)?;
    if matches!(a.trim(), "y" | "Y" | "yes") {
        Ok(())
    } else {
        Err(Fail::new("cancelled", "Cancelled."))
    }
}

fn target_args(t: &Targets) -> Value {
    if t.all {
        json!({ "all": true })
    } else {
        json!({ "ids": t.ids })
    }
}

fn target_words(t: &Targets, what: &str) -> String {
    if t.all {
        format!("ALL {what}s")
    } else {
        format!("{} {what}(s)", t.ids.len())
    }
}

fn state_line(st: &Value) -> String {
    let name = s(&st["state"]["name"]);
    let mut out = name.to_uppercase();
    let left = st["grace_remaining_ms"].as_i64().unwrap_or(0);
    if let Some(r) = st["state"]["reason"].as_str() {
        out += &format!(": {r}");
    } else if name == "disarmed" {
        out += " (protection is inactive)";
    } else if left > 0 {
        out += &format!(" (protection starting in {} s)", (left + 999) / 1000);
    } else if name != "arming" {
        out += " (protection is active)";
    }
    out
}

fn status(client: &Client, cli: &Cli) -> Result<u8, Fail> {
    let mut st = client.get("status")?;
    let diag = client.get("diagnostics")?;
    let cameras = client.get("cameras")?;
    st["input"] = diag["input"].clone();
    st["cameras"] = cameras;
    let degraded = st["state"]["name"] == "degraded";
    done(cli, st, |st| {
        println!("Protection   {}", clean(&state_line(st)));
        println!("Service      running, version {}", s(&st["version"]));
        if let Some(at) = st["armed_at"].as_i64() {
            println!("Armed since  {}", time(at));
        }
        let ok = st["input"]["ok"] == true;
        println!("Input        {}: {}", if ok { "available" } else { "UNAVAILABLE" }, clean(s(&st["input"]["detail"])));
        let cams: Vec<String> = st["cameras"].as_array().into_iter().flatten().map(|c| format!("{} ({}){}", s(&c["name"]), s(&c["path"]), if c["busy"] == true { ", in use by another app" } else { "" })).collect();
        println!("Camera       {}", if cams.is_empty() { "none found".into() } else { clean(&cams.join(", ")) });
        println!("Alarm        {}", if st["alarm_active"] == true { "SOUNDING" } else { "quiet" });
        if st["recording"] == true {
            println!("Video        recording");
        }
        println!("Save folder  {}", clean(s(&st["save_dir"])));
        println!("PIN          {}", if st["pin_set"] == true { "set" } else { "not set (nosysnooper pin set)" });
        for w in st["warnings"].as_array().into_iter().flatten() {
            println!("Warning      {}", clean(s(w)));
        }
    })?;
    Ok(if degraded { exit::DEGRADED } else { 0 })
}

fn source_name(a: SourceArg) -> &'static str {
    match a {
        SourceArg::Keyboard => "keyboard",
        SourceArg::Mouse => "mouse",
        SourceArg::Touchpad => "touchpad",
        SourceArg::Touchscreen => "touchscreen",
        SourceArg::Tablet => "tablet",
        SourceArg::Other => "other",
    }
}

fn list_incidents(client: &Client, cli: &Cli, f: &Filter) -> Result<u8, Fail> {
    let date = |d: &Option<String>| -> Result<Option<i64>, Fail> {
        d.as_deref().map(|d| day_start(d).ok_or_else(|| Fail::new("usage", format!("Not a date (YYYY-MM-DD): {d}")))).transpose()
    };
    let since = date(&f.since)?;
    // The whole of the last day counts.
    let until = date(&f.until)?.map(|t| t + 86_400_000);
    let all = client.call("incidents", json!({ "limit": 1000 }))?;
    let shown: Vec<Value> = all
        .as_array()
        .into_iter()
        .flatten()
        .filter(|i| {
            let at = i["at_ms"].as_i64().unwrap_or(0);
            f.source.is_none_or(|x| i["source"] == source_name(x))
                && f.kind.is_none_or(|k| i["kind"] == match k { KindArg::Interaction => "interaction", KindArg::System => "diagnostic" })
                && since.is_none_or(|t| at >= t)
                && until.is_none_or(|t| at < t)
                && f.phones != s(&i["phone"]).is_empty()
                && (!f.unreviewed || i["acknowledged"] == false)
                && f.media.is_none_or(|m| s(&i["media"]) == match m { MediaArg::Photo => "photo", MediaArg::Video => "video", MediaArg::None => "" })
        })
        .take(f.limit)
        .cloned()
        .collect();
    done(cli, Value::Array(shown), |v| {
        let rows: Vec<Vec<String>> = v.as_array().into_iter().flatten().map(|i| {
            vec![
                s(&i["id"]).into(),
                time(i["at_ms"].as_i64().unwrap_or(0)),
                s(&i["trigger"]).replace('_', " "),
                if s(&i["phone"]).is_empty() { s(&i["source"]) } else { s(&i["device_name"]) }.into(),
                match s(&i["media"]) {
                    "" => s(&i["capture"]["status"]).into(),
                    m => format!("{m}, {}", s(&i["capture"]["status"])),
                },
                if i["acknowledged"] == true { "yes" } else { "no" }.into(),
            ]
        }).collect();
        if rows.is_empty() {
            println!("No incidents.");
        } else {
            table(&["ID", "TIME", "EVENT", "SOURCE", "EVIDENCE", "REVIEWED"], &rows);
        }
    })
}

fn incidents(client: &Client, cli: &Cli, action: &IncidentCmd) -> Result<u8, Fail> {
    match action {
        IncidentCmd::Show { id } => {
            let i = client.call("incident", json!({ "id": id }))?;
            done(cli, i, |i| {
                let field = |k: &str, v: String| println!("{k:<12}{}", clean(&v));
                field("ID", s(&i["id"]).into());
                field("Time", time(i["at_ms"].as_i64().unwrap_or(0)));
                let phone = !s(&i["phone"]).is_empty();
                field(if phone { "Phone" } else { "Computer" }, s(&i["device_name"]).into());
                field("Event", s(&i["trigger"]).replace('_', " "));
                if !phone {
                    field("Source", s(&i["source"]).into());
                }
                field("Details", s(&i["detail"]).into());
                let reason = i["capture"]["reason"].as_str().map(|r| format!(": {r}")).unwrap_or_default();
                let what = match s(&i["media"]) { "video" => "Video", _ => "Photo" };
                field(what, format!("{}{reason}", s(&i["capture"]["status"])));
                for f in i["files"].as_array().into_iter().flatten() {
                    field("File", s(f).into());
                }
                field(if phone { "Alarm" } else { "PC alarm" }, s(&i["alarm"]).into());
                let d = i["deliveries"].as_array().cloned().unwrap_or_default();
                let got = d.iter().filter(|x| x["status"] == "acked").count();
                if phone {
                    field("Copied", format!("{} of {} file(s)", i["done_files"], i["expected_files"]));
                } else {
                    field("Delivery", format!("received by {got} of {} phone(s)", d.len()));
                }
                field("Reviewed", if i["acknowledged"] == true { "yes" } else { "no" }.into());
                if !s(&i["notes"]).is_empty() {
                    field("Notes", s(&i["notes"]).into());
                }
                println!("\nAn incident records an interaction. It does not identify who caused it.");
            })
        }
        IncidentCmd::Export(t) => {
            let r = client.call("export_incidents", target_args(t))?;
            done(cli, r, |r| {
                for p in r["paths"].as_array().into_iter().flatten() {
                    println!("Exported to {}", clean(s(p)));
                }
            })
        }
        IncidentCmd::Review(t) => {
            let r = client.call("acknowledge_incidents", target_args(t))?;
            done(cli, r, |r| println!("Marked {} reviewed.", r["count"]))
        }
        IncidentCmd::Note { targets, text } => {
            let mut args = target_args(targets);
            args["notes"] = text.as_str().into();
            let r = client.call("note_incidents", args)?;
            done(cli, r, |r| println!("Added the note to {} incident(s).", r["count"]))
        }
        IncidentCmd::Delete { targets: t, keep_on_phones } => {
            let phones = if *keep_on_phones { "" } else { " Paired phones delete their copies too." };
            confirm(cli, &format!("Permanently delete {} and their photos and videos, including the saved files?{phones}", target_words(t, "incident")))?;
            let mut args = target_args(t);
            args["keep_on_phones"] = (*keep_on_phones).into();
            let r = client.call("delete_incidents", args)?;
            done(cli, r, |r| println!("Deleted {} incident(s).", r["count"]))
        }
    }
}

fn pair(client: &Client, cli: &Cli) -> Result<u8, Fail> {
    if cli.json {
        return Err(Fail::new("usage", "Pairing is interactive and has no --json output."));
    }
    if !std::io::stdin().is_terminal() {
        return Err(Fail::new("usage", "Pairing needs a terminal so you can compare the numbers."));
    }
    let r = client.get("pair_start")?;
    let uri = s(&r["uri"]).to_string();
    let code = qrcode::QrCode::new(&uri).map_err(|e| Fail::new("error", e.to_string()))?;
    let picture = code.render::<qrcode::render::unicode::Dense1x2>().dark_color(qrcode::render::unicode::Dense1x2::Light).light_color(qrcode::render::unicode::Dense1x2::Dark).build();
    println!("{picture}\nScan with your phone's camera, or paste this link into the app:\n{uri}\n\nWaiting for the phone (Ctrl+C to cancel)…");
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let p = client.get("pair_status")?;
        match s(&p["stage"]) {
            "confirm" => {
                println!("\n{} wants to receive your incidents.\nIts screen must show: {}", clean(s(&p["name"])), s(&p["confirm"]));
                eprint!("Do the numbers match? [y/N] ");
                let mut a = String::new();
                std::io::stdin().read_line(&mut a)?;
                let approve = matches!(a.trim(), "y" | "Y" | "yes");
                let done = client.call("pair_decide", json!({ "approve": approve }))?;
                if !approve {
                    return Err(Fail::new("cancelled", "Pairing rejected."));
                }
                println!("{}", if done["replaced"] == true {
                    "This phone was already paired. Its entry was updated."
                } else {
                    "Approved. The phone will finish pairing."
                });
                return Ok(0);
            }
            "waiting" => {}
            _ => return Err(Fail::new("error", "The pairing code expired. Run the command again.")),
        }
    }
}

/// A phone's own protection, as it last said.
fn phone_state(g: &Value) -> &'static str {
    match s(&g["state"]) {
        _ if g["lost"] == true => "lost contact",
        "starting" => "starting",
        "on" => "on",
        "alarm" => "ALERT",
        "private" => "not shared",
        "off" => "off",
        _ => "not known",
    }
}

fn devices(client: &Client, cli: &Cli, action: &DeviceCmd) -> Result<u8, Fail> {
    match action {
        DeviceCmd::List => {
            let r = client.get("devices")?;
            done(cli, r, |r| {
                let rows: Vec<Vec<String>> = r["devices"].as_array().into_iter().flatten().map(|d| {
                    let seen = d["last_seen_ms"].as_i64().unwrap_or(0);
                    vec![
                        s(&d["id"]).into(),
                        s(&d["name"]).into(),
                        if now_ms() - seen < 40_000 { "connected".into() } else if seen == 0 { "never seen".into() } else { time(seen) },
                        if d["notify"] == true { "on" } else { "off" }.into(),
                        match s(&d["ip"]) { "" => "not available", ip => ip }.into(),
                        match s(&d["mac"]) { "" => "not available", mac => mac }.into(),
                        phone_state(&d["guard"]).into(),
                    ]
                }).collect();
                if rows.is_empty() {
                    println!("No phone paired. Pair one with: nosysnooper devices pair");
                } else {
                    table(&["ID", "NAME", "LAST SEEN", "NOTIFY", "IP ADDRESS", "MAC ADDRESS", "PHONE PROTECTION"], &rows);
                }
                if let Some(e) = r["error"].as_str() {
                    println!("{}", clean(e));
                }
            })
        }
        DeviceCmd::Pair => pair(client, cli),
        DeviceCmd::Remove(t) => {
            confirm(cli, &format!("Remove {}? Removed phones stop receiving incidents.", target_words(t, "phone")))?;
            let r = client.call("remove_devices", target_args(t))?;
            done(cli, r, |r| println!("Removed {} phone(s).", r["count"]))
        }
        DeviceCmd::Notify { id, state } => {
            let known = client.get("devices")?;
            if !known["devices"].as_array().into_iter().flatten().any(|d| d["id"] == id.as_str()) {
                return Err(Fail::new("not_found", format!("No such device: {id}")));
            }
            let on = matches!(state, OnOff::On);
            client.call("set_device_notify", json!({ "id": id, "notify": on }))?;
            done(cli, Value::Null, |_| println!("Notifications {}.", if on { "on" } else { "off" }))
        }
    }
}

fn hide_secrets(mut cfg: Value) -> Value {
    if cfg["relay_secret"].is_string() {
        cfg["relay_secret"] = "(set)".into();
    }
    cfg
}

fn lookup<'a>(cfg: &'a mut Value, key: &str) -> Result<&'a mut Value, Fail> {
    let mut v = cfg;
    for part in key.split('.') {
        v = v.as_object_mut().and_then(|o| o.get_mut(part)).ok_or_else(|| Fail::new("usage", format!("Unknown setting: {key}. See: nosysnooper config")))?;
    }
    Ok(v)
}

/// Reads `text` as the same type the setting already has.
fn parse_value(old: &Value, key: &str, text: &str) -> Result<Value, Fail> {
    let bad = |want: &str| Fail::new("usage", format!("{key} needs {want}."));
    Ok(match old {
        Value::Bool(_) => match text {
            "on" | "true" | "yes" => true.into(),
            "off" | "false" | "no" => false.into(),
            _ => return Err(bad("on or off")),
        },
        Value::Number(_) => text.parse::<u64>().map_err(|_| bad("a whole number, 0 or more"))?.into(),
        Value::Object(_) => return Err(bad("one of its sub-settings, such as custom.keys")),
        _ if matches!(key, "camera_path" | "relay_url" | "relay_secret") && matches!(text, "" | "none") => Value::Null,
        _ => text.into(),
    })
}

fn config(client: &Client, cli: &Cli, action: &ConfigCmd) -> Result<u8, Fail> {
    let cfg = client.get("get_config")?;
    match action {
        ConfigCmd::Show => done(cli, hide_secrets(cfg), |c| {
            for (k, v) in c.as_object().into_iter().flatten() {
                let show = |k: &str, v: &Value| println!("{k:<22}{}", clean(&v.as_str().map(String::from).unwrap_or_else(|| v.to_string())));
                match v.as_object() {
                    Some(sub) => sub.iter().for_each(|(s, v)| show(&format!("{k}.{s}"), v)),
                    None => show(k, v),
                }
            }
        }),
        ConfigCmd::Get { key } => {
            let mut shown = hide_secrets(cfg);
            let v = lookup(&mut shown, key)?.clone();
            done(cli, v, |v| println!("{}", clean(&v.as_str().map(String::from).unwrap_or_else(|| v.to_string()))))
        }
        ConfigCmd::Set { key, value } => {
            let mut next = cfg;
            let slot = lookup(&mut next, key)?;
            *slot = parse_value(slot, key, value)?;
            // The service validates again; this gives a clearer message.
            let parsed: Config = serde_json::from_value(next.clone()).map_err(|e| Fail::new("usage", format!("{key}: {e}")))?;
            parsed.validate().map_err(|e| Fail::new("usage", e))?;
            let r = client.call("set_config", json!({ "config": next }))?;
            done(cli, r, |r| {
                println!("Saved.");
                for w in r["warnings"].as_array().into_iter().flatten() {
                    println!("Warning: {}", clean(s(w)));
                }
            })
        }
    }
}

fn alarm(client: &Client, cli: &Cli, action: &AlarmCmd) -> Result<u8, Fail> {
    match action {
        AlarmCmd::Stop => {
            client.get("stop_alarm")?;
            client.get("stop_phone_test")?;
            let off = client.get("status")?["state"]["name"] == "disarmed";
            done(cli, Value::Null, |_| println!("Alarm stopped.{}", if off { " Protection is inactive." } else { "" }))
        }
        AlarmCmd::Test { phone: false } => {
            client.get("test_alarm")?;
            done(cli, Value::Null, |_| println!("Playing the computer alarm. Stop it with: nosysnooper alarm stop"))
        }
        AlarmCmd::Test { phone: true } => {
            let sent = client.get("test_remote")?;
            let (id, ringing) = (sent["id"].clone(), sent["ringing"] == true);
            let mut result = json!({ "received": 0, "total": 0 });
            for _ in 0..30 {
                std::thread::sleep(Duration::from_millis(500));
                let i = client.call("incident", json!({ "id": id }))?;
                let d = i["deliveries"].as_array().cloned().unwrap_or_default();
                let got = d.iter().filter(|x| x["status"] == "acked").count();
                result = json!({ "received": got, "total": d.len() });
                if got == d.len() {
                    break;
                }
            }
            let complete = result["received"] == result["total"];
            done(cli, result, |r| {
                println!("Test received by {} of {} phone(s) within 15 seconds.", r["received"], r["total"]);
                if ringing {
                    println!("Phones ring for 30 seconds. Stop them with: nosysnooper alarm stop");
                }
            })?;
            Ok(if complete { 0 } else { exit::ERROR })
        }
    }
}

fn pin(client: &Client, cli: &Cli, action: &PinCmd) -> Result<u8, Fail> {
    let set = client.get("status")?["pin_set"] == true;
    let current = if set { client.secret("Current PIN")? } else { String::new() };
    let PinCmd::Set = action;
    let new = client.secret("New PIN (4 characters or more)")?;
    if !cli.pin_stdin && client.secret("New PIN again")? != new {
        return Err(Fail::new("error", "The two PINs differ."));
    }
    let r = client.call("set_pin", json!({ "new": new, "current": current }))?;
    done(cli, r, |r| {
        println!("PIN saved.\nRecovery code (write it down, it is not shown again): {}", r["recovery_code"].as_str().unwrap_or_default())
    })
}

fn service(client: &Client, cli: &Cli, action: ServiceCmd) -> Result<u8, Fail> {
    let verb = match action {
        ServiceCmd::Status => {
            let daemon = client.get("status").is_ok();
            let [user_service, input_service, start_on_login] = platform::service_states();
            let r = json!({
                "daemon_responding": daemon,
                "user_service": user_service,
                "input_service": input_service,
                "start_on_login": start_on_login,
            });
            done(cli, r, |r| {
                println!("Background service   {} (responding: {})", s(&r["user_service"]), if r["daemon_responding"] == true { "yes" } else { "no" });
                println!("Input service        {}", s(&r["input_service"]));
                println!("Start on login       {}", s(&r["start_on_login"]));
            })?;
            return Ok(if daemon { 0 } else { exit::NO_SERVICE });
        }
        ServiceCmd::Start => "start",
        ServiceCmd::Stop => "stop",
        ServiceCmd::Restart => "restart",
    };
    // Stopping while armed would be a way round disarming.
    if !matches!(action, ServiceCmd::Start)
        && client.get("status").is_ok_and(|s| s["state"]["name"] != "disarmed") {
            return Err(Fail::new("error", "Protection is on. Run `nosysnooper disarm` first."));
        }
    platform::control_service(verb).map_err(|e| Fail::new("error", e))?;
    done(cli, json!({ "action": verb }), |_| println!("Done."))
}

fn logs(client: &Client, cli: &Cli, lines: usize, journal: bool) -> Result<u8, Fail> {
    if journal {
        return Ok(if platform::journal(lines)? { 0 } else { exit::ERROR });
    }
    let log = client.get("diagnostics")?["log"].as_array().cloned().unwrap_or_default();
    let skip = log.len().saturating_sub(lines);
    done(cli, Value::Array(log[skip..].to_vec()), |v| {
        for l in v.as_array().into_iter().flatten() {
            let (t, msg) = s(l).split_once(' ').unwrap_or(("0", s(l)));
            println!("{}  {}", time(t.parse().unwrap_or(0)), clean(msg));
        }
    })
}

fn watch(client: &Client, cli: &Cli) -> Result<u8, Fail> {
    let mut last_state = String::new();
    let mut seen: Option<std::collections::HashSet<String>> = None;
    let mut out = std::io::stdout();
    loop {
        let st = client.get("status")?;
        let line = state_line(&st);
        if line != last_state {
            if cli.json {
                writeln!(out, "{}", json!({ "type": "state", "at_ms": now_ms(), "status": st }))?;
            } else {
                writeln!(out, "{}  {}", time(now_ms()), clean(&line))?;
            }
            last_state = line;
        }
        let list = client.call("incidents", json!({ "limit": 20 }))?.as_array().cloned().unwrap_or_default();
        let ids = list.iter().map(|i| s(&i["id"]).to_string());
        match &mut seen {
            None => seen = Some(ids.collect()),
            Some(known) => {
                for i in list.iter().rev().filter(|i| !known.contains(s(&i["id"]))) {
                    if cli.json {
                        writeln!(out, "{}", json!({ "type": "incident", "incident": i }))?;
                    } else {
                        writeln!(out, "{}  incident {}: {} {}", time(i["at_ms"].as_i64().unwrap_or(0)), s(&i["id"]), s(&i["trigger"]).replace('_', " "), clean(s(&i["detail"])))?;
                    }
                }
                known.extend(ids);
            }
        }
        out.flush()?;
        std::thread::sleep(Duration::from_millis(500));
    }
}

fn version(client: &Client, cli: &Cli) -> Result<u8, Fail> {
    let diag = client.get("diagnostics").ok();
    let st = client.get("status").ok();
    let get = |v: &Option<Value>, k: &str| v.as_ref().map(|v| v[k].clone()).unwrap_or(Value::Null);
    let r = json!({
        "cli": env!("CARGO_PKG_VERSION"),
        "service": get(&st, "version"),
        "os": get(&diag, "os"),
        "desktop": get(&diag, "desktop"),
        "session": get(&diag, "session"),
        "data_dir": get(&diag, "data_dir"),
        "arch": std::env::consts::ARCH,
    });
    done(cli, r, |r| {
        for (k, v) in r.as_object().into_iter().flatten() {
            println!("{k:<10}{}", clean(v.as_str().unwrap_or("not available (service not running)")));
        }
    })
}

pub fn run(client: &Client, cli: &Cli) -> Result<u8, Fail> {
    let simple = |cmd: &str, message: &str| -> Result<u8, Fail> {
        let r = client.get(cmd)?;
        done(cli, r, |r| {
            println!("{message}");
            for w in r["warnings"].as_array().into_iter().flatten() {
                println!("Warning: {}", clean(s(w)));
            }
        })
    };
    match &cli.command {
        Command::Status => status(client, cli),
        Command::Arm => simple("arm", "Protection armed. `nosysnooper status` shows when it is active."),
        Command::Disarm => simple("disarm", "Protection is inactive."),
        Command::Incidents { action: None, filter } => list_incidents(client, cli, filter),
        Command::Incidents { action: Some(a), .. } => incidents(client, cli, a),
        Command::Devices { action } => devices(client, cli, action.as_ref().unwrap_or(&DeviceCmd::List)),
        Command::Config { action } => config(client, cli, action.as_ref().unwrap_or(&ConfigCmd::Show)),
        Command::Alarm { action } => alarm(client, cli, action),
        Command::Pin { action } => pin(client, cli, action),
        Command::Service { action } => service(client, cli, *action),
        Command::Logs { lines, journal } => logs(client, cli, *lines, *journal),
        Command::Watch => watch(client, cli),
        Command::Version => version(client, cli),
        Command::Completions { .. } => unreachable!("handled before connecting"),
    }
}
