//! Operator-selected cache/crawl budgets. Not a hard process RSS limit.
use anyhow::bail;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MemoryProfile {
    Ultra,
    #[default]
    Low,
    Balanced,
}
impl MemoryProfile {
    pub const fn cache_kib(self) -> i64 {
        match self {
            Self::Ultra => 512,
            Self::Low => 2048,
            Self::Balanced => 8192,
        }
    }
    pub const fn document_bytes(self) -> usize {
        match self {
            Self::Ultra => 128 * 1024,
            Self::Low => 256 * 1024,
            Self::Balanced => 1024 * 1024,
        }
    }
    pub const fn frontier_entries(self) -> usize {
        match self {
            Self::Ultra => 512,
            Self::Low => 2048,
            Self::Balanced => 20_000,
        }
    }
}
impl FromStr for MemoryProfile {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> anyhow::Result<Self> {
        match s {
            "ultra" => Ok(Self::Ultra),
            "low" => Ok(Self::Low),
            "balanced" => Ok(Self::Balanced),
            _ => bail!("memory profile must be ultra, low or balanced"),
        }
    }
}
