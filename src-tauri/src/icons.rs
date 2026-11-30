use crate::config::{ComApartment, wide};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    collections::HashMap,
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io,
    path::{Path, PathBuf},
    sync::Mutex,
};
use windows::{
    Win32::{
        Graphics::Gdi::*,
        Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES,
        UI::{
            Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGetFileInfoW},
            WindowsAndMessaging::{DI_NORMAL, DrawIconEx, HICON},
        },
    },
    core::{Owned, PCWSTR},
};

const SIZE: i32 = 32;
const BYTES: usize = (SIZE * SIZE * 4) as usize;

pub struct Icons {
    directory: PathBuf,
    memory: Mutex<HashMap<PathBuf, Option<String>>>,
}

impl Icons {
    pub fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            memory: Mutex::default(),
        }
    }

    pub fn get(&self, path: &Path) -> Option<String> {
        let mut memory = self.memory.lock().unwrap();
        memory
            .entry(path.to_path_buf())
            .or_insert_with(|| {
                self.png(path)
                    .ok()
                    .map(|png| format!("data:image/png;base64,{}", STANDARD.encode(png)))
            })
            .clone()
    }

    fn png(&self, path: &Path) -> io::Result<Vec<u8>> {
        let mut hash = DefaultHasher::new();
        path.hash(&mut hash);
        if let Ok(metadata) = fs::metadata(path) {
            metadata.len().hash(&mut hash);
            metadata.modified().ok().hash(&mut hash);
        }
        let file = self
            .directory
            .join(format!("v1-{:016x}.png", hash.finish()));
        if let Ok(png) = fs::read(&file) {
            if png.starts_with(b"\x89PNG\r\n\x1a\n") {
                return Ok(png);
            }
        }

        let rgba = rgba_icon(path)?;
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, SIZE as u32, SIZE as u32);
            encoder.set_color(png::ColorType::Rgba);
            let mut writer = encoder.write_header()?;
            writer.write_image_data(&rgba)?;
        }
        // In-memory icons still work when the cache directory is unavailable.
        if fs::create_dir_all(&self.directory).is_ok() {
            let temp = file.with_extension("tmp");
            if fs::write(&temp, &bytes).is_ok() {
                let _ = fs::rename(temp, file);
            }
        }
        Ok(bytes)
    }
}

fn rgba_icon(path: &Path) -> io::Result<[u8; BYTES]> {
    let _com = ComApartment::enter().map_err(io::Error::other)?;
    let path = wide(path.as_os_str());
    let mut info = SHFILEINFOW::default();
    let result = unsafe {
        SHGetFileInfoW(
            PCWSTR(path.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        )
    };
    if result == 0 || info.hIcon.is_invalid() {
        return Err(io::Error::other("shell icon is unavailable"));
    }
    let icon = unsafe { Owned::new(info.hIcon) };
    let dc = unsafe { CreateCompatibleDC(None) };
    if dc.is_invalid() {
        return Err(io::Error::last_os_error());
    }
    let result = render_icon(dc, *icon);
    let _ = unsafe { DeleteDC(dc) };
    result
}

fn render_icon(dc: HDC, icon: HICON) -> io::Result<[u8; BYTES]> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIZE,
            biHeight: -SIZE,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let bitmap = unsafe {
        Owned::new(
            CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
                .map_err(io::Error::other)?,
        )
    };
    if bits.is_null() {
        return Err(io::Error::other("icon bitmap has no pixel buffer"));
    }
    let old = unsafe { SelectObject(dc, (*bitmap).into()) };
    if old.is_invalid() {
        return Err(io::Error::other("could not select icon bitmap"));
    }

    let result = (|| {
        let draw = |background| -> io::Result<[u8; BYTES]> {
            unsafe { std::ptr::write_bytes(bits.cast::<u8>(), background, BYTES) };
            unsafe { DrawIconEx(dc, 0, 0, icon, SIZE, SIZE, 0, None, DI_NORMAL) }
                .map_err(io::Error::other)?;
            let _ = unsafe { GdiFlush() };
            Ok(unsafe { *bits.cast::<[u8; BYTES]>() })
        };
        let black = draw(0)?;
        let white = draw(255)?;
        let mut rgba = [0; BYTES];
        // Two backgrounds preserve alpha for both modern icons and legacy AND masks.
        for ((rgb, dark), light) in rgba
            .chunks_exact_mut(4)
            .zip(black.chunks_exact(4))
            .zip(white.chunks_exact(4))
        {
            let alpha = 255 - light[0].saturating_sub(dark[0]);
            if alpha != 0 {
                for channel in 0..3 {
                    rgb[channel] = ((u16::from(dark[2 - channel]) * 255 + u16::from(alpha) / 2)
                        / u16::from(alpha))
                    .min(255) as u8;
                }
                rgb[3] = alpha;
            }
        }
        Ok(rgba)
    })();
    unsafe { SelectObject(dc, old) };
    result
}
