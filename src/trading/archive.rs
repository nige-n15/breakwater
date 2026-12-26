//! Reads single files out of the price archives Kraken publishes, without downloading the rest.
//!
//! The full archive is over 9 GB and a market's file in it is a few MB, so this asks for the archive's list of
//! contents and then only the bytes of each file. Nothing is written to disk, and nothing in an archive is
//! trusted: files are found by exact name, sizes are limited and checksums are checked.

use laravel::Error;
use laravel::http::client::{self, Backoff};
use laravel::prelude::*;
use laravel::stream::TryStreamExt;
use miniz_oxide::inflate::decompress_to_vec_with_limit;

const PAGE: &str = "https://support.kraken.com/articles/360047124832-downloadable-historical-ohlcvt-open-high-low-close-volume-trades-data";
const LINK: &str = "https://assets.kraken.com/marketing/institutions/Kraken_OHLCVT_";

/// The largest file is about 7 MB unpacked, and the list of contents is under 1 MB.
pub const LARGEST: u64 = 64 << 20;
const LONGEST_LIST: u64 = 16 << 20;
/// The end of a zip: its closing record, the longest comment it can have, and the large-file records.
const ENDING: u64 = 22 + 65_535 + 20 + 56;

pub struct Archive {
    /// `Full`, or a quarter such as `2026Q3`.
    pub name: String,
    /// The full archive is cut into several downloads. In order, with sizes.
    parts: Vec<(String, u64)>,
}

/// One file inside an archive.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub checksum: u32,
    encrypted: bool,
    method: u16,
    packed: u64,
    size: u64,
    at: u64,
}

/// Every archive linked from Kraken's support page: the full one, then the quarters in order.
pub async fn archives() -> laravel::Result<Vec<Archive>> {
    let page = client::get(PAGE).ensure_successful().await?;
    let found = links(&page.text());
    if found.is_empty() {
        return Err(Error::msg(
            "Kraken's support page no longer links to its price archives",
        ));
    }

    let mut archives: Vec<Archive> = Vec::new();
    for (name, url) in found {
        let size = client::head(&url)
            .ensure_successful()
            .await?
            .header("content-length")
            .and_then(|size| size.parse().ok())
            .ok_or_else(|| Error::msg("Kraken didn't say how big its price archive is"))?;
        match archives.last_mut() {
            Some(last) if last.name == name => last.parts.push((url, size)),
            _ => archives.push(Archive {
                name,
                parts: vec![(url, size)],
            }),
        }
    }

    Ok(archives)
}

/// (archive, address), without repeats. Any other link is ignored.
fn links(page: &str) -> Vec<(String, String)> {
    let mut found: Vec<(bool, String, String)> = page
        .split(LINK)
        .skip(1)
        .filter_map(|rest| {
            let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
            let full = rest
                .strip_prefix("Full.zip.part")
                .and_then(|rest| rest.get(..2))
                .filter(|part| digits(part))
                .map(|part| (false, "Full".into(), format!("{LINK}Full.zip.part{part}")));

            full.or_else(|| {
                let quarter = rest.get(..6)?;
                let is_quarter = digits(&quarter[..4])
                    && matches!(&quarter[4..], "Q1" | "Q2" | "Q3" | "Q4")
                    && rest[6..].starts_with(".zip");
                is_quarter.then(|| (true, quarter.into(), format!("{LINK}{quarter}.zip")))
            })
        })
        .collect();
    found.sort();
    found.dedup();

    found.into_iter().map(|(_, name, url)| (name, url)).collect()
}

impl Archive {
    /// The archive's list of contents.
    pub async fn entries(&self) -> laravel::Result<Vec<Entry>> {
        let size = self.size();
        let from = size.saturating_sub(ENDING);
        let ending = self.bytes(from, size).await?;
        let (at, length) = directory(&ending).ok_or_else(|| self.broken())?;
        if length > LONGEST_LIST || at.checked_add(length).is_none_or(|end| end > size) {
            return Err(self.broken());
        }

        entries(&self.bytes(at, at + length).await?).ok_or_else(|| self.broken())
    }

    /// The contents of one file, checked against the archive's checksum.
    pub async fn read(&self, entry: &Entry) -> laravel::Result<String> {
        if entry.encrypted || entry.packed > LARGEST || entry.size > LARGEST || entry.at > self.size() {
            return Err(self.broken());
        }
        // The heading before each file repeats its name and may carry extra notes of unknown length.
        let end = entry.at + 30 + entry.name.len() as u64 + 1024 + entry.packed;
        let bytes = self.bytes(entry.at, end.min(self.size())).await?;
        let unpacked = unpack(&bytes, entry).ok_or_else(|| self.broken())?;

        String::from_utf8(unpacked).map_err(|_| self.broken())
    }

    fn size(&self) -> u64 {
        self.parts.iter().map(|part| part.1).sum()
    }

