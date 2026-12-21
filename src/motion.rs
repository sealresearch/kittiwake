//! Motion for the tab. Everything that changes shape rides on a spring, so a
//! change of mind halfway through (collapse, then open again) carries on from
//! where it is and at the speed it's going, instead of restarting.

/// `(response, damping)`: seconds to get there, and how little it bounces
/// (1 = not at all).
pub type Feel = (f32, f32);

/// Opening up: quick, with a hint of overshoot.
pub const OPEN: Feel = (0.40, 0.80);
/// Folding away: quicker, and it just lands.
pub const CLOSE: Feel = (0.32, 0.96);
/// Small things: hover, the stop button, panels under the tab.
pub const SMALL: Feel = (0.24, 0.90);
/// Leaving: out of the way fast.
pub const LEAVE: Feel = (0.16, 1.0);

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub x: f32,
    pub v: f32,
    to: f32,
    feel: Feel,
    /// Close enough to the target to stop.
    eps: f32,
}

impl Spring {
    pub fn new(x: f32, eps: f32) -> Self {
        Self { x, v: 0., to: x, feel: SMALL, eps }
    }

    /// Head for `to`, using `up` when it's above the current target and
    /// `down` when it's below.
    pub fn aim(&mut self, to: f32, up: Feel, down: Feel) {
        if to != self.to {
            self.feel = if to > self.to { up } else { down };
            self.to = to;
        }
    }

    /// Jump to `x` and stay there.
    pub fn set(&mut self, x: f32) {
        self.x = x;
        self.to = x;
        self.v = 0.;
    }

    /// Let go at `x`, moving at `v`, and spring back to `to`.
    pub fn release(&mut self, x: f32, v: f32, to: f32, feel: Feel) {
        *self = Self { x, v, to, feel, eps: self.eps };
    }

    pub fn step(&mut self, dt: f32) {
        let omega = std::f32::consts::TAU / self.feel.0;
        let n = (dt * 480.).ceil().max(1.);
        let h = dt / n;
        for _ in 0..n as usize {
            let a = -omega * omega * (self.x - self.to) - 2. * self.feel.1 * omega * self.v;
            self.v += a * h;
            self.x += self.v * h;
        }
        if (self.x - self.to).abs() < self.eps && self.v.abs() < self.eps * 20. {
            self.x = self.to;
            self.v = 0.;
        }
    }

    pub fn settled(&self) -> bool {
        self.x == self.to && self.v == 0.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(s: &mut Spring, secs: f32, fps: f32) -> f32 {
        let mut peak = s.x;
        for _ in 0..(secs * fps) as usize {
            s.step(1. / fps);
            peak = peak.max(s.x);
        }
        peak
    }

    #[test]
    fn opens_with_a_small_overshoot_and_settles() {
        let mut s = Spring::new(60., 0.1);
        s.aim(400., OPEN, CLOSE);
        let peak = run(&mut s, 1., 60.);
        assert!(s.settled(), "{s:?}");
        assert!(peak > 401. && peak < 412., "peak {peak}");
    }

    #[test]
    fn closes_without_visibly_undershooting() {
        let mut s = Spring::new(400., 0.1);
        s.aim(60., OPEN, CLOSE);
        let mut low = s.x;
        for _ in 0..60 {
            s.step(1. / 60.);
            low = low.min(s.x);
        }
        assert!(s.settled(), "{s:?}");
        assert!(low > 59., "low {low}");
    }

    #[test]
    fn changing_direction_keeps_the_speed() {
        let mut s = Spring::new(400., 0.1);
        s.aim(60., OPEN, CLOSE);
        run(&mut s, 0.1, 60.);
        let (x, v) = (s.x, s.v);
        s.aim(400., OPEN, CLOSE);
        assert_eq!((s.x, s.v), (x, v));
        assert!(v < 0.);
    }

    #[test]
    fn survives_a_slow_frame() {
        let mut s = Spring::new(0., 0.002);
        s.aim(1., LEAVE, LEAVE);
        for _ in 0..20 {
            s.step(0.05);
            assert!(s.x.is_finite() && s.x < 1.2, "{s:?}");
        }
        assert!(s.settled());
    }
}
