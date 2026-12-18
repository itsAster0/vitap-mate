//! The pack format is a single gzip member containing regular POSIX ustar files.
use std::collections::BTreeMap;
use std::io::{Read, Write};

use flate2::{Compression, bufread::GzDecoder, write::GzEncoder};
use vmate_domain::pack_state::{MAX_ARCHIVE_BYTES, MAX_ARCHIVE_FILE_BYTES, MAX_ARCHIVE_FILES};
use vmate_script::PackSource;

use super::PackError;
use PackError::{Archive, Limit, Toml};

const BLOCK: usize = 512;
const CHECKSUM: std::ops::Range<usize> = 148..156;

fn validate_path(path: &str) -> Result<(), PackError> {
    if path.contains(['\\', ':'])
        || path.contains("..")
        || path.chars().any(char::is_control)
        || path.split('/').any(|part| matches!(part, "" | "."))
    {
        return Err(Archive);
    }
    Ok(())
}

fn checksum(header: &[u8]) -> usize {
    header
        .iter()
        .enumerate()
        .map(|(i, &b)| {
            if CHECKSUM.contains(&i) {
                32
            } else {
                usize::from(b)
            }
        })
        .sum()
}

fn header(path: &str, size: usize) -> Result<[u8; BLOCK], PackError> {
    validate_path(path)?;
    let (prefix, name) = if path.len() <= 100 {
        ("", path)
    } else {
        path.match_indices('/')
            .rev()
            .find_map(|(i, _)| {
                let (prefix, rest) = path.split_at_checked(i)?;
                let name = rest.strip_prefix('/')?;
                (prefix.len() <= 155 && name.len() <= 100).then_some((prefix, name))
            })
            .ok_or(Archive)?
    };
    let mut header = [0; BLOCK];
    // POSIX ustar offsets. The untouched bytes supply numeric terminators and field padding.
    let put = |header: &mut [u8], offset: usize, value: &[u8]| -> Result<(), PackError> {
        header
            .get_mut(offset..offset + value.len())
            .ok_or(Archive)?
            .copy_from_slice(value);
        Ok(())
    };
    put(&mut header, 0, name.as_bytes())?;
    put(&mut header, 100, b"0000644")?;
    for offset in [108, 116, 329, 337] {
        put(&mut header, offset, b"0000000")?;
    }
    put(&mut header, 124, format!("{size:011o}").as_bytes())?;
    put(&mut header, 136, b"00000000000")?;
    put(&mut header, 156, b"0")?;
    put(&mut header, 257, b"ustar\x0000")?;
    put(&mut header, 345, prefix.as_bytes())?;
    let sum = format!("{:06o}\0 ", checksum(&header));
    put(&mut header, CHECKSUM.start, sum.as_bytes())?;
    Ok(header)
}

