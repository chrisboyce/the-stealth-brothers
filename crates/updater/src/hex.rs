//! Lower-case hex, for keys, signatures and hashes.

pub fn encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

const fn digit(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    }
}

/// Decode exactly `N` bytes. `const`, so a bad key fails the build.
pub const fn decode<const N: usize>(s: &str) -> Option<[u8; N]> {
    let s = s.as_bytes();
    if s.len() != N * 2 {
        return None;
    }
    let mut out = [0; N];
    let mut i = 0;
    while i < N {
        let (Some(high), Some(low)) = (digit(s[i * 2]), digit(s[i * 2 + 1])) else {
            return None;
        };
        out[i] = high << 4 | low;
        i += 1;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_rejects() {
        assert_eq!(decode::<3>(&encode(&[0, 171, 255])), Some([0, 171, 255]));
        assert_eq!(decode::<2>("00"), None);
        assert_eq!(decode::<1>("+1"), None);
        assert_eq!(decode::<1>("é"), None);
    }
}
