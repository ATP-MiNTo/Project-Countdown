//! Tray icon label and picture.

use crate::action::Action;

pub const SIZE: u32 = 32;

/// Minutes left, rounded up. From 100 minutes the label shows hours.
pub fn label(remaining_ms: u64) -> String {
    let minutes = remaining_ms.div_ceil(60_000);
    if minutes < 100 {
        minutes.to_string()
    } else {
        format!("{}h", ((minutes + 30) / 60).min(99))
    }
}

/// Human readable time left for the tooltip.
pub fn time_left(remaining_ms: u64) -> String {
    let minutes = remaining_ms.div_ceil(60_000);
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// Each row is three pixels wide, the highest bit on the left.
fn glyph(c: char) -> Option<[u8; 5]> {
    Some(match c {
        '0' => [7, 5, 5, 5, 7],
        '1' => [2, 6, 2, 2, 7],
        '2' => [7, 1, 7, 4, 7],
        '3' => [7, 1, 7, 1, 7],
        '4' => [5, 5, 7, 1, 1],
        '5' => [7, 4, 7, 1, 7],
        '6' => [7, 4, 7, 5, 7],
        '7' => [7, 1, 1, 2, 2],
        '8' => [7, 5, 7, 5, 7],
        '9' => [7, 5, 7, 1, 7],
        'h' => [4, 4, 7, 5, 5],
        _ => return None,
    })
}

/// A `SIZE` by `SIZE` RGBA picture: the label on the colour of the action.
pub fn icon(label: &str, action: Action) -> Vec<u8> {
    let background: [u8; 4] = match action {
        Action::Hibernate => [0x4f, 0xd0, 0x8a, 0xff],
        Action::Shutdown => [0xff, 0x8f, 0x7d, 0xff],
    };
    const INK: [u8; 4] = [0x10, 0x13, 0x18, 0xff];
    let size = SIZE as usize;
    let mut pixels = background.repeat(size * size);

    let glyphs: Vec<_> = label.chars().filter_map(glyph).take(3).collect();
    if glyphs.is_empty() {
        return pixels;
    }
    let scale = if glyphs.len() > 2 { 3 } else { 4 };
    let gap = if glyphs.len() > 2 { 1 } else { 3 };
    let width = glyphs.len() * 3 * scale + (glyphs.len() - 1) * gap;
    let left = (size - width) / 2;
    let top = (size - 5 * scale) / 2;

    for (index, rows) in glyphs.iter().enumerate() {
        let x0 = left + index * (3 * scale + gap);
        for (row, bits) in rows.iter().enumerate() {
            for column in (0..3).filter(|c| bits & (4 >> c) != 0) {
                for y in 0..scale {
                    for x in 0..scale {
                        let offset = ((top + row * scale + y) * size + x0 + column * scale + x) * 4;
                        pixels[offset..offset + 4].copy_from_slice(&INK);
                    }
                }
            }
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        for (ms, expected) in [
            (1, "1"),
            (60_000, "1"),
            (60_001, "2"),
            (15 * 60_000, "15"),
            (99 * 60_000, "99"),
            (100 * 60_000, "2h"),
            (150 * 60_000, "3h"),
            (362_439_000, "99h"),
        ] {
            assert_eq!(label(ms), expected, "{ms}");
        }
    }

    #[test]
    fn tooltip_times() {
        assert_eq!(time_left(24 * 60_000), "24 min");
        assert_eq!(time_left(120 * 60_000), "2 h");
        assert_eq!(time_left(100 * 60_000), "1 h 40 min");
    }

    #[test]
    fn icons_differ_by_label_and_stay_in_bounds() {
        for label in ["1", "15", "99", "2h", "99h", ""] {
            assert_eq!(
                icon(label, Action::Hibernate).len(),
                (SIZE * SIZE * 4) as usize
            );
        }
        assert_ne!(icon("1", Action::Shutdown), icon("2", Action::Shutdown));
        assert_ne!(icon("1", Action::Shutdown), icon("1", Action::Hibernate));
    }
}
