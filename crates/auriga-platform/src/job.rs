//! Windows Job Object 所有权只交给节点独占的子进程。

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::process::Child;
use std::ptr::null;

use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};

/// 持有此句柄直到宿主退出。进程异常退出时 Windows 同样会关闭它。
#[derive(Debug)]
pub struct ManagedJob {
    _handle: OwnedHandle,
}

impl ManagedJob {
    /// 在放行宿主的首条指令前调用。绑定失败时调用者必须终止子进程。
    pub fn attach(child: &Child) -> io::Result<Self> {
        // SAFETY: 空属性产生不可继承、无名的 Job，成功返回的新句柄由本函数接管。
        let raw = unsafe { CreateJobObjectW(null(), null()) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: 上面已排除失败返回值，未复制或转交过该句柄。
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: 两个句柄在调用期间存活，结构体类型和长度与信息类相符。
        unsafe {
            if SetInformationJobObject(
                handle.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&limits).cast(),
                size_of_val(&limits) as u32,
            ) == 0
                || AssignProcessToJobObject(handle.as_raw_handle(), child.as_raw_handle()) == 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(Self { _handle: handle })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    #[test]
    fn closing_job_terminates_host_and_descendant() {
        let script = r#"
process.stdin.once('data', () => {
  const child = require('node:child_process').spawn(process.execPath,
    ['-e', 'setInterval(() => {}, 1000)'], { stdio: 'ignore' });
  console.log(child.pid);
});"#;
        let mut host = Command::new("node")
            .args(["-e", script])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let job = ManagedJob::attach(&host).unwrap();
        host.stdin.take().unwrap().write_all(b"start").unwrap();
        let mut pid = String::new();
        BufReader::new(host.stdout.take().unwrap())
            .read_line(&mut pid)
            .unwrap();
        let pid = pid.trim().parse::<u32>().unwrap();
        drop(job);
        let start = Instant::now();
        while host.try_wait().unwrap().is_none() {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(10));
        }
        let status = Command::new("node")
            .args(["-e", "try {process.kill(+process.argv[1], 0);process.exitCode=1} catch(e){if(e.code!=='ESRCH')throw e}", &pid.to_string()])
            .status().unwrap();
        assert!(status.success());
    }
}
