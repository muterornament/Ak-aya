//! Durable operator-configured per-origin crawl jobs and bounded retries.
use crate::{
    crawler::{crawl, normalize, CrawlConfig, CrawlStats},
    index::Index,
};
use anyhow::{bail, Context, Result};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::Serialize;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use url::Url;

const MAX_JOBS: i64 = 10_000;
#[derive(Debug, Serialize)]
pub struct Job {
    pub id: i64,
    pub seed: String,
    pub origin: String,
    pub max_pages: usize,
    pub delay_ms: u64,
    pub interval_seconds: u64,
    pub next_due: i64,
    pub lease_until: i64,
    pub failures: u32,
    pub last_status: String,
}
#[derive(Debug, Serialize)]
pub struct RunResult {
    pub seed: String,
    pub status: String,
    pub next_due: i64,
    pub stats: Option<CrawlStats>,
}
pub(crate) fn schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS crawl_jobs(
      id INTEGER PRIMARY KEY, seed TEXT NOT NULL, origin TEXT NOT NULL UNIQUE,
      max_pages INTEGER NOT NULL, delay_ms INTEGER NOT NULL, interval_seconds INTEGER NOT NULL,
      next_due INTEGER NOT NULL, lease_until INTEGER NOT NULL DEFAULT 0,
      failures INTEGER NOT NULL DEFAULT 0,last_status TEXT NOT NULL DEFAULT 'queued'
      );
      CREATE INDEX IF NOT EXISTS crawl_jobs_due ON crawl_jobs(next_due,lease_until);",
    )?;
    Ok(())
}
fn time() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .min(i64::MAX as u64) as i64
}
fn read_job(r: &rusqlite::Row<'_>) -> rusqlite::Result<Job> {
    Ok(Job {
        id: r.get(0)?,
        seed: r.get(1)?,
        origin: r.get(2)?,
        max_pages: r.get(3)?,
        delay_ms: r.get(4)?,
        interval_seconds: r.get(5)?,
        next_due: r.get(6)?,
        lease_until: r.get(7)?,
        failures: r.get(8)?,
        last_status: r.get(9)?,
    })
}
const FIELDS: &str =
    "id,seed,origin,max_pages,delay_ms,interval_seconds,next_due,lease_until,failures,last_status";
fn backoff(failures: u32) -> u64 {
    crate::policy::crawl_retry_seconds(u64::from(failures))
}

