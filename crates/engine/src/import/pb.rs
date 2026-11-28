//! A protobuf message read without its schema (Antigravity's conversations, `antigravity`): its
//! fields one by one, borrowed from the bytes, by the wire's own rules (varints, fixed sizes,
//! lengths). What breaks those rules ends the message: another app's data never fails the rest.

/// A field's value as the wire carries it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Value<'a> {
    Int(u64),
    Bytes(&'a [u8]),
    /// A fixed-size number (none of the fields read is one).
    Fixed,
}

/// The fields of a message, in their order on the wire.
pub(crate) struct Fields<'a> {
    rest: &'a [u8],
}

pub(crate) fn fields(msg: &[u8]) -> Fields<'_> {
    Fields { rest: msg }
}

fn varint(b: &mut &[u8]) -> Option<u64> {
    let mut out = 0u64;
    for shift in (0..64).step_by(7) {
        let (&byte, rest) = b.split_first()?;
        *b = rest;
        // The tenth byte holds the last bit of 64: anything more overflows.
        if shift == 63 && byte > 1 {
            return None;
        }
        out |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Some(out);
        }
    }
    None
}

impl<'a> Iterator for Fields<'a> {
    type Item = (u32, Value<'a>);

    fn next(&mut self) -> Option<(u32, Value<'a>)> {
        let field = (|| {
            let key = varint(&mut self.rest)?;
            let number = u32::try_from(key >> 3).ok().filter(|&n| n > 0)?;
            let value = match key & 7 {
                0 => Value::Int(varint(&mut self.rest)?),
                1 | 5 => {
                    let size = if key & 7 == 1 { 8 } else { 4 };
                    self.rest = self.rest.get(size..)?;
                    Value::Fixed
                }
                2 => {
                    let len = usize::try_from(varint(&mut self.rest)?).ok()?;
                    let (bytes, rest) = self.rest.split_at_checked(len)?;
                    self.rest = rest;
                    Value::Bytes(bytes)
                }
                _ => return None,
            };
            Some((number, value))
        })();
        if field.is_none() {
            self.rest = &[];
        }
        field
    }
}

/// Field `n`'s bytes (a message, a string), its first occurrence.
pub(crate) fn bytes(msg: &[u8], n: u32) -> Option<&[u8]> {
    fields(msg).find_map(|(f, v)| match v {
        Value::Bytes(b) if f == n => Some(b),
        _ => None,
    })
}

/// Field `n` as text: a string that is not UTF-8 is not one.
pub(crate) fn text(msg: &[u8], n: u32) -> Option<&str> {
    bytes(msg, n).and_then(|b| std::str::from_utf8(b).ok())
}

/// Field `n` as a number.
pub(crate) fn int(msg: &[u8], n: u32) -> Option<u64> {
    fields(msg).find_map(|(f, v)| match v {
        Value::Int(i) if f == n => Some(i),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_varint_past_64_bits_ends_the_message() {
        // Field 1, a varint of ten bytes: the largest number, then one bit too many.
        let mut max = vec![0x08];
        max.extend([0xff; 9]);
        max.push(0x01);
        assert_eq!(int(&max, 1), Some(u64::MAX));
        let last = max.len() - 1;
        max[last] = 0x02;
        assert_eq!(fields(&max).next(), None);
    }
}
