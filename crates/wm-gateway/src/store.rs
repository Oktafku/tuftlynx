//! Data directory: `site.toml`, the CA file, and append-only logs of accepted frames (`frames.jsonl`), security
//! events (`events.jsonl`) and alerts (`alerts.jsonl`).

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use wm_shared::thresholds::INDICATIVE_NOTICE;

use crate::core::{Accepted, Output, SecurityEvent, SecurityKind};

/// Frame log file name.
pub const FRAMES: &str = "frames.jsonl";
/// Security event log file name.
pub const EVENTS: &str = "events.jsonl";
/// Alert log file name.
pub const ALERTS: &str = "alerts.jsonl";
/// Site configuration file name.
pub const SITE: &str = "site.toml";

/// Open log files in a data directory.
#[derive(Debug)]
pub struct Store {
    frames: BufWriter<File>,
    events: BufWriter<File>,
    alerts: BufWriter<File>,
}

fn append(dir: &Path, name: &str) -> io::Result<BufWriter<File>> {
    Ok(BufWriter::new(
        OpenOptions::new().create(true).append(true).open(dir.join(name))?,
    ))
}

impl Store {
    /// Opens (or creates) the logs in `dir`.
    ///
    /// # Errors
    ///
    /// I/O errors from creating or opening the files.
    pub fn open(dir: &Path) -> io::Result<Self> {
        Ok(Self {
            frames: append(dir, FRAMES)?,
            events: append(dir, EVENTS)?,
            alerts: append(dir, ALERTS)?,
        })
    }

    /// Appends one gateway output to its log.
    ///
    /// # Errors
    ///
    /// I/O errors from writing.
    pub fn record(&mut self, out: &Output) -> io::Result<()> {
        match out {
            Output::Accepted(a) => writeln!(self.frames, "{}", serde_json::to_string(a)?),
            Output::Security(e) => writeln!(self.events, "{}", serde_json::to_string(e)?),
            Output::Alert(a) => writeln!(self.alerts, "{}", a.to_json()),
        }
    }

    /// Writes buffered lines to disk.
    ///
    /// # Errors
    ///
    /// I/O errors from flushing.
    pub fn flush(&mut self) -> io::Result<()> {
        self.frames.flush()?;
        self.events.flush()?;
        self.alerts.flush()
    }
}

/// Accepted frames from the log, oldest first, to rebuild state after a restart. A torn last line (power loss
/// mid-write) is skipped.
///
/// # Errors
///
/// I/O errors other than a missing log.
pub fn read_frames(dir: &Path) -> io::Result<Vec<Accepted>> {
    let file = match File::open(dir.join(FRAMES)) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut out = Vec::new();
    for line in BufReader::new(file).lines() {
        if let Ok(rec) = serde_json::from_str::<Accepted>(&line?) {
            out.push(rec);
        }
    }
    Ok(out)
}

/// Writes all accepted readings as CSV, headed by the indicative notice (WM-FUN-09).
///
/// # Errors
///
/// I/O errors from reading the log or writing `out`.
pub fn export_csv(dir: &Path, out: &mut impl Write) -> io::Result<()> {
    writeln!(out, "# {INDICATIVE_NOTICE}")?;
    writeln!(
        out,
        "timestamp_ms,node,room,temperature_c,humidity_pct,laeq_db,lafmax_db,lcpeak_db,co2_ppm,illuminance_lux"
    )?;
    for a in read_frames(dir)? {
        let r = a.reading;
        writeln!(
            out,
            "{},{},{},{:.2},{:.1},{:.2},{:.2},{:.2},{},{}",
            r.timestamp_ms,
            a.node,
            a.room,
            f64::from(r.temperature_centi_c) / 100.0,
            f64::from(r.humidity_deci_pct) / 10.0,
            f64::from(r.laeq_centi_db) / 100.0,
            f64::from(r.lafmax_centi_db) / 100.0,
            f64::from(r.lcpeak_centi_db) / 100.0,
            r.co2_ppm,
            r.illuminance_lux
        )?;
    }
    Ok(())
}

