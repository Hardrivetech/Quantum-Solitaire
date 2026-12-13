//! Pure 2D rigid-body helpers for the card table.
//!
//! Nothing in here touches the window or global state, so everything can be
//! unit-tested. Cards are oriented rectangles (OBBs) with mass, rotational
//! inertia and friction; collisions are found with the separating-axis test and
//! resolved with sequential impulses at a real contact point, so a card hit
//! off-centre spins the way you'd expect.

use macroquad::prelude::*;
use std::f32::consts::PI;

/// Impacts slower than this (px/s along the normal) don't bounce at all, which
/// kills the endless micro-bouncing of resting cards.
const REST_SPEED: f32 = 70.0;
/// Largest single positional correction per contact, so deep overlaps (e.g. a
/// stacked pile suddenly released) spread out instead of teleporting.
const MAX_CORRECTION: f32 = 14.0;
/// Penetration tolerated before positional correction starts.
const SLOP: f32 = 0.4;

// ---------------------------------------------------------------------------
// Gravity
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GravityMode {
    Earth,
    Moon,
    ZeroG,
    Reverse,
}

impl GravityMode {
    pub fn next(self) -> Self {
        match self {
            GravityMode::Earth => GravityMode::Moon,
            GravityMode::Moon => GravityMode::ZeroG,
            GravityMode::ZeroG => GravityMode::Reverse,
            GravityMode::Reverse => GravityMode::Earth,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            GravityMode::Earth => "EARTH",
            GravityMode::Moon => "MOON",
            GravityMode::ZeroG => "ZERO-G",
            GravityMode::Reverse => "REVERSE",
        }
    }

    /// Acceleration in px/s^2 (screen y points down).
    pub fn accel(self) -> Vec2 {
        match self {
            GravityMode::Earth => vec2(0.0, 980.0),
            GravityMode::Moon => vec2(0.0, 240.0),
            GravityMode::ZeroG => Vec2::ZERO,
            GravityMode::Reverse => vec2(0.0, -640.0),
        }
    }

    /// Linear air drag per second.
    pub fn linear_drag(self) -> f32 {
        match self {
            GravityMode::Earth | GravityMode::Reverse => 0.32,
            GravityMode::Moon => 0.18,
            GravityMode::ZeroG => 0.55,
        }
    }
}

// ---------------------------------------------------------------------------
// Shapes
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct Obb {
    pub center: Vec2,
    pub half: Vec2,
    pub angle: f32,
}

impl Obb {
    pub fn new(center: Vec2, half: Vec2, angle: f32) -> Self {
        Self {
            center,
            half,
            angle,
        }
    }

    pub fn axes(&self) -> [Vec2; 2] {
        let (s, c) = self.angle.sin_cos();
        [vec2(c, s), vec2(-s, c)]
    }

    pub fn corners(&self) -> [Vec2; 4] {
        let [ax, ay] = self.axes();
        let hx = ax * self.half.x;
        let hy = ay * self.half.y;
        [
            self.center - hx - hy,
            self.center + hx - hy,
            self.center + hx + hy,
            self.center - hx + hy,
        ]
    }

    pub fn radius(&self) -> f32 {
        self.half.length()
    }

    /// Closest point on (or in) the box to `p`.
    pub fn closest_point(&self, p: Vec2) -> Vec2 {
        let [ax, ay] = self.axes();
        let d = p - self.center;
        let x = d.dot(ax).clamp(-self.half.x, self.half.x);
        let y = d.dot(ay).clamp(-self.half.y, self.half.y);
        self.center + ax * x + ay * y
    }
}

/// Contact between two bodies. `normal` points from the first body to the
/// second; `depth` is the penetration; `point` is in world space.
#[derive(Clone, Copy, Debug)]
pub struct Contact {
    pub normal: Vec2,
    pub depth: f32,
    pub point: Vec2,
}

