//! Spring motion. "Spatial" springs overshoot a little and move things;
//! "effects" springs never overshoot and drive colour and opacity.

use eframe::egui::{Context, Id};

#[derive(Clone, Copy)]
pub struct Spring {
    pub damping: f32,
    pub stiffness: f32,
}

pub const FAST: Spring = Spring { damping: 0.6, stiffness: 800.0 };
pub const SPATIAL: Spring = Spring { damping: 0.78, stiffness: 380.0 };
pub const EFFECTS: Spring = Spring { damping: 1.0, stiffness: 1600.0 };

#[derive(Clone, Copy)]
struct State {
    pos: f32,
    vel: f32,
    frame: u64,
}

/// Moves towards `target` and returns where it is now. The first call starts at `from`.
pub fn spring_from(ctx: &Context, id: Id, from: f32, target: f32, s: Spring) -> f32 {
    let frame = ctx.cumulative_frame_nr();
    let mut st: State = ctx.data(|d| d.get_temp(id)).unwrap_or(State { pos: from, vel: 0.0, frame });
    // Asked for twice in one frame, or not drawn for a while.
    if st.frame != frame {
        let mut dt = ctx.input(|i| i.stable_dt).min(1.0 / 20.0);
        while dt > 0.0 {
            let h = dt.min(1.0 / 240.0);
            let force = s.stiffness * (target - st.pos) - 2.0 * s.damping * s.stiffness.sqrt() * st.vel;
            st.vel += force * h;
            st.pos += st.vel * h;
            dt -= h;
        }
        st.frame = frame;
    }
    if (st.pos - target).abs() < 0.0015 && st.vel.abs() < 0.02 {
        st.pos = target;
        st.vel = 0.0;
    } else {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(id, st));
    st.pos
}

pub fn spring(ctx: &Context, id: Id, target: f32, s: Spring) -> f32 {
    spring_from(ctx, id, target, target, s)
}

pub fn spring_bool(ctx: &Context, id: Id, on: bool, s: Spring) -> f32 {
    spring(ctx, id, if on { 1.0 } else { 0.0 }, s)
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
