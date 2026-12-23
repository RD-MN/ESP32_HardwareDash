use super::{PollMode, SensorProvider, SensorSnapshot};
use serde::Deserialize;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tracing::{info, warn};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Deserialize)]
struct BridgeRaw {
    ok: bool,
    #[serde(default)]
    err: Option<String>,
    #[serde(default)]
    derived: super::DerivedMetrics,
    #[serde(default)]
    values: std::collections::HashMap<String, f64>,
    #[serde(default)]
    nics: Vec<super::NicSample>,
    #[serde(default)]
    tree: Option<Vec<super::HardwareNode>>,
}

pub struct LhmSidecarProvider {
    exe_path: Result<PathBuf, String>,
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    stdout: Option<BufReader<ChildStdout>>,
}

impl LhmSidecarProvider {
    pub fn new() -> Self {
        Self {
            exe_path: locate_bridge_exe(),
            child: None,
            stdin: None,
            stdout: None,
        }
    }

    fn ensure_spawned(&mut self) -> Result<(), String> {
        if let Some(ref mut c) = self.child {
            match c.try_wait() {
                Ok(None) => return Ok(()),
                Ok(Some(status)) => {
                    warn!("lhm-bridge exited with {status}; respawning");
                    self.reset_process();
                }
                Err(e) => {
                    warn!("lhm-bridge try_wait error: {e}; respawning");
                    self.reset_process();
                }
            }
        }

        let exe_path = self.exe_path.as_ref().map_err(Clone::clone)?;
        if !exe_path.exists() {
            return Err(format!("lhm-bridge not found at {}", exe_path.display()));
        }

        let mut cmd = Command::new(exe_path);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .creation_flags(CREATE_NO_WINDOW);
        if let Some(parent) = exe_path.parent() {
            if !parent.as_os_str().is_empty() {
                cmd.current_dir(parent);
            }
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("failed to spawn lhm-bridge: {e}"))?;
        let stdin = child.stdin.take().ok_or("missing bridge stdin")?;
        let stdout = child.stdout.take().ok_or("missing bridge stdout")?;
        info!("spawned lhm-bridge from {}", exe_path.display());
        self.stdin = Some(stdin);
        self.stdout = Some(BufReader::new(stdout));
        self.child = Some(child);
        Ok(())
    }

    fn reset_process(&mut self) {
        self.stdin = None;
        self.stdout = None;
        if let Some(mut c) = self.child.take() {
            let _ = c.start_kill();
            let _ = c.try_wait();
        }
    }
}

impl Drop for LhmSidecarProvider {
    fn drop(&mut self) {
        self.reset_process();
    }
}

impl SensorProvider for LhmSidecarProvider {
    fn poll<'a>(
        &'a mut self,
        mode: PollMode,
        extra_hw: &'a [String],
    ) -> Pin<Box<dyn Future<Output = Result<SensorSnapshot, String>> + Send + 'a>> {
        Box::pin(async move {
            self.ensure_spawned()?;

            let cmd_line = match mode {
                PollMode::FullTree => "all\n".to_string(),
                PollMode::AllValues => "values\n".to_string(),
                PollMode::Fast if extra_hw.is_empty() => "fast\n".to_string(),
                PollMode::Fast => format!("fast {}\n", extra_hw.join(",")),
            };

            let res: Result<SensorSnapshot, String> =
                match tokio::time::timeout(std::time::Duration::from_secs(10), async {
                    let stdin = self.stdin.as_mut().ok_or("bridge stdin missing")?;
                    stdin
                        .write_all(cmd_line.as_bytes())
                        .await
                        .map_err(|e| format!("bridge write error: {e}"))?;
                    stdin
                        .flush()
                        .await
                        .map_err(|e| format!("bridge flush error: {e}"))?;

                    let stdout = self.stdout.as_mut().ok_or("bridge stdout missing")?;
                    let mut line = String::new();
                    let n = stdout
                        .read_line(&mut line)
                        .await
                        .map_err(|e| format!("bridge read error: {e}"))?;
                    if n == 0 {
                        return Err("lhm-bridge exited unexpectedly".to_string());
                    }

                    let parsed: BridgeRaw = serde_json::from_str(&line)
                        .map_err(|e| format!("bridge json parse error: {e}"))?;
                    if !parsed.ok {
                        return Err(parsed
                            .err
                            .unwrap_or_else(|| "lhm-bridge returned ok=false".into()));
                    }

                    Ok(SensorSnapshot {
                        derived: parsed.derived,
                        values: parsed.values,
                        nics: parsed.nics,
                        tree: parsed.tree.unwrap_or_default(),
                    })
                })
                .await
                {
                    Ok(inner) => inner,
                    Err(_) => Err("lhm-bridge poll timed out after 10s".to_string()),
                };

            if let Err(ref e) = res {
                warn!("resetting lhm-bridge after error: {e}");
                self.reset_process();
            }
            res
        })
    }
}

