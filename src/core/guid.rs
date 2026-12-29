// guid -- the 128-bit ids of the file ("d3b07384-d9a0-4c9b-8f3a-0123456789ab")

use alloc::format;
use alloc::string::String;
use core::fmt;

use jflib::plat;

/// an id; ordered as its text is, which is also how .NET orders a Guid
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Guid(pub [u8; 16]);

impl Guid {
    pub const EMPTY: Guid = Guid([0; 16]);

    /// a random id (version 4)
    pub fn new() -> Guid {
        let mut b: [u8; 16] = plat::random_bytes();
        b[6] = b[6] & 0x0F | 0x40;
        b[8] = b[8] & 0x3F | 0x80;
        Guid(b)
    }

    /// a fixed id for tests
    #[cfg(test)]
    pub fn of(n: u32) -> Guid {
        let mut b = [0; 16];
        b[..4].copy_from_slice(&n.to_be_bytes());
        Guid(b)
    }

    /// the hyphenated form with 36 characters, upper or lower case
    pub fn parse(s: &str) -> Option<Guid> {
        let s = s.as_bytes();
        if s.len() != 36 {
            return None;
        }
        let mut out = [0u8; 16];
        let mut n = 0;
        for (i, &c) in s.iter().enumerate() {
            if matches!(i, 8 | 13 | 18 | 23) {
                if c != b'-' {
                    return None;
                }
                continue;
            }
            let d = (c as char).to_digit(16)? as u8;
            out[n / 2] = out[n / 2] << 4 | d;
            n += 1;
        }
        Some(Guid(out))
    }

    pub fn is_empty(&self) -> bool {
        *self == Guid::EMPTY
    }

    /// 32 digits without hyphens (file names)
    pub fn simple(&self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }
}

impl fmt::Display for Guid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, b) in self.0.iter().enumerate() {
            if matches!(i, 4 | 6 | 8 | 10) {
                f.write_str("-")?;
            }
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for Guid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    #[test]
    fn text_round_trips_and_other_forms_are_refused() {
        let g = Guid::new();
        assert_eq!(Guid::parse(&g.to_string()), Some(g));
        assert_eq!(Guid::parse(&g.to_string().to_uppercase()), Some(g));
        assert_eq!(g.to_string().as_bytes()[14], b'4');
        assert_eq!(Guid::parse(&g.simple()), None);
        assert_eq!(Guid::parse("{d3b07384-d9a0-4c9b-8f3a-0123456789ab}"), None);
        assert_eq!(Guid::parse("d3b07384-d9a0-4c9b-8f3a-0123456789ag"), None);
    }
}
