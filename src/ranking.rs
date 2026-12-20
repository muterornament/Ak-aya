//! Budgeted near-duplicate grouping and ranking evaluation.
use crate::index::{Hit, Index};
use anyhow::{bail, Result};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io::Read,
    path::Path,
};

#[derive(Debug, Clone, Copy)]
pub struct Fingerprint {
    pub bits: u64,
    pub words: usize,
}
const MAX_WORDS: usize = 4096;
fn fnv(bytes: impl IntoIterator<Item = u8>) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for b in bytes {
        hash = (hash ^ u64::from(b)).wrapping_mul(0x100000001b3);
    }
    // Avalanche the shingle hash before SimHash's bit votes.
    hash ^= hash >> 33;
    hash = hash.wrapping_mul(0xff51afd7ed558ccd);
    hash ^= hash >> 33;
    hash = hash.wrapping_mul(0xc4ceb9fe1a85ec53);
    hash ^ (hash >> 33)
}
pub fn fingerprint(text: &str) -> Option<Fingerprint> {
    // Maintain only the last three normalized words and a packed u64 shingle
    // buffer. No Vec<String> or hash table proportional to document length.
    let mut recent = [String::new(), String::new(), String::new()];
    let mut hashes = Vec::new();
    let mut words = 0;
    for word in text.split_whitespace() {
        let slot = words % 3;
        recent[slot].clear();
        recent[slot].extend(
            word.chars()
                .filter(|c| c.is_alphanumeric())
                .take(64)
                .flat_map(char::to_lowercase),
        );
        if recent[slot].is_empty() {
            continue;
        }
        words += 1;
        if words >= 3 {
            let hash = fnv((0..3).flat_map(|i| recent[(words + i) % 3].bytes().chain([255])));
            hashes.push(hash);
        }
        if words >= MAX_WORDS {
            break;
        }
    }
    if words < 32 {
        return None;
    }
    crate::native::simhash(&mut hashes).map(|bits| Fingerprint { bits, words })
}
pub fn near(a: Fingerprint, b: Fingerprint) -> bool {
    let (small, large) = (a.words.min(b.words), a.words.max(b.words));
    small >= 32 && small * 100 >= large * 85 && (a.bits ^ b.bits).count_ones() <= 4
}
pub(crate) fn schema(conn: &Connection) -> Result<()> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS fingerprints(page_id INTEGER PRIMARY KEY REFERENCES pages(id) ON DELETE CASCADE, bits INTEGER, words INTEGER NOT NULL);")?;
    Ok(())
}
pub(crate) fn write_fingerprint(conn: &Connection, id: i64, text: &str) -> Result<()> {
    let (bits, words) = fingerprint(text)
        .map(|f| (Some(f.bits as i64), f.words))
        .unwrap_or((None, 0));
    conn.execute("INSERT INTO fingerprints(page_id,bits,words) VALUES(?1,?2,?3) ON CONFLICT(page_id) DO UPDATE SET bits=excluded.bits,words=excluded.words",params![id,bits,words])?;
    Ok(())
}
impl Index {
    /// Bounded explicit migration of pages created before v0.3.
    pub fn backfill_fingerprints(&mut self, limit: usize) -> Result<usize> {
        let missing = {
            let mut stmt=self.conn.prepare("SELECT p.id FROM pages p LEFT JOIN fingerprints f ON f.page_id=p.id WHERE f.page_id IS NULL ORDER BY p.id LIMIT ?1")?;
            let rows = stmt.query_map([limit.clamp(1, 256) as i64], |r| r.get::<_, i64>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let tx = self.conn.transaction()?;
        for id in &missing {
            let body: String =
                tx.query_row("SELECT body FROM pages WHERE id=?1", [id], |r| r.get(0))?;
            write_fingerprint(&tx, *id, &body)?;
        }
        tx.commit()?;
        Ok(missing.len())
    }
}
pub(crate) struct Candidate {
    pub id: i64,
    pub snippet_allowed: bool,
    pub hit: Hit,
    pub host: String,
    pub fingerprint: Option<Fingerprint>,
}
pub(crate) fn rerank(
    mut input: Vec<Candidate>,
    limit: usize,
    show_duplicates: bool,
    diversity: bool,
    recent: bool,
) -> Vec<Candidate> {
    input.sort_by(|a, b| {
        let primary = if recent {
            b.hit.indexed_at.cmp(&a.hit.indexed_at)
        } else {
            std::cmp::Ordering::Equal
        };
        primary
            .then_with(|| b.hit.score.total_cmp(&a.hit.score))
            .then_with(|| a.hit.url.cmp(&b.hit.url))
    });
    let mut kept: Vec<Candidate> = Vec::new();
    for item in input {
        // Keep all documents on disk; only group conservative same-host candidates.
        if !show_duplicates
            && item.fingerprint.is_some_and(|f| {
                kept.iter().any(|other| {
                    other.host == item.host && other.fingerprint.is_some_and(|g| near(f, g))
                })
            })
        {
            continue;
        }
        kept.push(item);
    }
    let mut result = Vec::new();
    let mut deferred = Vec::new();
    let mut domains = HashMap::<String, usize>::new();
    for mut item in kept {
        let count = domains.entry(std::mem::take(&mut item.host)).or_default();
        if diversity && *count >= 3 {
            deferred.push(item);
        } else {
            *count += 1;
            result.push(item);
        }
    }
    result.extend(deferred);
    result.truncate(limit);
    result
}
#[derive(Deserialize)]
struct Judgment {
    query: String,
    relevant: BTreeMap<String, u8>,
}
#[derive(Debug, Serialize)]
pub struct QualityReport {
    pub queries: usize,
    pub k: usize,
    pub mean_ndcg: f64,
    pub mean_reciprocal_rank: f64,
    pub mean_recall: f64,
}
fn metrics(urls: &[String], relevant: &BTreeMap<String, u8>, k: usize) -> (f64, f64, f64) {
    let gain = |grade: u8, rank: usize| ((1u32 << grade) - 1) as f64 / ((rank + 2) as f64).log2();
    let mut dcg = 0.;
    let mut rr = 0.;
    let mut found = 0usize;
    let mut seen = HashSet::new();
    for (i, url) in urls.iter().take(k).enumerate() {
        if !seen.insert(url) {
            continue;
        }
        let grade = relevant.get(url).copied().unwrap_or(0);
        dcg += gain(grade, i);
        if grade > 0 {
            found += 1;
            if rr == 0. {
                rr = 1. / (i + 1) as f64;
            }
        }
    }
    let mut ideal: Vec<_> = relevant.values().copied().collect();
    ideal.sort_unstable_by(|a, b| b.cmp(a));
    let idcg: f64 = ideal
        .iter()
        .take(k)
        .enumerate()
        .map(|(i, &g)| gain(g, i))
        .sum();
    let total = relevant.values().filter(|&&g| g > 0).count();
    (
        if idcg > 0. { dcg / idcg } else { 0. },
        rr,
        if total > 0 {
            found as f64 / total as f64
        } else {
            0.
        },
    )
}
pub fn evaluate(index: &Index, path: &Path, k: usize) -> Result<QualityReport> {
    let mut content = String::new();
    std::fs::File::open(path)?
        .take(2_097_153)
        .read_to_string(&mut content)?;
    if content.len() > 2_097_152 {
        bail!("judgment file too large");
    }
    let k = k.clamp(1, 50);
    let mut report = QualityReport {
        queries: 0,
        k,
        mean_ndcg: 0.,
        mean_reciprocal_rank: 0.,
        mean_recall: 0.,
    };
    for line in content.lines().filter(|s| !s.trim().is_empty()) {
        if report.queries >= 1000 {
            bail!("too many judgments");
        }
        let case: Judgment = serde_json::from_str(line)?;
        if case.query.len() > 2048
            || case.query.is_empty()
            || case.relevant.len() > 1000
            || case.relevant.values().any(|&g| g > 3)
        {
            bail!("invalid judgment");
        }
        let urls: Vec<_> = index
            .search(&case.query, k)?
            .into_iter()
            .map(|h| h.url)
            .collect();
        let (n, r, c) = metrics(&urls, &case.relevant, k);
        report.queries += 1;
        report.mean_ndcg += n;
        report.mean_reciprocal_rank += r;
        report.mean_recall += c;
    }
    if report.queries == 0 {
        bail!("no judgment rows");
    }
    let n = report.queries as f64;
    report.mean_ndcg /= n;
    report.mean_reciprocal_rank /= n;
    report.mean_recall /= n;
    Ok(report)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_fingerprint_is_compatible_with_v030() {
        fn reference(text: &str) -> Option<Fingerprint> {
            let words: Vec<String> = text
                .split_whitespace()
                .filter_map(|w| {
                    let word: String = w
                        .chars()
                        .filter(|c| c.is_alphanumeric())
                        .take(64)
                        .flat_map(char::to_lowercase)
                        .collect();
                    (!word.is_empty()).then_some(word)
                })
                .take(MAX_WORDS)
                .collect();
            if words.len() < 32 {
                return None;
            }
            let hashes: HashSet<_> = words
                .windows(3)
                .map(|g| fnv(g.iter().flat_map(|w| w.bytes().chain([255]))))
                .collect();
            if hashes.len() < 24 {
                return None;
            }
            let mut bits = 0;
            for b in 0..64 {
                if hashes.iter().filter(|h| **h & (1u64 << b) != 0).count() * 2 > hashes.len() {
                    bits |= 1u64 << b;
                }
            }
            Some(Fingerprint {
                bits,
                words: words.len(),
            })
        }
        let mixed = (0..5000)
            .map(|i| format!("தமிழ் Akṣaya-{i} !!! हिंदी ÉCOLE"))
            .collect::<Vec<_>>()
            .join(" ");
        for text in [
            "short text",
            &mixed,
            "a a a a a a",
            &"alpha beta gamma ".repeat(1000),
        ] {
            let pair = |f: Fingerprint| (f.bits, f.words);
            assert_eq!(fingerprint(text).map(pair), reference(text).map(pair));
        }
    }
    #[test]
    fn simhash_and_quality() {
        let a = (0..400)
            .map(|n| format!("topic{n}"))
            .collect::<Vec<_>>()
            .join(" ");
        let b = format!("{a} extra");
        assert!(near(fingerprint(&a).unwrap(), fingerprint(&b).unwrap()));
        assert!(fingerprint("short or repetitive repetitive").is_none());
        let unrelated = (0..400)
            .map(|n| format!("foreign{n}"))
            .collect::<Vec<_>>()
            .join(" ");
        assert!(!near(
            fingerprint(&a).unwrap(),
            fingerprint(&unrelated).unwrap()
        ));
        let m = metrics(
            &["a".into(), "b".into()],
            &BTreeMap::from([("a".into(), 3), ("b".into(), 1)]),
            2,
        );
        assert_eq!(m, (1., 1., 1.));
    }
}
