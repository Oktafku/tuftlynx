//! Tests at the gateway core seam (docs/design.md, seam 5).

use super::{Accepted, Gateway, Output, RATE_LIMIT_PER_S, SecurityKind};
use crate::alert::{Kind, Rule, State};
use crate::config::SiteConfig;
use crate::config::tests::site;
use wm_shared::SigningKey;
use wm_shared::frame::{Frame, Reading};

/// 2026-12-19 08:00 UTC; the shift day starts at 06:00 UTC.
const T0: u64 = 1_766_131_200_000;

fn cfg(extra: &str) -> SiteConfig {
    let nodes = format!(
        "\n[[node]]\nid = 2\nroom = \"hall\"\npublic_key = \"{}\"\n\n[[node]]\nid = 3\nroom = \"office\"\npublic_key = \"{}\"\n{extra}",
        crate::config::tests::key_hex(2),
        crate::config::tests::key_hex(3)
    );
    SiteConfig::parse(&site(&nodes)).unwrap()
}

fn gw() -> Gateway {
    Gateway::new(&cfg(""), T0)
}

fn quiet(at_ms: u64) -> Reading {
    Reading {
        timestamp_ms: at_ms,
        temperature_centi_c: 2_000,
        humidity_deci_pct: 450,
        laeq_centi_db: 6_000,
        lafmax_centi_db: 6_500,
        lcpeak_centi_db: 8_000,
        co2_ppm: 600,
        illuminance_lux: 500,
    }
}

/// Frame from node `node` (key seed = node ID).
fn frame(node: u32, counter: u64, reading: Reading) -> Vec<u8> {
    let seed = u8::try_from(node).unwrap();
    Frame {
        node_id: node,
        counter,
        reading,
    }
    .seal(&SigningKey::from_bytes(&[seed; 32]))
    .as_bytes()
    .to_vec()
}

fn accepted(out: &[Output]) -> usize {
    out.iter().filter(|o| matches!(o, Output::Accepted(_))).count()
}

fn security(out: &[Output]) -> Vec<SecurityKind> {
    out.iter()
        .filter_map(|o| match o {
            Output::Security(e) => Some(e.kind.clone()),
            _ => None,
        })
        .collect()
}

fn alerts(out: &[Output]) -> Vec<(Rule, State)> {
    out.iter()
        .filter_map(|o| match o {
            Output::Alert(a) => Some((a.rule, a.state)),
            _ => None,
        })
        .collect()
}

/// Feeds one reading per second from `node`, built by `make(second)`, and returns all outputs with the second.
fn feed(g: &mut Gateway, node: u32, seconds: u64, make: impl Fn(u64) -> Reading) -> Vec<(u64, Output)> {
    let mut all = Vec::new();
    for s in 0..seconds {
        let at = T0 + s * 1000;
        let out = g.ingest(&frame(node, s + 1, make(at)), at);
        all.extend(out.into_iter().map(|o| (s, o)));
    }
    all
}

fn first_raised(outs: &[(u64, Output)], rule: Rule) -> Option<u64> {
    outs.iter().find_map(|(s, o)| match o {
        Output::Alert(a) if a.rule == rule && a.state == State::Raised => Some(*s),
        _ => None,
    })
}

mod wm_sec_01 {
    use super::{T0, accepted, frame, gw, quiet, security};
    use crate::core::SecurityKind;

    #[test]
    fn frame_from_a_node_not_in_the_registry_is_refused() {
        let mut g = gw();
        let out = g.ingest(&frame(9, 1, quiet(T0)), T0);
        assert_eq!(accepted(&out), 0);
        assert_eq!(security(&out), vec![SecurityKind::UnknownNode]);
    }
}

mod wm_sec_02 {
    use super::{Frame, SigningKey, T0, accepted, gw, quiet, security};
    use crate::core::SecurityKind;

    #[test]
    fn frame_claiming_a_node_but_signed_with_another_key_is_refused() {
        let mut g = gw();
        let forged = Frame {
            node_id: 1,
            counter: 1,
            reading: quiet(T0),
        }
        .seal(&SigningKey::from_bytes(&[77; 32]));
        let out = g.ingest(forged.as_bytes(), T0);
        assert_eq!(accepted(&out), 0);
        assert_eq!(security(&out), vec![SecurityKind::BadSignature]);
    }
}

mod wm_sec_03 {
    use super::{T0, accepted, frame, gw, quiet, security};
    use crate::core::SecurityKind;

