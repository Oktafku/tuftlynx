//! Data directory: `site.toml`, the CA file, and append-only logs of accepted frames (`frames.jsonl`), security
//! events (`events.jsonl`) and alerts (`alerts.jsonl`).

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use wm_shared::thresholds::INDICATIVE_NOTICE;

use crate::config::SiteConfig;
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

/// Opens a log for appending. Ends a line that a power loss tore, so the next one starts on its own line.
fn append(dir: &Path, name: &str) -> io::Result<BufWriter<File>> {
    let mut file = OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(dir.join(name))?;
    if file.metadata()?.len() > 0 {
        let mut last = [0];
        file.seek(SeekFrom::End(-1))?;
        file.read_exact(&mut last)?;
        if last != *b"\n" {
            file.write_all(b"\n")?;
        }
    }
    Ok(BufWriter::new(file))
}

/// Writes one log line in a single call, so the buffer never reaches the file with half a line.
fn write_line(log: &mut impl Write, mut line: String) -> io::Result<()> {
    line.push('\n');
    log.write_all(line.as_bytes())
}

/// Appends security events from outside the running gateway, in one write.
fn append_events(dir: &Path, now_ms: u64, kinds: impl IntoIterator<Item = SecurityKind>) -> io::Result<()> {
    let mut log = append(dir, EVENTS)?;
    for kind in kinds {
        let event = SecurityEvent {
            at_ms: now_ms,
            node: None,
            kind,
        };
        write_line(&mut log, serde_json::to_string(&event)?)?;
    }
    log.flush()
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
            Output::Accepted(a) => write_line(&mut self.frames, serde_json::to_string(a)?),
            Output::Security(e) => write_line(&mut self.events, serde_json::to_string(e)?),
            Output::Alert(a) => write_line(&mut self.alerts, a.to_json()),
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

/// What [`read_frames`] found.
#[derive(Debug, Default)]
pub struct FrameLog {
    /// Accepted frames, oldest first.
    pub frames: Vec<Accepted>,
    /// Lines that can't be read, for example one torn by a power loss.
    pub damaged: usize,
}

impl FrameLog {
    /// The security event for a damaged log, or nothing when every line was read.
    pub fn damage(&self) -> Option<SecurityKind> {
        (self.damaged > 0).then_some(SecurityKind::LogDamaged { lines: self.damaged })
    }
}

/// Reads the frame log, to rebuild state after a restart or to export it. Damaged lines are skipped and counted.
///
/// # Errors
///
/// I/O errors other than a missing log.
pub fn read_frames(dir: &Path) -> io::Result<FrameLog> {
    let file = match File::open(dir.join(FRAMES)) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(FrameLog::default()),
        Err(e) => return Err(e),
    };
    let mut log = FrameLog::default();
    for line in BufReader::new(file).split(b'\n') {
        match serde_json::from_slice(&line?) {
            Ok(rec) => log.frames.push(rec),
            Err(_) => log.damaged += 1,
        }
    }
    if log.damaged > 0 {
        tracing::warn!(
            lines = log.damaged,
            "frame log has damaged lines, their readings are missing"
        );
    }
    Ok(log)
}

/// Writes all accepted readings as CSV, headed by the indicative notice (WM-FUN-09). Records the export
/// first, unless the site configuration switches the security log off (WM-SEC-08).
///
/// # Errors
///
/// I/O errors from reading the log, recording the export or writing `out`.
pub fn export_csv(dir: &Path, out: &mut impl Write, now_ms: u64) -> io::Result<()> {
    let log = read_frames(dir)?;
    if SiteConfig::load(&dir.join(SITE)).map_or(true, |c| c.gateway.security_log) {
        let exported = SecurityKind::DataExported {
            readings: log.frames.len(),
        };
        append_events(dir, now_ms, [exported].into_iter().chain(log.damage()))?;
    }
    writeln!(out, "# {INDICATIVE_NOTICE}")?;
    writeln!(
        out,
        "timestamp_ms,node,room,temperature_c,humidity_pct,laeq_db,lafmax_db,lcpeak_db,co2_ppm,illuminance_lux"
    )?;
    for a in log.frames {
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
    append_events(dir, now_ms, [SecurityKind::DataErased])
}

#[cfg(test)]
mod tests {
    use super::{EVENTS, FRAMES, SITE, Store, erase, export_csv, read_frames};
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
            for rec in read_frames(dir.path()).unwrap().frames {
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

    mod wm_sec_08 {
        use std::io::Write as _;

        use super::{EVENTS, FRAMES, Gateway, SITE, T0, export_csv, read_frames, run, site};

        /// A data directory whose frame log holds readings 1 and 2, then `damage`.
        fn log_with(damage: &[u8]) -> tempfile::TempDir {
            let dir = tempfile::tempdir().unwrap();
            run(dir.path(), &mut Gateway::new(&site(), T0), 1..3);
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .open(dir.path().join(FRAMES))
                .unwrap();
            f.write_all(damage).unwrap();
            dir
        }

        fn events(dir: &tempfile::TempDir) -> String {
            std::fs::read_to_string(dir.path().join(EVENTS)).unwrap()
        }

        #[test]
        fn damaged_log_lines_are_counted_and_the_rest_is_kept() {
            let log = read_frames(log_with(b"{\"node\":1,\"ro\n\xff\xfe\n").path()).unwrap();
            assert_eq!((log.frames.len(), log.damaged), (2, 2));
            assert_eq!(read_frames(log_with(b"").path()).unwrap().damaged, 0, "intact log");
        }

        #[test]
        fn a_line_torn_by_power_loss_does_not_take_the_next_reading_with_it() {
            let dir = log_with(b"{\"node\":1,\"ro");
            run(dir.path(), &mut Gateway::new(&site(), T0), 3..4);
            let log = read_frames(dir.path()).unwrap();
            assert_eq!((log.frames.len(), log.damaged), (3, 1));
        }

        #[test]
        fn an_export_is_recorded_with_the_damage_it_skipped() {
            let dir = log_with(b"torn");
            export_csv(dir.path(), &mut Vec::new(), T0 + 9_000).unwrap();
            let text = events(&dir);
            assert!(text.contains(r#""type":"data_exported","readings":2"#), "{text}");
            assert!(text.contains(r#""type":"log_damaged","lines":1"#), "{text}");
            assert!(text.contains(&format!("\"at_ms\":{}", T0 + 9_000)), "{text}");
        }

        #[test]
        fn an_export_is_not_recorded_when_the_operator_switched_recording_off() {
            let dir = log_with(b"torn");
            let off = crate::config::tests::site("")
                .replace("username = \"gateway\"", "username = \"gateway\"\nsecurity_log = false");
            std::fs::write(dir.path().join(SITE), off).unwrap();
            export_csv(dir.path(), &mut Vec::new(), T0 + 9_000).unwrap();
            assert_eq!(events(&dir), "");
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
            export_csv(dir.path(), &mut csv, T0).unwrap();
            let text = String::from_utf8(csv).unwrap();
            assert_eq!(text.lines().next(), Some(format!("# {INDICATIVE_NOTICE}").as_str()));
            assert_eq!(text.lines().count(), 4, "notice, header, two readings");
        }
    }
}
