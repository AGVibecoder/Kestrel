//! Only sampled from the opt-in diagnostic row, after the disabled fast path.
use crate::hostmem::Pool;

#[derive(Default)]
pub(super) struct Monitor {
    previous: Option<u64>,
    consecutive: u8,
    warned: bool,
}

impl Monitor {
    pub(super) fn row(&mut self, fps: f64, card: &[(Pool, u64)]) -> String {
        let streamed = card
            .iter()
            .find(|(pool, _)| matches!(pool, Pool::Streamed))
            .map_or(0, |x| x.1);
        #[cfg(feature = "diagnostics")]
        let mip = crate::texevents::mips::pressure_now();
        #[cfg(not(feature = "diagnostics"))]
        let mip = None;
        self.format(fps, streamed, crate::pager::pressure_snapshot(), mip)
    }

    fn format(
        &mut self,
        fps: f64,
        streamed: u64,
        pager: Option<[u64; 4]>,
        mip: Option<[u64; 2]>,
    ) -> String {
        let mib = |x: u64| x as f64 / 1048576.;
        let delta = self.previous.replace(streamed).map_or_else(
            || "n/a".to_string(),
            |b| format!("{:+.1}", mib(streamed) - mib(b)),
        );
        let pool = pager.map_or_else(
            || "unavailable".to_string(),
            |[used, budget, refused, room]| {
                format!(
                    "{:.1}/{:.1}MiB refused-budget={refused} refused-room={room}",
                    mib(used),
                    mib(budget)
                )
            },
        );
        let flags = mip.map_or_else(
            || "unavailable".to_string(),
            |[starved, pressure]| format!("starved-now={starved} pressure-now={pressure}"),
        );
        let starved =
            pager.is_some_and(|[_, _, b, r]| b > 0 || r > 0) || mip.is_some_and(|[s, _]| s > 0);
        self.consecutive = if starved {
            self.consecutive.saturating_add(1)
        } else {
            0
        };
        let warning = if self.consecutive >= 3 && !self.warned {
            self.warned = true;
            format!(
                " | WARNING stream starvation for 3 consecutive samples at {fps:.1} FPS. Compare pool refusals, VRAM and system commit with GPU wait and copies. Try lower texture detail if pressure persists."
            )
        } else {
            String::new()
        };
        format!(
            "stream pool={pool} streamed={:.1}MiB delta={delta} mip={flags}{warning}",
            mib(streamed)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transient_or_missing_samples_reset_and_only_one_warning_fires() {
        let mut m = Monitor::default();
        for n in [1, 1, 0, 1, 1] {
            assert!(
                !m.format(29., 0, Some([10, 12, n, 0]), None)
                    .contains("WARNING")
            );
        }
        let missing = m.format(27., 0, None, None);
        assert!(missing.contains("pool=unavailable"));
        for i in 0..300 {
            let line = m.format(26., 0, None, Some([1, 1]));
            assert_eq!(line.contains("WARNING"), i == 2);
        }
        for r in [0, 1, 1, 1] {
            assert!(
                !m.format(32., 0, Some([8, 10, 0, r]), None)
                    .contains("WARNING")
            );
        }
    }

    #[test]
    fn distinguishes_pool_budget_from_streamed_changes_and_pressure() {
        let mut m = Monitor::default();
        for _ in 0..4 {
            let line = m.format(42., 3 << 20, Some([8 << 20, 10 << 20, 0, 0]), Some([0, 5]));
            assert!(line.contains("8.0/10.0MiB") && !line.contains("WARNING"));
        }
        assert!(m.format(35., 1 << 20, None, None).contains("delta=-2.0"));
    }
}
