//! 固定目录句柄禁止共享删除，逐级拒绝重解析点。
use super::{Directory, Fault, File, Identity, Kind, Path, io};
use std::os::windows::{
    ffi::OsStrExt,
    io::{AsRawHandle, FromRawHandle},
};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::{INVALID_HANDLE_VALUE, LocalFree},
    Security::{
        ACCESS_ALLOWED_ACE,
        Authorization::{
            ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
            SE_FILE_OBJECT,
        },
        DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetSecurityDescriptorControl,
        GetSecurityDescriptorOwner, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
        SE_DACL_PROTECTED, SECURITY_ATTRIBUTES,
    },
    Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, CREATE_NEW, CreateDirectoryW, CreateFileW, DELETE,
        FILE_ATTRIBUTE_DEVICE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL,
        FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_BASIC_INFO,
        FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TRAVERSE, FILE_WRITE_ATTRIBUTES,
        FileBasicInfo, FileDispositionInfo, GetFileInformationByHandle, OPEN_EXISTING,
        READ_CONTROL, SetFileInformationByHandle,
    },
};

struct Descriptor(PSECURITY_DESCRIPTOR);
impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: 描述符由转换或查询接口分配，且仅此处释放。
        unsafe {
            LocalFree(self.0);
        }
    }
}
fn rights(dir: bool) -> u32 {
    FILE_GENERIC_READ | FILE_GENERIC_WRITE | DELETE | if dir { FILE_TRAVERSE } else { 0 }
}
fn descriptor(dir: bool) -> Result<Descriptor, Fault> {
    let sid = crate::ipc::current_os_user_id().map_err(|_| Fault::new(Kind::Query))?;
    parse_descriptor(&format!("O:{sid}D:P(A;;0x{:x};;;{sid})", rights(dir)))
}
fn parse_descriptor(text: &str) -> Result<Descriptor, Fault> {
    let sddl: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let mut sd = null_mut();
    // SAFETY: NUL 结尾 SDDL，仅使用系统返回的主体标识。
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &raw mut sd,
            null_mut(),
        )
    } == 0
    {
        return Err(last());
    }
    Ok(Descriptor(sd))
}
fn attrs(sd: &Descriptor) -> SECURITY_ATTRIBUTES {
    SECURITY_ATTRIBUTES {
        nLength: u32::try_from(std::mem::size_of::<SECURITY_ATTRIBUTES>()).unwrap_or_default(),
        lpSecurityDescriptor: sd.0,
        bInheritHandle: 0,
    }
}
fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}
fn last() -> Fault {
    io::Error::last_os_error().into()
}
// 既有父目录可含系统维护项，但其他普通主体不能替换子项或改写父授权。
fn trust_parent(file: &File) -> Result<(), Fault> {
    use windows_sys::Win32::{
        Foundation::GENERIC_ALL,
        Security::{
            INHERIT_ONLY_ACE, IsWellKnownSid, WinBuiltinAdministratorsSid, WinLocalSystemSid,
        },
        Storage::FileSystem::{FILE_DELETE_CHILD, WRITE_DAC, WRITE_OWNER},
    };
    let mut owner = null_mut();
    let mut acl = null_mut();
    let mut raw = null_mut();
    // SAFETY: 只读取固定父目录句柄的属主与访问表，指针由返回描述符持有。
    let code = unsafe {
        GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &raw mut owner,
            null_mut(),
            &raw mut acl,
            null_mut(),
            &raw mut raw,
        )
    };
    if code != 0 {
        return Err(last_query(code));
    }
    let _sd = Descriptor(raw);
    let expected = descriptor(true)?;
    let mut user = null_mut();
    let mut defaulted = 0;
    // SAFETY: GetAce 返回系统已验证 ACL 内的有效条目，只解读普通允许项。
    unsafe {
        if owner.is_null()
            || acl.is_null()
            || GetSecurityDescriptorOwner(expected.0, &raw mut user, &raw mut defaulted) == 0
            || user.is_null()
        {
            return Err(Fault::new(Kind::Query));
        }
        let trusted = |sid| {
            EqualSid(user, sid) != 0
                || IsWellKnownSid(sid, WinLocalSystemSid) != 0
                || IsWellKnownSid(sid, WinBuiltinAdministratorsSid) != 0
        };
        if !trusted(owner) {
            return Err(Fault::new(Kind::Permission));
        }
        for index in 0..u32::from((*acl).AceCount) {
            let mut ace = null_mut();
            if GetAce(acl, index, &raw mut ace) == 0 || ace.is_null() {
                return Err(Fault::new(Kind::Query));
            }
            let header = &*ace.cast::<windows_sys::Win32::Security::ACE_HEADER>();
            if header.AceType == 1 || u32::from(header.AceFlags) & INHERIT_ONLY_ACE != 0 {
                continue;
            }
            if header.AceType != 0 {
                return Err(Fault::new(Kind::Unsupported));
            }
            let item = &*ace.cast::<ACCESS_ALLOWED_ACE>();
            if item.Mask & (FILE_DELETE_CHILD | WRITE_OWNER | WRITE_DAC | GENERIC_ALL) != 0
                && !trusted((&raw const item.SidStart).cast_mut().cast())
            {
                return Err(Fault::new(Kind::Permission));
            }
        }
    }
    Ok(())
}
fn last_query(code: u32) -> Fault {
    Fault {
        code: Some(code.cast_signed()),
        ..Fault::new(Kind::Query)
    }
}
pub(super) fn mkdir(parent: &Directory, name: &str) -> Result<(), Fault> {
    trust_parent(&parent.handle)?;
    let sd = descriptor(true)?;
    // SAFETY: 有效路径与存活的访问控制描述符。
    if unsafe { CreateDirectoryW(wide(&parent.path.join(name)).as_ptr(), &attrs(&sd)) } == 0 {
        return Err(last());
    }
    Ok(())
}
pub(super) fn open(path: &Path, dir: bool, remove: bool) -> Result<File, Fault> {
    let access = FILE_READ_ATTRIBUTES
        | READ_CONTROL
        | if dir { FILE_LIST_DIRECTORY } else { 0 }
        | if remove {
            DELETE | FILE_WRITE_ATTRIBUTES
        } else {
            0
        };
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | if dir { 0 } else { FILE_SHARE_DELETE };
    // SAFETY: 只打开对象自身，不跟随重解析点，返回值交给 File。
    let raw = unsafe {
        CreateFileW(
            wide(path).as_ptr(),
            access,
            share,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            null_mut(),
        )
    };
    if raw == INVALID_HANDLE_VALUE {
        return Err(last());
    }
    // SAFETY: 新取得的有效句柄只移交一次。
    let f = unsafe { File::from_raw_handle(raw) };
    check_type(&f, dir)?;
    Ok(f)
}
fn info(file: &File) -> Result<BY_HANDLE_FILE_INFORMATION, Fault> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: 有效句柄与独占输出缓冲。
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &raw mut info) } == 0 {
        return Err(last());
    }
    Ok(info)
}
fn check_type(file: &File, dir: bool) -> Result<(), Fault> {
    let attr = info(file)?.dwFileAttributes;
    if attr & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(Fault::new(Kind::Redirect));
    }
    if (attr & FILE_ATTRIBUTE_DIRECTORY != 0) != dir || attr & FILE_ATTRIBUTE_DEVICE != 0 {
        return Err(Fault::new(Kind::Type));
    }
    Ok(())
}
pub(super) fn identity(file: &File) -> Result<Identity, Fault> {
    let i = info(file)?;
    Ok((
        u64::from(i.dwVolumeSerialNumber),
        (u64::from(i.nFileIndexHigh) << 32) | u64::from(i.nFileIndexLow),
    ))
}
pub(super) fn create(parent: &Directory, name: &str) -> Result<File, Fault> {
    trust_parent(&parent.handle)?;
    let sd = descriptor(false)?;
    // SAFETY: 独占创建，授权在首次打开时生效。
    let raw = unsafe {
        CreateFileW(
            wide(&parent.path.join(name)).as_ptr(),
            FILE_GENERIC_READ | FILE_GENERIC_WRITE,
            FILE_SHARE_READ,
            &attrs(&sd),
            CREATE_NEW,
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        )
    };
    if raw == INVALID_HANDLE_VALUE {
        return Err(last());
    }
    // SAFETY: 新句柄由 File 独占。
    Ok(unsafe { File::from_raw_handle(raw) })
}
pub(super) fn verify(file: &File, dir: bool) -> Result<(), Fault> {
    check_type(file, dir)?;
    let i = info(file)?;
    if !dir && (i.nNumberOfLinks != 1 || i.dwFileAttributes & FILE_ATTRIBUTE_READONLY != 0) {
        return Err(Fault::new(Kind::Permission));
    }
    let mut owner = null_mut();
    let mut acl = null_mut();
    let mut raw = null_mut();
    // SAFETY: OWNER 和 DACL 指针借用返回的描述符，直到校验完成。
    let code = unsafe {
        GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &raw mut owner,
            null_mut(),
            &raw mut acl,
            null_mut(),
            &raw mut raw,
        )
    };
    if code != 0 {
        return Err(io::Error::from_raw_os_error(code.cast_signed()).into());
    }
    let sd = Descriptor(raw);
    let expected = descriptor(dir)?;
    let mut user = null_mut();
    let mut defaulted = 0;
    let mut control = 0;
    let mut revision = 0;
    let mut ace = null_mut();
    // SAFETY: 所有指针均来自有效的系统描述符，校验指针、条数和类型后才访问允许项。
    unsafe {
        if GetSecurityDescriptorControl(sd.0, &raw mut control, &raw mut revision) == 0
            || GetSecurityDescriptorOwner(expected.0, &raw mut user, &raw mut defaulted) == 0
        {
            return Err(last());
        }
        if acl.is_null()
            || owner.is_null()
            || user.is_null()
            || control & SE_DACL_PROTECTED == 0
            || (*acl).AceCount != 1
            || EqualSid(user, owner) == 0
            || GetAce(acl, 0, &raw mut ace) == 0
            || ace.is_null()
        {
            return Err(Fault::new(Kind::Permission));
        }
        let item = &*ace.cast::<ACCESS_ALLOWED_ACE>();
        if item.Header.AceType != 0
            || item.Header.AceFlags != 0
            || item.Mask != rights(dir)
            || EqualSid(user, (&raw const item.SidStart).cast_mut().cast()) == 0
        {
            return Err(Fault::new(Kind::Permission));
        }
    }
    Ok(())
}
pub(super) fn unlink(
    _parent: &Directory,
    _name: &str,
    file: &File,
    dir: bool,
    budget: &super::Budget,
) -> Result<(), Fault> {
    let meta = info(file)?;
    budget.check()?;
    let readonly = meta.dwFileAttributes & FILE_ATTRIBUTE_READONLY != 0;
    let set = |attr| {
        let basic = FILE_BASIC_INFO {
            FileAttributes: attr,
            ..Default::default()
        };
        // SAFETY: 按已验证的同一文件句柄设置基本属性，时间字段为零表示不变。
        unsafe {
            SetFileInformationByHandle(
                file.as_raw_handle(),
                FileBasicInfo,
                (&raw const basic).cast(),
                u32::try_from(std::mem::size_of_val(&basic)).unwrap_or_default(),
            )
        }
    };
    if readonly {
        if !dir && meta.nNumberOfLinks != 1 {
            return Err(Fault::new(Kind::Identity));
        }
        let flags = meta.dwFileAttributes & !FILE_ATTRIBUTE_READONLY;
        if set(if flags == 0 {
            FILE_ATTRIBUTE_NORMAL
        } else {
            flags
        }) == 0
        {
            return Err(last());
        }
    }
    if let Err(mut fault) = budget.check() {
        if readonly && set(meta.dwFileAttributes) == 0 {
            fault.rollback = Some(Kind::Restore);
            fault.effect = super::Effect::Possible;
        }
        return Err(fault);
    }
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: 只删除已核验的对象，系统拒绝非空目录。
    if unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&raw const disposition).cast(),
            u32::try_from(std::mem::size_of_val(&disposition)).unwrap_or_default(),
        )
    } == 0
    {
        let mut fault = last();
        if readonly && set(meta.dwFileAttributes) == 0 {
            fault.rollback = Some(Kind::Restore);
            fault.effect = super::Effect::Possible;
        }
        return Err(fault);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parent_delete_child_refused_but_inherit_only_does_not_propagate() {
        let root = Directory::temporary("auri-acl").unwrap();
        let user = crate::ipc::current_os_user_id().unwrap();
        for (name, extra, reject) in [
            ("unsafe", "(A;;0x40;;;WD)", true),
            ("inherit", "(A;OICIIO;FA;;;WD)", false),
        ] {
            let path = root.directory().path().join(name);
            let sd = parse_descriptor(&format!("O:{user}D:P(A;;FA;;;{user}){extra}")).unwrap();
            // SAFETY: 测试目录名与安全描述符在调用期间有效。
            assert_ne!(
                unsafe { CreateDirectoryW(wide(&path).as_ptr(), &attrs(&sd)) },
                0
            );
            let parent = root.directory().existing(name).unwrap();
            let result = parent.exclusive("child");
            if reject {
                assert_eq!(result.unwrap_err().kind, Kind::Permission);
                assert!(!path.join("child").exists());
            } else {
                let child = result.unwrap();
                let file = child.copy("private", &mut &b"x"[..]).unwrap();
                file.verify().unwrap();
                file.remove(&mut super::super::Budget::default()).unwrap();
                drop(file);
                child.remove_empty().unwrap();
            }
            drop(parent);
            std::fs::remove_dir(path).unwrap();
        }
        root.remove_empty().unwrap();
    }
}
