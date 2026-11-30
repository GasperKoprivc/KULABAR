use super::system::UNAVAILABLE;
use nvml_wrapper::{Nvml, enum_wrappers::device::TemperatureSensor};
use serde_json::{Value, json};
use std::{
    collections::HashMap, os::windows::process::CommandExt, process::Command, sync::OnceLock,
    time::Duration,
};
use windows::{
    Win32::{
        Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1},
        System::{Performance::*, Threading::CREATE_NO_WINDOW},
    },
    core::{PCWSTR, w},
};

fn nvml() -> Option<&'static Nvml> {
    static NVML: OnceLock<Option<Nvml>> = OnceLock::new();
    NVML.get_or_init(|| Nvml::init().ok()).as_ref()
}

struct Pdh(PDH_HQUERY);
impl Drop for Pdh {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.0) };
    }
}

fn read(counter: PDH_HCOUNTER) -> Vec<(String, f64)> {
    let (mut bytes, mut len) = (0, 0);
    unsafe { PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut len, None) };
    if bytes == 0 || bytes > 16_000_000 {
        return Vec::new();
    }
    let mut buffer = vec![0u64; (bytes as usize).div_ceil(size_of::<u64>())];
    let ptr = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
    if unsafe {
        PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut len, Some(ptr))
    } != 0
    {
        return Vec::new();
    }
    unsafe { std::slice::from_raw_parts(ptr, len as usize) }
        .iter()
        .filter_map(|item| {
            if item.FmtValue.CStatus > 1 {
                return None;
            }
            let value = unsafe { item.FmtValue.Anonymous.doubleValue };
            let name = unsafe { item.szName.to_string() }.ok()?;
            value.is_finite().then_some((name, value))
        })
        .collect()
}

fn pdh() -> Result<Value, &'static str> {
    let mut handle = PDH_HQUERY::default();
    if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut handle) } != 0 {
        return Err(UNAVAILABLE);
    }
    let query = Pdh(handle);
    let (mut usage, mut memory) = (PDH_HCOUNTER::default(), PDH_HCOUNTER::default());
    if unsafe {
        PdhAddEnglishCounterW(
            query.0,
            w!(r"\GPU Engine(*)\Utilization Percentage"),
            0,
            &mut usage,
        )
    } != 0
    {
        return Err("Windows did not expose GPU counters.");
    }
    let have_memory = unsafe {
        PdhAddEnglishCounterW(
            query.0,
            w!(r"\GPU Adapter Memory(*)\Dedicated Usage"),
            0,
            &mut memory,
        )
    } == 0;
    if unsafe { PdhCollectQueryData(query.0) } != 0 {
        return Err(UNAVAILABLE);
    }
    std::thread::sleep(Duration::from_millis(210));
    if unsafe { PdhCollectQueryData(query.0) } != 0 {
        return Err(UNAVAILABLE);
    }
    let mut engines = HashMap::<&str, f64>::new();
    let readings = read(usage);
    for (name, value) in &readings {
        // Instances include process IDs. Sum utilization for matching physical engines.
        let engine = name
            .find("luid_")
            .map_or(name.as_str(), |index| &name[index..]);
        *engines.entry(engine).or_default() += value;
    }
    let utilization = engines
        .into_values()
        .reduce(f64::max)
        .map(|value| value.clamp(0.0, 100.0));
    let vram = have_memory.then(|| {
        read(memory)
            .into_iter()
            .map(|(_, value)| value)
            .sum::<f64>()
    });
    let dedicated = unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }
        .ok()
        .and_then(|factory| unsafe {
            (0..16)
                .map_while(|i| factory.EnumAdapters1(i).ok())
                .filter_map(|adapter| adapter.GetDesc1().ok())
                .map(|adapter| adapter.DedicatedVideoMemory as u64)
                .reduce(u64::saturating_add)
        });
    Ok(
        json!({"usage":utilization,"vram":vram,"vramTotal":dedicated,"temperature":null,"source":"Windows PDH"}),
    )
}

pub fn sample() -> Result<Value, &'static str> {
    if let Some(device) = nvml().and_then(|nvml| nvml.device_by_index(0).ok()) {
        if let Ok(usage) = device.utilization_rates() {
            let memory = device.memory_info().ok();
            return Ok(
                json!({"usage":usage.gpu,"vram":memory.as_ref().map(|memory|memory.used),
                "vramTotal":memory.as_ref().map(|memory|memory.total),
                "temperature":device.temperature(TemperatureSensor::Gpu).ok(),
                "source":device.name().unwrap_or_else(|_|"NVIDIA NVML".into())}),
            );
        }
    }
    pdh()
}

pub fn temperatures() -> Result<Value, &'static str> {
    let gpu = nvml()
        .and_then(|nvml| nvml.device_by_index(0).ok())
        .and_then(|device| device.temperature(TemperatureSensor::Gpu).ok())
        .map(f64::from);
    let output=Command::new("powershell.exe").args(["-NoLogo","-NoProfile","-NonInteractive","-Command",
        "$s=Get-CimInstance -Namespace root/LibreHardwareMonitor -ClassName Sensor -Filter 'SensorType=\"Temperature\"' -ErrorAction Stop | Where-Object {$_.Name -eq 'CPU Package'} | Select-Object -First 1; if ($s) {$s.Value.ToString([CultureInfo]::InvariantCulture)}"])
        .creation_flags(CREATE_NO_WINDOW.0).output().ok();
    let cpu = output
        .filter(|value| value.status.success())
        .and_then(|value| {
            String::from_utf8_lossy(&value.stdout)
                .trim()
                .parse::<f64>()
                .ok()
        });
    if cpu.is_none() && gpu.is_none() {
        return Err(
            "No temperature sensor is available. CPU readings require LibreHardwareMonitor.",
        );
    }
    Ok(json!({"cpu":cpu,"gpu":gpu}))
}
