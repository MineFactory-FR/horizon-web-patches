//! Smooth camera zoom (`key.baf2_ui.zoom`, default `X`), configured directly inside
//! Horizon's official `Options -> Controls -> Minefactory — Camera Zoom` section.
//!
//! - Supports **Hold** (default) or **Toggle** mode (`mfZoomToggle`).
//! - Configurable default magnification (`mfZoomDefaultTenths`: `2.0x`, `3.2x`, `4.5x`, `6.0x`).
//! - Optional scroll-wheel magnification tuning (`mfZoomScroll`, `1.8x..=8.0x`) without cycling hotbar.
//! - Optional smooth FOV easing (`mfZoomSmooth`).
//! - Mouse turning speed scales inversely with magnification (`(1 / factor).clamp(0.18, 0.55)`).
//! - Automatically yields to the vanilla Spyglass (enforced by Horizon) and releases whenever a
//!   screen/menu opens or the session disconnects.

pub const ZOOM_KEY_ID: &str = "zoom";
pub const ZOOM_DEFAULT_FACTOR: f32 = 3.2;
pub const ZOOM_MIN_FACTOR: f32 = 1.8;
pub const ZOOM_MAX_FACTOR: f32 = 8.0;
const ZOOM_SCROLL_STEP_RATIO: f32 = 1.18;

#[derive(Clone, Copy, Debug)]
pub struct ZoomPrefs {
    pub toggle_mode: bool,
    pub default_factor: f32,
    pub scroll_enabled: bool,
    pub smooth: bool,
}

impl Default for ZoomPrefs {
    fn default() -> Self {
        Self {
            toggle_mode: false,
            default_factor: ZOOM_DEFAULT_FACTOR,
            scroll_enabled: true,
            smooth: true,
        }
    }
}

