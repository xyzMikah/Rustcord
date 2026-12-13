//! A PE32+ image read from disk, addressed by RVA.
//!
//! Only what the locators need: section table, image base and the exception
//! directory. No relocations, imports or resources.

use std::path::Path;

use crate::error::{Error, Result};

const IMAGE_SCN_MEM_EXECUTE: u32 = 0x2000_0000;
const DIR_EXCEPTION: usize = 3;

#[derive(Clone, Debug)]
pub struct Section {
    pub name: String,
    pub rva: u32,
    pub vsize: u32,
    pub raw_offset: u32,
    pub raw_size: u32,
    pub characteristics: u32,
}

impl Section {
    #[must_use]
    pub fn executable(&self) -> bool {
        self.characteristics & IMAGE_SCN_MEM_EXECUTE != 0
    }

    /// The RVA range backed by file bytes.
    #[must_use]
    pub fn file_range(&self) -> std::ops::Range<u32> {
        self.rva..self.rva + self.vsize.min(self.raw_size)
    }
}

/// One `RUNTIME_FUNCTION` from `.pdata`. Chained entries split one function
/// into several; each fragment is kept as its own range.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Func {
    pub start: u32,
    pub end: u32,
}

pub struct Image {
    bytes: Vec<u8>,
    pub base: u64,
    pub sections: Vec<Section>,
    exception: (u32, u32),
}

impl Image {
    pub fn open(path: &Path) -> Result<Self> {
        let bytes = std::fs::read(path).map_err(|source| Error::Io {
            path: path.to_owned(),
            source,
        })?;
        Self::parse(bytes)
    }

    pub fn parse(bytes: Vec<u8>) -> Result<Self> {
        let u16_at = |at: usize| -> Result<u16> {
            bytes
                .get(at..at + 2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .ok_or(Error::Malformed("truncated header"))
        };
        let u32_at = |at: usize| -> Result<u32> {
            bytes
                .get(at..at + 4)
                .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
                .ok_or(Error::Malformed("truncated header"))
        };

        if bytes.get(..2) != Some(b"MZ") {
            return Err(Error::Malformed("no MZ signature"));
        }
        let pe = u32_at(0x3c)? as usize;
        if bytes.get(pe..pe + 4) != Some(b"PE\0\0") {
            return Err(Error::Malformed("no PE signature"));
        }
        let coff = pe + 4;
        let n_sections = u16_at(coff + 2)? as usize;
        let opt_size = u16_at(coff + 16)? as usize;
        let opt = coff + 20;
        if u16_at(opt)? != 0x20b {
            return Err(Error::Malformed("not PE32+"));
        }
        let base = u64::from(u32_at(opt + 24)?) | (u64::from(u32_at(opt + 28)?) << 32);
        let n_dirs = u32_at(opt + 108)? as usize;
        let exception = if n_dirs > DIR_EXCEPTION {
            let dir = opt + 112 + DIR_EXCEPTION * 8;
            (u32_at(dir)?, u32_at(dir + 4)?)
        } else {
            (0, 0)
        };

        let table = opt + opt_size;
        let mut sections = Vec::with_capacity(n_sections);
        for i in 0..n_sections {
            let at = table + i * 40;
            let raw_name = bytes
                .get(at..at + 8)
                .ok_or(Error::Malformed("truncated section table"))?;
            let name = String::from_utf8_lossy(raw_name)
                .trim_end_matches('\0')
                .to_owned();
            sections.push(Section {
                name,
                vsize: u32_at(at + 8)?,
                rva: u32_at(at + 12)?,
                raw_size: u32_at(at + 16)?,
                raw_offset: u32_at(at + 20)?,
                characteristics: u32_at(at + 36)?,
            });
        }

        Ok(Self {
            bytes,
            base,
            sections,
            exception,
        })
    }

    #[must_use]
    pub fn section_of(&self, rva: u32) -> Option<&Section> {
        self.sections.iter().find(|s| s.file_range().contains(&rva))
    }

    #[must_use]
    pub fn read(&self, rva: u32, len: usize) -> Option<&[u8]> {
        let s = self.section_of(rva)?;
        let rel = (rva - s.rva) as usize;
        if rel + len > s.vsize.min(s.raw_size) as usize {
            return None;
        }
        let off = s.raw_offset as usize + rel;
        self.bytes.get(off..off + len)
    }

    /// The file bytes of a section, starting at its RVA.
    #[must_use]
    pub fn section_bytes(&self, s: &Section) -> &[u8] {
        let r = s.file_range();
        let off = s.raw_offset as usize;
        &self.bytes[off..off + (r.end - r.start) as usize]
    }

    #[must_use]
    pub fn is_exec(&self, rva: u32) -> bool {
        self.section_of(rva).is_some_and(Section::executable)
    }

    /// Function ranges from the exception directory, sorted by start.
    #[must_use]
    pub fn functions(&self) -> Vec<Func> {
        let (rva, size) = self.exception;
        let Some(raw) = self.read(rva, size as usize) else {
            return Vec::new();
        };
        let mut out: Vec<Func> = raw
            .chunks_exact(12)
            .map(|e| Func {
                start: u32::from_le_bytes(e[0..4].try_into().unwrap()),
                end: u32::from_le_bytes(e[4..8].try_into().unwrap()),
            })
            .filter(|f| f.start < f.end)
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }
}
