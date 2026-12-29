//! Independent overlapped reads and writes. Cancellation also wakes a pending connect.
use super::{wire::{Frame, MAX}, *};
use std::sync::{Arc, mpsc::{sync_channel, SyncSender}};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::{IO::*, Pipes::*};

pub fn name() -> Result<String> {
    Ok(format!(r"\\.\pipe\SmoothPlus-{}-{}", sid()?, session(std::process::id())?))
}

fn secured<T>(sddl: &str, f: impl FnOnce(&SECURITY_ATTRIBUTES) -> Result<T>) -> Result<T> {
    unsafe {
        let mut sd = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&HSTRING::from(sddl), SDDL_REVISION_1, &mut sd, None)?;
        let result = f(&SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as _, lpSecurityDescriptor: sd.0, bInheritHandle: FALSE });
        let _ = LocalFree(Some(HLOCAL(sd.0)));
        result
    }
}

// Both hook threads take this lease before installing, including during timeout recovery.
pub(crate) fn lease() -> Result<impl Drop> {
    let user = sid()?;
    named_lease(&user, &format!(r"Local\SmoothPlusKeys-{user}"))
}

fn named_lease(user: &str, name: &str) -> Result<impl Drop> {
    struct Lease(Owned);
    impl Drop for Lease {
        fn drop(&mut self) { unsafe { let _ = ReleaseMutex(self.0.0); } }
    }
    let name = HSTRING::from(name);
    let acl = format!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;{user})S:(ML;;NW;;;ME)");
    let mutex = Owned(secured(&acl, |sa| unsafe { CreateMutexW(Some(sa), false, &name) })?);
    match unsafe { WaitForSingleObject(mutex.0, 450) } {
        WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Lease(mutex)),
        _ => Err(E_FAIL.into())
    }
}

pub struct Pipe {
    file: Owned,
    stop: Owned,
    peer: Option<Owned>,
}

fn event() -> Result<Owned> {
    unsafe { CreateEventW(None, true, false, None).map(Owned) }
}

impl Pipe {
    pub fn server(name: &str) -> Result<Self> {
        let name = HSTRING::from(name);
        let acl = format!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x00100183;;;{})S:(ML;;NW;;;ME)", sid()?);
        let file = secured(&acl, |sa| unsafe {
            let start = Instant::now();
            loop {
                let h = CreateNamedPipeW(&name, PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
                    PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_REJECT_REMOTE_CLIENTS, 1, 8192, 8192, 0, Some(sa));
                if !h.is_invalid() { break Ok(Owned(h)); }
                let err = Error::from_thread();
                if start.elapsed() >= Duration::from_secs(2) { break Err(err); }
                std::thread::sleep(Duration::from_millis(40));
            }
        })?;
        Ok(Self { file, stop: event()?, peer: None })
    }

    pub fn accept(mut self, check: impl FnOnce(u32) -> Result<Owned>) -> Result<Self> {
        unsafe {
            if let Err(e) = self.io(15000, |h, o| ConnectNamedPipe(h, Some(o))) {
                if e.code() != ERROR_PIPE_CONNECTED.to_hresult() { return Err(e); }
            }
            let mut pid = 0;
            GetNamedPipeClientProcessId(self.file.0, &mut pid)?;
            self.peer = Some(check(pid)?);
            Ok(self)
        }
    }

    pub fn client(name: &str, check: impl FnOnce(u32) -> Result<Owned>) -> Result<Self> {
        unsafe {
            let file = Owned(CreateFileW(&HSTRING::from(name), FILE_READ_DATA.0 | FILE_WRITE_DATA.0 | FILE_WRITE_ATTRIBUTES.0 | FILE_READ_ATTRIBUTES.0 | SYNCHRONIZE.0,
                FILE_SHARE_NONE, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION, None)?);
            let mut pid = 0;
            GetNamedPipeServerProcessId(file.0, &mut pid)?;
            let peer = Some(check(pid)?);
            SetNamedPipeHandleState(file.0, Some(&PIPE_READMODE_MESSAGE), None, None)?;
            Ok(Self { file, stop: event()?, peer })
        }
    }

    pub fn alive(&self) -> bool {
        unsafe { PeekNamedPipe(self.file.0, None, 0, None, None, None).is_ok() }
    }

    pub fn cancel(&self) { unsafe { let _ = SetEvent(self.stop.0); } }

    fn io(&self, ms: u32, start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> Result<()>) -> Result<usize> {
        let done = event()?;
        let mut o = OVERLAPPED { hEvent: done.0, ..Default::default() };
        let h = self.file.0;
        let mut n = 0;
        unsafe {
            let wait = [self.stop.0, self.peer.as_ref().map_or(done.0, |p| p.0), done.0];
            let handles = if self.peer.is_some() { &wait[..] } else { &wait[..2] };
            if WaitForMultipleObjects(&handles[..handles.len() - 1], false, 0) != WAIT_TIMEOUT { return Err(E_ABORT.into()); }
            if let Err(e) = start(h, &raw mut o) {
                if e.code() != ERROR_IO_PENDING.to_hresult() { return Err(e); }
                if WaitForMultipleObjects(handles, false, ms).0 != handles.len() as u32 - 1 {
                    let _ = CancelIoEx(h, Some(&o));
                    // The kernel must release the buffer and OVERLAPPED before they go out of scope.
                    let _ = GetOverlappedResult(h, &o, &mut n, true);
                    return Err(E_ABORT.into());
                }
            }
            GetOverlappedResult(h, &o, &mut n, true)?;
        }
        Ok(n as usize)
    }

    pub fn read(&self, ms: u32) -> Result<Frame> {
        let mut data = [0; MAX];
        let n = self.io(ms, |h, o| unsafe { ReadFile(h, Some(&mut data), None, Some(o)) })?;
        Frame::decode(&data[..n]).ok_or_else(|| E_INVALIDARG.into())
    }

    fn write(&self, f: Frame) -> Result<()> {
        let data = f.encode();
        let n = self.io(500, |h, o| unsafe { WriteFile(h, Some(&data), None, Some(o)) })?;
        if n != data.len() { return Err(E_FAIL.into()); }
        Ok(())
    }

    pub fn writer(self: &Arc<Self>) -> Sender {
        let (tx, rx) = sync_channel(256);
        let pipe = self.clone();
        util::thread("helper-write", move || {
            while let Ok(f) = rx.recv() {
                if pipe.write(f).is_err() { break; }
            }
            pipe.cancel();
        });
        Sender(tx, self.clone())
    }
}

