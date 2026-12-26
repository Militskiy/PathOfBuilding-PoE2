//! A saved login belongs to this app, Windows user, profile, client and scope.
//! Bearer tokens, authorization codes and account names are never persisted.
use super::{Failure, Registration, Result, Session, consent::SCOPE, lock};
use crate::item::hash;
use fs2::FileExt;
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use zeroize::Zeroizing;

pub(super) trait Credentials: Send + Sync {
    fn read(&self) -> Result<Option<Zeroizing<String>>>;
    fn replace(&self, value: Option<&str>) -> Result<()>;
}

pub(super) struct Vault {
    home: PathBuf,
    credentials: Arc<dyn Credentials>,
    // A window can only rotate or delete the exact grant that it observed.
    observed: Mutex<Option<String>>,
}

impl Vault {
    pub fn new(home: &Path, credentials: Arc<dyn Credentials>) -> Self {
        Self {
            home: home.into(),
            credentials,
            observed: Mutex::new(None),
        }
    }

    #[cfg(windows)]
    pub fn desktop(home: &Path, reg: &Registration) -> Result<Self> {
        let path = std::path::absolute(home).map_err(|_| Failure::Credential)?;
        let key = hash(&format!(
            "windows-v1\n{}\n{}\n{}\n{:?}\n{}\n{SCOPE}",
            path.to_str().ok_or(Failure::Credential)?.to_lowercase(),
            reg.client_id,
            reg.host,
            reg.ports,
            reg.path
        ));
        // Existing Windows grants are looked up by this exact pre-rename target.
        let target = format!("PoE2 Assistant/GGG/{key}");
        Ok(Self::new(home, Arc::new(win::WindowsCredential(target))))
    }

    pub fn restore(&self, registration: &Registration) -> Result<Option<Session>> {
        let Some(data) = self.credentials.read()? else {
            return Ok(None);
        };
        *lock(&self.observed)? = Some(hash(&data));
        let mut fields = data.split('\n');
        let (Some(account), Some(redirect), Some(token), None) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            return Err(Failure::Credential);
        };
        if !super::character::valid_id(account)
            || !registration.ports.iter().any(|port| {
                redirect == format!("http://{}:{port}{}", registration.host, registration.path)
            })
            || token.is_empty()
            || token.len() > 8192
            || !token.bytes().all(|c| c.is_ascii_graphic())
        {
            return Err(Failure::Credential);
        }
        Ok(Some(Session {
            account: account.into(),
            redirect: redirect.into(),
            access: Zeroizing::default(),
            refresh: Some(Zeroizing::new(token.to_owned())),
            // Restoration is local. The first roster or sync request renews it.
            expires: 0,
            epoch: 0,
            saved: true,
        }))
    }

    // These are empty advisory locks. Keep the network wait separate from the
    // short write lock so Sign out can cancel an in-flight renewal.
    fn exclusive(&self, name: &str) -> Result<File> {
        fs::create_dir_all(&self.home).map_err(|_| Failure::Credential)?;
        let file = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.home.join(name))
            .map_err(|_| Failure::Credential)?;
        file.try_lock_exclusive()
            .map_err(|_| Failure::CredentialBusy)?;
        Ok(file)
    }

    pub fn renewal(&self) -> Result<File> {
        self.exclusive("ggg-renew.lock")
    }

    fn check(&self, expected: &Option<String>) -> Result<()> {
        let actual = self.credentials.read()?;
        if actual.as_deref().map(|value| hash(value)) != *expected {
            return Err(Failure::Changed);
        }
        Ok(())
    }

    pub fn current(&self) -> Result<()> {
        self.check(&*lock(&self.observed)?)
    }

    pub fn replace(&self, session: Option<&Session>) -> Result<()> {
        let blob = session.and_then(|s| {
            let refresh = s.refresh.as_ref()?;
            Some(Zeroizing::new(format!(
                "{}\n{}\n{}",
                s.account,
                s.redirect,
                refresh.as_str()
            )))
        });
        let _exclusive = self.exclusive("ggg-login.lock")?;
        let mut observed = lock(&self.observed)?;
        self.check(&observed)?;
        if blob.is_some() || observed.is_some() {
            self.credentials
                .replace(blob.as_ref().map(|s| s.as_str()))?;
            *observed = blob.as_deref().map(|value| hash(value));
        }
        Ok(())
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use windows::{
        Win32::{
            Foundation::ERROR_NOT_FOUND,
            Security::Credentials::{
                CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
                CREDENTIALW, CredDeleteW, CredFree, CredReadW, CredWriteW,
            },
        },
        core::{HRESULT, PCWSTR, PWSTR},
    };
    use zeroize::Zeroize;

    pub(super) struct WindowsCredential(pub String);

    fn missing(error: &windows::core::Error) -> bool {
        error.code() == HRESULT::from_win32(ERROR_NOT_FOUND.0)
    }
    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain([0]).collect()
    }
    impl Credentials for WindowsCredential {
        fn read(&self) -> Result<Option<Zeroizing<String>>> {
            let target = wide(&self.0);
            let mut raw = std::ptr::null_mut();
            // SAFETY: target is NUL terminated. CredReadW allocates a single
            // block owned by us until CredFree, including the binary blob.
            unsafe {
                match CredReadW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None, &mut raw) {
                    Err(e) if missing(&e) => return Ok(None),
                    Err(_) => return Err(Failure::Credential),
                    Ok(()) => {}
                }
                let credential = raw.as_ref().ok_or(Failure::Credential)?;
                let len = credential.CredentialBlobSize;
                let data = if credential.CredentialBlob.is_null()
                    || !(1..=CRED_MAX_CREDENTIAL_BLOB_SIZE).contains(&len)
                {
                    Err(Failure::Credential)
                } else {
                    let bytes =
                        std::slice::from_raw_parts_mut(credential.CredentialBlob, len as usize);
                    let value = std::str::from_utf8(bytes)
                        .map(|s| Some(Zeroizing::new(s.to_owned())))
                        .map_err(|_| Failure::Credential);
                    bytes.zeroize();
                    value
                };
                CredFree(raw.cast());
                data
            }
        }

        fn replace(&self, value: Option<&str>) -> Result<()> {
            let mut target = wide(&self.0);
            let Some(value) = value else {
                // SAFETY: target is valid for this synchronous call.
                return match unsafe {
                    CredDeleteW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None)
                } {
                    Err(e) if missing(&e) => Ok(()),
                    Err(_) => Err(Failure::Credential),
                    Ok(()) => Ok(()),
                };
            };
            if value.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
                return Err(Failure::Credential);
            }
            let mut user = wide("PoE2 Optimizer");
            let mut blob = Zeroizing::new(value.as_bytes().to_vec());
            let data = CREDENTIALW {
                Type: CRED_TYPE_GENERIC,
                TargetName: PWSTR(target.as_mut_ptr()),
                UserName: PWSTR(user.as_mut_ptr()),
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                CredentialBlobSize: blob.len() as u32,
                CredentialBlob: blob.as_mut_ptr(),
                ..Default::default()
            };
            // SAFETY: both UTF-16 buffers and the counted blob live through
            // this call. No credential is shared with another Windows user.
            unsafe { CredWriteW(&data, 0) }.map_err(|_| Failure::Credential)
        }
    }
}