/// Average of the box corners that lie deepest along `n` (one corner for a
/// corner hit, two for a face-on-face contact, which keeps flat stacking calm).
fn deepest_point(corners: [Vec2; 4], n: Vec2, deepest_is_min: bool) -> Vec2 {
    let proj = |c: Vec2| c.dot(n);
    let extreme = if deepest_is_min {
        corners.iter().map(|&c| proj(c)).fold(f32::MAX, f32::min)
    } else {
        corners.iter().map(|&c| proj(c)).fold(f32::MIN, f32::max)
    };
    let mut sum = Vec2::ZERO;
    let mut count = 0.0;
    for c in corners {
        if (proj(c) - extreme).abs() <= 2.0 {
            sum += c;
            count += 1.0;
        }
    }
    sum / count
}

/// Separating-axis test between two oriented boxes.
pub fn obb_contact(a: &Obb, b: &Obb) -> Option<Contact> {
    let d = b.center - a.center;
    let reach = a.radius() + b.radius();
    if d.length_squared() > reach * reach {
        return None;
    }

    let ca = a.axes();
    let cb = b.axes();
    let mut best_overlap = f32::MAX;
    let mut best_axis = Vec2::X;
    let mut from_a = true;

    for (k, &axis) in ca.iter().chain(cb.iter()).enumerate() {
        let ra = a.half.x * axis.dot(ca[0]).abs() + a.half.y * axis.dot(ca[1]).abs();
        let rb = b.half.x * axis.dot(cb[0]).abs() + b.half.y * axis.dot(cb[1]).abs();
        let dist = d.dot(axis);
        let overlap = ra + rb - dist.abs();
        if overlap <= 0.0 {
            return None;
        }
        if overlap < best_overlap {
            best_overlap = overlap;
            best_axis = if dist < 0.0 { -axis } else { axis };
            from_a = k < 2;
        }
    }

    let n = best_axis;
    let point = if from_a {
        deepest_point(b.corners(), n, true) + n * (best_overlap * 0.5)
    } else {
        deepest_point(a.corners(), n, false) - n * (best_overlap * 0.5)
    };
    Some(Contact {
        normal: n,
        depth: best_overlap,
        point,
    })
}

/// Circle (e.g. a bumper) against a box. Normal points from the box to the circle.
pub fn circle_contact(center: Vec2, radius: f32, obb: &Obb) -> Option<Contact> {
    let cp = obb.closest_point(center);
    let diff = center - cp;
    let dist = diff.length();
    if dist >= radius {
        return None;
    }
    let normal = if dist > 1e-4 {
        diff / dist
    } else {
        (center - obb.center).normalize_or(Vec2::Y)
    };
    Some(Contact {
        normal,
        depth: radius - dist,
        point: cp,
    })
}

/// Contacts between a box and the screen edges. Normals point from the box
/// towards the wall (so "floor" has normal `(0, 1)`).
pub fn wall_contacts(obb: &Obb, min: Vec2, max: Vec2) -> Vec<Contact> {
    let corners = obb.corners();
    let mut out = Vec::new();

    let lowest = corners
        .iter()
        .copied()
        .fold(corners[0], |a, c| if c.y > a.y { c } else { a });
    if lowest.y > max.y {
        out.push(Contact {
            normal: vec2(0.0, 1.0),
            depth: lowest.y - max.y,
            point: lowest,
        });
    }
    let highest = corners
        .iter()
        .copied()
        .fold(corners[0], |a, c| if c.y < a.y { c } else { a });
    if highest.y < min.y {
        out.push(Contact {
            normal: vec2(0.0, -1.0),
            depth: min.y - highest.y,
            point: highest,
        });
    }
    let rightmost = corners
        .iter()
        .copied()
        .fold(corners[0], |a, c| if c.x > a.x { c } else { a });
    if rightmost.x > max.x {
        out.push(Contact {
            normal: vec2(1.0, 0.0),
            depth: rightmost.x - max.x,
            point: rightmost,
        });
    }
    let leftmost = corners
        .iter()
        .copied()
        .fold(corners[0], |a, c| if c.x < a.x { c } else { a });
    if leftmost.x < min.x {
        out.push(Contact {
            normal: vec2(-1.0, 0.0),
            depth: min.x - leftmost.x,
            point: leftmost,
        });
    }
    out
}