    #[test]
    fn lower_counter_is_a_replay_and_is_refused() {
        let mut g = gw();
        assert_eq!(accepted(&g.ingest(&frame(1, 10, quiet(T0)), T0)), 1);
        let out = g.ingest(&frame(1, 9, quiet(T0)), T0 + 1000);
        assert_eq!(accepted(&out), 0);
        assert_eq!(security(&out), vec![SecurityKind::Replay { last: 10, got: 9 }]);
    }

    #[test]
    fn same_counter_again_is_dropped_without_a_security_event() {
        // MQTT at-least-once delivery can repeat the last frame; it carries nothing new.
        let mut g = gw();
        g.ingest(&frame(1, 10, quiet(T0)), T0);
        let out = g.ingest(&frame(1, 10, quiet(T0)), T0 + 10);
        assert!(out.is_empty(), "{out:?}");
        assert_eq!(g.stats().rejected, 1);
    }
}

mod wm_sec_07 {
    use super::{T0, accepted, frame, gw, quiet, security};
    use crate::core::SecurityKind;

    #[test]
    fn garbage_is_recorded_and_the_next_valid_frame_still_counts() {
        let mut g = gw();
        let out = g.ingest(b"\xff\x00not a frame", T0);
        assert!(
            matches!(security(&out)[..], [SecurityKind::Malformed { .. }]),
            "{out:?}"
        );
        assert_eq!(accepted(&g.ingest(&frame(2, 1, quiet(T0)), T0)), 1);
        assert!(matches!(
            security(&g.ingest(&vec![0u8; 4096], T0 + 1000))[..],
            [SecurityKind::Malformed { .. }]
        ));
    }
}

mod wm_sec_08 {
    use super::{Gateway, Output, T0, cfg, frame, quiet};
    use crate::core::SecurityKind;

    #[test]
    fn events_carry_time_and_node_and_are_on_by_default() {
        let mut g = Gateway::new(&cfg(""), T0);
        let out = g.ingest(&frame(9, 1, quiet(T0)), T0 + 42);
        let Some(Output::Security(e)) = out.first() else {
            panic!("no event: {out:?}")
        };
        assert_eq!((e.at_ms, e.node), (T0 + 42, Some(9)));
        assert!(
            g.security(SecurityKind::ConfigLoaded { rooms: 2, nodes: 3 }, None, T0)
                .is_some()
        );
    }

    #[test]
    fn operator_can_switch_recording_off() {
        let text = super::site("").replace("username = \"gateway\"", "username = \"gateway\"\nsecurity_log = false");
        let mut g = Gateway::new(&crate::config::SiteConfig::parse(&text).unwrap(), T0);
        assert!(g.ingest(&frame(9, 1, quiet(T0)), T0).is_empty(), "no event when off");
        assert_eq!(g.stats().rejected, 1, "the frame is still refused");
    }
}

mod wm_sec_09 {
    use super::{T0, accepted, frame, gw, quiet, security};
    use crate::core::{Gateway, SecurityKind};

    /// Sends `n` frames of node 1 at `now_ms`, counters from `first`, and returns how many are accepted.
    fn burst(g: &mut Gateway, first: u64, n: u64, now_ms: u64) -> usize {
        (first..first + n)
            .map(|c| accepted(&g.ingest_from("wm/frames/1", &frame(1, c, quiet(T0)), now_ms)))
            .sum()
    }

    #[test]
    fn frames_above_the_burst_are_dropped_and_other_nodes_keep_flowing() {
        let mut g = gw();
        assert_eq!(burst(&mut g, 1, 150, T0), 100, "a burst of 100 passes");
        assert_eq!(
            accepted(&g.ingest_from("wm/frames/2", &frame(2, 1, quiet(T0)), T0)),
            1,
            "node 2 unaffected"
        );
    }

    #[test]
    fn after_a_burst_ten_frames_per_second_pass() {
        let mut g = gw();
        burst(&mut g, 1, 150, T0);
        assert_eq!(burst(&mut g, 200, 50, T0 + 1000), 10);
        assert_eq!(burst(&mut g, 300, 50, T0 + 3000), 20, "two seconds later");
        assert_eq!(burst(&mut g, 400, 150, T0 + 60_000), 100, "never more than one burst");
    }