impl Index {
    pub fn schedule(
        &mut self,
        seed: &str,
        max_pages: usize,
        delay_ms: u64,
        interval_seconds: u64,
    ) -> Result<()> {
        if !(1..=500).contains(&max_pages) {
            bail!("scheduled pages must be 1..=500");
        }
        if !(500..=60000).contains(&delay_ms) || !(300..=31_536_000).contains(&interval_seconds) {
            bail!("delay must be 500..=60000ms and interval 300..=31536000s");
        }
        let seed = normalize(Url::parse(seed)?).context("invalid seed URL")?;
        let now = time();
        let origin = seed.origin().ascii_serialization();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let count: i64 = tx.query_row("SELECT count(*) FROM crawl_jobs", [], |r| r.get(0))?;
        let existing = tx
            .query_row(
                "SELECT lease_until FROM crawl_jobs WHERE origin=?1",
                [&origin],
                |r| r.get::<_, i64>(0),
            )
            .optional()?;
        if count >= MAX_JOBS && existing.is_none() {
            bail!("crawl-job budget exhausted");
        }
        if existing.is_some_and(|v| v > now) {
            bail!("cannot change a leased crawl job");
        }
        tx.execute("INSERT INTO crawl_jobs(seed,origin,max_pages,delay_ms,interval_seconds,next_due) VALUES(?1,?2,?3,?4,?5,?6)
          ON CONFLICT(origin) DO UPDATE SET seed=excluded.seed,max_pages=excluded.max_pages,delay_ms=excluded.delay_ms,interval_seconds=excluded.interval_seconds,next_due=excluded.next_due,lease_until=0,failures=0,last_status='queued'",
          params![seed.as_str(),origin,max_pages,delay_ms,interval_seconds,now])?;
        tx.commit()?;
        Ok(())
    }
    pub fn jobs(&self, limit: usize) -> Result<Vec<Job>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {FIELDS} FROM crawl_jobs ORDER BY next_due,id LIMIT ?1"
        ))?;
        let rows = stmt.query_map([limit.clamp(1, 1000) as i64], read_job)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn unschedule(&mut self, id: i64) -> Result<bool> {
        Ok(self.conn.execute(
            "DELETE FROM crawl_jobs WHERE id=?1 AND lease_until<=?2",
            params![id, time()],
        )? == 1)
    }
    fn claim_job(&mut self, now: i64) -> Result<Option<Job>> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let job=tx.query_row(&format!("SELECT {FIELDS} FROM crawl_jobs WHERE next_due<=?1 AND lease_until<=?1 ORDER BY next_due,id LIMIT 1"),[now],read_job).optional()?;
        if let Some(mut job) = job {
            // Lease covers request timeouts, configured delays and sitemap overhead.
            let seconds = (job.max_pages as u64 + 8)
                .saturating_mul(job.delay_ms.div_ceil(1000) + 30)
                .saturating_add(180);
            job.lease_until = now.saturating_add(seconds as i64);
            tx.execute(
                "UPDATE crawl_jobs SET lease_until=?1,last_status='running' WHERE id=?2",
                params![job.lease_until, job.id],
            )?;
            tx.commit()?;
            Ok(Some(job))
        } else {
            tx.commit()?;
            Ok(None)
        }
    }
    fn complete_job(
        &mut self,
        job: &Job,
        success: bool,
        server_delay: u64,
        status: &str,
        now: i64,
    ) -> Result<i64> {
        let failures = if success {
            0
        } else {
            job.failures.saturating_add(1)
        };
        let delay = if success {
            job.interval_seconds
        } else {
            backoff(failures).max(server_delay)
        };
        let due = now.saturating_add(delay.min(i64::MAX as u64) as i64);
        if self.conn.execute("UPDATE crawl_jobs SET next_due=?1,lease_until=0,failures=?2,last_status=?3 WHERE id=?4 AND lease_until=?5",params![due,failures,status,job.id,job.lease_until])?!=1{bail!("crawl lease changed; result not committed");}
        Ok(due)
    }
    /// Explicit operator invocation. No server routes or automatic background process.
    pub fn run_due(&mut self, max_jobs: usize, allow_private: bool) -> Result<Vec<RunResult>> {
        if !(1..=50).contains(&max_jobs) {
            bail!("run-due limit must be 1..=50");
        }
        let mut results = Vec::new();
        for _ in 0..max_jobs {
            let Some(job) = self.claim_job(time())? else {
                break;
            };
            let config = CrawlConfig {
                max_pages: job.max_pages,
                delay: Duration::from_millis(job.delay_ms),
                allow_private,
            };
            match crawl(self, &job.seed, config) {
                Ok(stats) => {
                    let success = stats.backoff_seconds.is_none()
                        && (stats.indexed + stats.not_modified + stats.duplicate > 0
                            || stats.failed == 0);
                    let status = if success {
                        "complete"
                    } else if stats.backoff_seconds.is_some() {
                        "server-backoff"
                    } else {
                        "retry"
                    };
                    let due = self.complete_job(
                        &job,
                        success,
                        stats.backoff_seconds.unwrap_or(0),
                        status,
                        time(),
                    )?;
                    results.push(RunResult {
                        seed: job.seed,
                        status: status.into(),
                        next_due: due,
                        stats: Some(stats),
                    });
                }
                Err(error) => {
                    eprintln!("crawl {} failed: {error:#}", job.seed);
                    let due = self.complete_job(&job, false, 0, "failed", time())?;
                    results.push(RunResult {
                        seed: job.seed,
                        status: "failed".into(),
                        next_due: due,
                        stats: None,
                    });
                }
            }
        }
        Ok(results)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scheduler_lease_and_failure_backoff() -> Result<()> {
        let mut idx = Index::open(":memory:")?;
        idx.schedule("https://example.org/", 20, 500, 3600)?;
        let now = time();
        let job = idx.claim_job(now)?.unwrap();
        assert!(idx.claim_job(now)?.is_none());
        assert!(!idx.unschedule(job.id)?);
        assert_eq!(
            idx.complete_job(&job, false, 777, "server-backoff", now)?,
            now + 777
        );
        assert!(idx.claim_job(now + 776)?.is_none());
        let job = idx.claim_job(now + 777)?.unwrap();
        assert_eq!(job.failures, 1);
        assert_eq!(
            idx.complete_job(&job, true, 0, "complete", now + 777)?,
            now + 4377
        );
        assert_eq!(idx.jobs(10)?[0].failures, 0);
        assert!(idx.unschedule(job.id)?);
        Ok(())
    }
}
