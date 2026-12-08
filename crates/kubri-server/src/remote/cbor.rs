//! The part of CBOR (RFC 8949) that passkeys use: what a browser sends when it makes a passkey,
//! and the public key inside it. Lengths are always given up front there, so items of unknown
//! length are refused, and so is anything nested deeper than passkeys need.

/// One item.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Item {
    Integer(i128),
    Bytes(Vec<u8>),
    Text(String),
    Array(Vec<Item>),
    Map(Vec<(Item, Item)>),
    Bool(bool),
    Null,
    /// A floating-point number, an undefined value or another simple value: read past, never
    /// used.
    Other,
}

/// Why bytes are not the CBOR Kubri reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Malformed {
    /// The bytes end inside an item.
    Short,
    /// An item of unknown length, a reserved value or text that is not UTF-8.
    Unsupported,
    /// Items inside items, deeper than passkeys go.
    TooDeep,
}

impl std::fmt::Display for Malformed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Malformed::Short => "the data ends too early",
            Malformed::Unsupported => "the data holds an item Kubri does not read",
            Malformed::TooDeep => "the data is nested too deeply",
        })
    }
}

/// How deep items may nest: a passkey's attestation holds a map with a map of lists of bytes.
const MAX_DEPTH: usize = 8;

/// The first item of `bytes`, and how many bytes it took.
pub(crate) fn decode(bytes: &[u8]) -> Result<(Item, usize), Malformed> {
    let mut reader = Reader { bytes, at: 0 };
    let item = reader.item(0)?;
    Ok((item, reader.at))
}

/// The only item of `bytes`, with nothing after it.
pub(crate) fn decode_all(bytes: &[u8]) -> Result<Item, Malformed> {
    match decode(bytes)? {
        (item, used) if used == bytes.len() => Ok(item),
        _ => Err(Malformed::Unsupported),
    }
}

impl Item {
    /// The value of `key` in a map.
    pub(crate) fn get(&self, key: &Item) -> Option<&Item> {
        match self {
            Item::Map(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// The value of the text key `key` in a map.
    pub(crate) fn field(&self, key: &str) -> Option<&Item> {
        self.get(&Item::Text(key.to_owned()))
    }

    /// The value of the number key `key` in a map, as COSE keys have them.
    pub(crate) fn label(&self, key: i128) -> Option<&Item> {
        self.get(&Item::Integer(key))
    }

    pub(crate) fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Item::Bytes(bytes) => Some(bytes),
            _ => None,
        }
    }

    pub(crate) fn as_integer(&self) -> Option<i128> {
        match self {
            Item::Integer(value) => Some(*value),
            _ => None,
        }
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], Malformed> {
        let end = self.at.checked_add(n).ok_or(Malformed::Short)?;
        let taken = self.bytes.get(self.at..end).ok_or(Malformed::Short)?;
        self.at = end;
        Ok(taken)
    }

    fn left(&self) -> usize {
        self.bytes.len() - self.at
    }

    /// The number after an item's first byte: in the byte itself, or in the 1, 2, 4 or 8
    /// bytes after it.
    fn argument(&mut self, info: u8) -> Result<u64, Malformed> {
        let size = match info {
            0..=23 => return Ok(u64::from(info)),
            24 => 1,
            25 => 2,
            26 => 4,
            27 => 8,
            // Reserved, or an item of unknown length.
            _ => return Err(Malformed::Unsupported),
        };
        let bytes = self.take(size)?;
        Ok(bytes
            .iter()
            .fold(0, |value, byte| (value << 8) | u64::from(*byte)))
    }

    /// A length that the bytes left can hold, each part taking at least one byte.
    fn length(&mut self, info: u8) -> Result<usize, Malformed> {
        let length = usize::try_from(self.argument(info)?).map_err(|_| Malformed::Short)?;
        if length > self.left() {
            return Err(Malformed::Short);
        }
        Ok(length)
    }

    fn item(&mut self, depth: usize) -> Result<Item, Malformed> {
        if depth > MAX_DEPTH {
            return Err(Malformed::TooDeep);
        }
        let first = self.take(1)?[0];
        let (major, info) = (first >> 5, first & 0x1f);
        Ok(match major {
            0 => Item::Integer(i128::from(self.argument(info)?)),
            1 => Item::Integer(-1 - i128::from(self.argument(info)?)),
            2 => {
                let length = self.length(info)?;
                Item::Bytes(self.take(length)?.to_vec())
            }
            3 => {
                let length = self.length(info)?;
                let text = std::str::from_utf8(self.take(length)?).map_err(|_| Malformed::Unsupported)?;
                Item::Text(text.to_owned())
            }
            4 => {
                let length = self.length(info)?;
                let items = (0..length)
                    .map(|_| self.item(depth + 1))
                    .collect::<Result<_, _>>()?;
                Item::Array(items)
            }
            5 => {
                let length = self.length(info)?;
                let entries = (0..length)
                    .map(|_| Ok((self.item(depth + 1)?, self.item(depth + 1)?)))
                    .collect::<Result<_, _>>()?;
                Item::Map(entries)
            }
            // A tag says how to read the item after it; the item is what counts here.
            6 => {
                self.argument(info)?;
                self.item(depth + 1)?
            }
            _ => match info {
                20 => Item::Bool(false),
                21 => Item::Bool(true),
                22 => Item::Null,
                0..=19 | 23 => Item::Other,
                24..=27 => {
                    self.argument(info)?;
                    Item::Other
                }
                _ => return Err(Malformed::Unsupported),
            },
        })
    }
}

/// Writes CBOR, for the tests: passkey data made up in them.
#[cfg(test)]
pub(crate) mod write {
    use super::Item;