impl ZoomPrefs {
    pub fn from_live_options() -> Self {
        let o = horizon_os::minefactory_options();
        Self {
            toggle_mode: o.zoom_toggle,
            default_factor: (f32::from(o.zoom_default_tenths) / 10.0)
                .clamp(ZOOM_MIN_FACTOR, ZOOM_MAX_FACTOR),
            scroll_enabled: o.zoom_scroll,
            smooth: o.zoom_smooth,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ZoomState {
    pub factor: f32,
    pub active: bool,
    pub adjusted_by_scroll: bool,
    pub toggled_on: bool,
    pub prev_key_down: bool,
}

impl Default for ZoomState {
    fn default() -> Self {
        Self {
            factor: ZOOM_DEFAULT_FACTOR,
            active: false,
            adjusted_by_scroll: false,
            toggled_on: false,
            prev_key_down: false,
        }
    }
}

impl ZoomState {
    /// Evaluates active zoom state using live `horizon_os::minefactory_options()`.
    pub fn evaluate(&mut self, playing: bool, key_down: bool) -> Option<mod_api::Zoom> {
        self.evaluate_with_prefs(playing, key_down, ZoomPrefs::from_live_options())
    }

    pub fn evaluate_with_prefs(
        &mut self,
        playing: bool,
        key_down: bool,
        prefs: ZoomPrefs,
    ) -> Option<mod_api::Zoom> {
        if !playing {
            self.reset_with_default(prefs.default_factor);
            self.toggled_on = false;
            self.prev_key_down = false;
            return None;
        }
        let rising = key_down && !self.prev_key_down;
        self.prev_key_down = key_down;

        let engaged = if prefs.toggle_mode {
            if rising {
                self.toggled_on = !self.toggled_on;
            }
            self.toggled_on
        } else {
            self.toggled_on = false;
            key_down
        };

        if !engaged {
            if self.active || !self.adjusted_by_scroll {
                self.reset_with_default(prefs.default_factor);
            }
            return None;
        }
        if !self.active && !self.adjusted_by_scroll {
            self.factor = prefs.default_factor.clamp(ZOOM_MIN_FACTOR, ZOOM_MAX_FACTOR);
        }
        self.active = true;
        let factor = self.factor.clamp(ZOOM_MIN_FACTOR, ZOOM_MAX_FACTOR);
        Some(mod_api::Zoom {
            factor,
            smooth: prefs.smooth,
            turn: turn_scale_for_factor(factor),
        })
    }

    /// Consumes gameplay mouse scroll while zoomed to adjust magnification smoothly without
    /// scrolling the hotbar (respecting the `mfZoomScroll` option).
    pub fn handle_scroll(&mut self, playing: bool, key_down: bool, scroll_y: f64) -> bool {
        self.handle_scroll_with_prefs(playing, key_down, scroll_y, ZoomPrefs::from_live_options())
    }

    pub fn handle_scroll_with_prefs(
        &mut self,
        playing: bool,
        key_down: bool,
        scroll_y: f64,
        prefs: ZoomPrefs,
    ) -> bool {
        if !playing || !prefs.scroll_enabled {
            return false;
        }
        let zoomed = if prefs.toggle_mode {
            self.toggled_on || self.active
        } else {
            key_down
        };
        if !zoomed {
            return false;
        }
        if !self.active && !self.adjusted_by_scroll {
            self.factor = prefs.default_factor.clamp(ZOOM_MIN_FACTOR, ZOOM_MAX_FACTOR);
        }
        self.active = true;
        if scroll_y.is_finite() && scroll_y.abs() > 1e-4 {
            let steps = scroll_y.clamp(-4.0, 4.0) as f32;
            let next = (self.factor * ZOOM_SCROLL_STEP_RATIO.powf(steps))
                .clamp(ZOOM_MIN_FACTOR, ZOOM_MAX_FACTOR);
            if (next - self.factor).abs() > 0.01 {
                self.factor = next;
                self.adjusted_by_scroll = true;
            }
        }
        true
    }

    pub fn reset(&mut self) {
        self.reset_with_default(ZoomPrefs::from_live_options().default_factor);
        self.toggled_on = false;
        self.prev_key_down = false;
    }

    fn reset_with_default(&mut self, default_factor: f32) {
        self.factor = default_factor.clamp(ZOOM_MIN_FACTOR, ZOOM_MAX_FACTOR);
        self.active = false;
        self.adjusted_by_scroll = false;
    }

    /// Returns a subtle badge string only while zoomed after scroll-wheel magnification tuning.
    pub fn hud_badge(&self) -> Option<String> {
        (self.active && self.adjusted_by_scroll).then(|| format!("Zoom {:.1}x", self.factor))
    }
}

/// Scales mouse turning sensitivity inversely with zoom magnification so aiming feels crisp
/// and controlled without feeling sluggish.
pub fn turn_scale_for_factor(factor: f32) -> f32 {
    if !factor.is_finite() || factor <= 1.0 {
        return 1.0;
    }
    (1.0 / factor).clamp(0.18, 0.55)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hold_scroll_and_release_follow_smooth_zoom_contract() {
        let prefs = ZoomPrefs::default();
        let mut z = ZoomState::default();
        assert!(z.evaluate_with_prefs(true, false, prefs).is_none());
        assert!(z.hud_badge().is_none());

        // Holding zoom key activates smooth 3.2x zoom with proportional turn damping
        let first = z
            .evaluate_with_prefs(true, true, prefs)
            .expect("zoom active while held");
        assert!(first.smooth);
        assert!((first.factor - ZOOM_DEFAULT_FACTOR).abs() < 1e-4);
        assert!((first.turn - (1.0 / ZOOM_DEFAULT_FACTOR)).abs() < 1e-4);
        assert!(z.hud_badge().is_none(), "clean view at default magnification");

        // Scrolling while held tunes magnification and consumes the scroll (no hotbar swap)
        assert!(z.handle_scroll_with_prefs(true, true, 2.0, prefs));
        assert!(z.factor > ZOOM_DEFAULT_FACTOR);
        assert!(z.hud_badge().is_some());

        // Scrolling far clamps cleanly within [ZOOM_MIN_FACTOR, ZOOM_MAX_FACTOR]
        for _ in 0..20 {
            assert!(z.handle_scroll_with_prefs(true, true, 4.0, prefs));
        }
        assert!((z.factor - ZOOM_MAX_FACTOR).abs() < 1e-4);
        assert!((turn_scale_for_factor(z.factor) - 0.18).abs() < 1e-4);

        for _ in 0..20 {
            assert!(z.handle_scroll_with_prefs(true, true, -4.0, prefs));
        }
        assert!((z.factor - ZOOM_MIN_FACTOR).abs() < 1e-4);

        // Releasing resets cleanly back to default 3.2x for next press
        assert!(z.evaluate_with_prefs(true, false, prefs).is_none());
        assert!((z.factor - ZOOM_DEFAULT_FACTOR).abs() < 1e-4);
        assert!(!z.active);
        assert!(z.hud_badge().is_none());

        // Opening a screen (`playing == false`) releases zoom immediately
        assert!(z.evaluate_with_prefs(true, true, prefs).is_some());
        assert!(z.evaluate_with_prefs(false, true, prefs).is_none());
        assert!(!z.active);
        assert!(!z.handle_scroll_with_prefs(false, true, 1.0, prefs));
    }

    #[test]
    fn toggle_mode_custom_default_and_scroll_off_work_cleanly() {
        let prefs = ZoomPrefs {
            toggle_mode: true,
            default_factor: 4.5,
            scroll_enabled: false,
            smooth: false,
        };
        let mut z = ZoomState::default();

        // Tap key once -> stays zoomed after release
        let on = z.evaluate_with_prefs(true, true, prefs).expect("toggle on");
        assert!(!on.smooth);
        assert!((on.factor - 4.5).abs() < 1e-4);
        assert!(z.evaluate_with_prefs(true, false, prefs).is_some());

        // Scroll disabled -> mouse wheel is NOT consumed
        assert!(!z.handle_scroll_with_prefs(true, false, 2.0, prefs));

        // Second tap toggles off cleanly
        assert!(z.evaluate_with_prefs(true, true, prefs).is_none());
        assert!(z.evaluate_with_prefs(true, false, prefs).is_none());

        // Opening a screen cancels an active toggle immediately
        assert!(z.evaluate_with_prefs(true, true, prefs).is_some());
        assert!(z.evaluate_with_prefs(false, false, prefs).is_none());
        assert!(z.evaluate_with_prefs(true, false, prefs).is_none());
    }
}