/// Erases everything in the data directory (logs, site configuration with the device registry, CA file) and
/// leaves one security event recording the erase (WM-SEC-10). The gateway then refuses to start until it is
/// configured again: its default state.
///
/// # Errors
///
/// I/O errors from deleting or writing.
pub fn erase(dir: &Path, now_ms: u64) -> io::Result<()> {
    let entries: Vec<PathBuf> = fs::read_dir(dir)?
        .map(|e| e.map(|e| e.path()))
        .collect::<io::Result<_>>()?;
    for p in entries {
        if p.is_dir() {
            fs::remove_dir_all(&p)?;
        } else {
            fs::remove_file(&p)?;
        }
    }
    let event = SecurityEvent {
        at_ms: now_ms,
        node: None,
        kind: SecurityKind::DataErased,
    };
    let mut f = append(dir, EVENTS)?;
    writeln!(f, "{}", serde_json::to_string(&event)?)?;
    f.flush()
}

#[cfg(test)]
mod tests {
    use super::{EVENTS, SITE, Store, erase, export_csv, read_frames};
    use crate::config::SiteConfig;
    use crate::core::{Gateway, Output};
    use wm_shared::SigningKey;
    use wm_shared::frame::{Frame, Reading};

    const T0: u64 = 1_766_131_200_000;

    fn site() -> SiteConfig {
        SiteConfig::parse(&crate::config::tests::site("")).unwrap()
    }

    fn loud(counter: u64) -> Vec<u8> {
        let at = T0 + counter * 1000;
        Frame {
            node_id: 1,
            counter,
            reading: Reading {
                timestamp_ms: at,
                laeq_centi_db: 9_000,
                temperature_centi_c: 2_000,
                ..Reading::default()
            },
        }
        .seal(&SigningKey::from_bytes(&[1; 32]))
        .as_bytes()
        .to_vec()
    }

    fn run(dir: &std::path::Path, g: &mut Gateway, counters: std::ops::Range<u64>) {
        let mut store = Store::open(dir).unwrap();
        for c in counters {
            for o in g.ingest(&loud(c), T0 + c * 1000) {
                store.record(&o).unwrap();
            }
        }
        store.flush().unwrap();
    }

    mod wm_fun_06 {
        use super::{Gateway, Output, T0, loud, read_frames, run, site};

        #[test]
        fn exposure_sum_and_counters_survive_a_restart() {
            let dir = tempfile::tempdir().unwrap();
            let mut g = Gateway::new(&site(), T0);
            run(dir.path(), &mut g, 1..61);
            let before = g.daily_exposure_pa2s("hall").unwrap();

            let mut restarted = Gateway::new(&site(), T0 + 61_000);
            for rec in read_frames(dir.path()).unwrap() {
                restarted.restore(&rec, T0 + 61_000);
            }
            let after = restarted.daily_exposure_pa2s("hall").unwrap();
            assert!((after - before).abs() < 1e-9, "exposure {before} became {after}");
            let replay = restarted.ingest(&loud(30), T0 + 62_000);
            assert!(
                !replay.iter().any(|o| matches!(o, Output::Accepted(_))),
                "old counter refused after restart"
            );
        }
    }

    mod wm_sec_10 {
        use super::{EVENTS, Gateway, SITE, T0, erase, run, site};

        #[test]
        fn erase_removes_all_data_and_settings_and_records_that_it_happened() {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(dir.path().join(SITE), "registry with node keys").unwrap();
            std::fs::write(dir.path().join("ca.pem"), "ca").unwrap();
            let mut g = Gateway::new(&site(), T0);
            run(dir.path(), &mut g, 1..5);

            erase(dir.path(), T0 + 9_000).unwrap();

            let left: Vec<String> = std::fs::read_dir(dir.path())
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            assert_eq!(left, vec![EVENTS.to_owned()]);
            let events = std::fs::read_to_string(dir.path().join(EVENTS)).unwrap();
            assert_eq!(events.lines().count(), 1, "old events gone too");
            assert!(events.contains("data_erased"), "{events}");
        }
    }

    mod wm_fun_09 {
        use super::{Gateway, T0, export_csv, run, site};
        use wm_shared::thresholds::INDICATIVE_NOTICE;

        #[test]
        fn data_export_starts_with_the_indicative_notice() {
            let dir = tempfile::tempdir().unwrap();
            let mut g = Gateway::new(&site(), T0);
            run(dir.path(), &mut g, 1..3);
            let mut csv = Vec::new();
            export_csv(dir.path(), &mut csv).unwrap();
            let text = String::from_utf8(csv).unwrap();
            assert_eq!(text.lines().next(), Some(format!("# {INDICATIVE_NOTICE}").as_str()));
            assert_eq!(text.lines().count(), 4, "notice, header, two readings");
        }
    }
}
