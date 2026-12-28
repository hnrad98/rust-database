//! Packs numbers into as few whole bytes as possible.
//!
//! Numbers in one column are often close together. So we write the smallest one, and
//! for each number only how far it is above that: 1000003, 1000001 becomes 2, 0.

use crate::bytes::Reader;

pub fn write_numbers(bytes: &mut Vec<u8>, numbers: &[i64]) {
    let smallest = numbers.iter().copied().min().unwrap_or(0);
    let largest = numbers.iter().copied().max().unwrap_or(0);
    let width = width(largest.abs_diff(smallest));

    bytes.extend(smallest.to_le_bytes());
    bytes.push(width as u8);
    for number in numbers {
        let distance = number.abs_diff(smallest);
        bytes.extend(&distance.to_le_bytes()[..width]);
    }
}

/// How many bytes the largest distance needs. If all numbers are the same, that's none.
fn width(distance: u64) -> usize {
    match distance {
        0 => 0,
        1..=0xff => 1,
        0x100..=0xffff => 2,
        0x1_0000..=0xffff_ffff => 4,
        _ => 8,
    }
}

pub fn read_numbers(reader: &mut Reader, count: usize) -> Option<Vec<i64>> {
    let smallest = reader.i64()?;
    let width = reader.u8()? as usize;
    if width == 0 {
        return Some(vec![smallest; count]);
    }
    if width > 8 {
        return None;
    }

    let mut numbers = Vec::with_capacity(count);
    for packed in reader.take(count.checked_mul(width)?)?.chunks_exact(width) {
        let mut distance = [0; 8];
        distance[..width].copy_from_slice(packed);
        numbers.push(smallest.wrapping_add_unsigned(u64::from_le_bytes(distance)));
    }
    Some(numbers)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Packs the numbers, checks that they come back, and returns the bytes per number.
    fn bytes_each(numbers: &[i64]) -> usize {
        let mut bytes = Vec::new();
        write_numbers(&mut bytes, numbers);
        let mut reader = Reader::new(&bytes);
        assert_eq!(
            read_numbers(&mut reader, numbers.len()).as_deref(),
            Some(numbers)
        );
        assert!(reader.is_empty());
        (bytes.len() - 9) / numbers.len()
    }

    #[test]
    fn close_numbers_take_little_space() {
        assert_eq!(bytes_each(&[7, 7, 7]), 0);
        assert_eq!(bytes_each(&[1_000_000, 1_000_255]), 1);
        assert_eq!(bytes_each(&[-128, 128]), 2);
        assert_eq!(bytes_each(&[0, 0xffff]), 2);
        assert_eq!(bytes_each(&[0, 0x1_0000]), 4);
        assert_eq!(bytes_each(&[-1, 0xffff_ffff]), 8);
        assert_eq!(bytes_each(&[i64::MIN, 0, i64::MAX]), 8);
    }

    #[test]
    fn refuses_bytes_that_make_no_sense() {
        let mut bytes = Vec::new();
        write_numbers(&mut bytes, &[1, 300]);
        assert_eq!(read_numbers(&mut Reader::new(&bytes), 3), None);
        bytes[8] = 9;
        assert_eq!(read_numbers(&mut Reader::new(&bytes), 2), None);
    }
}