    #[test]
    fn a_clock_set_back_does_not_lock_a_node_out() {
        let mut g = gw();
        burst(&mut g, 1, 150, T0 + 9000);
        burst(&mut g, 200, 1, T0);
        assert_eq!(burst(&mut g, 300, 50, T0 + 1000), 10);
    }

    /// A signature check costs far more than a counter. If forged frames reached it, a flood would hold up the queue
    /// that all nodes share.
    #[test]
    fn frames_above_the_limit_are_dropped_before_their_signature_is_checked() {
        let mut g = gw();
        let mut forged = frame(1, 1, quiet(T0));
        *forged.last_mut().unwrap() ^= 1;
        let mut events = Vec::new();
        for _ in 0..150 {
            events.extend(security(&g.ingest_from("wm/frames/1", &forged, T0)));
        }
        assert_eq!(events, vec![SecurityKind::BadSignature, SecurityKind::RateLimited]);
        assert_eq!(g.stats().rejected, 150);
    }
}

mod wm_sec_13 {
    use super::{Accepted, T0, accepted, frame, gw, quiet, security};
    use crate::core::SecurityKind;

    #[test]
    fn reading_dated_more_than_ten_seconds_ahead_is_refused() {
        let mut g = gw();
        let out = g.ingest(&frame(1, 1, quiet(T0 + 10_001)), T0);
        assert_eq!(accepted(&out), 0);
        assert_eq!(
            security(&out),
            vec![SecurityKind::AheadOfClock {
                timestamp_ms: T0 + 10_001,
                counter: 1
            }]
        );
        assert_eq!(
            accepted(&g.ingest(&frame(1, 2, quiet(T0 + 10_000)), T0)),
            1,
            "10 s ahead is accepted"
        );
    }

    #[test]
    fn a_far_future_reading_does_not_freeze_the_room() {
        let mut g = gw();
        g.ingest(&frame(2, 1, quiet(T0 + 86_400_000)), T0);
        g.ingest(&frame(2, 2, quiet(T0)), T0);
        assert!(
            g.daily_exposure_pa2s("hall").unwrap() > 0.0,
            "today's reading still counts"
        );
    }

    #[test]
    fn counter_ahead_of_the_gateway_clock_is_refused_and_does_not_lock_the_node_out() {
        let mut g = gw();
        let out = g.ingest(&frame(1, u64::MAX, quiet(T0)), T0);
        assert_eq!(accepted(&out), 0);
        assert_eq!(
            security(&out),
            vec![SecurityKind::AheadOfClock {
                timestamp_ms: T0,
                counter: u64::MAX
            }]
        );
        assert_eq!(accepted(&g.ingest(&frame(1, 5, quiet(T0 + 1000)), T0 + 1000)), 1);
    }

    #[test]
    fn restore_skips_records_from_ahead_of_the_clock() {
        let mut g = gw();
        let future = Accepted {
            node: 2,
            room: "hall".into(),
            counter: u64::MAX,
            reading: quiet(T0 + 86_400_000).into(),
        };
        g.restore(&future, T0);
        assert!(
            g.daily_exposure_pa2s("hall").unwrap() < 1e-9,
            "future reading not replayed"
        );
        assert_eq!(
            accepted(&g.ingest(&frame(2, 1, quiet(T0)), T0)),
            1,
            "counter not restored"
        );
    }
}

mod wm_sec_14 {
    use super::{Frame, SigningKey, T0, frame, gw, quiet, security};
    use crate::core::SecurityKind;

    #[test]
    fn a_flood_of_rejected_frames_writes_one_event_per_kind_and_second() {
        let mut g = gw();
        let mut events = Vec::new();
        for i in 0..100 {
            events.extend(security(&g.ingest(b"\xff garbage", T0 + i)));
            events.extend(security(
                &g.ingest(&frame(100 + u32::try_from(i).unwrap(), 1, quiet(T0)), T0 + i),
            ));
            let forged = Frame {
                node_id: 1,
                counter: i + 1,
                reading: quiet(T0),
            }
            .seal(&SigningKey::from_bytes(&[77; 32]));
            events.extend(security(&g.ingest(forged.as_bytes(), T0 + i)));
        }
        assert!(
            matches!(
                events[..],
                [
                    SecurityKind::Malformed { .. },
                    SecurityKind::UnknownNode,
                    SecurityKind::BadSignature
                ]
            ),
            "{events:?}"
        );
        assert_eq!(g.stats().rejected, 300, "every frame is still refused");
        assert_eq!(g.stats().events_suppressed, 297);
        assert_eq!(
            security(&g.ingest(b"\xff garbage", T0 + 1000)).len(),
            1,
            "next second records again"
        );
    }
}