pub fn locate_bridge_exe_with(
    exe_dir: Option<&std::path::Path>,
    env_override: Option<&str>,
    allow_dev_paths: bool,
) -> Result<PathBuf, String> {
    if allow_dev_paths {
        if let Some(env_path) = env_override.filter(|s| !s.trim().is_empty()) {
            let p = PathBuf::from(env_path);
            if p.exists() {
                return std::fs::canonicalize(&p).or(Ok(p));
            }
        }
    }

    let mut candidates = Vec::new();
    if let Some(dir) = exe_dir {
        candidates.push(dir.join("lhm-bridge").join("lhm-bridge.exe"));
        candidates.push(dir.join("lhm-bridge.exe"));
    }
    if allow_dev_paths {
        candidates.push(PathBuf::from("lhm-bridge/bin/Release/net10.0/lhm-bridge.exe"));
        candidates.push(PathBuf::from("../lhm-bridge/bin/Release/net10.0/lhm-bridge.exe"));
        candidates.push(PathBuf::from("lhm-bridge/bin/Debug/net10.0/lhm-bridge.exe"));
        candidates.push(PathBuf::from("../lhm-bridge/bin/Debug/net10.0/lhm-bridge.exe"));
    }

    for p in candidates {
        if p.exists() {
            return std::fs::canonicalize(&p).or(Ok(p));
        }
    }

    Err("lhm-bridge.exe not found next to host executable".to_string())
}

pub fn locate_bridge_exe() -> Result<PathBuf, String> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(std::path::Path::to_path_buf));
    let env_override = if cfg!(debug_assertions) {
        std::env::var("LHM_BRIDGE_PATH").ok()
    } else {
        None
    };
    locate_bridge_exe_with(exe_dir.as_deref(), env_override.as_deref(), cfg!(debug_assertions))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn locate_bridge_release_ignores_env_and_requires_exe_dir() {
        let uniq = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("esp32_hwm_bridge_{uniq}"));
        let exe_dir = root.join("app");
        let env_dir = root.join("evil");
        std::fs::create_dir_all(exe_dir.join("lhm-bridge")).unwrap();
        std::fs::create_dir_all(&env_dir).unwrap();

        let fake_env_exe = env_dir.join("lhm-bridge.exe");
        std::fs::write(&fake_env_exe, b"stub").unwrap();

        // Missing in exe_dir -> error even though env_override points to existing file
        let res = locate_bridge_exe_with(
            Some(&exe_dir),
            Some(fake_env_exe.to_str().unwrap()),
            false,
        );
        assert!(res.is_err());

        // Present in <exe_dir>\lhm-bridge\lhm-bridge.exe -> resolves canonicalized path
        let real_exe = exe_dir.join("lhm-bridge").join("lhm-bridge.exe");
        std::fs::write(&real_exe, b"stub").unwrap();
        let ok_res = locate_bridge_exe_with(
            Some(&exe_dir),
            Some(fake_env_exe.to_str().unwrap()),
            false,
        )
        .unwrap();
        assert_eq!(ok_res, std::fs::canonicalize(&real_exe).unwrap());

        // Debug mode honors env override
        let dbg_res = locate_bridge_exe_with(
            Some(&exe_dir),
            Some(fake_env_exe.to_str().unwrap()),
            true,
        )
        .unwrap();
        assert_eq!(dbg_res, std::fs::canonicalize(&fake_env_exe).unwrap());

        let _ = std::fs::remove_dir_all(root);
    }
}
