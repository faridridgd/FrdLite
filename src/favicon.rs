//! Helpers for tab icons: PNG bytes to a `data:` URL. Platform independent.

const MAX_BYTES: usize = 24 * 1024;
const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// `data:image/png;base64,...` for a small, valid-looking PNG; otherwise `None`.
/// The icon bytes come from a website, so they are only ever shown in an
/// `<img>` element of the chrome (images cannot run scripts).
pub fn png_data_url(bytes: &[u8]) -> Option<String> {
    if bytes.len() < PNG_MAGIC.len() || bytes.len() > MAX_BYTES || bytes[..8] != PNG_MAGIC {
        return None;
    }
    Some(format!("data:image/png;base64,{}", base64(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_vectors() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foob"), "Zm9vYg==");
        assert_eq!(base64(b"fooba"), "Zm9vYmE=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn only_small_pngs() {
        let mut png = PNG_MAGIC.to_vec();
        png.extend([1, 2, 3]);
        assert!(png_data_url(&png)
            .unwrap()
            .starts_with("data:image/png;base64,iVBORw0KGgo"));
        assert_eq!(png_data_url(b"GIF89a....."), None);
        assert_eq!(png_data_url(b"<svg onload=alert(1)>"), None);
        let mut big = PNG_MAGIC.to_vec();
        big.resize(MAX_BYTES + 1, 0);
        assert_eq!(png_data_url(&big), None);
        assert_eq!(png_data_url(&[]), None);
    }
}
