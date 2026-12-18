//! Instances secondaires : chacune reçoit une teinte stable dérivée du
//! chemin du dépôt, pour distinguer les fenêtres d'un coup d'œil.

use crate::paths;

/// Teintes choisies loin du bleu de l'instance principale.
pub const INSTANCE_TINT_HUES: [u16; 6] = [28, 145, 280, 330, 172, 50];

/// CRC-32 (IEEE), identique à `zlib.crc32`.
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Teinte stable pour un dépôt : le même chemin donne toujours la même couleur.
pub fn hue_for_path(path: &str) -> u16 {
    let key = paths::normcase_abs(path);
    INSTANCE_TINT_HUES[(crc32(key.as_bytes()) as usize) % INSTANCE_TINT_HUES.len()]
}
