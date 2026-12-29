//! The Windows connection between the service, the app and the command line: a
//! named pipe that only the user who owns the service can open. Empty elsewhere.

#![cfg(windows)]

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::time::{Duration, Instant};
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, GetLastError, LocalFree, ERROR_ALREADY_EXISTS, ERROR_PIPE_CONNECTED, HANDLE, HLOCAL};
use windows::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{GetTokenInformation, TokenUser, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PeekNamedPipe, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT};
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, OpenProcessToken};

fn win(e: windows::core::Error) -> io::Error {
    io::Error::other(e.message())
}

/// The signed-in user's security identifier, as text.
pub fn user_sid() -> io::Result<String> {
    // SAFETY: the buffer is as long as Windows asked for, and what it returns is freed.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).map_err(win)?;
        let mut length = 0;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut length);
        // Whole words, so that the structure inside is aligned.
        let mut buffer = vec![0u64; (length as usize).div_ceil(8).max(1)];
        let read = GetTokenInformation(token, TokenUser, Some(buffer.as_mut_ptr().cast()), length, &mut length);
        let _ = CloseHandle(token);
        read.map_err(win)?;
        let user = &*(buffer.as_ptr().cast::<TOKEN_USER>());
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text).map_err(win)?;
        let sid = text.to_string().map_err(io::Error::other);
        LocalFree(Some(HLOCAL(text.0.cast())));
        sid
    }
}

/// The pipe for this user. A different runtime folder, as used by the tests,
/// gives a different pipe.
pub fn name() -> io::Result<String> {
    let mut name = format!(r"\\.\pipe\nosysnooper-{}", user_sid()?);
    if let Some(dir) = std::env::var_os("NOSYSNOOPER_RUNTIME_DIR") {
        // FNV-1a: only has to be the same in every program.
        let hash = dir.encode_wide().fold(0xcbf2_9ce4_8422_2325u64, |h, c| (h ^ u64::from(c)).wrapping_mul(0x100_0000_01b3));
        name.push_str(&format!("-{hash:016x}"));
    }
    Ok(name)
}

/// One end of a connection.
pub struct Stream {
    pipe: File,
    timeout: Option<Duration>,
}

impl Stream {
    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(Self { pipe: self.pipe.try_clone()?, timeout: self.timeout })
    }

    pub fn set_read_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        self.timeout = timeout;
        Ok(())
    }

    /// Waits until there is something to read, or the other end has gone.
    fn wait(&self, limit: Duration) -> io::Result<()> {
        let end = Instant::now() + limit;
        let mut pause = Duration::from_millis(1);
        loop {
            let mut ready = 0;
            // SAFETY: asking how much is waiting; nothing is read.
            let peeked = unsafe { PeekNamedPipe(HANDLE(self.pipe.as_raw_handle()), None, 0, None, Some(&mut ready), None) };
            if peeked.is_err() || ready > 0 {
                return Ok(());
            }
            if Instant::now() >= end {
                return Err(io::ErrorKind::TimedOut.into());
            }
            std::thread::sleep(pause);
            pause = (pause * 2).min(Duration::from_millis(20));
        }
    }
}

impl Read for Stream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if let Some(limit) = self.timeout {
            self.wait(limit)?;
        }
        match self.pipe.read(buffer) {
            // The other end closed.
            Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(0),
            other => other,
        }
    }
}

impl Write for Stream {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.pipe.write(buffer)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Connects to the service. Waits a moment if every instance is busy.
pub fn connect() -> io::Result<Stream> {
    let name = name()?;
    let end = Instant::now() + Duration::from_secs(2);
    loop {
        match OpenOptions::new().read(true).write(true).open(&name) {
            Ok(pipe) => return Ok(Stream { pipe, timeout: None }),
            // ERROR_PIPE_BUSY
            Err(e) if e.raw_os_error() == Some(231) && Instant::now() < end => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(e),
        }
    }
}

/// The service's side.
pub struct Listener {
    name: HSTRING,
    sid: String,
    waiting: Option<File>,
    /// Held for as long as the service runs.
    only: HANDLE,
}

// SAFETY: the handle is only closed, once, by whoever owns the listener.
unsafe impl Send for Listener {}

impl Drop for Listener {
    fn drop(&mut self) {
        // SAFETY: our own handle.
        let _ = unsafe { CloseHandle(self.only) };
    }
}

impl Listener {
    /// Fails if another copy already has the pipe, so there is only one service.
    pub fn bind() -> io::Result<Self> {
        let pipe = name()?;
        let lock = HSTRING::from(format!("Local\\{}", pipe.trim_start_matches(r"\\.\pipe\")));
        // SAFETY: the error is read straight after the call that sets it.
        let (only, taken) = unsafe {
            let only = CreateMutexW(None, false, PCWSTR(lock.as_ptr())).map_err(win)?;
            (only, GetLastError() == ERROR_ALREADY_EXISTS)
        };
        let mut listener = Self { name: HSTRING::from(pipe), sid: user_sid()?, waiting: None, only };
        if taken {
            return Err(io::ErrorKind::AddrInUse.into());
        }
        listener.waiting = Some(listener.instance(true)?);
        Ok(listener)
    }

    fn instance(&self, first: bool) -> io::Result<File> {
        // Full access for this user and nobody else.
        let rule = HSTRING::from(format!("D:P(A;;GA;;;{})", self.sid));
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: the descriptor is freed after the pipe has copied it.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(&rule, SDDL_REVISION_1, &mut descriptor, None).map_err(win)?;
            let security = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: descriptor.0, bInheritHandle: false.into() };
            let mode = if first { PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE } else { PIPE_ACCESS_DUPLEX };
            let handle = CreateNamedPipeW(
                PCWSTR(self.name.as_ptr()),
                mode,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                64 * 1024,
                64 * 1024,
                0,
                Some(&security),
            );
            LocalFree(Some(HLOCAL(descriptor.0)));
            if handle.is_invalid() {
                return Err(io::Error::last_os_error());
            }
            Ok(File::from_raw_handle(handle.0))
        }
    }

    /// Waits for the next caller.
    pub fn accept(&mut self) -> io::Result<Stream> {
        let pipe = match self.waiting.take() {
            Some(p) => p,
            None => self.instance(false)?,
        };
        // SAFETY: a pipe handle owned by `pipe`.
        if let Err(e) = unsafe { ConnectNamedPipe(HANDLE(pipe.as_raw_handle()), None) } {
            // The caller connected before we asked.
            if e.code() != ERROR_PIPE_CONNECTED.to_hresult() {
                return Err(win(e));
            }
        }
        // The next instance is ready before this caller is served.
        self.waiting = Some(self.instance(false)?);
        Ok(Stream { pipe, timeout: None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_service_and_messages_both_ways() {
        std::env::set_var("NOSYSNOOPER_RUNTIME_DIR", format!("pipe-test-{}", std::process::id()));
        let mut listener = Listener::bind().unwrap();
        assert!(Listener::bind().is_err(), "a second service must not get the pipe");
        let server = std::thread::spawn(move || {
            let mut s = listener.accept().unwrap();
            let mut got = [0u8; 4];
            s.read_exact(&mut got).unwrap();
            s.write_all(b"pong").unwrap();
            got
        });
        let mut client = connect().unwrap();
        client.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        client.write_all(b"ping").unwrap();
        let mut reply = [0u8; 4];
        client.read_exact(&mut reply).unwrap();
        assert_eq!(&reply, b"pong");
        assert_eq!(&server.join().unwrap(), b"ping");
    }
}
