//! The pairing QR code's modules, for every interface that draws it: the window's tile, the
//! terminal's blocks.

use qrcodegen::{QrCode, QrCodeEcc};

/// A QR code's modules, row by row.
pub struct Qr {
    /// Its side, in modules (the quiet margin around it is the drawer's).
    pub size: usize,
    /// Dark or not, row by row.
    pub dark: Vec<bool>,
}

impl Qr {
    /// The code of `text`; None when it is too long for any version.
    pub fn encode(text: &str) -> Option<Qr> {
        // Low correction: a screen is never torn or stained, and fewer modules make larger ones
        // (version 9 at most for the longest address), which a camera reads from further away.
        let code = QrCode::encode_text(text, QrCodeEcc::Low).ok()?;
        let side = code.size();
        // One flag per module, kept by the caller until the address changes.
        let dark = (0..side)
            .flat_map(|y| (0..side).map(move |x| (x, y)))
            .map(|(x, y)| code.get_module(x, y))
            .collect();
        Some(Qr {
            size: usize::try_from(side).ok()?,
            dark,
        })
    }

    /// Whether the module at (`x`, `y`) is dark; outside the code (its margin), never.
    pub fn at(&self, x: isize, y: isize) -> bool {
        let n = self.size as isize;
        (0..n).contains(&x) && (0..n).contains(&y) && self.dark[(y * n + x) as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pairing_address_fits_a_code_a_camera_reads() {
        let url = "http://192.168.100.200:39999/#v=1&r=wss://relay.noalpa.com&s=nKVdt3X8oVGkBEKChRCzkw\
                   &k=hSDwCYkwp1R0i33ctD73Wg2_Og0mOBr066Spjqqbtmo&t=AQIDBAUGBwgJCgsMDQ4PEA\
                   &l=192.168.100.200:39999&o=1";
        let code = Qr::encode(url).unwrap();
        // Version 9 or less (53 modules): large modules on the screen's tile, and a terminal of
        // 40 rows shows it whole.
        assert!(code.size <= 53, "{}", code.size);
        assert_eq!(code.dark.len(), code.size * code.size);
        // The finder pattern's corner is dark, the margin light.
        assert!(code.at(0, 0) && !code.at(-1, 0) && !code.at(0, code.size as isize));
        // The app on the relay's host (docs/MOBILE.md §2.1): its bundle in the path, no local
        // routes.
        let url = "https://relay.noalpa.com/app/WieaBBetGlCm-9pO4AZazA/#v=1&r=wss%3A%2F%2Frelay.noalpa.com\
                   &s=nKVdt3X8oVGkBEKChRCzkw&k=hSDwCYkwp1R0i33ctD73Wg2_Og0mOBr066Spjqqbtmo\
                   &t=AQIDBAUGBwgJCgsMDQ4PEA&o=1";
        assert!(Qr::encode(url).unwrap().size <= 53);
    }
}
