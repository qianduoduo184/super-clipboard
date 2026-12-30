use std::collections::HashMap;

pub(super) const CTRL_LEFT: u16 = 0xa2;
pub(super) const CTRL_RIGHT: u16 = 0xa3;
const TAP_LIMIT_MS: u64 = 250;
const DOUBLE_TAP_MS: u64 = 400;

/// Only two complete, short, unaccompanied Ctrl presses count as a gesture.
#[derive(Default)]
pub(super) struct CtrlDoubleTap {
    pressed: HashMap<u16, u64>,
    down: Option<(u16, u64)>,
    previous_up: Option<u64>,
}

impl CtrlDoubleTap {
    pub fn seed_pressed(&mut self, key: u16) {
        self.pressed.insert(key, 0);
    }

    pub fn is_pressed(&self, key: u16) -> bool {
        self.pressed.contains_key(&key)
    }

    pub fn reset_taps(&mut self) {
        self.down = None;
        self.previous_up = None;
    }

    pub fn reconcile_pressed(&mut self, time_ms: u64, mut is_down: impl FnMut(u16) -> bool) {
        let before = self.pressed.len();
        self.pressed.retain(|&key, last| elapsed(time_ms, *last) <= DOUBLE_TAP_MS || (is_modifier(key) && is_down(key)));
        if self.pressed.len() != before {
            // A missed release cancels the old gesture, but must not block new ones.
            self.reset_taps();
        }
    }

    pub fn update(&mut self, key: u16, down: bool, time_ms: u64) -> bool {
        if down {
            if matches!(key, CTRL_LEFT | CTRL_RIGHT) {
                // A logical ordinary key may never produce a matching keyup.
                // Held typing keys refresh their timestamp through auto-repeat.
                let before = self.pressed.len();
                self.pressed.retain(|&key, last| is_modifier(key) || elapsed(time_ms, *last) <= DOUBLE_TAP_MS);
                if self.pressed.len() != before {self.reset_taps();}
            }
            if self.pressed.insert(key, time_ms).is_some() { return false; } // Auto-repeat.
            if matches!(key, CTRL_LEFT | CTRL_RIGHT) && self.pressed.len() == 1 {
                self.down = Some((key, time_ms));
            } else {
                self.reset_taps();
            }
            return false;
        }
        if self.pressed.remove(&key).is_none() {return false;} // Duplicate/orphan release.
        if !matches!(key, CTRL_LEFT | CTRL_RIGHT) { return false; }
        let tap = self.down.take().filter(|(pressed, start)| {
            *pressed == key && self.pressed.is_empty()
                && elapsed(time_ms, *start) <= TAP_LIMIT_MS
        });
        if tap.is_none() {
            self.previous_up = None;
            return false;
        }
        if self.previous_up.take().is_some_and(|up| elapsed(time_ms, up) <= DOUBLE_TAP_MS) {
            true
        } else {
            self.previous_up = Some(time_ms);
            false
        }
    }
}

pub(super) fn is_modifier(key: u16) -> bool {
    matches!(key, 0x10..=0x12 | 0x5b | 0x5c | 0xa0..=0xa5)
}

fn elapsed(now: u64, before: u64) -> u64 {
    // Windows keyboard event timestamps wrap after about 49 days.
    (now as u32).wrapping_sub(before as u32) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tap(tracker: &mut CtrlDoubleTap, key: u16, start: u64) -> bool {
        assert!(!tracker.update(key, true, start));
        tracker.update(key, false, start + 50)
    }

    #[test]
    fn left_and_right_ctrl_double_taps_fire_once_after_release() {
        for key in [CTRL_LEFT, CTRL_RIGHT] {
            let mut tracker = CtrlDoubleTap::default();
            assert!(!tap(&mut tracker, key, 0));
            assert!(tap(&mut tracker, key, 200));
            assert!(!tap(&mut tracker, key, 300));
        }
    }

    #[test]
    fn held_repeated_slow_and_combined_ctrl_do_not_trigger() {
        let mut tracker = CtrlDoubleTap::default();
        assert!(!tap(&mut tracker, CTRL_LEFT, 0));
        assert!(!tap(&mut tracker, CTRL_LEFT, 600));
        tracker.update(CTRL_LEFT, true, 700);
        tracker.update(CTRL_LEFT, true, 750);
        assert!(!tracker.update(CTRL_LEFT, false, 1100));
        assert!(!tap(&mut tracker, CTRL_LEFT, 1200));
        tracker.update(CTRL_LEFT, true, 1300);
        tracker.update(0x43, true, 1310); // Ctrl+C interrupts the sequence.
        tracker.update(0x43, false, 1320);
        assert!(!tracker.update(CTRL_LEFT, false, 1330));
        assert!(!tap(&mut tracker, CTRL_LEFT, 1400));
    }

    #[test]
    fn other_held_keys_overlapping_ctrl_and_reset_cancel_pending_taps() {
        let mut tracker = CtrlDoubleTap::default();
        tracker.seed_pressed(0xa0); // Shift was held when the hook started.
        assert!(!tap(&mut tracker, CTRL_LEFT, 0));
        assert!(!tap(&mut tracker, CTRL_LEFT, 200));
        tracker.update(0xa0, false, 250);
        tracker.update(CTRL_LEFT, true, 300);
        tracker.update(CTRL_RIGHT, true, 310);
        assert!(!tracker.update(CTRL_LEFT, false, 320));
        assert!(!tracker.update(CTRL_RIGHT, false, 330));
        assert!(!tap(&mut tracker, CTRL_LEFT, 400));
        tracker.reset_taps();
        assert!(!tap(&mut tracker, CTRL_LEFT, 500));
    }

    #[test]
    fn repeat_during_a_short_tap_does_not_create_extra_presses() {
        let mut tracker = CtrlDoubleTap::default();
        tracker.update(CTRL_LEFT, true, 0);
        assert!(!tracker.update(CTRL_LEFT, true, 10));
        assert!(!tracker.update(CTRL_LEFT, false, 50));
        assert!(tap(&mut tracker, CTRL_RIGHT, 200));
    }

    #[test]
    fn timestamp_wrap_and_duplicate_keyup_keep_complete_taps() {
        let mut tracker = CtrlDoubleTap::default();
        let first = u32::MAX as u64 - 100;
        assert!(!tap(&mut tracker, CTRL_LEFT, first));
        assert!(!tracker.update(CTRL_LEFT, false, first + 60));
        assert!(tap(&mut tracker, CTRL_RIGHT, 20));
    }

    #[test]
    fn maintenance_preserves_held_modifiers_and_recent_typing_repeats() {
        let mut tracker = CtrlDoubleTap::default();
        tracker.seed_pressed(0xa0);
        tracker.reconcile_pressed(1000, |_| true);
        assert!(!tap(&mut tracker, CTRL_LEFT, 1000));
        assert!(!tap(&mut tracker, CTRL_LEFT, 1200));
        tracker.reconcile_pressed(1500, |_| false);
        assert!(!tap(&mut tracker, CTRL_LEFT, 1600));
        assert!(tap(&mut tracker, CTRL_LEFT, 1800));
        tracker.update(0x56, true, 2000);
        tracker.update(0x56, true, 2300);
        tracker.update(0x56, true, 2500);
        assert!(!tap(&mut tracker, CTRL_LEFT, 2600));
        tracker.update(0x56, false, 2700);
        assert!(!tap(&mut tracker, CTRL_LEFT, 2800));
        assert!(tap(&mut tracker, CTRL_LEFT, 3000));
    }
}
