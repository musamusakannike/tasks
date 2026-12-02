//! Subtle embedded audio chimes for task completion, level-up, and focus end.
//! Gated by user settings; fails silently when audio output is unavailable.

#[derive(Debug, Clone, Copy)]
pub enum SoundEffect {
    TaskComplete,
    LevelUp,
    FocusEnd,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub fn play(effect: SoundEffect, enabled: bool, volume: f32) {
    if !enabled || volume <= 0.01 {
        return;
    }
    let bytes: &'static [u8] = match effect {
        SoundEffect::TaskComplete => include_bytes!("../assets/sounds/complete.wav"),
        SoundEffect::LevelUp => include_bytes!("../assets/sounds/level_up.wav"),
        SoundEffect::FocusEnd => include_bytes!("../assets/sounds/focus_end.wav"),
    };
    let vol = volume.clamp(0.0, 1.0);
    std::thread::spawn(move || {
        if let Ok((_stream, handle)) = rodio::OutputStream::try_default() {
            if let Ok(sink) = rodio::Sink::try_new(&handle) {
                sink.set_volume(vol);
                if let Ok(source) = rodio::Decoder::new(std::io::Cursor::new(bytes)) {
                    sink.append(source);
                    sink.sleep_until_end();
                }
            }
        }
    });
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn play(_effect: SoundEffect, _enabled: bool, _volume: f32) {
    // No-op on Linux builds without ALSA audio backend.
}