mod wm_sec_15 {
    use super::{Output, T0, accepted, frame, gw, quiet, security};
    use crate::core::SecurityKind;

    #[test]
    fn frame_whose_node_id_differs_from_its_topic_is_refused_under_the_topic_node() {
        let mut g = gw();
        let out = g.ingest_from("wm/frames/2", &frame(1, 1, quiet(T0)), T0);
        assert_eq!(accepted(&out), 0);
        assert_eq!(security(&out), vec![SecurityKind::TopicMismatch { claimed: 1 }]);
        let Some(Output::Security(e)) = out.first() else {
            panic!("no event: {out:?}")
        };
        assert_eq!(e.node, Some(2), "logged under the account that sent it");
    }

    #[test]
    fn frame_on_its_own_topic_is_accepted() {
        let mut g = gw();
        assert_eq!(accepted(&g.ingest_from("wm/frames/1", &frame(1, 1, quiet(T0)), T0)), 1);
    }
}

mod wm_fun_05 {
    use super::{T0, feed, gw, quiet};

    #[test]
    fn daily_exposure_level_matches_the_definition() {
        // Reference: L_EX,8h = L_Aeq,Te + 10·log10(Te / 8 h) (Directive 2003/10/EC, Art. 2(b)).
        let mut worst = 0.0f64;
        for (level_centi, seconds) in [(8_500u16, 3_600u64), (9_400, 900), (7_000, 1_800), (10_000, 60)] {
            let mut g = gw();
            feed(&mut g, 1, seconds, |at| {
                let mut r = quiet(at);
                r.laeq_centi_db = level_centi;
                r
            });
            #[expect(clippy::cast_precision_loss, clippy::as_conversions, reason = "test durations")]
            let expected = f64::from(level_centi) / 100.0 + (seconds as f64 / 28_800.0).log10() * 10.0;
            let got = g.lex_8h_db("hall").unwrap();
            worst = worst.max((got - expected).abs());
        }
        wm_evidence::record(
            "WM-FUN-05",
            "lex8h_max_error_db",
            worst,
            "wm-gateway core::tests::wm_fun_05",
        )
        .unwrap();
        assert!(worst <= 0.1, "L_EX,8h off by {worst:.4} dB");
    }

    #[test]
    fn exposure_restarts_at_the_shift_start() {
        let mut g = gw();
        feed(&mut g, 1, 10, quiet);
        let before = g.daily_exposure_pa2s("hall").unwrap();
        let next_day = T0 + 86_400_000;
        g.ingest(&super::frame(1, 100, quiet(next_day)), next_day);
        assert!(g.daily_exposure_pa2s("hall").unwrap() < before, "new day, new sum");
    }
}

mod wm_fun_08 {
    use super::{T0, alerts, frame, gw, quiet};
    use crate::alert::{Rule, State};

    #[test]
    fn silent_node_raises_offline_after_5_seconds_and_clears_on_the_next_frame() {
        let mut g = gw();
        assert!(alerts(&g.tick(T0 + 5_000)).is_empty(), "5 s is not yet offline");
        let raised = alerts(&g.tick(T0 + 5_001));
        assert_eq!(raised.len(), 3, "all three nodes silent");
        assert!(
            raised.iter().all(|a| *a == (Rule::NodeOffline, State::Raised)),
            "{raised:?}"
        );
        assert!(alerts(&g.tick(T0 + 9_000)).is_empty(), "raised once");
        let back = alerts(&g.ingest(&frame(1, 1, quiet(T0 + 9_000)), T0 + 9_000));
        assert!(back.contains(&(Rule::NodeOffline, State::Cleared)), "{back:?}");
    }
}

mod wm_fun_09 {
    use crate::alert::{Alert, Rule, State};
    use wm_shared::thresholds::INDICATIVE_NOTICE;

    #[test]
    fn every_alert_message_carries_the_indicative_notice() {
        let a = Alert {
            at_ms: 1,
            room: "hall".into(),
            rule: Rule::NoiseExposureAlarm,
            state: State::Raised,
            value: 3_700.0,
            threshold: 3_640.0,
        };
        let json: serde_json::Value = serde_json::from_str(&a.to_json()).unwrap();
        assert_eq!(json["notice"], INDICATIVE_NOTICE);
        assert_eq!(json["requirement"], "WM-ALM-02");
        assert!(
            INDICATIVE_NOTICE.contains("not an accredited measurement"),
            "notice wording"
        );
    }
}

