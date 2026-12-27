/// Reads a list of bytes from front to back.
/// Every function returns `None` if there aren't enough bytes left.
pub struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Reader<'a> {
        Reader { rest: bytes }
    }

    pub fn is_empty(&self) -> bool {
        self.rest.is_empty()
    }

    pub fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.rest.split_at_checked(count)?;
        self.rest = rest;
        Some(taken)
    }

    pub fn u8(&mut self) -> Option<u8> {
        let bytes = self.take(1)?;
        Some(bytes[0])
    }

    pub fn u32(&mut self) -> Option<u32> {
        let bytes = self.take(4)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    }

    pub fn u64(&mut self) -> Option<u64> {
        let bytes = self.take(8)?;
        Some(u64::from_le_bytes(bytes.try_into().ok()?))
    }

    pub fn i64(&mut self) -> Option<i64> {
        let bytes = self.take(8)?;
        Some(i64::from_le_bytes(bytes.try_into().ok()?))
    }

    pub fn count(&mut self) -> Option<usize> {
        usize::try_from(self.u64()?).ok()
    }

    pub fn text(&mut self) -> Option<String> {
        let length = self.count()?;
        let bytes = self.take(length)?;
        String::from_utf8(bytes.to_vec()).ok()
    }
}

pub fn write_count(bytes: &mut Vec<u8>, count: usize) {
    bytes.extend((count as u64).to_le_bytes());
}

pub fn write_text(bytes: &mut Vec<u8>, text: &str) {
    write_count(bytes, text.len());
    bytes.extend(text.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_back_what_was_written() {
        let mut bytes = Vec::new();
        write_text(&mut bytes, "日本");
        bytes.extend((-5_i64).to_le_bytes());
        write_count(&mut bytes, 3);

        let mut reader = Reader::new(&bytes);
        assert_eq!(reader.text().as_deref(), Some("日本"));
        assert_eq!(reader.i64(), Some(-5));
        assert_eq!(reader.count(), Some(3));
        assert!(reader.is_empty());
    }

    #[test]
    fn stops_at_the_end() {
        let mut bytes = Vec::new();
        write_text(&mut bytes, "apple");
        bytes.pop();
        assert_eq!(Reader::new(&bytes).text(), None);
        assert_eq!(Reader::new(&[1, 2, 3]).u32(), None);
    }
}