    pub(crate) fn encode(item: &Item) -> Vec<u8> {
        let mut out = Vec::new();
        put(&mut out, item);
        out
    }

    fn head(out: &mut Vec<u8>, major: u8, value: u64) {
        let major = major << 5;
        match value {
            0..=23 => out.push(major | value as u8),
            24..=0xff => out.extend([major | 24, value as u8]),
            0x100..=0xffff => {
                out.push(major | 25);
                out.extend((value as u16).to_be_bytes());
            }
            0x1_0000..=0xffff_ffff => {
                out.push(major | 26);
                out.extend((value as u32).to_be_bytes());
            }
            _ => {
                out.push(major | 27);
                out.extend(value.to_be_bytes());
            }
        }
    }

    fn put(out: &mut Vec<u8>, item: &Item) {
        match item {
            Item::Integer(value) if *value >= 0 => head(out, 0, *value as u64),
            Item::Integer(value) => head(out, 1, (-1 - *value) as u64),
            Item::Bytes(bytes) => {
                head(out, 2, bytes.len() as u64);
                out.extend(bytes);
            }
            Item::Text(text) => {
                head(out, 3, text.len() as u64);
                out.extend(text.as_bytes());
            }
            Item::Array(items) => {
                head(out, 4, items.len() as u64);
                items.iter().for_each(|item| put(out, item));
            }
            Item::Map(entries) => {
                head(out, 5, entries.len() as u64);
                for (key, value) in entries {
                    put(out, key);
                    put(out, value);
                }
            }
            Item::Bool(false) => out.push(0xf4),
            Item::Bool(true) => out.push(0xf5),
            Item::Null => out.push(0xf6),
            Item::Other => out.push(0xf7),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(t: &str) -> Item {
        Item::Text(t.into())
    }

    #[test]
    fn reads_what_passkeys_hold() {
        let attestation = Item::Map(vec![
            (text("fmt"), text("none")),
            (text("attStmt"), Item::Map(vec![])),
            (text("authData"), Item::Bytes(vec![1, 2, 3])),
        ]);
        let bytes = write::encode(&attestation);
        assert_eq!(decode_all(&bytes), Ok(attestation.clone()));
        assert_eq!(attestation.field("fmt"), Some(&text("none")));

        let key = Item::Map(vec![
            (Item::Integer(1), Item::Integer(2)),
            (Item::Integer(3), Item::Integer(-7)),
            (Item::Integer(-1), Item::Integer(1)),
            (Item::Integer(-2), Item::Bytes(vec![7; 32])),
            (Item::Integer(-257), Item::Integer(70_000)),
        ]);
        let bytes = write::encode(&key);
        let (read, used) = decode(&[bytes.as_slice(), &[0xff]].concat()).unwrap();
        assert_eq!((read.clone(), used), (key, bytes.len()));
        assert_eq!(read.label(3).and_then(Item::as_integer), Some(-7));
        assert_eq!(read.label(-257).and_then(Item::as_integer), Some(70_000));
        // A tag, a float and the simple values are read past.
        assert_eq!(decode_all(&[0xc2, 0x41, 0x05]), Ok(Item::Bytes(vec![5])));
        assert_eq!(
            decode_all(&[0x83, 0xf9, 0x3c, 0x00, 0xf5, 0xf6]),
            Ok(Item::Array(vec![Item::Other, Item::Bool(true), Item::Null]))
        );
        assert_eq!(
            decode_all(&[0x3b, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]),
            Ok(Item::Integer(-(1_i128 << 64)))
        );
    }

    #[test]
    fn refuses_what_does_not_add_up() {
        // Lengths beyond the end, items of unknown length, reserved values, broken text.
        for bytes in [
            &[][..],
            &[0x58],
            &[0x5a, 0xff, 0xff, 0xff, 0xff],
            &[0x9b, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
            &[0xbb, 0, 0, 0, 0, 0, 0, 0, 2, 1],
            &[0x5f, 0x41, 0x00, 0xff],
            &[0x1c],
            &[0xfc],
            &[0x62, 0xff, 0xfe],
            &[0xa1, 0x01],
        ] {
            assert!(decode(bytes).is_err(), "{bytes:?}");
        }
        assert_eq!(decode_all(&[0x01, 0x02]), Err(Malformed::Unsupported));
        let deep = [vec![0x81; 20], vec![0x01]].concat();
        assert_eq!(decode(&deep).map(|_| ()), Err(Malformed::TooDeep));
    }

    #[test]
    fn never_panics_on_random_bytes() {
        // A small, fixed generator: the same bytes on every run.
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..20_000 {
            let length = (next() % 64) as usize;
            let bytes: Vec<u8> = (0..length).map(|_| next() as u8).collect();
            let _ = decode(&bytes);
        }
    }
}
