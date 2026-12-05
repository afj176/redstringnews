//! Unlock through PAM for the current user (spec/ui.md 4.9, Linux column).
//!
//! Windows asks Windows Hello; Linux does what screen lockers do: a non-root process verifies its
//! own user's password through the PAM stack (pam_unix runs its setuid `unix_chkpwd` helper, and a
//! stack that includes pam_fprintd accepts a fingerprint the same way). The password is never
//! logged or stored: it lives in a [`Secret`] that is zeroed when dropped, and the copy handed to
//! PAM is zeroed by PAM before it is freed.

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;

const PAM_SUCCESS: c_int = 0;
const PAM_PROMPT_ECHO_OFF: c_int = 1;
const PAM_PROMPT_ECHO_ON: c_int = 2;
const PAM_ERROR_MSG: c_int = 3;
const PAM_TEXT_INFO: c_int = 4;
const PAM_BUF_ERR: c_int = 5;
const PAM_CONV_ERR: c_int = 19;

#[repr(C)]
struct PamMessage {
    msg_style: c_int,
    msg: *const c_char,
}

#[repr(C)]
struct PamResponse {
    resp: *mut c_char,
    resp_retcode: c_int,
}

type ConvFn = unsafe extern "C" fn(c_int, *mut *const PamMessage, *mut *mut PamResponse, *mut c_void) -> c_int;

#[repr(C)]
struct PamConv {
    conv: ConvFn,
    appdata_ptr: *mut c_void,
}

#[link(name = "pam")]
unsafe extern "C" {
    fn pam_start(service: *const c_char, user: *const c_char, conv: *const PamConv, pamh: *mut *mut c_void) -> c_int;
    fn pam_authenticate(pamh: *mut c_void, flags: c_int) -> c_int;
    fn pam_end(pamh: *mut c_void, status: c_int) -> c_int;
}

unsafe extern "C" {
    fn calloc(n: usize, size: usize) -> *mut c_void;
    fn malloc(size: usize) -> *mut c_void;
    fn getuid() -> u32;
    fn getpwuid(uid: u32) -> *const *const c_char;
}

/// A password that is zeroed when dropped.
pub struct Secret(Vec<u8>);

impl Secret {
    pub fn new(s: String) -> Secret {
        Secret(s.into_bytes())
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        for b in self.0.iter_mut() {
            unsafe { std::ptr::write_volatile(b, 0) };
        }
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    }
}

/// The service whose stack is used: our own file when installed (packaging/pam.d), else `login`,
/// else `other`.
pub fn service() -> &'static str {
    if Path::new("/etc/pam.d/redstringnews").exists() {
        "redstringnews"
    } else if Path::new("/etc/pam.d/login").exists() {
        "login"
    } else {
        "other"
    }
}

/// The current user's login name (from the password database, not the environment).
pub fn user() -> Option<String> {
    unsafe {
        let pw = getpwuid(getuid());
        if pw.is_null() || (*pw).is_null() {
            return None;
        }
        Some(CStr::from_ptr(*pw).to_string_lossy().into_owned())
    }
}

struct Conversation<'a> {
    password: Option<&'a [u8]>,
    user: &'a [u8],
    info: &'a mut dyn FnMut(&str),
}

/// A NUL-terminated copy in malloc'd memory (PAM frees responses with free()).
unsafe fn c_copy(bytes: &[u8]) -> *mut c_char {
    unsafe {
        let p = malloc(bytes.len() + 1) as *mut u8;
        if !p.is_null() {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            *p.add(bytes.len()) = 0;
        }
        p as *mut c_char
    }
}

unsafe extern "C" fn converse(n: c_int, msg: *mut *const PamMessage, resp: *mut *mut PamResponse, data: *mut c_void) -> c_int {
    unsafe {
        if n <= 0 || msg.is_null() || resp.is_null() || data.is_null() {
            return PAM_CONV_ERR;
        }
        let conv = &mut *(data as *mut Conversation);
        let out = calloc(n as usize, std::mem::size_of::<PamResponse>()) as *mut PamResponse;
        if out.is_null() {
            return PAM_BUF_ERR;
        }
        for i in 0..n as usize {
            // Linux-PAM passes an array of pointers.
            let m = *msg.add(i);
            if m.is_null() {
                continue;
            }
            let text = if (*m).msg.is_null() { String::new() } else { CStr::from_ptr((*m).msg).to_string_lossy().into_owned() };
            match (*m).msg_style {
                PAM_PROMPT_ECHO_OFF => match conv.password {
                    // One answer only: a second password prompt (e.g. "new password") is refused.
                    Some(p) => {
                        (*out.add(i)).resp = c_copy(p);
                        conv.password = None;
                    }
                    None => return PAM_CONV_ERR,
                },
                PAM_PROMPT_ECHO_ON => (*out.add(i)).resp = c_copy(conv.user),
                PAM_ERROR_MSG | PAM_TEXT_INFO => (conv.info)(text.trim()),
                _ => {}
            }
        }
        *resp = out;
        PAM_SUCCESS
    }
}

/// Starts a transaction for the current user and ends it at once: whether PAM can be used.
pub fn available() -> bool {
    let Some(user) = user() else { return false };
    let (Ok(svc), Ok(u)) = (CString::new(service()), CString::new(user.clone())) else { return false };
    let mut info = |_: &str| {};
    let mut c = Conversation { password: None, user: user.as_bytes(), info: &mut info };
    let conv = PamConv { conv: converse, appdata_ptr: &mut c as *mut Conversation as *mut c_void };
    let mut h: *mut c_void = std::ptr::null_mut();
    unsafe {
        let r = pam_start(svc.as_ptr(), u.as_ptr(), &conv, &mut h);
        if !h.is_null() {
            pam_end(h, r);
        }
        r == PAM_SUCCESS
    }
}

/// Checks the password of the current user. `info` receives PAM's messages (for example a
/// fingerprint reader's "Place your finger"). Ok(false) is a wrong password.
pub fn authenticate(password: Secret, info: &mut dyn FnMut(&str)) -> Result<bool, String> {
    let user = user().ok_or_else(|| "The current user is not in the password database.".to_string())?;
    let svc = CString::new(service()).map_err(|e| e.to_string())?;
    let u = CString::new(user.clone()).map_err(|e| e.to_string())?;
    let mut c = Conversation { password: Some(&password.0), user: user.as_bytes(), info };
    let conv = PamConv { conv: converse, appdata_ptr: &mut c as *mut Conversation as *mut c_void };
    let mut h: *mut c_void = std::ptr::null_mut();
    unsafe {
        let r = pam_start(svc.as_ptr(), u.as_ptr(), &conv, &mut h);
        if r != PAM_SUCCESS || h.is_null() {
            if !h.is_null() {
                pam_end(h, r);
            }
            return Err(format!("PAM could not start ({r})."));
        }
        let r = pam_authenticate(h, 0);
        pam_end(h, r);
        drop(c);
        drop(password);
        Ok(r == PAM_SUCCESS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transaction_starts_for_current_user() {
        assert!(user().is_some());
        assert!(available());
    }

    #[test]
    fn wrong_password_is_refused() {
        let mut seen = Vec::new();
        let r = authenticate(Secret::new("definitely-not-the-password-\u{1}".into()), &mut |m| seen.push(m.to_string()));
        assert_eq!(r, Ok(false));
    }
}
