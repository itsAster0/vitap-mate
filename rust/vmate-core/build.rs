//! Reproducible baseline for the same strict ustar reader as signed downloads.
#![forbid(unsafe_code)]
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use flate2::{Compression, write::GzEncoder};

const ROOT: &str = "../../scripts";
const BLOCK: usize = 512;

fn collect(dir: &Path, files: &mut BTreeMap<String, PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            collect(&path, files)?;
        } else if kind.is_file() {
            let name = path
                .strip_prefix(ROOT)
                .map_err(io::Error::other)?
                .to_str()
                .ok_or_else(|| io::Error::other("non-UTF8 script path"))?
                .replace(std::path::MAIN_SEPARATOR, "/");
            if name == "pack.toml" || (name.ends_with(".luau") && !name.ends_with(".d.luau")) {
                files.insert(name, path);
            }
        }
    }
    Ok(())
}

fn header(path: &str, size: usize) -> io::Result<[u8; BLOCK]> {
    let (prefix, name) = if path.len() <= 100 {
        ("", path)
    } else {
        path.match_indices('/')
            .rev()
            .find_map(|(i, _)| {
                let (prefix, suffix) = path.split_at(i);
                let name = suffix.strip_prefix('/')?;
                (prefix.len() <= 155 && name.len() <= 100).then_some((prefix, name))
            })
            .ok_or_else(|| io::Error::other("script path exceeds ustar limits"))?
    };
    let mut block = [0; BLOCK];
    block[..name.len()].copy_from_slice(name.as_bytes());
    block[100..107].copy_from_slice(b"0000644");
    for start in [108, 116, 329, 337] {
        block[start..start + 7].copy_from_slice(b"0000000");
    }
    write!(&mut block[124..135], "{size:011o}")?;
    block[136..147].fill(b'0');
    block[148..156].fill(b' ');
    block[156] = b'0';
    block[257..265].copy_from_slice(b"ustar\x0000");
    block[345..345 + prefix.len()].copy_from_slice(prefix.as_bytes());
    let sum: usize = block.iter().copied().map(usize::from).sum();
    write!(&mut block[148..156], "{sum:06o}\0 ")?;
    Ok(block)
}

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed={ROOT}");
    let mut files = BTreeMap::new();
    collect(Path::new(ROOT), &mut files)?;
    if !files.contains_key("pack.toml") {
        return Err(io::Error::other("missing scripts/pack.toml"));
    }
    let out = std::env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("missing OUT_DIR"))?;
    let file = File::create(PathBuf::from(out).join("embedded_pack.tar.gz"))?;
    let mut gzip = GzEncoder::new(file, Compression::default());
    for (name, path) in files {
        println!("cargo:rerun-if-changed={}", path.display());
        let data = fs::read(path)?;
        gzip.write_all(&header(&name, data.len())?)?;
        gzip.write_all(&data)?;
        gzip.write_all(&[0; BLOCK][..data.len().next_multiple_of(BLOCK) - data.len()])?;
    }
    gzip.write_all(&[0; 2 * BLOCK])?;
    gzip.finish()?;
    Ok(())
}
