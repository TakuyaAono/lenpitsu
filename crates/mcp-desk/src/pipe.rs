//! A named pipe. Only the same user can connect, and connections from other PCs are not accepted.
//!
//! The name of the pipe is `\\.\pipe\<channel of the app>-<SID of the user>`. The app listens, and the relay
//! connects.
//! - Access rights: allowed only for the SID of that user (DACL)
//! - From other PCs: refused with `PIPE_REJECT_REMOTE_CLIENTS` (the default of tokio)
//! - Impersonation: the relay checks that the process it connected to belongs to the same user
//!   ([`server_is_same_user`])

use std::io;

use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
    TokenUser,
};
use windows::Win32::System::Pipes::GetNamedPipeServerProcessId;
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::core::{HSTRING, PWSTR};

fn win(e: windows::core::Error) -> io::Error {
    io::Error::from_raw_os_error(e.code().0 & 0xFFFF)
}

/// SID of the owner of a process (string).
fn process_user_sid(process: HANDLE) -> io::Result<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token).map_err(win)?;
        let mut len = 0u32;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut len);
        let mut buf = vec![0u8; len as usize];
        let r = GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr().cast()),
            len,
            &mut len,
        );
        let _ = CloseHandle(token);
        r.map_err(win)?;
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut s = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut s).map_err(win)?;
        let out = s
            .to_string()
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e));
        let _ = LocalFree(Some(HLOCAL(s.0.cast())));
        out
    }
}

/// SID of the current user.
pub fn current_user_sid() -> io::Result<String> {
    process_user_sid(unsafe { GetCurrentProcess() })
}

/// Name of the pipe of this user.
pub fn pipe_name(channel: &str) -> io::Result<String> {
    Ok(format!(r"\\.\pipe\{channel}-{}", current_user_sid()?))
}

/// A security descriptor that grants access only to the user. Valid only while it is alive.
pub struct OwnerOnly {
    sd: PSECURITY_DESCRIPTOR,
    attrs: SECURITY_ATTRIBUTES,
}

impl OwnerOnly {
    /// Only for the current user.
    pub fn new() -> io::Result<Self> {
        let sid = current_user_sid()?;
        // D:P = a DACL that does not inherit. (A;;GA;;;SID) = everything granted to the user. Nobody else
        // gets in
        let sddl = HSTRING::from(format!("D:P(A;;GA;;;{sid})"));
        let mut sd = PSECURITY_DESCRIPTOR::default();
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &sddl,
                SDDL_REVISION_1,
                &mut sd,
                None,
            )
            .map_err(win)?;
        }
        Ok(Self {
            sd,
            attrs: SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: sd.0,
                bInheritHandle: false.into(),
            },
        })
    }
}

impl Drop for OwnerOnly {
    fn drop(&mut self) {
        unsafe {
            let _ = LocalFree(Some(HLOCAL(self.sd.0)));
        }
    }
}

/// Whether the process at the other end of the connected pipe belongs to the same user.
pub fn server_is_same_user(pipe: HANDLE) -> io::Result<bool> {
    unsafe {
        let mut pid = 0u32;
        GetNamedPipeServerProcessId(pipe, &mut pid).map_err(win)?;
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).map_err(win)?;
        let sid = process_user_sid(p);
        let _ = CloseHandle(p);
        Ok(sid? == current_user_sid()?)
    }
}

/// Creates a listener. With `first`, fails if a pipe of the same name already exists (to check that another
/// process has not taken the name).
pub fn create_server(
    name: &str,
    first: bool,
    sec: &mut OwnerOnly,
) -> io::Result<tokio::net::windows::named_pipe::NamedPipeServer> {
    let mut o = tokio::net::windows::named_pipe::ServerOptions::new();
    o.first_pipe_instance(first).reject_remote_clients(true);
    unsafe {
        o.create_with_security_attributes_raw(
            name,
            (&mut sec.attrs as *mut SECURITY_ATTRIBUTES).cast(),
        )
    }
}