    /// From `from` up to but not including `to`, across as many parts as it takes.
    async fn bytes(&self, from: u64, to: u64) -> laravel::Result<Vec<u8>> {
        let mut bytes = Vec::with_capacity((to - from) as usize);
        let mut start = 0;
        for (url, size) in &self.parts {
            let (first, last) = (from.max(start), to.min(start + size));
            if first < last {
                bytes.extend(range(url, first - start, last - start).await?);
            }
            start += size;
        }

        Ok(bytes)
    }

    fn broken(&self) -> Error {
        Error::msg(format!("Kraken's {} price archive can't be read", self.name))
    }
}

async fn range(url: &str, from: u64, to: u64) -> laravel::Result<Vec<u8>> {
    let response = client::get(url)
        .header("range", format!("bytes={from}-{}", to - 1))
        .retry(3, Backoff::exponential(1.second()))
        .ensure_successful()
        .stream()
        .await?;
    // Anything else would be the whole archive, which can be 2 GB.
    if response.status() != 206 {
        return Err(Error::msg("Kraken would not send part of its price archive"));
    }

    let wanted = (to - from) as usize;
    let mut bytes = Vec::with_capacity(wanted);
    let mut chunks = response.chunks();
    while let Some(chunk) = chunks.try_next().await? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > wanted {
            break;
        }
    }
    if bytes.len() != wanted {
        return Err(Error::msg("Kraken sent the wrong part of its price archive"));
    }

    Ok(bytes)
}

/// Where the list of contents is and how long it is, from the last bytes of a zip.
fn directory(ending: &[u8]) -> Option<(u64, u64)> {
    let find = |mark: &[u8]| ending.windows(4).rposition(|bytes| bytes == mark);
    let end = find(b"PK\x05\x06")?;
    let (length, at) = (number(ending, end + 12, 4)?, number(ending, end + 16, 4)?);
    if length < u64::from(u32::MAX) && at < u64::from(u32::MAX) {
        return Some((at, length));
    }

    // An archive over 4 GB keeps the real figures in an extra record.
    let large = find(b"PK\x06\x06")?;

    Some((number(ending, large + 48, 8)?, number(ending, large + 40, 8)?))
}

fn entries(list: &[u8]) -> Option<Vec<Entry>> {
    let mut entries = Vec::new();
    let mut at = 0;
    while at < list.len() {
        if list.get(at..at + 4)? != b"PK\x01\x02" {
            return None;
        }
        let field = |offset: usize, bytes: usize| number(list, at + offset, bytes);
        let name_end = at + 46 + field(28, 2)? as usize;
        let extra_end = name_end + field(30, 2)? as usize;
        let mut entry = Entry {
            name: String::from_utf8_lossy(list.get(at + 46..name_end)?).into_owned(),
            encrypted: field(8, 2)? & 1 != 0,
            method: field(10, 2)? as u16,
            checksum: field(16, 4)? as u32,
            packed: field(20, 4)?,
            size: field(24, 4)?,
            at: field(42, 4)?,
        };
        enlarge(&mut entry, list.get(name_end..extra_end)?)?;
        entries.push(entry);
        at = extra_end + field(32, 2)? as usize;
    }

    Some(entries)
}

/// Figures too big for their own field are kept in the notes after the name, in this order.
fn enlarge(entry: &mut Entry, notes: &[u8]) -> Option<()> {
    let mut large = [&mut entry.size, &mut entry.packed, &mut entry.at]
        .into_iter()
        .filter(|field| **field == u64::from(u32::MAX))
        .peekable();
    if large.peek().is_none() {
        return Some(());
    }

    let mut at = 0;
    while number(notes, at, 2)? != 1 {
        at += 4 + number(notes, at + 2, 2)? as usize;
    }
    for (field, offset) in large.zip((at + 4..).step_by(8)) {
        *field = number(notes, offset, 8)?;
    }

    Some(())
}

/// `bytes` starts at the file's own heading and may run past its end.
fn unpack(bytes: &[u8], entry: &Entry) -> Option<Vec<u8>> {
    if bytes.get(..4)? != b"PK\x03\x04" {
        return None;
    }
    let start = 30 + number(bytes, 26, 2)? as usize + number(bytes, 28, 2)? as usize;
    let packed = bytes.get(start..start + entry.packed as usize)?;
    let unpacked = match entry.method {
        0 => packed.to_vec(),
        8 => decompress_to_vec_with_limit(packed, entry.size as usize).ok()?,
        _ => return None,
    };

    (unpacked.len() as u64 == entry.size && checksum(&unpacked) == entry.checksum).then_some(unpacked)
}

fn number(bytes: &[u8], at: usize, length: usize) -> Option<u64> {
    let bytes = bytes.get(at..at + length)?;

    Some(
        bytes
            .iter()
            .rev()
            .fold(0, |number, &byte| number << 8 | u64::from(byte)),
    )
}

/// CRC-32, as zip files use.
pub fn checksum(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0, |crc, &byte| {
        (0..8).fold(crc ^ u32::from(byte), |crc, _| crc >> 1 ^ (0xEDB8_8320 * (crc & 1)))
    })
}
