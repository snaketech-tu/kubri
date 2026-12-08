//! The QR code a new device scans, as an SVG path the UI draws.

use std::fmt::Write;

use qrcode::{Color, EcLevel, QrCode};
use serde::Serialize;

/// A QR code `size` modules wide and high, with its dark modules as an SVG path in that grid.
/// The UI draws it in a `viewBox` of that size and adds the light border around it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct Qr {
    pub size: u32,
    pub path: String,
}

impl Qr {
    /// The QR code of `text`, or `None` when it is too long for one.
    pub fn of(text: &str) -> Option<Self> {
        let code = QrCode::with_error_correction_level(text, EcLevel::M).ok()?;
        let size = code.width();
        let colors = code.into_colors();
        let mut path = String::new();
        for (y, row) in colors.chunks(size).enumerate() {
            // One rectangle for each run of dark modules in the row.
            let mut x = 0;
            while x < size {
                let run = row[x..].iter().take_while(|c| **c == Color::Dark).count();
                if run > 0 {
                    let _ = write!(path, "M{x} {y}h{run}v1h-{run}z");
                }
                x += run.max(1);
            }
        }
        Some(Self {
            size: u32::try_from(size).ok()?,
            path,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_the_dark_modules_row_by_row() {
        let qr = Qr::of("https://pc.example.ts.net/#pair=abc").unwrap();
        // Version 3 holds this address at level M: 29 modules a side.
        assert_eq!(qr.size, 29);
        // The finder pattern in the top left corner: a row of 7 dark modules, then the light
        // separator.
        assert!(qr.path.starts_with("M0 0h7v1h-7z"));
        // Every rectangle is one module high and lies inside the code.
        for part in qr.path.split('z').filter(|p| !p.is_empty()) {
            let numbers: Vec<u32> = part
                .trim_start_matches('M')
                .split(['h', 'v', ' ', '-'])
                .filter(|n| !n.is_empty())
                .map(|n| n.parse().unwrap())
                .collect();
            let [x, y, run, one, back] = numbers[..] else {
                panic!("unexpected part {part}");
            };
            assert_eq!((one, back), (1, run));
            assert!(x + run <= qr.size && y < qr.size);
        }
    }

    #[test]
    fn too_much_for_one_code_is_none() {
        assert!(Qr::of(&"x".repeat(5000)).is_none());
    }
}