// ---------------------------------------------------------------------------
// Rigid bodies and impulse resolution
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct Body {
    pub pos: Vec2,
    pub vel: Vec2,
    pub angle: f32,
    pub ang_vel: f32,
    pub inv_mass: f32,
    pub inv_inertia: f32,
}

impl Body {
    /// An immovable body that may still be moving (a flipper, a dragged card).
    pub fn kinematic(pos: Vec2, vel: Vec2, angle: f32, ang_vel: f32) -> Self {
        Self {
            pos,
            vel,
            angle,
            ang_vel,
            inv_mass: 0.0,
            inv_inertia: 0.0,
        }
    }

    /// Unit-mass rectangle of the given full size.
    pub fn dynamic_rect(pos: Vec2, vel: Vec2, angle: f32, ang_vel: f32, size: Vec2) -> Self {
        Self {
            pos,
            vel,
            angle,
            ang_vel,
            inv_mass: 1.0,
            inv_inertia: 12.0 / (size.x * size.x + size.y * size.y),
        }
    }

    pub fn point_vel(&self, p: Vec2) -> Vec2 {
        let r = p - self.pos;
        self.vel + vec2(-r.y, r.x) * self.ang_vel
    }
}

/// Resolves one contact between `a` and `b` (normal pointing a -> b) with
/// restitution and Coulomb friction. Returns the normal impulse magnitude,
/// which callers use to decide whether an impact was worth a sound or sparks.
pub fn resolve_contact(
    a: &mut Body,
    b: &mut Body,
    c: &Contact,
    restitution: f32,
    friction: f32,
) -> f32 {
    let inv_sum = a.inv_mass + b.inv_mass;
    if inv_sum <= 0.0 {
        return 0.0;
    }

    let ra = c.point - a.pos;
    let rb = c.point - b.pos;

    let correction = ((c.depth - SLOP).max(0.0) * 0.85).min(MAX_CORRECTION) / inv_sum;
    a.pos -= c.normal * correction * a.inv_mass;
    b.pos += c.normal * correction * b.inv_mass;

    let vrel = b.point_vel(c.point) - a.point_vel(c.point);
    let vn = vrel.dot(c.normal);
    if vn >= 0.0 {
        return 0.0;
    }

    let rn_a = ra.perp_dot(c.normal);
    let rn_b = rb.perp_dot(c.normal);
    let denom = inv_sum + rn_a * rn_a * a.inv_inertia + rn_b * rn_b * b.inv_inertia;
    let e = if -vn < REST_SPEED { 0.0 } else { restitution };
    let j = -(1.0 + e) * vn / denom;
    let impulse = c.normal * j;
    a.vel -= impulse * a.inv_mass;
    b.vel += impulse * b.inv_mass;
    a.ang_vel -= ra.perp_dot(impulse) * a.inv_inertia;
    b.ang_vel += rb.perp_dot(impulse) * b.inv_inertia;

    // Friction acts along the contact tangent, limited by the normal impulse.
    let vrel = b.point_vel(c.point) - a.point_vel(c.point);
    let tangent = vrel - c.normal * vrel.dot(c.normal);
    let tl = tangent.length();
    if tl > 1e-3 {
        let t = tangent / tl;
        let rt_a = ra.perp_dot(t);
        let rt_b = rb.perp_dot(t);
        let denom_t = inv_sum + rt_a * rt_a * a.inv_inertia + rt_b * rt_b * b.inv_inertia;
        let jt = (-(vrel.dot(t)) / denom_t).clamp(-friction * j, friction * j);
        let fi = t * jt;
        a.vel -= fi * a.inv_mass;
        b.vel += fi * b.inv_mass;
        a.ang_vel -= ra.perp_dot(fi) * a.inv_inertia;
        b.ang_vel += rb.perp_dot(fi) * b.inv_inertia;
    }

    j
}

// ---------------------------------------------------------------------------
// Flippers
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct Flipper {
    pub pivot: Vec2,
    pub length: f32,
    pub thickness: f32,
    pub angle: f32,
    pub ang_vel: f32,
}

