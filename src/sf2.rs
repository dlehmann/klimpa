//! Minimal SoundFont 2 reader that only extracts the preset headers (PHDR).
//!
//! Loading a large SoundFont into FluidSynth can take seconds, so the library
//! scan reads only the preset list and skips the sample data by seeking.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use anyhow::{Context, Result, bail};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetHeader {
    pub name: String,
    pub bank: u16,
    pub program: u16,
}

fn read_fourcc(r: &mut impl Read) -> Result<[u8; 4]> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(b)
}

fn read_u32(r: &mut impl Read) -> Result<u32> {
    Ok(u32::from_le_bytes(read_fourcc(r)?))
}

/// Reads all presets of a SoundFont file, sorted by bank and program.
pub fn read_presets(path: &Path) -> Result<Vec<PresetHeader>> {
    let file = File::open(path).with_context(|| format!("open {}", path.display()))?;
    let mut r = BufReader::new(file);

    if &read_fourcc(&mut r)? != b"RIFF" {
        bail!("not a RIFF file");
    }
    let riff_size = read_u32(&mut r)? as u64;
    if &read_fourcc(&mut r)? != b"sfbk" {
        bail!("not a SoundFont (sfbk) file");
    }

    let riff_end = 8 + riff_size;
    let mut pos = 12u64;
    while pos + 8 <= riff_end {
        let id = read_fourcc(&mut r)?;
        let size = read_u32(&mut r)? as u64;
        let padded = size + (size & 1);
        if &id == b"LIST" {
            let list_type = read_fourcc(&mut r)?;
            if &list_type == b"pdta" {
                return read_pdta(&mut r, size - 4);
            }
            r.seek(SeekFrom::Current(padded as i64 - 4))?;
        } else {
            r.seek(SeekFrom::Current(padded as i64))?;
        }
        pos += 8 + padded;
    }
    bail!("no pdta chunk found")
}

fn read_pdta(r: &mut (impl Read + Seek), list_size: u64) -> Result<Vec<PresetHeader>> {
    let mut consumed = 0u64;
    while consumed + 8 <= list_size {
        let id = read_fourcc(r)?;
        let size = read_u32(r)? as u64;
        let padded = size + (size & 1);
        if &id == b"phdr" {
            let mut data = vec![0u8; size as usize];
            r.read_exact(&mut data)?;
            return Ok(parse_phdr(&data));
        }
        r.seek(SeekFrom::Current(padded as i64))?;
        consumed += 8 + padded;
    }
    bail!("no phdr chunk found")
}

fn parse_phdr(data: &[u8]) -> Vec<PresetHeader> {
    const RECORD: usize = 38;
    let count = data.len() / RECORD;
    // The last record is the terminal "EOP" record.
    let mut presets: Vec<PresetHeader> = data
        .chunks_exact(RECORD)
        .take(count.saturating_sub(1))
        .map(|rec| {
            let raw_name = &rec[0..20];
            let end = raw_name.iter().position(|&b| b == 0).unwrap_or(20);
            let name = String::from_utf8_lossy(&raw_name[..end]).trim().to_string();
            PresetHeader {
                name,
                program: u16::from_le_bytes([rec[20], rec[21]]),
                bank: u16::from_le_bytes([rec[22], rec[23]]),
            }
        })
        .collect();
    presets.sort_by_key(|p| (p.bank, p.program));
    presets.dedup_by_key(|p| (p.bank, p.program));
    presets
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(name: &str, program: u16, bank: u16) -> Vec<u8> {
        let mut rec = vec![0u8; 38];
        rec[..name.len()].copy_from_slice(name.as_bytes());
        rec[20..22].copy_from_slice(&program.to_le_bytes());
        rec[22..24].copy_from_slice(&bank.to_le_bytes());
        rec
    }

    #[test]
    fn parses_and_sorts_presets() {
        let mut data = Vec::new();
        data.extend(record("Strings", 48, 0));
        data.extend(record("Piano", 0, 0));
        data.extend(record("Drums", 0, 128));
        data.extend(record("EOP", 0, 0));
        let presets = parse_phdr(&data);
        assert_eq!(presets.len(), 3);
        assert_eq!(presets[0].name, "Piano");
        assert_eq!(presets[1].name, "Strings");
        assert_eq!(presets[2].bank, 128);
    }
}
