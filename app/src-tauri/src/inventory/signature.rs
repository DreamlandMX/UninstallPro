//! 文件的 Authenticode 数字签名：WinVerifyTrust（不联网查吊销），取签名者名称。

use crate::i18n::tr;
use serde::Serialize;
use std::path::Path;

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Sig {
    /// 签名有效
    Signed { signer: String },
    /// 没有签名
    Unsigned,
    /// 有签名但验证不通过（证书过期且没有时间戳、不受信任、文件被改过等）
    Invalid { signer: Option<String> },
}

impl Sig {
    pub fn signer(&self) -> Option<&str> {
        match self {
            Sig::Signed { signer } => Some(signer),
            Sig::Invalid { signer } => signer.as_deref(),
            Sig::Unsigned => None,
        }
    }
}

#[cfg(windows)]
pub fn check(path: &Path) -> Option<Sig> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::{HANDLE, HWND};
    use windows::Win32::Security::Cryptography::{CERT_NAME_SIMPLE_DISPLAY_TYPE, CertGetNameStringW};
    use windows::Win32::Security::WinTrust::{
        WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL,
        WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE, WTHelperGetProvSignerFromChain,
        WTHelperProvDataFromStateData, WinVerifyTrust,
    };
    use windows::core::PCWSTR;

    if !path.is_file() {
        return None;
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    unsafe {
        let mut file = WINTRUST_FILE_INFO {
            cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
            pcwszFilePath: PCWSTR(wide.as_ptr()),
            hFile: HANDLE::default(),
            pgKnownSubject: std::ptr::null_mut(),
        };
        let mut data = WINTRUST_DATA {
            cbStruct: size_of::<WINTRUST_DATA>() as u32,
            dwUIChoice: WTD_UI_NONE,
            fdwRevocationChecks: WTD_REVOKE_NONE,
            dwUnionChoice: WTD_CHOICE_FILE,
            Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
            dwStateAction: WTD_STATEACTION_VERIFY,
            dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
            ..Default::default()
        };
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let status = WinVerifyTrust(HWND::default(), &mut action, &mut data as *mut _ as *mut _);

        let mut signer = None;
        let prov = WTHelperProvDataFromStateData(data.hWVTStateData);
        if !prov.is_null() {
            let sg = WTHelperGetProvSignerFromChain(prov, 0, false, 0);
            if !sg.is_null() && (*sg).csCertChain > 0 && !(*sg).pasCertChain.is_null() {
                let cert = (*(*sg).pasCertChain).pCert;
                if !cert.is_null() {
                    let mut buf = [0u16; 512];
                    let n = CertGetNameStringW(cert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, None, Some(&mut buf));
                    if n > 1 {
                        signer = Some(String::from_utf16_lossy(&buf[..n as usize - 1]).trim().to_string()).filter(|s| !s.is_empty());
                    }
                }
            }
        }
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        let _ = WinVerifyTrust(HWND::default(), &mut action, &mut data as *mut _ as *mut _);

        const TRUST_E_NOSIGNATURE: i32 = 0x800B_0100_u32 as i32;
        const TRUST_E_SUBJECT_FORM_UNKNOWN: i32 = 0x800B_0003_u32 as i32;
        const TRUST_E_PROVIDER_UNKNOWN: i32 = 0x800B_0001_u32 as i32;
        Some(match status {
            0 => Sig::Signed { signer: signer.unwrap_or_else(|| tr("未知签名者", "Unknown signer").into()) },
            TRUST_E_NOSIGNATURE | TRUST_E_SUBJECT_FORM_UNKNOWN | TRUST_E_PROVIDER_UNKNOWN if signer.is_none() => Sig::Unsigned,
            _ => Sig::Invalid { signer },
        })
    }
}

#[cfg(not(windows))]
pub fn check(_path: &Path) -> Option<Sig> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_and_unsigned() {
        let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        // explorer.exe 是嵌入签名的
        let s = check(&Path::new(&windir).join("explorer.exe")).unwrap();
        assert!(matches!(&s, Sig::Signed { signer } if signer.contains("Microsoft")), "{s:?}");
        // 自己写一个没签名的 exe（只要是个文件就行：WinVerifyTrust 对非 PE 也返回无签名）
        let p = std::env::temp_dir().join(format!("up-unsigned-{}.exe", std::process::id()));
        std::fs::write(&p, b"MZ not really a program").unwrap();
        assert_eq!(check(&p), Some(Sig::Unsigned));
        let _ = std::fs::remove_file(&p);
        assert_eq!(check(Path::new(r"C:\no\such\file.exe")), None);
    }
}