impl Flipper {
    pub fn obb(&self) -> Obb {
        let dir = Vec2::from_angle(self.angle);
        Obb::new(
            self.pivot + dir * self.length * 0.5,
            vec2(self.length * 0.5, self.thickness * 0.5),
            self.angle,
        )
    }

    /// Kinematic body whose surface velocity matches a rotation about the pivot.
    pub fn body(&self) -> Body {
        let o = self.obb();
        let r = o.center - self.pivot;
        Body::kinematic(
            o.center,
            vec2(-r.y, r.x) * self.ang_vel,
            self.angle,
            self.ang_vel,
        )
    }
}

/// Left and right flippers for the given screen size. `swing` runs 0 (resting)
/// to 1 (fully raised); `swing_vel` is its rate of change per second.
pub fn flippers(screen: Vec2, swing: f32, swing_vel: f32) -> [Flipper; 2] {
    let rest = 0.42;
    let up = -0.55;
    let span = rest - up;
    let theta = rest - span * swing;
    let dtheta = -span * swing_vel;
    let y = screen.y * 0.86;
    let length = (screen.x * 0.13).clamp(90.0, 170.0);
    [
        Flipper {
            pivot: vec2(screen.x * 0.16, y),
            length,
            thickness: 14.0,
            angle: theta,
            ang_vel: dtheta,
        },
        Flipper {
            pivot: vec2(screen.x * 0.84, y),
            length,
            thickness: 14.0,
            angle: PI - theta,
            ang_vel: -dtheta,
        },
    ]
}