pub fn encode_pack_archive(files: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, PackError> {
    if files.len() > MAX_ARCHIVE_FILES {
        return Err(Limit);
    }
    let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
    let mut total = 2 * BLOCK;
    for (path, data) in files {
        if data.len() > MAX_ARCHIVE_FILE_BYTES {
            return Err(Limit);
        }
        let padded = data.len().next_multiple_of(BLOCK);
        total += BLOCK + padded;
        if total as u64 > MAX_ARCHIVE_BYTES {
            return Err(Limit);
        }
        gzip.write_all(&header(path, data.len())?)?;
        gzip.write_all(data)?;
        gzip.write_all([0; BLOCK].get(..padded - data.len()).ok_or(Archive)?)?;
    }
    gzip.write_all(&[0; 2 * BLOCK])?;
    let compressed = gzip.finish()?;
    if compressed.len() as u64 > MAX_ARCHIVE_BYTES {
        return Err(Limit);
    }
    Ok(compressed)
}

fn string(field: &[u8]) -> Result<&str, PackError> {
    let value = std::str::from_utf8(field)
        .map_err(|_| Archive)?
        .trim_end_matches('\0');
    if value.contains('\0') {
        return Err(Archive);
    }
    Ok(value)
}

fn octal(field: &[u8]) -> Result<usize, PackError> {
    let digits = std::str::from_utf8(field)
        .map_err(|_| Archive)?
        .trim_start_matches(' ')
        .trim_end_matches([' ', '\0']);
    if !digits.bytes().all(|b| matches!(b, b'0'..=b'7')) {
        return Err(Archive);
    }
    usize::from_str_radix(digits, 8).map_err(|_| Archive)
}

fn read_header(header: &[u8]) -> Result<(String, usize), PackError> {
    let field = |range| header.get(range).ok_or(Archive);
    if field(257..265)? != b"ustar\x0000"
        || !matches!(header.get(156), Some(b'0' | 0))
        || field(157..257)?.iter().any(|&b| b != 0)
        || checksum(header) != octal(field(CHECKSUM)?)?
    {
        return Err(Archive);
    }
    for range in [100..108, 108..116, 116..124, 136..148] {
        octal(field(range)?)?;
    }
    let name = string(field(0..100)?)?;
    let prefix = string(field(345..500)?)?;
    let path = if prefix.is_empty() {
        name.to_owned()
    } else {
        format!("{prefix}/{name}")
    };
    validate_path(&path)?;
    Ok((path, octal(field(124..136)?)?))
}

pub fn decode_pack_archive(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, PackError> {
    decode_with_hash(bytes).map(|(files, _)| files)
}

pub(super) type Files = BTreeMap<String, Vec<u8>>;

pub(crate) fn decode_with_hash(bytes: &[u8]) -> Result<(Files, String), PackError> {
    if bytes.len() as u64 > MAX_ARCHIVE_BYTES {
        return Err(Limit);
    }
    let mut gzip = GzDecoder::new(bytes);
    let mut tar = Vec::new();
    gzip.by_ref()
        .take(MAX_ARCHIVE_BYTES + 1)
        .read_to_end(&mut tar)
        .map_err(|_| Archive)?;
    if tar.len() as u64 > MAX_ARCHIVE_BYTES {
        return Err(Limit);
    }
    if !gzip.into_inner().is_empty() || !tar.len().is_multiple_of(BLOCK) {
        return Err(Archive);
    }
    let mut files = BTreeMap::new();
    let mut rest = tar.as_slice();
    loop {
        let (header, body) = rest.split_at_checked(BLOCK).ok_or(Archive)?;
        if header == [0; BLOCK] {
            if body.len() < BLOCK || body.iter().any(|&b| b != 0) {
                return Err(Archive);
            }
            return Ok((files, super::verify::digest(&tar)));
        }
        let (path, size) = read_header(header)?;
        if files.len() >= MAX_ARCHIVE_FILES || size > MAX_ARCHIVE_FILE_BYTES {
            return Err(Limit);
        }
        let (entry, next) = body
            .split_at_checked(size.next_multiple_of(BLOCK))
            .ok_or(Archive)?;
        let (data, padding) = entry.split_at_checked(size).ok_or(Archive)?;
        if padding.iter().any(|&b| b != 0) || files.insert(path, data.to_vec()).is_some() {
            return Err(Archive);
        }
        rest = next;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackToml {
    pub id: String,
    pub version: u32,
    pub api: u32,
    pub min_engine: u32,
    pub capabilities: BTreeMap<String, bool>,
    pub entries: BTreeMap<String, String>,
}

fn quoted(value: &str) -> Result<String, PackError> {
    let text = value
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .ok_or(Toml)?;
    if text.is_empty() || text.contains(['"', '\\']) || text.chars().any(char::is_control) {
        return Err(Toml);
    }
    Ok(text.to_owned())
}

fn number(value: &str) -> Result<u32, PackError> {
    if !value.bytes().all(|b| b.is_ascii_digit()) || (value.starts_with('0') && value.len() > 1) {
        return Err(Toml);
    }
    value.parse().map_err(|_| Toml)
}

/// Only the pack schema's bare keys, decimal integers, booleans and simple quoted strings.
pub fn parse_pack_toml(raw: &str) -> Result<PackToml, PackError> {
    let mut root = BTreeMap::new();
    let mut capabilities = BTreeMap::new();
    let mut entries = BTreeMap::new();
    let mut sections = std::collections::BTreeSet::new();
    let mut section = "";
    for line in raw.lines() {
        let line = line.split_once('#').map_or(line, |(code, _)| code).trim();
        if line.is_empty() {
            continue;
        }
        if matches!(line, "[capabilities]" | "[entries]") {
            if !sections.insert(line) {
                return Err(Toml);
            }
            section = line;
            continue;
        }
        let (key, value) = line.split_once('=').ok_or(Toml)?;
        let (key, value) = (key.trim(), value.trim());
        if key.is_empty()
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return Err(Toml);
        }
        let repeated = match section {
            "[capabilities]" => capabilities
                .insert(key.to_owned(), value.parse().map_err(|_| Toml)?)
                .is_some(),
            "[entries]" => {
                let path = quoted(value)?;
                validate_path(&path).map_err(|_| Toml)?;
                entries.insert(key.to_owned(), path).is_some()
            }
            _ => root.insert(key, value).is_some(),
        };
        if repeated {
            return Err(Toml);
        }
    }
    if root.len() != 4 {
        return Err(Toml);
    }
    Ok(PackToml {
        id: quoted(root.get("id").ok_or(Toml)?)?,
        version: number(root.get("version").ok_or(Toml)?)?,
        api: number(root.get("api").ok_or(Toml)?)?,
        min_engine: number(root.get("min_engine").ok_or(Toml)?)?,
        capabilities,
        entries,
    })
}

pub fn to_pack_source(files: &BTreeMap<String, Vec<u8>>) -> Result<PackSource, PackError> {
    let mut source = PackSource::default();
    for (path, data) in files {
        if path.ends_with(".luau") {
            source
                .insert(path, data)
                .map_err(|_| PackError::Module(path.clone()))?;
        }
    }
    Ok(source)
}
