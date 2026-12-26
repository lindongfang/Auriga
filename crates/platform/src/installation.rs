//! 安装程序与已安装映像的互斥。维护状态只由安装程序建立或释放。

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::windows::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::path::Path;
use std::ptr;

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, FILE_SHARE_READ};
use windows_sys::Win32::System::Registry::{
    HKEY, KEY_READ, KEY_WOW64_64KEY, REG_OPTION_OPEN_LINK, RegCloseKey, RegOpenCurrentUser,
    RegOpenKeyExW,
};

#[cfg(test)]
mod tests;

// 必须与 Windows 安装器的 UpgradeCode 保持一致，跨版本共用。
const MAINTENANCE: &str = ".auriga-msi-D123A397-459B-41C3-B2FA-033DFFF938EE";
const JOURNAL: windows_sys::core::PCWSTR =
    windows_sys::w!(r"Software\Auriga\Maintenance-D123A397-459B-41C3-B2FA-033DFFF938EE");

/// 进程入口持有的映像读取句柄。普通独立部署没有安装事务。
#[must_use]
pub struct InstallationGuard {
    _image: Option<File>,
}

/// 从本进程实际映像位置检查是否允许启动，不接受调用者传入的目录。
///
/// # Errors
/// 维护目录或恢复登记存在、映像占用冲突或无法确认状态时拒绝启动。
pub fn guard_current_image() -> io::Result<InstallationGuard> {
    acquire(&std::env::current_exe()?)
}

fn named(path: &Path, expected: &str) -> bool {
    path.file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(expected))
}

fn local_root(image: &Path) -> Option<&Path> {
    if !named(image, "auri.exe") && !named(image, "auri-desktop.exe") {
        return None;
    }
    let version = image.parent()?;
    let mut parts = version.file_name()?.to_str()?.split('.');
    for max in [255, 255, 65535] {
        let part = parts.next()?;
        if !part.bytes().all(|b| b.is_ascii_digit()) || part.parse::<u32>().ok()? > max {
            return None;
        }
    }
    let product = version.parent()?;
    let programs = product.parent()?;
    if parts.next().is_some() || !named(product, "Auriga") || !named(programs, "Programs") {
        return None;
    }
    programs.parent()
}

fn check_layout(image: &Path) -> io::Result<()> {
    // 映像、版本、产品目录、Programs。不要跟随这一段内的联接或符号链接。
    for path in image.ancestors().take(4) {
        if fs::symlink_metadata(path)?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    Ok(())
}

struct UserKey(HKEY);

impl Drop for UserKey {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}

fn journal_absent(user: &UserKey) -> io::Result<()> {
    let mut key = ptr::null_mut();
    let status = unsafe {
        RegOpenKeyExW(
            user.0,
            JOURNAL,
            REG_OPTION_OPEN_LINK,
            KEY_READ | KEY_WOW64_64KEY,
            &raw mut key,
        )
    };
    match status {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(()),
        ERROR_SUCCESS => {
            drop(UserKey(key));
            Err(io::ErrorKind::WouldBlock.into())
        }
        code => Err(io::Error::from_raw_os_error(code.cast_signed())),
    }
}

fn acquire(image: &Path) -> io::Result<InstallationGuard> {
    acquire_with(image, || {
        let mut user = ptr::null_mut();
        let status = unsafe { RegOpenCurrentUser(KEY_READ, &raw mut user) };
        if status != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(status.cast_signed()));
        }
        journal_absent(&UserKey(user))
    })
}

fn acquire_with(
    image: &Path,
    check_journal: impl FnOnce() -> io::Result<()>,
) -> io::Result<InstallationGuard> {
    let actual = fs::canonicalize(image)?;
    let Some(root) = local_root(&actual) else {
        if local_root(image).is_some() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        return Ok(InstallationGuard { _image: None });
    };
    check_layout(image)?;
    // 先取得拒绝写入和删除的句柄，再观察维护目录。安装器先建立目录，
    // 再请求现有映像的写访问，因而两个路径不能同时获准进入。
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&actual)?;
    match fs::symlink_metadata(root.join(MAINTENANCE)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            check_journal()?;
            Ok(InstallationGuard { _image: Some(file) })
        }
        Ok(_) => Err(io::ErrorKind::WouldBlock.into()),
        Err(error) => Err(error),
    }
}
