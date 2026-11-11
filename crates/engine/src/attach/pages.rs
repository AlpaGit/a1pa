//! How many pages a PDF holds, to keep a request inside its model's window and a provider's
//! count of pages (`Reader::pdf_pages`): its page objects, those packed in compressed object
//! streams too. Nothing else of the file is read.

use std::io::Read as _;

/// The most the object streams of one file are inflated to, together: page objects are small,
/// and a file that inflates past this (a stream made to grow without end) counts what it had.
const INFLATED: u64 = 64 * 1024 * 1024;

/// How far after `/ObjStm` its stream starts at most: the rest of a dictionary is short.
const DICT: usize = 4096;

/// A PDF of which no page object is found (encrypted, damaged) counts a page for each this many
/// bytes: more pages than most files hold, so it is sent whole only when that many would fit.
const BYTES_A_PAGE: usize = 20_000;

/// The pages of the PDF `bytes`.
pub(super) fn count(bytes: &[u8]) -> u64 {
    let mut n = pages_in(bytes);
    let (mut at, mut left) = (0, INFLATED);
    while left > 0
        && let Some(k) = find(&bytes[at..], b"/ObjStm")
    {
        at += k + b"/ObjStm".len();
        if let Some(inflated) = stream_after(&bytes[at..], left) {
            left = left.saturating_sub(inflated.len() as u64);
            n += pages_in(&inflated);
        }
    }
    if n == 0 {
        (bytes.len() / BYTES_A_PAGE).max(1) as u64
    } else {
        n
    }
}

/// The page objects in `bytes`: `/Type /Page`, never `/Pages`.
fn pages_in(bytes: &[u8]) -> u64 {
    let mut n = 0;
    let mut at = 0;
    while let Some(k) = find(&bytes[at..], b"/Type") {
        at += k + b"/Type".len();
        let rest = &bytes[at..];
        let blank = rest.iter().take_while(|b| b.is_ascii_whitespace()).count();
        let Some(name) = rest[blank..].strip_prefix(b"/Page") else {
            continue;
        };
        if !name.first().is_some_and(u8::is_ascii_alphanumeric) {
            n += 1;
        }
    }
    n
}

/// The inflated data, `left` bytes at most, of the stream that starts within `DICT` bytes of
/// the start of `bytes` (an object stream's dictionary, then `stream`); None: none there, or not
/// deflated.
fn stream_after(bytes: &[u8], left: u64) -> Option<Vec<u8>> {
    let open = find(&bytes[..bytes.len().min(DICT)], b"stream")?;
    // The dictionary ends before its stream: another object's stream is not this one's.
    if find(&bytes[..open], b"endobj").is_some() {
        return None;
    }
    let mut data = &bytes[open + b"stream".len()..];
    data = data.strip_prefix(b"\r").unwrap_or(data);
    data = data.strip_prefix(b"\n").unwrap_or(data);
    // Allocated: the inflated stream, within what the file has left of `INFLATED`, dropped once
    // counted.
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(data)
        .take(left)
        .read_to_end(&mut out)
        .ok()?;
    Some(out)
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    #[test]
    fn pages_are_counted_in_the_file_and_in_its_object_streams() {
        let plain = b"%PDF-1.4\n1 0 obj << /Type /Pages /Count 2 >> endobj\n\
            2 0 obj << /Type /Page >> endobj\n3 0 obj <</Type/Page/Parent 1 0 R>> endobj\n";
        assert_eq!(count(plain), 2);

        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(b"<</Type/Page>> <</Type /Page>> <</Type/Pages>> <</Type/PageLabel>>")
            .unwrap();
        let packed = z.finish().unwrap();
        let mut file = b"%PDF-1.5\n4 0 obj << /Type /Page >> endobj\n\
            5 0 obj << /Type /ObjStm /N 3 /Filter /FlateDecode >>\nstream\r\n"
            .to_vec();
        file.extend_from_slice(&packed);
        file.extend_from_slice(b"\nendstream\nendobj\n");
        assert_eq!(count(&file), 3);
    }

    #[test]
    fn a_pdf_whose_pages_are_not_found_counts_by_its_size() {
        assert_eq!(count(&vec![b'x'; 100_000]), 5);
        assert_eq!(count(b"%PDF-1.7 encrypted"), 1);
    }
}
