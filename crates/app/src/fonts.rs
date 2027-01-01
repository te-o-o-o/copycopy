//! Fonts.
//!
//! Geist is the interface's own face, embedded so the three systems draw the
//! same window (SIL Open Font License, `fonts/OFL.txt`).
//!
//! What it lacks comes from the system: cosmic-text finds those fonts on its
//! own. `EXTRA` only serves systems without CJK or emoji fonts — typically a
//! minimal WSL, where we go and fetch the Windows ones.

pub const GEIST: [&[u8]; 3] = [
    include_bytes!("../fonts/Geist-Regular.ttf"),
    include_bytes!("../fonts/Geist-Medium.ttf"),
    include_bytes!("../fonts/GeistMono-Regular.ttf"),
];

/// Paths tried on top of what the system already exposes. None is required.
const EXTRA: &[&str] = &[
    // WSL: the Windows fonts are mounted and cover everything.
    "/mnt/c/Windows/Fonts/segoeui.ttf",
    "/mnt/c/Windows/Fonts/seguiemj.ttf",
    "/mnt/c/Windows/Fonts/YuGothR.ttc",
    "/mnt/c/Windows/Fonts/msyh.ttc",
    "/mnt/c/Windows/Fonts/malgun.ttf",
    // Linux, when present.
    "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
];

pub struct Loaded {
    pub bytes: Vec<Vec<u8>>,
    pub paths: Vec<&'static str>,
}

pub fn extra() -> Loaded {
    let mut bytes = Vec::new();
    let mut paths = Vec::new();
    for path in EXTRA {
        if let Ok(data) = std::fs::read(path) {
            bytes.push(data);
            paths.push(*path);
        }
    }
    Loaded { bytes, paths }
}