/// 100 dB gives 4 Pa²·s per second: warning after 287.5 s, half NDN after 455 s, NDN after 910 s.
fn loud_100db(at: u64) -> Reading {
    let mut r = quiet(at);
    r.laeq_centi_db = 10_000;
    r
}

mod wm_alm_01 {
    use super::{Kind, Rule, feed, first_raised, gw, loud_100db};

    #[test]
    fn warning_when_daily_exposure_reaches_the_lower_action_value() {
        let mut g = gw();
        let outs = feed(&mut g, 1, 300, loud_100db);
        let s = first_raised(&outs, Rule::NoiseExposureWarning).expect("warning raised");
        assert!((287..=289).contains(&s), "raised at second {s}");
        assert_eq!(Rule::NoiseExposureWarning.kind(), Kind::Warning);
    }
}

mod wm_alm_02 {
    use super::{Kind, Rule, feed, first_raised, gw, loud_100db};

    #[test]
    fn alarm_when_daily_exposure_reaches_the_ndn() {
        let mut g = gw();
        let outs = feed(&mut g, 1, 920, loud_100db);
        let s = first_raised(&outs, Rule::NoiseExposureAlarm).expect("alarm raised");
        assert!((908..=911).contains(&s), "raised at second {s}");
        assert_eq!(Rule::NoiseExposureAlarm.kind(), Kind::Alarm);
    }
}

mod wm_alm_11 {
    use super::{Kind, Rule, feed, first_raised, gw, loud_100db};

    #[test]
    fn remeasure_advisory_above_half_the_ndn() {
        let mut g = gw();
        let outs = feed(&mut g, 1, 460, loud_100db);
        let s = first_raised(&outs, Rule::NoiseRemeasure).expect("advisory raised");
        assert!((453..=456).contains(&s), "raised at second {s}");
        assert_eq!(Rule::NoiseRemeasure.kind(), Kind::Advisory);
    }
}

mod wm_alm_03 {
    use super::{Rule, State, T0, alerts, frame, gw, quiet};

    #[test]
    fn alarm_at_115_db_max_level_and_not_below() {
        let mut g = gw();
        let mut r = quiet(T0);
        r.lafmax_centi_db = 11_499;
        assert!(alerts(&g.ingest(&frame(1, 1, r), T0)).is_empty(), "114.99 dB");
        r.lafmax_centi_db = 11_500;
        assert_eq!(
            alerts(&g.ingest(&frame(1, 2, r), T0 + 1000)),
            vec![(Rule::NoiseMaxLevel, State::Raised)]
        );
        r.lafmax_centi_db = 9_000;
        assert_eq!(
            alerts(&g.ingest(&frame(1, 3, r), T0 + 2000)),
            vec![(Rule::NoiseMaxLevel, State::Cleared)]
        );
    }
}

mod wm_alm_04 {
    use super::{Rule, State, T0, alerts, frame, gw, quiet};

    #[test]
    fn alarm_at_135_db_c_peak() {
        let mut g = gw();
        let mut r = quiet(T0);
        r.lcpeak_centi_db = 13_500;
        assert_eq!(
            alerts(&g.ingest(&frame(1, 1, r), T0)),
            vec![(Rule::NoisePeak, State::Raised)]
        );
    }
}

mod wm_alm_05 {
    use super::{Gateway, Output, Rule, State, cfg, feed, first_raised, gw, quiet};

    fn temp(c: i16) -> impl Fn(u64) -> super::Reading {
        move |at| {
            let mut r = quiet(at);
            r.temperature_centi_c = c;
            r
        }
    }

    #[test]
    fn office_alarms_below_18_and_clears_only_half_a_degree_above() {
        let mut g = gw();
        let outs = feed(&mut g, 3, 60, temp(1_750));
        assert!(
            first_raised(&outs, Rule::LowTemperature).is_some(),
            "17.5 °C in an office"
        );
        // Warm up: the 5-minute mean climbs; the clear must come at a mean of at least 18.5 °C.
        let mut cleared_at = None;
        for s in 60..400 {
            let at = super::T0 + s * 1000;
            for o in g.ingest(&super::frame(3, s + 1, temp(1_900)(at)), at) {
                if let Output::Alert(a) = o
                    && a.rule == Rule::LowTemperature
                    && a.state == State::Cleared
                {
                    cleared_at = Some(a.value);
                }
            }
        }
        let mean = cleared_at.expect("cleared");
        assert!(mean >= 18.5, "cleared at a mean of {mean}");
    }

