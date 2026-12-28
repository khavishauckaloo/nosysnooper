//! The connection to nosysnooperd. Every rule, including who needs the PIN, is
//! enforced there; this only asks.

use serde_json::{json, Value};
use std::cell::RefCell;
use std::io::{BufRead, BufReader, IsTerminal, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

pub mod exit {
    pub const ERROR: u8 = 1;
    /// Also used by clap for bad arguments.
    pub const USAGE: u8 = 2;
    pub const NO_SERVICE: u8 = 3;
    pub const AUTH: u8 = 4;
    pub const LOCKED: u8 = 5;
    pub const NOT_FOUND: u8 = 6;
    pub const DEGRADED: u8 = 7;
    pub const CANCELLED: u8 = 8;
}

#[derive(Debug)]
pub struct Fail {
    pub code: String,
    pub message: String,
}

impl Fail {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self { code: code.into(), message: message.into() }
    }

    pub fn exit_code(&self) -> u8 {
        match self.code.as_str() {
            "usage" => exit::USAGE,
            "no_service" => exit::NO_SERVICE,
            "pin_required" | "pin_wrong" | "pin_unset" => exit::AUTH,
            "locked" => exit::LOCKED,
            "not_found" => exit::NOT_FOUND,
            "cancelled" => exit::CANCELLED,
            _ => exit::ERROR,
        }
    }
}

impl<E: std::error::Error> From<E> for Fail {
    fn from(e: E) -> Self {
        Fail::new("error", e.to_string())
    }
}

pub struct Client {
    pin: RefCell<Option<String>>,
    pin_stdin: bool,
}

fn socket() -> Result<PathBuf, Fail> {
    std::env::var_os("NOSYSNOOPER_RUNTIME_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("nosysnooper")))
        .map(|d| d.join("daemon.sock"))
        .ok_or_else(|| Fail::new("no_service", "XDG_RUNTIME_DIR is not set. Run this from your own login session."))
}

impl Client {
    pub fn new(pin_stdin: bool) -> Self {
        Self { pin: RefCell::new(None), pin_stdin }
    }

    fn send(&self, request: &Value) -> Result<Value, Fail> {
        let offline = |_| Fail::new("no_service", "The NosySnooper service is not running. Start it with: nosysnooper service start");
        let mut stream = UnixStream::connect(socket()?).map_err(offline)?;
        stream.set_read_timeout(Some(Duration::from_secs(40)))?;
        stream.write_all(format!("{request}\n").as_bytes())?;
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line)?;
        Ok(serde_json::from_str(&line)?)
    }

    /// Reads a secret without echoing it. Never taken from the command line,
    /// where other processes and shell history could see it.
    pub fn secret(&self, prompt: &str) -> Result<String, Fail> {
        let value = if self.pin_stdin {
            let mut s = String::new();
            std::io::stdin().read_line(&mut s)?;
            s.trim_end_matches(['\r', '\n']).to_string()
        } else if std::io::stdin().is_terminal() {
            rpassword::prompt_password(format!("{prompt}: "))?
        } else {
            return Err(Fail::new("pin_required", "A PIN is needed. Run in a terminal, or pipe it in with --pin-stdin."));
        };
        if value.is_empty() {
            return Err(Fail::new("pin_required", "No PIN entered."));
        }
        Ok(value)
    }

    pub fn call(&self, cmd: &str, mut args: Value) -> Result<Value, Fail> {
        args["cmd"] = cmd.into();
        loop {
            if let Some(p) = self.pin.borrow().as_ref() {
                args["pin"] = p.as_str().into();
            }
            let reply = self.send(&args)?;
            if reply["ok"] == true {
                return Ok(reply["data"].clone());
            }
            let code = reply["code"].as_str().unwrap_or("error");
            if code == "pin_required" && self.pin.borrow().is_none() {
                let pin = self.secret("NosySnooper PIN")?;
                *self.pin.borrow_mut() = Some(pin);
                continue;
            }
            return Err(Fail::new(code, reply["error"].as_str().unwrap_or("Something went wrong")));
        }
    }

    pub fn get(&self, cmd: &str) -> Result<Value, Fail> {
        self.call(cmd, json!({}))
    }
}
