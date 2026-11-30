use crate::config::ComApartment;
use rustfft::{FftPlanner, num_complex::Complex32};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    sync::{Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    Media::Audio::{
        AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
        IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole,
        eRender,
    },
    System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree},
};

const FRAMES: usize = 1024;
const BANDS: usize = 16;
const MISSING: &str = "WASAPI loopback is unavailable for the current output.";

struct Lease {
    running: bool,
    sampled: Instant,
    retry: Instant,
    bands: [f32; BANDS],
    error: bool,
}
static STATE: OnceLock<Mutex<Lease>> = OnceLock::new();
fn state() -> &'static Mutex<Lease> {
    STATE.get_or_init(|| {
        Mutex::new(Lease {
            running: false,
            sampled: Instant::now(),
            retry: Instant::now(),
            bands: [0.0; BANDS],
            error: false,
        })
    })
}

pub fn read() -> Result<Value, &'static str> {
    let mut lease = state().lock().map_err(|_| MISSING)?;
    lease.sampled = Instant::now();
    if !lease.running && lease.retry <= lease.sampled {
        lease.running = true;
        lease.error = false;
        if thread::Builder::new()
            .name("audio-spectrum".into())
            .spawn(|| {
                let result = capture();
                if let Ok(mut lease) = state().lock() {
                    lease.running = false;
                    lease.error = result.is_err();
                    lease.retry =
                        Instant::now() + Duration::from_secs(if lease.error { 5 } else { 0 });
                    if lease.error {
                        lease.bands = [0.0; BANDS];
                    }
                }
            })
            .is_err()
        {
            lease.running = false;
            lease.error = true;
        }
    }
    if lease.error {
        return Err(MISSING);
    }
    Ok(json!({"bands":lease.bands}))
}

fn capture() -> Result<(), &'static str> {
    let _apartment = ComApartment::enter().map_err(|_| MISSING)?;
    unsafe {
        let devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)
                .map_err(|_| MISSING)?;
        let device = devices
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .map_err(|_| MISSING)?;
        let client: IAudioClient = device
            .Activate(CLSCTX_INPROC_SERVER, None)
            .map_err(|_| MISSING)?;
        let mix = client.GetMixFormat().map_err(|_| MISSING)?;
        if mix.is_null() {
            return Err(MISSING);
        }
        let channels = (*mix).nChannels as usize;
        let frame = (*mix).nBlockAlign as usize;
        let bits = (*mix).wBitsPerSample;
        let tag = (*mix).wFormatTag;
        let sample_rate = (*mix).nSamplesPerSec;
        // WAVEFORMATEXTENSIBLE has a subtype GUID beginning at byte 24.
        let tag = if tag == 0xfffe && (*mix).cbSize >= 22 {
            std::ptr::read_unaligned(mix.cast::<u8>().add(24).cast::<u16>())
        } else {
            tag
        };
        let initialized = client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK,
            0,
            0,
            mix,
            None,
        );
        CoTaskMemFree(Some(mix.cast()));
        initialized.map_err(|_| MISSING)?;
        if !matches!((tag, bits), (3, 32) | (1, 16) | (1, 32))
            || channels == 0
            || frame < channels * usize::from(bits / 8)
        {
            return Err("This output uses an unsupported PCM format.");
        }
        let capture: IAudioCaptureClient = client.GetService().map_err(|_| MISSING)?;
        client.Start().map_err(|_| MISSING)?;
        let result = sample_loop(&capture, channels, frame, tag, bits, sample_rate);
        let _ = client.Stop();
        result
    }
}

fn sample_loop(
    capture: &IAudioCaptureClient,
    channels: usize,
    frame: usize,
    tag: u16,
    bits: u16,
    rate: u32,
) -> Result<(), &'static str> {
    let mut samples = VecDeque::from(vec![0.0; FRAMES]);
    let fft = FftPlanner::new().plan_fft_forward(FRAMES);
    let window: Vec<_> = (0..FRAMES)
        .map(|i| 0.5 - 0.5 * (i as f32 * std::f32::consts::TAU / (FRAMES - 1) as f32).cos())
        .collect();
    let mut spectrum = vec![Complex32::default(); FRAMES];
    loop {
        if state().lock().map_err(|_| MISSING)?.sampled.elapsed() > Duration::from_secs(2) {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(32));
        let mut any = false;
        for _ in 0..64 {
            if unsafe { capture.GetNextPacketSize() }.map_err(|_| MISSING)? == 0 {
                break;
            }
            let (mut data, mut count, mut flags) = (std::ptr::null_mut(), 0, 0);
            unsafe { capture.GetBuffer(&mut data, &mut count, &mut flags, None, None) }
                .map_err(|_| MISSING)?;
            let silent = data.is_null() || flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
            let first = (count as usize).saturating_sub(FRAMES);
            for index in first..count as usize {
                let mut mean = 0.0;
                if !silent {
                    for channel in 0..channels {
                        let ptr =
                            unsafe { data.add(index * frame + channel * usize::from(bits / 8)) };
                        mean += match (tag, bits) {
                            (3, 32) => unsafe { std::ptr::read_unaligned(ptr.cast::<f32>()) },
                            (1, 16) => {
                                (unsafe { std::ptr::read_unaligned(ptr.cast::<i16>()) }) as f32
                                    / 32768.0
                            }
                            _ => {
                                (unsafe { std::ptr::read_unaligned(ptr.cast::<i32>()) }) as f32
                                    / 2147483648.0
                            }
                        };
                    }
                }
                samples.pop_front();
                samples.push_back(if mean.is_finite() {
                    mean / channels as f32
                } else {
                    0.0
                });
            }
            let _ = unsafe { capture.ReleaseBuffer(count) };
            any |= count > 0;
        }
        let mut bands = [0.0; BANDS];
        if any {
            for ((target, sample), window) in spectrum.iter_mut().zip(samples.iter()).zip(&window) {
                *target = Complex32::new(sample * window, 0.0);
            }
            fft.process(&mut spectrum);
            let bin_for = |i: usize| {
                ((60.0 * (180.0_f32).powf(i as f32 / BANDS as f32)) * FRAMES as f32 / rate as f32)
                    .round() as usize
            };
            for (band, level) in bands.iter_mut().enumerate() {
                let first = bin_for(band).clamp(1, FRAMES / 2 - 1);
                let last = bin_for(band + 1).clamp(first + 1, FRAMES / 2);
                let peak = spectrum[first..last]
                    .iter()
                    .map(|bin| bin.norm() * 4.0 / FRAMES as f32)
                    .fold(0.0, f32::max);
                *level = ((20.0 * peak.max(0.0001).log10() + 65.0) / 65.0).clamp(0.0, 1.0);
            }
        }
        if let Ok(mut lease) = state().lock() {
            lease.bands = bands;
        }
    }
}