    #[test]
    fn other_work_room_floor_is_14() {
        let mut g = gw();
        assert!(
            first_raised(&feed(&mut g, 1, 30, temp(1_500)), Rule::LowTemperature).is_none(),
            "15 °C ok"
        );
        let mut g = gw();
        assert!(
            first_raised(&feed(&mut g, 1, 30, temp(1_350)), Rule::LowTemperature).is_some(),
            "13.5 °C"
        );
    }

    #[test]
    fn exempt_room_raises_no_temperature_alarm() {
        let text = super::site("").replace(
            "work_type = \"other\"\n",
            "work_type = \"other\"\nmin_temperature_exempt = \"cold store next to the furnace line\"\n",
        );
        let _ = cfg("");
        let mut g = Gateway::new(&crate::config::SiteConfig::parse(&text).unwrap(), super::T0);
        assert!(first_raised(&feed(&mut g, 1, 30, temp(500)), Rule::LowTemperature).is_none());
    }
}

mod wm_alm_06 {
    use super::{Kind, Rule, feed, first_raised, gw, quiet};

    #[test]
    fn ventilation_advisory_at_1000_ppm() {
        let mut g = gw();
        let outs = feed(&mut g, 1, 10, |at| {
            let mut r = quiet(at);
            r.co2_ppm = 1_000;
            r
        });
        assert_eq!(first_raised(&outs, Rule::Ventilation), Some(0));
        assert_eq!(Rule::Ventilation.kind(), Kind::Advisory, "a guideline, not a limit");
    }
}

fn co2(ppm: u16) -> impl Fn(u64) -> Reading {
    move |at| {
        let mut r = quiet(at);
        r.co2_ppm = ppm;
        r
    }
}

mod wm_alm_07 {
    use super::{Rule, co2, feed, first_raised, gw};

    #[test]
    fn nds_alarm_when_the_8_hour_twa_reaches_9000_mg_m3() {
        // 5000 ppm = 9148 mg/m³; the 8-hour TWA reaches 9000 mg/m³ after 9000/9148 x 480 min = 472.2 min.
        let mut g = gw();
        let outs = feed(&mut g, 1, 8 * 3_600, co2(5_000));
        let s = first_raised(&outs, Rule::Co2Nds).expect("NDS alarm");
        assert!((471 * 60..=474 * 60).contains(&s), "raised at minute {}", s / 60);
        assert!(
            first_raised(&outs, Rule::Co2Ndsch).is_none(),
            "far below the short-term limit"
        );
    }
}

mod wm_alm_08 {
    use super::{Rule, co2, feed, first_raised, gw};

    #[test]
    fn ndsch_alarm_when_the_15_minute_twa_reaches_27000_mg_m3() {
        // 15 000 ppm = 27 444 mg/m³; the 15-minute TWA reaches 27 000 after 27000/27444 x 15 min = 14.76 min.
        let mut g = gw();
        let outs = feed(&mut g, 1, 16 * 60, co2(15_000));
        let s = first_raised(&outs, Rule::Co2Ndsch).expect("NDSCh alarm");
        assert!((14 * 60..=15 * 60).contains(&s), "raised at second {s}");
    }
}

mod wm_alm_09 {
    use super::{Rule, feed, first_raised, gw, quiet};

    #[test]
    fn advisory_below_the_configured_illuminance() {
        let mut g = gw();
        let outs = feed(&mut g, 3, 10, |at| {
            let mut r = quiet(at);
            r.illuminance_lux = 300;
            r
        });
        assert_eq!(
            first_raised(&outs, Rule::LowIlluminance),
            Some(0),
            "office set to 500 lx"
        );
    }
}

mod wm_alm_10 {
    use super::{Rule, State, T0, alerts, frame, gw, quiet};