#[derive(Clone)]
pub struct Sender(SyncSender<Frame>, Arc<Pipe>);
impl Sender {
    pub fn send(&self, f: Frame) {
        if self.0.try_send(f).is_err() { self.1.cancel(); }
    }
    pub fn cancel(&self) { self.1.cancel(); }
}

pub fn peer(pid: u32, path: &str, client: bool) -> Result<Owned> {
    unsafe {
        let process = Owned(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, pid)?);
        let mut buf = vec![0u16; 32768];
        let mut len = buf.len() as u32;
        QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)?;
        if !same(&String::from_utf16_lossy(&buf[..len as usize]), path)
            || session(pid)? != session(std::process::id())?
            || client && token_sid(process.0)? != sid()? { return Err(E_ACCESSDENIED.into()); }
        Ok(process)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::Key;
    fn local(pid: u32) -> Result<Owned> {
        assert_eq!(pid, std::process::id());
        unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid).map(Owned) }
    }
    #[test]
    fn hook_lease_is_exclusive() {
        let name = format!(r"Local\SmoothPlusTest-{:?}", GUID::new().unwrap());
        let user = sid().unwrap();
        let lease = named_lease(&user, &name).unwrap();
        std::thread::scope(|s| {
            assert!(s.spawn(|| named_lease(&user, &name).is_err()).join().unwrap());
        });
        drop(lease);
        assert!(named_lease(&user, &name).is_ok());
    }
    #[test]
    fn roundtrip_and_disconnect() {
        for allowed in [true, false] {
            let n = format!(r"\\.\pipe\SmoothPlusTest-{:?}", GUID::new().unwrap());
            let server = Pipe::server(&n).unwrap();
            let join = std::thread::spawn(move || {
                let result = server.accept(|pid| if allowed { local(pid) } else { Err(E_ACCESSDENIED.into()) });
                if !allowed { assert!(result.is_err()); return; }
                let s = Arc::new(result.unwrap());
                let tx = s.writer();
                assert!(matches!(s.read(3000).unwrap(), Frame::State(state) if state.enabled && state.win));
                tx.send(Frame::Ready);
                tx.send(Frame::Key(crate::keys::synthetic_win(), 0));
                assert!(s.read(3000).is_err());
            });
            let c = Pipe::client(&n, local);
            if allowed {
                let c = c.unwrap();
                assert!(c.alive());
                c.write(Frame::State(wire::State { enabled: true, win: true, ..Default::default() })).unwrap();
                assert_eq!(c.read(3000).unwrap(), Frame::Ready);
                assert_eq!(c.read(3000).unwrap(), Frame::Key(Key::Win, 0));
            } else if let Ok(c) = c { assert!(c.read(3000).is_err()); }
            join.join().unwrap();
        }
    }
}
