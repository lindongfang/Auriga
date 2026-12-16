//! 只比较本轮约定的目录和非密变量。请求中的路径不用于文件访问。
use std::path::Path;
use std::{env, fs};

use sha2::{Digest, Sha256};

use super::{Driver, Result, State, Value, json, matches_marker};

fn plain(path: &Path) -> Option<&Path> {
    let text = path.to_str()?;
    #[cfg(windows)]
    let text = text.strip_prefix(r"\\?\").unwrap_or(text);
    Some(Path::new(text))
}

// desktop-startup.ps1 为每一轮建立独立的同级工作区。
fn startup_workspace(name: &str) -> bool {
    ["Npkginitial", "Npkgcold", "Npkghot"].iter().any(|s| {
        name.strip_prefix(s)
            .is_some_and(|n| matches!(n, "1" | "2" | "3" | "4" | "5"))
    })
}

fn environment_matches(state: &State) -> bool {
    #[cfg(windows)]
    let keys = ["PATH", "PATHEXT", "OS", "PROCESSOR_ARCHITECTURE"];
    #[cfg(unix)]
    let keys = ["PATH"];

    let mut hash = Sha256::new();
    hash.update(&state.nonce);
    for key in keys {
        let Ok(value) = env::var(key) else {
            return false;
        };
        if value.is_empty() {
            return false;
        }
        hash.update([0]);
        hash.update(value.as_bytes());
    }
    matches_marker(
        &state.dir.join("environment.sha256"),
        &format!("{:x}", hash.finalize()),
    )
}

impl State {
    fn relative<'a>(&self, path: &'a Path) -> Option<&'a Path> {
        let root = plain(self.dir.parent()?)?;
        plain(path)?.strip_prefix(root).ok()
    }

    fn process_directory(&self) -> Result<&'static str> {
        let cwd = env::current_dir().map_err(|_| "process-directory")?;
        let relative = self.relative(&cwd).ok_or("process-directory")?;
        let neutral = match self.driver {
            Driver::Agy => "acp-probe-cwd",
            Driver::Codex => "codex-empty-cwd",
        };
        if relative == Path::new("data").join("runtime").join(neutral) {
            if !fs::read_dir(&cwd).is_ok_and(|mut entries| entries.next().is_none()) {
                return Err("nonempty-neutral-directory");
            }
            return Ok(neutral);
        }
        if self.driver == Driver::Agy
            && relative
                .to_str()
                .is_some_and(|s| s == "workspace" || startup_workspace(s))
        {
            return Ok("workspace");
        }
        Err("process-directory")
    }

    pub(super) fn check_launch(&mut self, args: &[String], created: u64) -> Result<()> {
        let mut clean = true;
        let mut stripped = true;
        for (name, _) in env::vars_os() {
            let key = name.to_string_lossy().to_ascii_uppercase();
            clean &= !key.starts_with("AURIGA_MOCK_") && !key.starts_with("AURIGA_HOST_TEST_MOCK_");
            stripped &= !key.starts_with("AURIGA_LOCAL_IPC_") && key != "AURIGA_OWNER_CHANNEL";
        }
        let environment = environment_matches(self);
        let cwd = self.process_directory();
        self.record(&json!({
            "event":"launch", "driver":self.driver.tag(), "args":args,
            "pid":std::process::id(), "created":created.to_string(),
            "noTestOverrides":clean, "ipcStripped":stripped, "environmentMatches":environment,
            "cwd":cwd.ok()
        }));
        cwd?;
        if !clean || !stripped || !environment {
            return Err("environment");
        }
        Ok(())
    }

    pub(super) fn check_workspace(&self, params: &Value, resume: bool) -> Result<&'static str> {
        let supplied = params["cwd"].as_str().ok_or("missing-cwd")?;
        let path = Path::new(supplied);
        let relative = self.relative(path).ok_or("wrong-cwd")?;
        match self.driver {
            Driver::Agy => {
                let cwd = env::current_dir().map_err(|_| "process-directory")?;
                if plain(path) != plain(&cwd) || self.process_directory()? != "workspace" {
                    return Err("wrong-cwd");
                }
                Ok("workspace")
            }
            Driver::Codex => {
                let expected = if resume || !self.sessions.is_empty() {
                    "workspace-b"
                } else {
                    "workspace"
                };
                if relative != Path::new(expected) {
                    return Err("wrong-cwd");
                }
                Ok(expected)
            }
        }
    }
}
