//! Who may open the pipe: the account that started Lattice, and nobody else.
//!
//! A pipe made with no descriptor gets its creator's default one, which lets
//! every signed-in account read it, so the pipe is made with this one. It is a
//! protected DACL (it inherits nothing) with a single allow entry for the
//! current account's SID, built from SDDL text.

use std::{ffi::c_void, io, mem::size_of, ptr, slice};

use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, LocalFree},
    Security::{
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            SDDL_REVISION_1,
        },
        GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
        TokenUser,
    },
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

/// The current account's SID as text (`S-1-5-21-…`).
pub(crate) fn current_sid_string() -> io::Result<String> {
    // SAFETY: every pointer handed to a call below is to a local that outlives
    // the call, and the buffers are sized by the call that asks for the size.
    unsafe {
        let mut token: HANDLE = ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let result = (|| {
            let mut needed = 0u32;
            GetTokenInformation(token, TokenUser, ptr::null_mut(), 0, &mut needed);
            // `u64`s, so the TOKEN_USER the buffer holds is aligned.
            let mut buffer = vec![0u64; (needed as usize).div_ceil(8).max(1)];
            if GetTokenInformation(
                token,
                TokenUser,
                buffer.as_mut_ptr().cast(),
                needed,
                &mut needed,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let user = &*(buffer.as_ptr() as *const TOKEN_USER);
            sid_string(user.User.Sid)
        })();
        CloseHandle(token);
        result
    }
}

/// A SID's text.
///
/// # Safety
/// `sid` is a valid SID.
pub(crate) unsafe fn sid_string(sid: *mut c_void) -> io::Result<String> {
    let mut text: *mut u16 = ptr::null_mut();
    // SAFETY: the caller's guarantee; `text` is written by the call.
    unsafe {
        if ConvertSidToStringSidW(sid, &mut text) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut length = 0;
        while *text.add(length) != 0 {
            length += 1;
        }
        let string = String::from_utf16_lossy(slice::from_raw_parts(text, length));
        LocalFree(text.cast());
        Ok(string)
    }
}

/// A security descriptor allowing the current account alone, which frees
/// itself.
pub(crate) struct Descriptor(PSECURITY_DESCRIPTOR);

// SAFETY: the descriptor is immutable memory the OS allocated, read by the
// pipe's creation and freed once.
unsafe impl Send for Descriptor {}
unsafe impl Sync for Descriptor {}

impl Descriptor {
    pub(crate) fn current_account_only() -> io::Result<Self> {
        // `D:P(A;;GA;;;<sid>)`: a protected DACL with one entry, allow, all
        // access, that SID.
        let sddl = format!("D:P(A;;GA;;;{})", current_sid_string()?);
        let wide: Vec<u16> = sddl.encode_utf16().chain(Some(0)).collect();
        let mut descriptor: PSECURITY_DESCRIPTOR = ptr::null_mut();
        // SAFETY: `wide` is NUL-terminated and outlives the call.
        let converted = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                ptr::null_mut(),
            )
        };
        if converted == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(descriptor))
    }

    /// The attributes a pipe is created with. Valid while `self` is.
    pub(crate) fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0,
            // A child process must not inherit the pipe's handle.
            bInheritHandle: 0,
        }
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: allocated by the conversion above, freed here alone.
        unsafe { LocalFree(self.0.cast()) };
    }
}

/// The allow entries of an object's DACL, as SID text, and how many entries
/// of any other kind it holds; read back from the handle itself, which is
/// what a test of "only this account may open it" has to look at.
#[cfg(test)]
pub(crate) fn dacl_of(handle: HANDLE) -> io::Result<(Vec<String>, usize)> {
    use windows_sys::Win32::{
        Foundation::ERROR_SUCCESS,
        Security::{
            ACCESS_ALLOWED_ACE, ACL, ACL_SIZE_INFORMATION, AclSizeInformation,
            Authorization::{GetSecurityInfo, SE_KERNEL_OBJECT},
            DACL_SECURITY_INFORMATION, GetAce, GetAclInformation,
        },
    };

    // SAFETY: the pointers are to locals, and the ACL they come to lives in
    // the descriptor the call allocated, freed at the end.
    unsafe {
        let mut dacl: *mut ACL = ptr::null_mut();
        let mut descriptor: PSECURITY_DESCRIPTOR = ptr::null_mut();
        let status = GetSecurityInfo(
            handle,
            SE_KERNEL_OBJECT,
            DACL_SECURITY_INFORMATION,
            ptr::null_mut(),
            ptr::null_mut(),
            &mut dacl,
            ptr::null_mut(),
            &mut descriptor,
        );
        if status != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        if dacl.is_null() {
            // No DACL at all grants everyone access.
            LocalFree(descriptor.cast());
            return Ok((vec!["everyone: no DACL".to_string()], 0));
        }
        let mut info = ACL_SIZE_INFORMATION { AceCount: 0, AclBytesInUse: 0, AclBytesFree: 0 };
        GetAclInformation(
            dacl,
            (&mut info as *mut ACL_SIZE_INFORMATION).cast(),
            size_of::<ACL_SIZE_INFORMATION>() as u32,
            AclSizeInformation,
        );
        let mut allowed = Vec::new();
        let mut other = 0;
        let mut failure = None;
        for index in 0..info.AceCount {
            let mut ace: *mut c_void = ptr::null_mut();
            GetAce(dacl, index, &mut ace);
            let entry = &*(ace as *const ACCESS_ALLOWED_ACE);
            // ACCESS_ALLOWED_ACE_TYPE is 0; any other type is a denial or an
            // audit entry, which a test counts apart.
            if entry.Header.AceType == 0 {
                let sid = (&entry.SidStart as *const u32 as *mut u32).cast::<c_void>();
                match sid_string(sid) {
                    Ok(text) => allowed.push(text),
                    Err(error) => {
                        failure = Some(error);
                        break;
                    }
                }
            } else {
                other += 1;
            }
        }
        LocalFree(descriptor.cast());
        match failure {
            Some(error) => Err(error),
            None => Ok((allowed, other)),
        }
    }
}
