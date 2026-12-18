use super::{SensorProvider, SensorSnapshot};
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
    exe_path: PathBuf,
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
        if self.child.is_some() {
            return Ok(());
        }
        if !self.exe_path.exists() {
            return Err(format!("lhm-bridge not found at {}", self.exe_path.display()));
        }

        let mut cmd = Command::new(&self.exe_path);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);
        if let Some(parent) = self.exe_path.parent() {
            cmd.current_dir(parent);
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("failed to spawn lhm-bridge: {e}"))?;
        let stdin = child.stdin.take().ok_or("missing bridge stdin")?;
        let stdout = child.stdout.take().ok_or("missing bridge stdout")?;
        info!("spawned lhm-bridge from {}", self.exe_path.display());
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
        full_tree: bool,
        extra_hw: &'a [String],
    ) -> Pin<Box<dyn Future<Output = Result<SensorSnapshot, String>> + Send + 'a>> {
        Box::pin(async move {
            self.ensure_spawned()?;

            let cmd_line = if full_tree {
                "all\n".to_string()
            } else if extra_hw.is_empty() {
                "fast\n".to_string()
            } else {
                format!("fast {}\n", extra_hw.join(","))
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

pub fn locate_bridge_exe() -> PathBuf {
    if let Ok(env_path) = std::env::var("LHM_BRIDGE_PATH") {
        let p = PathBuf::from(env_path);
        if p.exists() {
            return p;
        }
    }

    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("lhm-bridge.exe"));
            candidates.push(dir.join("lhm-bridge").join("lhm-bridge.exe"));
        }
    }
    candidates.push(PathBuf::from("lhm-bridge/bin/Release/net10.0/lhm-bridge.exe"));
    candidates.push(PathBuf::from("../lhm-bridge/bin/Release/net10.0/lhm-bridge.exe"));
    candidates.push(PathBuf::from("lhm-bridge/bin/Debug/net10.0/lhm-bridge.exe"));
    candidates.push(PathBuf::from("../lhm-bridge/bin/Debug/net10.0/lhm-bridge.exe"));

    candidates
        .into_iter()
        .find(|p| p.exists())
        .unwrap_or_else(|| PathBuf::from("lhm-bridge.exe"))
}