/// Nearest angle at which a card lies flat (a multiple of PI).
pub fn flat_angle(angle: f32) -> f32 {
    (angle / PI).round() * PI
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, angle: f32) -> Obb {
        Obb::new(vec2(x, y), vec2(40.0, 60.0), angle)
    }

    #[test]
    fn separated_boxes_do_not_collide() {
        assert!(obb_contact(&rect(0.0, 0.0, 0.0), &rect(200.0, 0.0, 0.0)).is_none());
        assert!(obb_contact(&rect(0.0, 0.0, 0.3), &rect(0.0, 300.0, 1.0)).is_none());
    }

    #[test]
    fn overlapping_boxes_report_axis_and_depth() {
        let c = obb_contact(&rect(0.0, 0.0, 0.0), &rect(70.0, 0.0, 0.0)).unwrap();
        assert!((c.normal - Vec2::X).length() < 1e-4);
        assert!((c.depth - 10.0).abs() < 1e-3);
    }

    #[test]
    fn contact_normal_points_from_first_to_second() {
        let c = obb_contact(&rect(0.0, 0.0, 0.0), &rect(0.0, -100.0, 0.0)).unwrap();
        assert!(c.normal.y < -0.99);
        let c = obb_contact(&rect(0.0, -100.0, 0.0), &rect(0.0, 0.0, 0.0)).unwrap();
        assert!(c.normal.y > 0.99);
    }

    #[test]
    fn thin_boxes_with_a_gap_do_not_collide() {
        // Circle approximations of these tall boxes would overlap; boxes don't.
        let a = Obb::new(vec2(0.0, 0.0), vec2(10.0, 60.0), 0.0);
        let b = Obb::new(vec2(75.0, 0.0), vec2(10.0, 60.0), 0.0);
        assert!(obb_contact(&a, &b).is_none());
    }

    #[test]
    fn head_on_impulse_conserves_momentum_and_stops_approach() {
        let size = vec2(80.0, 120.0);
        let mut a = Body::dynamic_rect(vec2(0.0, 0.0), vec2(300.0, 0.0), 0.0, 0.0, size);
        let mut b = Body::dynamic_rect(vec2(75.0, 0.0), vec2(-300.0, 0.0), 0.0, 0.0, size);
        let oa = Obb::new(a.pos, size * 0.5, 0.0);
        let ob = Obb::new(b.pos, size * 0.5, 0.0);
        let c = obb_contact(&oa, &ob).unwrap();
        let before = a.vel + b.vel;
        let j = resolve_contact(&mut a, &mut b, &c, 0.5, 0.4);
        assert!(j > 0.0);
        assert!(((a.vel + b.vel) - before).length() < 1.0);
        assert!(
            b.vel.x - a.vel.x >= -1e-3,
            "bodies must separate afterwards"
        );
    }

    #[test]
    fn off_centre_hit_makes_the_card_spin() {
        let size = vec2(80.0, 120.0);
        let mut card = Body::dynamic_rect(vec2(0.0, 0.0), Vec2::ZERO, 0.0, 0.0, size);
        let mut wall = Body::kinematic(vec2(0.0, 0.0), vec2(0.0, -400.0), 0.0, 0.0);
        // Contact near the top-left corner, wall moving up into the card.
        let c = Contact {
            normal: vec2(0.0, -1.0),
            depth: 1.0,
            point: vec2(-35.0, -60.0),
        };
        // `wall` is the first body so normal points wall -> card.
        resolve_contact(&mut wall, &mut card, &c, 0.3, 0.2);
        assert!(card.ang_vel.abs() > 0.1, "ang_vel = {}", card.ang_vel);
        assert!(card.vel.y < 0.0);
    }

    #[test]
    fn slow_impacts_do_not_bounce() {
        let size = vec2(80.0, 120.0);
        let mut card = Body::dynamic_rect(vec2(0.0, 0.0), vec2(0.0, 30.0), 0.0, 0.0, size);
        let mut floor = Body::kinematic(vec2(0.0, 60.0), Vec2::ZERO, 0.0, 0.0);
        let c = Contact {
            normal: vec2(0.0, 1.0),
            depth: 0.5,
            point: vec2(0.0, 60.0),
        };
        resolve_contact(&mut card, &mut floor, &c, 0.9, 0.5);
        assert!(card.vel.y.abs() < 1.0, "vy = {}", card.vel.y);
    }

    #[test]
    fn friction_slows_a_sliding_card() {
        let size = vec2(80.0, 120.0);
        let mut card = Body::dynamic_rect(vec2(0.0, 0.0), vec2(400.0, 50.0), 0.0, 0.0, size);
        let mut floor = Body::kinematic(vec2(0.0, 60.0), Vec2::ZERO, 0.0, 0.0);
        let c = Contact {
            normal: vec2(0.0, 1.0),
            depth: 0.5,
            point: vec2(0.0, 60.0),
        };
        resolve_contact(&mut card, &mut floor, &c, 0.0, 0.6);
        assert!(card.vel.x < 400.0);
    }

    #[test]
    fn static_pair_resolves_to_nothing() {
        let mut a = Body::kinematic(Vec2::ZERO, Vec2::ZERO, 0.0, 0.0);
        let mut b = Body::kinematic(vec2(10.0, 0.0), Vec2::ZERO, 0.0, 0.0);
        let c = Contact {
            normal: Vec2::X,
            depth: 5.0,
            point: vec2(5.0, 0.0),
        };
        assert_eq!(resolve_contact(&mut a, &mut b, &c, 0.5, 0.5), 0.0);
        assert_eq!(b.pos, vec2(10.0, 0.0));
    }

    #[test]
    fn walls_report_the_lowest_corner_of_a_tilted_card() {
        let obb = Obb::new(vec2(100.0, 770.0), vec2(40.0, 60.0), 0.4);
        let hits = wall_contacts(&obb, Vec2::ZERO, vec2(1000.0, 800.0));
        let floor = hits.iter().find(|c| c.normal.y > 0.5).expect("floor hit");
        assert!(floor.depth > 0.0);
        assert!(floor.point.y > 800.0);
    }

    #[test]
    fn card_inside_the_screen_touches_no_walls() {
        let obb = Obb::new(vec2(500.0, 400.0), vec2(40.0, 60.0), 0.7);
        assert!(wall_contacts(&obb, Vec2::ZERO, vec2(1000.0, 800.0)).is_empty());
    }

    #[test]
    fn circle_contact_pushes_away_from_the_box() {
        let obb = rect(0.0, 0.0, 0.0);
        let c = circle_contact(vec2(55.0, 0.0), 20.0, &obb).unwrap();
        assert!(c.normal.x > 0.99);
        assert!((c.depth - 5.0).abs() < 1e-3);
        assert!(circle_contact(vec2(90.0, 0.0), 20.0, &obb).is_none());
    }

    #[test]
    fn flippers_swing_up_and_mirror() {
        let screen = vec2(1280.0, 800.0);
        let [l_rest, r_rest] = flippers(screen, 0.0, 0.0);
        let [l_up, r_up] = flippers(screen, 1.0, 0.0);
        // Tips rise when raised, symmetrically.
        let tip = |f: &Flipper| f.pivot + Vec2::from_angle(f.angle) * f.length;
        assert!(tip(&l_up).y < tip(&l_rest).y);
        assert!(tip(&r_up).y < tip(&r_rest).y);
        assert!(((tip(&l_rest).y) - (tip(&r_rest).y)).abs() < 1e-3);
        assert!(tip(&l_rest).x < tip(&r_rest).x);
    }

    #[test]
    fn raising_flipper_moves_its_tip_upwards() {
        let [l, _] = flippers(vec2(1280.0, 800.0), 0.5, 10.0);
        let b = l.body();
        let tip = l.pivot + Vec2::from_angle(l.angle) * l.length;
        assert!(b.point_vel(tip).y < -100.0);
    }

    #[test]
    fn flat_angle_snaps_to_multiples_of_pi() {
        assert!((flat_angle(0.2)).abs() < 1e-6);
        assert!((flat_angle(3.0) - PI).abs() < 1e-5);
        assert!((flat_angle(-3.2) + PI).abs() < 1e-5);
    }

    #[test]
    fn gravity_modes_cycle_and_differ() {
        let mut m = GravityMode::Earth;
        let mut seen = vec![m];
        for _ in 0..3 {
            m = m.next();
            seen.push(m);
        }
        assert_eq!(m.next(), GravityMode::Earth);
        assert!(GravityMode::Moon.accel().y < GravityMode::Earth.accel().y);
        assert_eq!(GravityMode::ZeroG.accel(), Vec2::ZERO);
        assert!(GravityMode::Reverse.accel().y < 0.0);
        assert_eq!(seen.len(), 4);
    }

    /// Mirrors the game's per-substep loop on a pure body list.
    fn simulate(bodies: &mut [Body], seconds: f32, screen: Vec2, mode: GravityMode) {
        let size = vec2(86.0, 120.0);
        let half = size * 0.5;
        let dt = 1.0 / 60.0;
        let steps = (seconds / dt) as usize;
        let gdir = mode.accel().normalize_or_zero();
        for _ in 0..steps {
            for b in bodies.iter_mut() {
                b.vel += mode.accel() * dt;
                b.vel *= (1.0 - mode.linear_drag() * dt).max(0.0);
                b.ang_vel *= (1.0 - 0.35 * dt).max(0.0);
                b.vel = b.vel.clamp_length_max(2400.0);
                b.ang_vel = b.ang_vel.clamp(-30.0, 30.0);
                b.pos += b.vel * dt;
                b.angle += b.ang_vel * dt;
            }
            let n = bodies.len();
            for i in 0..n {
                for j in (i + 1)..n {
                    let oa = Obb::new(bodies[i].pos, half, bodies[i].angle);
                    let ob = Obb::new(bodies[j].pos, half, bodies[j].angle);
                    if let Some(c) = obb_contact(&oa, &ob) {
                        let (mut a, mut b) = (bodies[i], bodies[j]);
                        resolve_contact(&mut a, &mut b, &c, 0.5, 0.45);
                        bodies[i] = a;
                        bodies[j] = b;
                    }
                }
            }
            for body in bodies.iter_mut() {
                let obb = Obb::new(body.pos, half, body.angle);
                let mut grounded = false;
                for c in wall_contacts(&obb, Vec2::ZERO, screen) {
                    let mut wall = Body::kinematic(c.point, Vec2::ZERO, 0.0, 0.0);
                    let ground = c.normal.dot(gdir) > 0.7;
                    resolve_contact(body, &mut wall, &c, 0.55, if ground { 0.55 } else { 0.2 });
                    grounded |= ground;
                }
                if grounded && body.vel.length() < 260.0 {
                    let target = flat_angle(body.angle);
                    body.ang_vel += (target - body.angle) * 26.0 * dt;
                    body.ang_vel *= (1.0 - 7.0 * dt).max(0.0);
                }
            }
        }
    }

    fn pile(count: usize, screen: Vec2) -> Vec<Body> {
        let size = vec2(86.0, 120.0);
        (0..count)
            .map(|i| {
                let col = (i % 8) as f32;
                let row = (i / 8) as f32;
                let jitter = ((i * 37 % 11) as f32 - 5.0) * 3.0;
                Body::dynamic_rect(
                    vec2(120.0 + col * 100.0 + jitter, 150.0 + row * 140.0),
                    vec2(((i * 53 % 17) as f32 - 8.0) * 40.0, -100.0),
                    ((i * 29 % 13) as f32 - 6.0) * 0.12,
                    ((i * 17 % 7) as f32 - 3.0) * 2.0,
                    size,
                )
            })
            .map(|mut b| {
                b.pos.x = b.pos.x.min(screen.x - 60.0);
                b
            })
            .collect()
    }

    #[test]
    fn a_pile_of_104_cards_stays_finite_and_on_screen() {
        let screen = vec2(1280.0, 800.0);
        let mut bodies = pile(104, screen);
        simulate(&mut bodies, 6.0, screen, GravityMode::Earth);
        for b in &bodies {
            assert!(b.pos.is_finite() && b.vel.is_finite());
            assert!(
                b.pos.x > -150.0 && b.pos.x < screen.x + 150.0,
                "x = {}",
                b.pos.x
            );
            assert!(
                b.pos.y > -200.0 && b.pos.y < screen.y + 150.0,
                "y = {}",
                b.pos.y
            );
        }
    }

    #[test]
    fn a_dropped_pile_loses_energy_and_settles() {
        let screen = vec2(1280.0, 800.0);
        let mut bodies = pile(40, screen);
        simulate(&mut bodies, 1.0, screen, GravityMode::Earth);
        let early: f32 = bodies.iter().map(|b| b.vel.length()).sum::<f32>() / 40.0;
        simulate(&mut bodies, 10.0, screen, GravityMode::Earth);
        let late: f32 = bodies.iter().map(|b| b.vel.length()).sum::<f32>() / 40.0;
        assert!(late < early * 0.5, "early {early:.0} late {late:.0}");
        assert!(late < 120.0, "still moving at {late:.0} px/s");
    }

    #[test]
    fn settled_cards_lie_flat() {
        let screen = vec2(1280.0, 800.0);
        let mut bodies = pile(6, screen);
        simulate(&mut bodies, 12.0, screen, GravityMode::Earth);
        for b in &bodies {
            let off = (b.angle - flat_angle(b.angle)).abs();
            assert!(off < 0.35, "card left tilted by {off:.2} rad");
        }
    }

    #[test]
    fn reverse_gravity_pins_cards_to_the_ceiling() {
        let screen = vec2(1280.0, 800.0);
        let mut bodies = pile(6, screen);
        simulate(&mut bodies, 8.0, screen, GravityMode::Reverse);
        for b in &bodies {
            assert!(b.pos.y < 200.0, "card at y = {}", b.pos.y);
        }
    }

    #[test]
    fn zero_g_keeps_cards_inside_the_walls() {
        let screen = vec2(1280.0, 800.0);
        let mut bodies = pile(20, screen);
        simulate(&mut bodies, 8.0, screen, GravityMode::ZeroG);
        for b in &bodies {
            assert!(b.pos.is_finite());
            assert!(b.pos.x > -100.0 && b.pos.x < screen.x + 100.0);
            assert!(b.pos.y > -100.0 && b.pos.y < screen.y + 100.0);
        }
    }
}
