//! Operator-imported, provenance-preserving place and product indexes.
use crate::index::Index;
use anyhow::{bail, Context, Result};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{BufRead, BufReader, Read},
    path::Path,
};
use url::Url;

const MAX_ROWS: usize = 10_000;
const MAX_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listing {
    pub kind: String,
    pub external_id: String,
    pub source_url: String,
    pub title: String,
    pub description: String,
    pub observed_at: i64,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub currency: Option<String>,
    pub price_minor: Option<i64>,
}
#[derive(Debug, Serialize)]
pub struct ListingHit {
    #[serde(flatten)]
    pub listing: Listing,
    pub distance_km: Option<f64>,
}

pub(crate) fn schema(conn: &Connection) -> Result<()> {
    conn.execute_batch("
        CREATE TABLE IF NOT EXISTS listings(
          id INTEGER PRIMARY KEY, kind TEXT NOT NULL, external_id TEXT NOT NULL,
          source_url TEXT NOT NULL, title TEXT NOT NULL, description TEXT NOT NULL,
          observed_at INTEGER NOT NULL, latitude REAL, longitude REAL, currency TEXT, price_minor INTEGER,
          UNIQUE(kind,source_url,external_id));
        CREATE INDEX IF NOT EXISTS listings_kind_currency ON listings(kind,currency,price_minor);
        CREATE INDEX IF NOT EXISTS listings_geo ON listings(kind,latitude,longitude);
        CREATE VIRTUAL TABLE IF NOT EXISTS listings_fts USING fts5(title,description,
          content='listings',content_rowid='id',tokenize='unicode61 remove_diacritics 2');
        CREATE TRIGGER IF NOT EXISTS listings_insert AFTER INSERT ON listings BEGIN
          INSERT INTO listings_fts(rowid,title,description) VALUES(new.id,new.title,new.description);
        END;
        CREATE TRIGGER IF NOT EXISTS listings_update AFTER UPDATE OF title,description ON listings BEGIN
          INSERT INTO listings_fts(listings_fts,rowid,title,description) VALUES('delete',old.id,old.title,old.description);
          INSERT INTO listings_fts(rowid,title,description) VALUES(new.id,new.title,new.description);
        END;
        CREATE TRIGGER IF NOT EXISTS listings_delete AFTER DELETE ON listings BEGIN
          INSERT INTO listings_fts(listings_fts,rowid,title,description) VALUES('delete',old.id,old.title,old.description);
        END;")?;
    Ok(())
}
fn valid_coords(lat: f64, lon: f64) -> bool {
    (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)
}
fn valid_currency(currency: &str) -> bool {
    currency.len() == 3 && currency.bytes().all(|c| c.is_ascii_uppercase())
}
fn validate(l: &Listing) -> Result<()> {
    let source = Url::parse(&l.source_url)?;
    if !matches!(source.scheme(), "http" | "https")
        || source.host_str().is_none()
        || !source.username().is_empty()
        || source.password().is_some()
        || l.source_url.len() > 2048
        || l.external_id.trim().is_empty()
        || l.external_id.len() > 256
        || l.title.trim().is_empty()
        || l.title.len() > 512
        || l.description.len() > 4096
        || l.observed_at <= 0
    {
        bail!("invalid listing provenance or text");
    }
    match l.kind.as_str() {
        "place"
            if l.latitude
                .zip(l.longitude)
                .is_some_and(|(a, b)| valid_coords(a, b))
                && l.currency.is_none()
                && l.price_minor.is_none() =>
        {
            Ok(())
        }
        "product"
            if l.latitude.is_none()
                && l.longitude.is_none()
                && l.currency.as_deref().is_some_and(valid_currency)
                && l.price_minor
                    .is_some_and(|p| (0..=1_000_000_000_000).contains(&p)) =>
        {
            Ok(())
        }
        _ => bail!("invalid kind or listing attributes"),
    }
}
fn read_listing(row: &rusqlite::Row<'_>) -> rusqlite::Result<Listing> {
    Ok(Listing {
        kind: row.get(0)?,
        external_id: row.get(1)?,
        source_url: row.get(2)?,
        title: row.get(3)?,
        description: row.get(4)?,
        observed_at: row.get(5)?,
        latitude: row.get(6)?,
        longitude: row.get(7)?,
        currency: row.get(8)?,
        price_minor: row.get(9)?,
    })
}
fn distance(lat: f64, lon: f64, a: f64, b: f64) -> f64 {
    let dlat = (a - lat).to_radians();
    let dlon = (b - lon).to_radians();
    let h = (dlat / 2.0).sin().powi(2)
        + lat.to_radians().cos() * a.to_radians().cos() * (dlon / 2.0).sin().powi(2);
    6371.0088 * 2.0 * h.clamp(0.0, 1.0).sqrt().asin()
}
// Treat listing queries as the same escaped lexical grammar as web queries.
fn expression(q: &str) -> Result<String> {
    let parsed = crate::query::parse(q);
    if parsed.expression.is_empty() || parsed.url_contains.is_some() {
        bail!("a positive search term is required");
    }
    Ok(parsed.expression)
}
impl Index {
    /// Atomic bounded JSONL ingestion, never fetches remote URLs.
    pub fn import_listings(&mut self, path: impl AsRef<Path>) -> Result<usize> {
        const MAX_LINE: usize = 64 * 1024;
        let mut reader =
            BufReader::with_capacity(8192, File::open(path)?.take((MAX_BYTES + 1) as u64));
        let tx = self.conn.transaction()?;
        let mut count = 0;
        let mut line = Vec::new();
        let mut total_bytes = 0;
        let mut i = 0;
        loop {
            line.clear();
            let read = (&mut reader)
                .take((MAX_LINE + 1) as u64)
                .read_until(b'\n', &mut line)?;
            if read == 0 {
                break;
            }
            total_bytes += read;
            i += 1;
            if total_bytes > MAX_BYTES {
                bail!("listing feed exceeds 4 MiB");
            }
            if read > MAX_LINE {
                bail!("listing line {i} exceeds 64 KiB");
            }
            let text = std::str::from_utf8(&line)?;
            if text.trim().is_empty() {
                continue;
            }
            count += 1;
            if count > MAX_ROWS {
                bail!("listing feed exceeds {MAX_ROWS} records");
            }
            let l: Listing =
                serde_json::from_str(text).with_context(|| format!("listing line {i}"))?;
            validate(&l).with_context(|| format!("listing line {i}"))?;
            tx.execute("INSERT INTO listings(kind,external_id,source_url,title,description,observed_at,latitude,longitude,currency,price_minor)
                VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
                ON CONFLICT(kind,source_url,external_id) DO UPDATE SET title=excluded.title,description=excluded.description,
                observed_at=excluded.observed_at,latitude=excluded.latitude,longitude=excluded.longitude,currency=excluded.currency,price_minor=excluded.price_minor
                WHERE excluded.observed_at >= listings.observed_at",
                params![l.kind,l.external_id,l.source_url,l.title,l.description,l.observed_at,l.latitude,l.longitude,l.currency,l.price_minor])?;
        }
        let total: usize = tx.query_row("SELECT count(*) FROM listings", [], |r| r.get(0))?;
        if total > 50_000 {
            bail!("listing index exceeds 50,000 records");
        }
        tx.commit()?;
        Ok(count)
    }
    /// Lexical/latitude candidate pool, then great-circle distance including antimeridian.
    pub fn local_search(
        &self,
        q: &str,
        lat: f64,
        lon: f64,
        radius: f64,
        limit: usize,
    ) -> Result<Vec<ListingHit>> {
        if !valid_coords(lat, lon) || !(0.01..=500.0).contains(&radius) {
            bail!("invalid coordinates or radius (0.01..=500 km)");
        }
        let expr = expression(q)?;
        let bound = (radius / 6371.0088).to_degrees();
        // Keep only the nearest K (distance, ID) pairs. Full descriptions are
        // loaded for the selected rows, never the entire 5,000-row candidate pool.
        let mut stmt = self.conn.prepare("SELECT l.id,l.latitude,l.longitude
            FROM listings_fts JOIN listings l ON l.id=listings_fts.rowid WHERE listings_fts MATCH ?1 AND l.kind='place'
            AND l.latitude BETWEEN ?2 AND ?3 ORDER BY bm25(listings_fts,5,1),l.id LIMIT 5000")?;
        let limit = limit.clamp(1, 100);
        let mut nearest: Vec<(f64, i64)> = Vec::with_capacity(limit + 1);
        let rows = stmt.query_map(params![expr, lat - bound, lat + bound], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, f64>(1)?,
                r.get::<_, f64>(2)?,
            ))
        })?;
        for row in rows {
            let (id, a, b) = row?;
            let km = distance(lat, lon, a, b);
            if km > radius {
                continue;
            }
            let pos = nearest.partition_point(|(d, _)| *d <= km);
            if pos < limit {
                nearest.insert(pos, (km, id));
                if nearest.len() > limit {
                    nearest.pop();
                }
            }
        }
        let mut fetch=self.conn.prepare("SELECT kind,external_id,source_url,title,description,observed_at,latitude,longitude,currency,price_minor FROM listings WHERE id=?1")?;
        let mut hits = Vec::with_capacity(nearest.len());
        for (km, id) in nearest {
            let listing = fetch.query_row([id], read_listing)?;
            hits.push(ListingHit {
                listing,
                distance_km: Some(km),
            });
        }
        Ok(hits)
    }
    /// Only compares the same currency; prices are integer minor units, not live quotes.
    pub fn shopping_search(
        &self,
        q: &str,
        currency: &str,
        by_price: bool,
        limit: usize,
    ) -> Result<Vec<ListingHit>> {
        if !valid_currency(currency) {
            bail!("currency must be a three-letter uppercase code");
        }
        let expr = expression(q)?;
        let order = if by_price {
            "l.price_minor,bm25(listings_fts,5,1),l.id"
        } else {
            "bm25(listings_fts,5,1),l.id"
        };
        let mut stmt=self.conn.prepare(&format!("SELECT l.kind,l.external_id,l.source_url,l.title,l.description,l.observed_at,l.latitude,l.longitude,l.currency,l.price_minor
             FROM listings_fts JOIN listings l ON l.id=listings_fts.rowid WHERE listings_fts MATCH ?1 AND l.kind='product'
             AND l.currency=?2 ORDER BY {order} LIMIT ?3"))?;
        let rows = stmt.query_map(params![expr, currency, limit.clamp(1, 100)], read_listing)?;
        Ok(rows
            .map(|r| {
                r.map(|listing| ListingHit {
                    listing,
                    distance_km: None,
                })
            })
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }
    pub fn check_index(&self) -> Result<()> {
        let status: String = self
            .conn
            .query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        if status != "ok" {
            bail!("SQLite quick_check: {status}");
        }
        self.conn.execute_batch("INSERT INTO search(search,rank) VALUES('integrity-check',1); INSERT INTO listings_fts(listings_fts,rank) VALUES('integrity-check',1); INSERT INTO reference_fts(reference_fts,rank) VALUES('integrity-check',1);")?;
        Ok(())
    }
    pub fn optimize_index(&self) -> Result<()> {
        self.conn.execute_batch("INSERT INTO search(search) VALUES('optimize'); INSERT INTO listings_fts(listings_fts) VALUES('optimize'); INSERT INTO reference_fts(reference_fts) VALUES('optimize'); PRAGMA optimize;")?;
        Ok(())
    }
}