    #[test]
    fn advisory_when_adjacent_rooms_differ_more_than_5_to_1() {
        let mut g = gw();
        let mut office = quiet(T0);
        office.illuminance_lux = 500;
        g.ingest(&frame(3, 1, office), T0);
        let mut hall = quiet(T0);
        hall.illuminance_lux = 2_400;
        assert!(alerts(&g.ingest(&frame(1, 1, hall), T0)).is_empty(), "4.8:1 is fine");
        let mut g = gw();
        g.ingest(&frame(3, 1, office), T0);
        hall.illuminance_lux = 3_000;
        assert_eq!(
            alerts(&g.ingest(&frame(1, 1, hall), T0)),
            vec![(Rule::IlluminanceRatio, State::Raised)]
        );
    }
}

fn temp(centi_c: i16) -> impl Fn(u64) -> Reading {
    move |at| {
        let mut r = quiet(at);
        r.temperature_centi_c = centi_c;
        r
    }
}

/// Site where the hall is set to heavy physical work, or exempt from the 35 °C cap, by `line`.
fn hall_with(line: &str) -> Gateway {
    let text = site("").replace("work_type = \"other\"\n", &format!("work_type = \"other\"\n{line}\n"));
    Gateway::new(&SiteConfig::parse(&text).unwrap(), T0)
}

mod wm_alm_12 {
    use super::{Kind, Output, Rule, State, feed, first_raised, gw, hall_with, temp};

    #[test]
    fn heat_warning_when_a_work_room_exceeds_28() {
        let mut g = gw();
        let outs = feed(&mut g, 1, 30, temp(2_800));
        assert!(
            first_raised(&outs, Rule::HighTemperature).is_none(),
            "28.0 °C does not exceed 28 °C"
        );
        let mut g = gw();
        let outs = feed(&mut g, 1, 30, temp(2_850));
        assert!(first_raised(&outs, Rule::HighTemperature).is_some(), "28.5 °C");
        assert_eq!(
            Rule::HighTemperature.kind(),
            Kind::Warning,
            "a duty threshold, not the cap"
        );
    }

    #[test]
    fn heavy_physical_work_room_threshold_is_25() {
        let mut g = hall_with("heavy_physical_work = true");
        let outs = feed(&mut g, 1, 30, temp(2_550));
        assert!(
            first_raised(&outs, Rule::HighTemperature).is_some(),
            "25.5 °C, heavy work"
        );
        let mut g = gw();
        let outs = feed(&mut g, 1, 30, temp(2_550));
        assert!(
            first_raised(&outs, Rule::HighTemperature).is_none(),
            "25.5 °C, other work"
        );
    }

    #[test]
    fn clears_only_half_a_degree_below_the_threshold() {
        let mut g = gw();
        assert!(first_raised(&feed(&mut g, 1, 60, temp(2_900)), Rule::HighTemperature).is_some());
        let mut cleared_at = None;
        for s in 60..400 {
            let at = super::T0 + s * 1000;
            for o in g.ingest(&super::frame(1, s + 1, temp(2_600)(at)), at) {
                if let Output::Alert(a) = o
                    && a.rule == Rule::HighTemperature
                    && a.state == State::Cleared
                {
                    cleared_at = Some(a.value);
                }
            }
        }
        let mean = cleared_at.expect("cleared");
        assert!(mean <= 27.5, "cleared at a mean of {mean}");
    }
}

mod wm_alm_13 {
    use super::{Kind, Rule, feed, first_raised, gw, hall_with, temp};

    #[test]
    fn alarm_when_a_work_room_exceeds_35() {
        let mut g = gw();
        let outs = feed(&mut g, 1, 30, temp(3_500));
        assert!(
            first_raised(&outs, Rule::MaxTemperature).is_none(),
            "35.0 °C is not above 35 °C"
        );
        let mut g = gw();
        let outs = feed(&mut g, 1, 30, temp(3_550));
        assert!(first_raised(&outs, Rule::MaxTemperature).is_some(), "35.5 °C");
        assert_eq!(Rule::MaxTemperature.kind(), Kind::Alarm);
    }

    #[test]
    fn exempt_room_keeps_the_heat_warning_but_not_the_alarm() {
        let mut g = hall_with("max_temperature_exempt = \"forge line, technology keeps it hot\"");
        let outs = feed(&mut g, 1, 30, temp(3_600));
        assert!(
            first_raised(&outs, Rule::MaxTemperature).is_none(),
            "exempt from the cap"
        );
        assert!(
            first_raised(&outs, Rule::HighTemperature).is_some(),
            "duties above 28 °C still apply"
        );
    }
}

#[test]
fn rate_limit_constant_is_ten_times_the_frame_rate() {
    assert_eq!(RATE_LIMIT_PER_S, 10);
}
