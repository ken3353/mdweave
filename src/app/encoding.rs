use std::io;

use serde::{Deserialize, Serialize};

use crate::i18n::Lang;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Encoding {
    #[default]
    Utf8,
    Utf8Bom,
    Big5,
    Gbk,
    ShiftJis,
    EucKr,
    Windows1252,
    Utf16Le,
    Utf16Be,
}

impl Encoding {
    pub(super) const ALL: &'static [Self] = &[
        Self::Utf8,
        Self::Utf8Bom,
        Self::Big5,
        Self::Gbk,
        Self::ShiftJis,
        Self::EucKr,
        Self::Windows1252,
        Self::Utf16Le,
        Self::Utf16Be,
    ];

    #[must_use]
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 BOM",
            Self::Big5 => "Big5",
            Self::Gbk => "GBK",
            Self::ShiftJis => "Shift_JIS",
            Self::EucKr => "EUC-KR",
            Self::Windows1252 => "Windows-1252",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
        }
    }

    #[must_use]
    pub(super) fn fallback(lang: Lang) -> Self {
        match lang {
            Lang::ZhTw => Self::Big5,
            Lang::ZhCn => Self::Gbk,
            Lang::Ja => Self::ShiftJis,
            Lang::Ko => Self::EucKr,
            _ => Self::Windows1252,
        }
    }

    pub(super) fn detect(bytes: &[u8], fallback: Self) -> io::Result<(String, Self)> {
        let encoding = [Self::Utf8Bom, Self::Utf16Le, Self::Utf16Be]
            .into_iter()
            .find(|encoding| bytes.starts_with(encoding.bom()))
            .unwrap_or_else(|| {
                if std::str::from_utf8(bytes).is_ok() {
                    Self::Utf8
                } else {
                    fallback
                }
            });
        encoding.decode(bytes).map(|text| (text, encoding))
    }

    pub(super) fn decode(self, bytes: &[u8]) -> io::Result<String> {
        let bytes = bytes.strip_prefix(self.bom()).unwrap_or(bytes);
        match self {
            Self::Utf8 | Self::Utf8Bom => std::str::from_utf8(bytes)
                .map(str::to_owned)
                .map_err(|_| self.invalid_data()),
            Self::Utf16Le | Self::Utf16Be => {
                if !bytes.len().is_multiple_of(2) {
                    return Err(self.invalid_data());
                }
                let units = bytes.chunks_exact(2).map(|pair| {
                    let pair = [pair[0], pair[1]];
                    if self == Self::Utf16Le {
                        u16::from_le_bytes(pair)
                    } else {
                        u16::from_be_bytes(pair)
                    }
                });
                char::decode_utf16(units)
                    .collect::<Result<String, _>>()
                    .map_err(|_| self.invalid_data())
            }
            _ => self
                .legacy()
                .decode_without_bom_handling_and_without_replacement(bytes)
                .map(std::borrow::Cow::into_owned)
                .ok_or_else(|| self.invalid_data()),
        }
    }

    pub(super) fn encode(self, text: &str) -> io::Result<Vec<u8>> {
        let mut bytes = match self {
            Self::Utf8 | Self::Utf8Bom => text.as_bytes().to_vec(),
            Self::Utf16Le | Self::Utf16Be => text
                .encode_utf16()
                .flat_map(|unit| {
                    if self == Self::Utf16Le {
                        unit.to_le_bytes()
                    } else {
                        unit.to_be_bytes()
                    }
                })
                .collect(),
            _ => {
                let (bytes, _, errors) = self.legacy().encode(text);
                if errors
                    || self
                        .legacy()
                        .decode_without_bom_handling_and_without_replacement(&bytes)
                        .as_deref()
                        != Some(text)
                {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("Text cannot be represented in {}", self.label()),
                    ));
                }
                bytes.into_owned()
            }
        };
        if self != Self::Utf8 {
            bytes.splice(0..0, self.bom().iter().copied());
        }
        Ok(bytes)
    }

    fn bom(self) -> &'static [u8] {
        match self {
            Self::Utf8 | Self::Utf8Bom => &[0xef, 0xbb, 0xbf],
            Self::Utf16Le => &[0xff, 0xfe],
            Self::Utf16Be => &[0xfe, 0xff],
            _ => &[],
        }
    }

    fn legacy(self) -> &'static encoding_rs::Encoding {
        match self {
            Self::Big5 => encoding_rs::BIG5,
            Self::Gbk => encoding_rs::GBK,
            Self::ShiftJis => encoding_rs::SHIFT_JIS,
            Self::EucKr => encoding_rs::EUC_KR,
            Self::Windows1252 => encoding_rs::WINDOWS_1252,
            _ => unreachable!(),
        }
    }

    fn invalid_data(self) -> io::Error {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Invalid {} data", self.label()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_fallback_matches_regional_encodings() {
        for (lang, expected) in [
            (Lang::ZhTw, Encoding::Big5),
            (Lang::ZhCn, Encoding::Gbk),
            (Lang::Ja, Encoding::ShiftJis),
            (Lang::Ko, Encoding::EucKr),
            (Lang::En, Encoding::Windows1252),
            (Lang::De, Encoding::Windows1252),
            (Lang::Fr, Encoding::Windows1252),
            (Lang::Es, Encoding::Windows1252),
        ] {
            assert_eq!(Encoding::fallback(lang), expected);
        }
    }

    #[test]
    fn strict_decoders_reject_malformed_sequences() {
        for (encoding, bytes) in [
            (Encoding::Utf8, &[0xff][..]),
            (Encoding::Utf16Le, &[0x00][..]),
            (Encoding::Utf16Le, &[0x00, 0xd8][..]),
            (Encoding::Utf16Be, &[0xd8, 0x00][..]),
            (Encoding::Big5, &[0x81][..]),
            (Encoding::ShiftJis, &[0x82][..]),
            (Encoding::EucKr, &[0xb0][..]),
            (Encoding::Gbk, &[0x81][..]),
        ] {
            assert!(encoding.decode(bytes).is_err(), "{encoding:?}");
        }
    }

    #[test]
    fn legacy_encoders_reject_lossy_character_aliases() {
        for text in ["\u{00a5}", "\u{203e}", "\u{2212}"] {
            assert!(Encoding::ShiftJis.encode(text).is_err(), "{text}");
        }
        assert_eq!(Encoding::ShiftJis.encode("\\~").expect("ascii"), b"\\~");
    }

    #[test]
    fn encoding_round_trips_and_boms_are_explicit() {
        for encoding in Encoding::ALL {
            let bytes = encoding.encode("abc").expect("encode");
            assert_eq!(encoding.decode(&bytes).expect("decode"), "abc");
            match encoding {
                Encoding::Utf8Bom => assert!(bytes.starts_with(&[0xef, 0xbb, 0xbf])),
                Encoding::Utf16Le => assert!(bytes.starts_with(&[0xff, 0xfe])),
                Encoding::Utf16Be => assert!(bytes.starts_with(&[0xfe, 0xff])),
                _ => assert_eq!(bytes, b"abc"),
            }
        }
        for encoding in [Encoding::Utf16Le, Encoding::Utf16Be] {
            let bytes = encoding.encode("\u{1f600}文字").expect("encode");
            assert_eq!(encoding.decode(&bytes).expect("decode"), "\u{1f600}文字");
        }
        assert!(Encoding::Windows1252.encode("\u{1f600}").is_err());
    }
}
