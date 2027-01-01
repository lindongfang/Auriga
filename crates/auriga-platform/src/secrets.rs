//! Windows Credential Manager storage, limited to Auriga's device bindings.

use keyring::{Entry, Error};
use sha2::{Digest, Sha256};

fn entry(key: &str) -> Result<Entry, String> {
    if key.len() > 1024 || !key.starts_with("auriga:device:") || key.contains('\0') {
        return Err("设备标识无效".into());
    }
    let account = format!("{:x}", Sha256::digest(key));
    Entry::new("Auriga.Device", &account).map_err(|_| "无法访问 Windows 凭据管理器".into())
}

pub fn read(key: &str) -> Result<Option<String>, String> {
    match entry(key)?.get_password() {
        Ok(value) => Ok(Some(value)),
        Err(Error::NoEntry) => Ok(None),
        Err(_) => Err("无法读取设备凭据".into()),
    }
}

pub fn write(key: &str, value: Option<&str>) -> Result<(), String> {
    let entry = entry(key)?;
    match value {
        Some(value) => entry
            .set_password(value)
            .map_err(|_| "无法保存设备凭据".into()),
        None => match entry.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(_) => Err("无法移除设备凭据".into()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_foreign_keys() {
        assert!(read("other-app").is_err());
        assert!(write("other-app", None).is_err());
    }
}
