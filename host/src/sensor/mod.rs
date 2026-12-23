pub mod lhm_sidecar;
pub mod network;
pub mod rtss;

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DerivedMetrics {
    pub cpu_percent: i32,
    pub cpu_temp: f64,
    pub cpu_watt: i32,
    pub gpu_percent: i32,
    pub gpu_temp: f64,
    pub gpu_watt: i32,
    pub fps: i32,
    pub cpu_rpm: i32,
    pub case_rpm: i32,
    pub gpu_rpm: i32,
    pub gpu_clock: i32,
    pub vram_used: i32,
    pub ram_used: i32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NicSample {
    pub name: String,
    pub is_wifi: bool,
    pub down_bps: u64,
    pub up_bps: u64,
    pub util: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SensorEntry {
    pub key: String,
    pub name: String,
    #[serde(rename = "type")]
    pub sensor_type: String,
    pub val: f64,
    pub unit: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HardwareNode {
    pub hw: String,
    pub hw_type: String,
    pub sensors: Vec<SensorEntry>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SensorSnapshot {
    pub derived: DerivedMetrics,
    pub values: HashMap<String, f64>,
    pub nics: Vec<NicSample>,
    #[serde(default)]
    pub tree: Vec<HardwareNode>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PollMode {
    Fast,
    AllValues,
    FullTree,
}

pub trait SensorProvider: Send {
    fn poll<'a>(
        &'a mut self,
        mode: PollMode,
        extra_hw: &'a [String],
    ) -> Pin<Box<dyn Future<Output = Result<SensorSnapshot, String>> + Send + 'a>>;
}
