use super::{Directory, Fault, File, Identity, Kind, Path, io};
use std::ffi::CString;
use std::os::unix::{
    ffi::OsStrExt,
    fs::MetadataExt,
    io::{AsRawFd, FromRawFd},
};

fn component(bytes: &[u8]) -> Result<CString, Fault> {
    CString::new(bytes).map_err(|_| Fault::new(Kind::Range))
}
fn open_at(fd: i32, name: &CString, flags: i32) -> Result<File, Fault> {
    // SAFETY: 只使用固定父描述符和已检查的 NUL 结尾单分量，第四参数按 C 可变参数提升。
    let raw = unsafe {
        libc::openat(
            fd,
            name.as_ptr(),
            flags | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
            0o600_i32,
        )
    };
    if raw < 0 {
        return Err(io::Error::last_os_error().into());
    }
    // SAFETY: 新描述符仅移交一次。
    Ok(unsafe { File::from_raw_fd(raw) })
}
pub(super) fn root(path: &Path) -> Result<File, Fault> {
    open_at(
        libc::AT_FDCWD,
        &component(path.as_os_str().as_bytes())?,
        libc::O_DIRECTORY,
    )
}
pub(super) fn open(parent: &Directory, name: &str, dir: bool) -> Result<File, Fault> {
    let name = component(name.as_bytes())?;
    let fd = parent.pin.handle.as_raw_fd();
    // SAFETY: 不跟随链接，先排除设备和管道。
    let mut stat: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: 有效父目录与可写 stat 缓冲区。
    if unsafe { libc::fstatat(fd, name.as_ptr(), &raw mut stat, libc::AT_SYMLINK_NOFOLLOW) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    if stat.st_mode & libc::S_IFMT == libc::S_IFLNK {
        return Err(Fault::new(Kind::Redirect));
    }
    if stat.st_mode & libc::S_IFMT != if dir { libc::S_IFDIR } else { libc::S_IFREG } {
        return Err(Fault::new(Kind::Type));
    }
    let file = open_at(
        fd,
        &name,
        if dir {
            libc::O_DIRECTORY
        } else {
            libc::O_RDONLY
        },
    )?;
    #[cfg(target_os = "macos")]
    let device = u64::from(stat.st_dev.cast_unsigned());
    #[cfg(target_os = "linux")]
    let device = stat.st_dev;
    if identity(&file)? != (device, stat.st_ino) {
        return Err(Fault::new(Kind::Identity));
    }
    Ok(file)
}
pub(super) fn mkdir(parent: &Directory, name: &str) -> Result<(), Fault> {
    let name = component(name.as_bytes())?;
    // SAFETY: 固定目录内独占创建单分量。
    if unsafe { libc::mkdirat(parent.pin.handle.as_raw_fd(), name.as_ptr(), 0o700) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}
pub(super) fn create(parent: &Directory, name: &str) -> Result<File, Fault> {
    open_at(
        parent.pin.handle.as_raw_fd(),
        &component(name.as_bytes())?,
        libc::O_CREAT | libc::O_EXCL | libc::O_RDWR,
    )
}
pub(super) fn identity(file: &File) -> Result<Identity, Fault> {
    let m = file.metadata()?;
    Ok((m.dev(), m.ino()))
}
pub(super) fn trust_root(file: &File, temporary: bool) -> Result<(), Fault> {
    let m = file.metadata()?;
    // SAFETY: 无参数身份查询。
    let uid = unsafe { libc::geteuid() };
    if (m.uid() != uid && m.uid() != 0)
        || (m.mode() & 0o022 != 0 && !(temporary && m.mode() & 0o1000 != 0))
    {
        return Err(Fault::new(Kind::Permission));
    }
    Ok(())
}
pub(super) fn verify(file: &File, dir: bool) -> Result<(), Fault> {
    let m = file.metadata()?;
    // SAFETY: 只读查询当前有效主体。
    if m.uid() != unsafe { libc::geteuid() }
        || m.mode() & 0o7777 != if dir { 0o700 } else { 0o600 }
        || (!dir && (!m.is_file() || m.nlink() != 1))
        || dir != m.is_dir()
    {
        return Err(Fault::new(Kind::Permission));
    }
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn acl_get_fd(fd: libc::c_int) -> *mut libc::c_void;
            fn acl_free(acl: *mut libc::c_void) -> libc::c_int;
        }
        // SAFETY: Darwin acl_get_fd 查询存活描述符的扩展 ACL，不通过保留的安全属性推测权限。
        let acl = unsafe { acl_get_fd(file.as_raw_fd()) };
        if !acl.is_null() {
            // SAFETY: 唯一持有查询结果，释放一次，不再使用。
            unsafe { acl_free(acl) };
            return Err(Fault::new(Kind::Permission));
        }
        let err = io::Error::last_os_error();
        // Darwin filesec_get_property 对没有 FILESEC_ACL 的有效描述符返回 ENOENT。
        if err.raw_os_error() != Some(libc::ENOENT) {
            return Err(err.into());
        }
    }
    Ok(())
}
pub(super) fn unlink(
    parent: &Directory,
    name: &str,
    file: &File,
    dir: bool,
    budget: &super::Budget,
) -> Result<(), Fault> {
    if identity(&open(parent, name, dir)?)? != identity(file)? {
        return Err(Fault::new(Kind::Identity));
    }
    let name = component(name.as_bytes())?;
    budget.check()?;
    // SAFETY: 已复核同一父描述符内的目标身份，不跟随链接，不为删除改变文件模式。
    if unsafe {
        libc::unlinkat(
            parent.pin.handle.as_raw_fd(),
            name.as_ptr(),
            if dir { libc::AT_REMOVEDIR } else { 0 },
        )
    } != 0
    {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn macos_private_file_rejects_extended_grant() {
    use std::os::unix::fs::OpenOptionsExt;
    let path = std::env::temp_dir().join(format!("auriga-acl-{}", std::process::id()));
    let file = File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&path)
        .unwrap();
    let private = verify(&file, false);
    let grant = std::process::Command::new("/bin/chmod")
        .args(["+a", "everyone allow read"])
        .arg(&path)
        .status();
    let extended = verify(&file, false);
    std::fs::remove_file(path).unwrap();
    private.unwrap();
    assert!(grant.unwrap().success());
    assert_eq!(extended.unwrap_err().kind, Kind::Permission);
}
