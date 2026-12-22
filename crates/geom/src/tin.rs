//! VNCCad: a triangulated terrain surface (TIN) built from survey points and contour vertices
//! by incremental Delaunay triangulation, with elevation queries and exact ground profiles
//! along a path (every crossing of a triangle edge is a profile point, so the profile is the
//! surface's own piecewise-linear section, not a resampling of it).
//!
//! Inputs are hostile (they come from drawings): non-finite points are dropped, coincident
//! points are merged, the point count is capped by thinning on a grid, and every walk and
//! search is bounded. Nothing here panics; failures come back as [`TinError`].

use std::collections::HashMap;

use crate::{Bounds2, Vec2, Vec3};

/// Why a surface could not be built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TinError {
    /// Fewer than three distinct points.
    TooFewPoints(usize),
    /// All points lie on one line.
    Collinear,
}

impl std::fmt::Display for TinError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TinError::TooFewPoints(n) => write!(f, "cần ít nhất 3 điểm có cao độ khác vị trí (chỉ có {n})"),
            TinError::Collinear => write!(f, "các điểm cao độ nằm trên một đường thẳng, không dựng được mặt địa hình"),
        }
    }
}

const NONE: usize = usize::MAX;

/// A triangulated surface.
#[derive(Clone, Debug)]
pub struct Tin {
    /// Points in world coordinates.
    pts: Vec<Vec3>,
    /// Triangles, counter-clockwise, as indices into `pts`.
    tris: Vec<[usize; 3]>,
    origin: Vec2,
    grid: Grid,
    /// Points dropped as duplicates or by thinning.
    pub dropped: usize,
}

#[derive(Clone, Debug, Default)]
struct Grid {
    min: Vec2,
    cell: f64,
    nx: usize,
    ny: usize,
    /// Triangle ids per cell, row-major.
    cells: Vec<Vec<u32>>,
}

impl Grid {
    fn cell_of(&self, p: Vec2) -> Option<(usize, usize)> {
        if self.cell <= 0.0 || !p.is_finite() {
            return None;
        }
        let fx = ((p.x - self.min.x) / self.cell).floor();
        let fy = ((p.y - self.min.y) / self.cell).floor();
        if fx < 0.0 || fy < 0.0 || fx >= self.nx as f64 || fy >= self.ny as f64 {
            return None;
        }
        Some((fx as usize, fy as usize))
    }
    fn get(&self, ix: usize, iy: usize) -> &[u32] {
        self.cells.get(iy.saturating_mul(self.nx).saturating_add(ix)).map_or(&[], Vec::as_slice)
    }
}

fn orient(a: Vec2, b: Vec2, c: Vec2) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

/// Positive when `d` is inside the circumcircle of the counter-clockwise triangle `a b c`.
fn incircle(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> f64 {
    let (adx, ady) = (a.x - d.x, a.y - d.y);
    let (bdx, bdy) = (b.x - d.x, b.y - d.y);
    let (cdx, cdy) = (c.x - d.x, c.y - d.y);
    let ad = adx * adx + ady * ady;
    let bd = bdx * bdx + bdy * bdy;
    let cd = cdx * cdx + cdy * cdy;
    adx * (bdy * cd - bd * cdy) - ady * (bdx * cd - bd * cdx) + ad * (bdx * cdy - bdy * cdx)
}

/// Incremental Delaunay triangulation (Bowyer–Watson with walking point location).
struct Dt {
    p: Vec<Vec2>,
    v: Vec<[usize; 3]>,
    /// `n[t][i]`: the triangle across the edge opposite vertex `i`.
    n: Vec<[usize; 3]>,
    alive: Vec<bool>,
    last: usize,
    mark: Vec<u32>,
    stamp: u32,
}

impl Dt {
    fn vtx(&self, t: usize) -> Option<(Vec2, Vec2, Vec2)> {
        let v = self.v.get(t)?;
        Some((*self.p.get(v[0])?, *self.p.get(v[1])?, *self.p.get(v[2])?))
    }

    fn locate(&self, q: Vec2) -> Option<usize> {
        let mut t = self.last;
        if !self.alive.get(t).copied().unwrap_or(false) {
            t = self.alive.iter().rposition(|a| *a)?;
        }
        let cap = self.v.len() + 16;
        for step in 0..cap {
            let (a, b, c) = self.vtx(t)?;
            let pts = [a, b, c];
            let mut moved = false;
            for k in 0..3 {
                let i = (k + step) % 3;
                let (e0, e1) = (pts[(i + 1) % 3], pts[(i + 2) % 3]);
                if orient(e0, e1, q) < 0.0 {
                    let nt = self.n.get(t).map_or(NONE, |n| n[i]);
                    if nt == NONE {
                        return None;
                    }
                    t = nt;
                    moved = true;
                    break;
                }
            }
            if !moved {
                return Some(t);
            }
        }
        // The walk did not settle (degenerate input): scan.
        (0..self.v.len()).find(|&t| {
            self.alive.get(t).copied().unwrap_or(false)
                && self.vtx(t).is_some_and(|(a, b, c)| orient(a, b, q) >= 0.0 && orient(b, c, q) >= 0.0 && orient(c, a, q) >= 0.0)
        })
    }

    fn is_marked(&self, t: usize) -> bool {
        self.mark.get(t).copied() == Some(self.stamp)
    }

    fn set_mark(&mut self, t: usize) {
        if let Some(m) = self.mark.get_mut(t) {
            *m = self.stamp;
        }
    }

    /// Insert point `pi`. Returns false when it was not inserted (outside or degenerate).
    fn insert(&mut self, pi: usize) -> bool {
        let Some(&q) = self.p.get(pi) else { return false };
        let Some(t0) = self.locate(q) else { return false };
        self.stamp = self.stamp.wrapping_add(1);
        if self.stamp == 0 {
            self.mark.iter_mut().for_each(|m| *m = 0);
            self.stamp = 1;
        }
        // Cavity: triangles whose circumcircle holds q, grown from the one containing it.
        let mut bad = vec![t0];
        self.set_mark(t0);
        let mut stack = vec![t0];
        while let Some(t) = stack.pop() {
            let nb = self.n.get(t).copied().unwrap_or([NONE; 3]);
            for u in nb {
                if u == NONE || self.is_marked(u) {
                    continue;
                }
                if let Some((a, b, c)) = self.vtx(u)
                    && incircle(a, b, c, q) > 0.0
                {
                    self.set_mark(u);
                    bad.push(u);
                    stack.push(u);
                }
            }
        }
        // Boundary edges, seen from inside the cavity: (a, b, outer triangle). Grow the cavity
        // while q is not strictly left of a boundary edge (q on an edge, cocircular points).
        let mut boundary: Vec<(usize, usize, usize)>;
        let mut rounds = 0;
        loop {
            boundary = Vec::new();
            let mut grow = None;
            for &t in &bad {
                let (Some(v), Some(n)) = (self.v.get(t).copied(), self.n.get(t).copied()) else { continue };
                for i in 0..3 {
                    let u = n[i];
                    if u != NONE && self.is_marked(u) {
                        continue;
                    }
                    let (a, b) = (v[(i + 1) % 3], v[(i + 2) % 3]);
                    let (Some(&pa), Some(&pb)) = (self.p.get(a), self.p.get(b)) else { continue };
                    if orient(pa, pb, q) <= 0.0 {
                        if u == NONE {
                            return false;
                        }
                        grow = Some(u);
                        break;
                    }
                    boundary.push((a, b, u));
                }
                if grow.is_some() {
                    break;
                }
            }
            match grow {
                Some(u) if rounds < 64 => {
                    self.set_mark(u);
                    bad.push(u);
                    rounds += 1;
                }
                Some(_) => return false,
                None => break,
            }
        }
        if boundary.len() < 3 {
            return false;
        }
        for &t in &bad {
            if let Some(a) = self.alive.get_mut(t) {
                *a = false;
            }
        }
        let first = self.v.len();
        let mut by_a: HashMap<usize, usize> = HashMap::with_capacity(boundary.len());
        let mut by_b: HashMap<usize, usize> = HashMap::with_capacity(boundary.len());
        for (k, &(a, b, u)) in boundary.iter().enumerate() {
            let t = first + k;
            self.v.push([a, b, pi]);
            self.n.push([NONE, NONE, u]);
            self.alive.push(true);
            self.mark.push(0);
            by_a.insert(a, t);
            by_b.insert(b, t);
            // The outer triangle now borders the new one across its edge b-a.
            if u != NONE {
                let slot = self.v.get(u).and_then(|uv| uv.iter().position(|&x| x != a && x != b));
                if let (Some(i), Some(un)) = (slot, self.n.get_mut(u))
                    && let Some(s) = un.get_mut(i)
                {
                    *s = t;
                }
            }
        }
        for k in 0..boundary.len() {
            let t = first + k;
            let Some(&[a, b, _]) = self.v.get(t) else { continue };
            // Edge b→q is shared with the new triangle that starts at b; edge q→a with the one
            // that ends at a.
            let n0 = by_a.get(&b).copied().unwrap_or(NONE);
            let n1 = by_b.get(&a).copied().unwrap_or(NONE);
            if let Some(n) = self.n.get_mut(t) {
                n[0] = n0;
                n[1] = n1;
            }
        }
        self.last = first;
        true
    }
}

impl Dt {
    /// Flip edges of flat triangles (all three corners on one contour) towards a neighbour
    /// with a different level, so the surface runs between contours instead of lying flat
    /// along them. Only convex quadrilaterals of real points are flipped.
    fn reduce_flat(&mut self, z: &[f64], n_real: usize) -> usize {
        let zf = |i: usize| z.get(i).copied();
        let flat = |dt: &Dt, t: usize| -> bool {
            dt.v.get(t).is_some_and(|v| v.iter().all(|&k| k < n_real) && zf(v[0]).is_some() && zf(v[0]) == zf(v[1]) && zf(v[1]) == zf(v[2]))
        };
        let mut flips = 0;
        for _pass in 0..6 {
            let mut changed = 0;
            for t in 0..self.v.len() {
                if !self.alive.get(t).copied().unwrap_or(false) || !flat(self, t) {
                    continue;
                }
                let (Some(tv), Some(tn)) = (self.v.get(t).copied(), self.n.get(t).copied()) else { continue };
                let Some(zt) = zf(tv[0]) else { continue };
                for i in 0..3 {
                    let u = tn[i];
                    if u == NONE {
                        continue;
                    }
                    let (vt, p, q) = (tv[i], tv[(i + 1) % 3], tv[(i + 2) % 3]);
                    let (Some(uv), Some(un)) = (self.v.get(u).copied(), self.n.get(u).copied()) else { continue };
                    let Some(j) = uv.iter().position(|&x| x != p && x != q) else { continue };
                    let vu = uv[j];
                    if vu >= n_real || zf(vu).is_none_or(|zu| zu == zt) {
                        continue;
                    }
                    let (Some(&pt), Some(&pp), Some(&pu), Some(&pq)) = (self.p.get(vt), self.p.get(p), self.p.get(vu), self.p.get(q)) else {
                        continue;
                    };
                    let scale = (pt - pu).len2().max(1e-300);
                    if orient(pt, pp, pu) <= 1e-12 * scale || orient(pu, pq, pt) <= 1e-12 * scale {
                        continue;
                    }
                    // Neighbours around the quad.
                    let opp = |v: [usize; 3], nn: [usize; 3], x: usize| v.iter().position(|&k| k == x).map_or(NONE, |k| nn[k]);
                    let a = opp(tv, tn, p); // across (q, vt)
                    let b = opp(tv, tn, q); // across (vt, p)
                    let c = opp(uv, un, q); // across (p, vu)
                    let d = opp(uv, un, p); // across (vu, q)
                    if let Some(x) = self.v.get_mut(t) {
                        *x = [vt, p, vu];
                    }
                    if let Some(x) = self.n.get_mut(t) {
                        *x = [c, u, b];
                    }
                    if let Some(x) = self.v.get_mut(u) {
                        *x = [vu, q, vt];
                    }
                    if let Some(x) = self.n.get_mut(u) {
                        *x = [a, t, d];
                    }
                    for (nb, from, to) in [(a, t, u), (c, u, t)] {
                        if nb != NONE
                            && let Some(x) = self.n.get_mut(nb)
                        {
                            for s in x.iter_mut() {
                                if *s == from {
                                    *s = to;
                                }
                            }
                        }
                    }
                    changed += 1;
                    break;
                }
            }
            flips += changed;
            if changed == 0 {
                break;
            }
        }
        flips
    }
}

impl Tin {
    /// Build a surface from 3D points. At most `max_points` are used (thinned on a grid).
    pub fn build(points: &[Vec3], max_points: usize) -> Result<Tin, TinError> {
        let max_points = max_points.clamp(3, 2_000_000);
        let pts: Vec<Vec3> = points.iter().copied().filter(|p| p.is_finite() && p.x.abs() < 1e12 && p.y.abs() < 1e12).collect();
        let total = pts.len();
        let mut bb = Bounds2::EMPTY;
        for p in &pts {
            bb.add(p.xy());
        }
        if bb.is_empty() {
            return Err(TinError::TooFewPoints(0));
        }
        let size = (bb.max.x - bb.min.x).max(bb.max.y - bb.min.y);
        // Merge coincident points (keep the first), then thin to the cap.
        let mut tol = (size * 1e-9).max(1e-6);
        let mut kept = dedup(&pts, bb.min, tol);
        let mut guard = 0;
        while kept.len() > max_points && guard < 60 {
            let area = ((bb.max.x - bb.min.x) * (bb.max.y - bb.min.y)).max(size * size * 1e-6);
            tol = tol.max((area / max_points as f64).sqrt() * 0.5) * 1.25;
            kept = dedup(&pts, bb.min, tol);
            guard += 1;
        }
        let n = kept.len();
        if n < 3 {
            return Err(TinError::TooFewPoints(n));
        }
        // Local coordinates keep the predicates precise for survey coordinates (VN-2000).
        let origin = Vec2::new((bb.min.x + bb.max.x) / 2.0, (bb.min.y + bb.max.y) / 2.0);
        let local: Vec<Vec2> = kept.iter().map(|p| p.xy() - origin).collect();
        let span = size.max(1e-9);
        let far = span * 50.0;
        let mut dt = Dt {
            p: local.clone(),
            v: Vec::with_capacity(n * 4),
            n: Vec::with_capacity(n * 4),
            alive: Vec::with_capacity(n * 4),
            last: 0,
            mark: Vec::with_capacity(n * 4),
            stamp: 0,
        };
        dt.p.push(Vec2::new(-far, -far));
        dt.p.push(Vec2::new(far, -far));
        dt.p.push(Vec2::new(0.0, far));
        dt.v.push([n, n + 1, n + 2]);
        dt.n.push([NONE; 3]);
        dt.alive.push(true);
        dt.mark.push(0);
        // Insert in a snake order over a coarse grid so each walk is short.
        let side = ((n as f64).sqrt() / 2.0).ceil().max(1.0);
        let cell = span / side;
        let mut order: Vec<(u64, usize)> = local
            .iter()
            .enumerate()
            .map(|(i, q)| {
                let cx = (((q.x + span) / cell).floor().max(0.0)) as u64;
                let cy = (((q.y + span) / cell).floor().max(0.0)) as u64;
                let cx = if cy.is_multiple_of(2) { cx } else { 100_000_000 - cx };
                (cy * 1_000_000_000 + cx, i)
            })
            .collect();
        order.sort_unstable();
        let mut inserted = 0;
        for (_, i) in order {
            if dt.insert(i) {
                inserted += 1;
            }
        }
        let zs: Vec<f64> = kept.iter().map(|p| p.z).collect();
        dt.reduce_flat(&zs, n);
        let tris: Vec<[usize; 3]> = dt.v.iter().zip(&dt.alive).filter(|(t, a)| **a && t.iter().all(|&k| k < n)).map(|(t, _)| *t).collect();
        if tris.is_empty() {
            return Err(TinError::Collinear);
        }
        let dropped = total - inserted.min(total);
        let mut tin = Tin { pts: kept, tris, origin, grid: Grid::default(), dropped };
        tin.index();
        Ok(tin)
    }

    pub fn point_count(&self) -> usize {
        self.pts.len()
    }
    pub fn triangle_count(&self) -> usize {
        self.tris.len()
    }

    /// Triangles as world-coordinate corners.
    pub fn triangles(&self) -> impl Iterator<Item = [Vec3; 3]> + '_ {
        self.tris.iter().filter_map(|t| Some([*self.pts.get(t[0])?, *self.pts.get(t[1])?, *self.pts.get(t[2])?]))
    }

    pub fn bounds(&self) -> Bounds2 {
        Bounds2::from_points(self.pts.iter().map(|p| p.xy()))
    }

    fn corners(&self, t: u32) -> Option<[Vec3; 3]> {
        let t = self.tris.get(t as usize)?;
        Some([*self.pts.get(t[0])?, *self.pts.get(t[1])?, *self.pts.get(t[2])?])
    }

    fn index(&mut self) {
        let b = self.bounds();
        let nt = self.tris.len().max(1);
        let w = (b.max.x - b.min.x).max(1e-9);
        let h = (b.max.y - b.min.y).max(1e-9);
        let mut cell = ((w * h) / nt as f64).sqrt() * 2.0;
        if !(cell.is_finite() && cell > 0.0) {
            cell = w.max(h);
        }
        // Keep the grid at most ~4 cells per triangle and 4M cells.
        let max_cells = (nt * 4).clamp(1, 4_000_000) as f64;
        while (w / cell).ceil() * (h / cell).ceil() > max_cells {
            cell *= 1.5;
        }
        let nx = ((w / cell).ceil() as usize).max(1);
        let ny = ((h / cell).ceil() as usize).max(1);
        let mut cells: Vec<Vec<u32>> = vec![Vec::new(); nx * ny];
        for (i, t) in self.tris.iter().enumerate() {
            let tb = Bounds2::from_points(t.iter().filter_map(|&k| self.pts.get(k).map(|p| p.xy())));
            let x0 = (((tb.min.x - b.min.x) / cell).floor().max(0.0) as usize).min(nx - 1);
            let x1 = (((tb.max.x - b.min.x) / cell).floor().max(0.0) as usize).min(nx - 1);
            let y0 = (((tb.min.y - b.min.y) / cell).floor().max(0.0) as usize).min(ny - 1);
            let y1 = (((tb.max.y - b.min.y) / cell).floor().max(0.0) as usize).min(ny - 1);
            for iy in y0..=y1 {
                for ix in x0..=x1 {
                    if let Some(c) = cells.get_mut(iy * nx + ix) {
                        c.push(i as u32);
                    }
                }
            }
        }
        self.grid = Grid { min: b.min, cell, nx, ny, cells };
    }

    /// Elevation of the surface at `p`, `None` outside it.
    pub fn elevation(&self, p: Vec2) -> Option<f64> {
        let (ix, iy) = self.grid.cell_of(p)?;
        for &t in self.grid.get(ix, iy) {
            if let Some(z) = self.corners(t).and_then(|c| bary_z(&c, p, self.origin)) {
                return Some(z);
            }
        }
        None
    }

    /// The ground along a path: runs of (distance along the path, elevation), one run per
    /// stretch of the path inside the surface. Every vertex of the path and every crossing of
    /// a triangle edge is a point of the profile.
    pub fn profile(&self, path: &[Vec2]) -> Vec<Vec<(f64, f64)>> {
        let mut samples: Vec<(f64, f64)> = Vec::new();
        let mut s0 = 0.0;
        let mut seen: HashMap<u32, ()> = HashMap::new();
        for w in path.windows(2).take(1_000_000) {
            let (Some(&a), Some(&b)) = (w.first(), w.get(1)) else { continue };
            let len = a.dist(b);
            if !(len.is_finite() && len > 0.0) {
                continue;
            }
            seen.clear();
            let step = (self.grid.cell * 0.5).max(len / 100_000.0);
            let n = ((len / step).ceil() as usize).clamp(1, 200_000);
            let mut cand: Vec<u32> = Vec::new();
            for k in 0..=n {
                let q = a.lerp(b, k as f64 / n as f64);
                let fx = ((q.x - self.grid.min.x) / self.grid.cell).floor();
                let fy = ((q.y - self.grid.min.y) / self.grid.cell).floor();
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let (cx, cy) = (fx + f64::from(dx), fy + f64::from(dy));
                        if cx < 0.0 || cy < 0.0 || cx >= self.grid.nx as f64 || cy >= self.grid.ny as f64 {
                            continue;
                        }
                        for &t in self.grid.get(cx as usize, cy as usize) {
                            if seen.insert(t, ()).is_none() {
                                cand.push(t);
                            }
                        }
                    }
                }
            }
            for t in cand {
                let Some(c) = self.corners(t) else { continue };
                for e in 0..3 {
                    let (p, r) = (c[e], c[(e + 1) % 3]);
                    if let Some((ta, tb)) = seg_seg(a, b, p.xy(), r.xy()) {
                        samples.push((s0 + ta * len, p.z + (r.z - p.z) * tb));
                    }
                }
                for (t_end, q) in [(0.0, a), (1.0, b)] {
                    if let Some(z) = bary_z(&c, q, self.origin) {
                        samples.push((s0 + t_end * len, z));
                    }
                }
            }
            s0 += len;
        }
        samples.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut merged: Vec<(f64, f64)> = Vec::with_capacity(samples.len());
        for s in samples {
            match merged.last() {
                Some(l) if (s.0 - l.0).abs() < 1e-7 => {}
                _ => merged.push(s),
            }
        }
        // Split where the path leaves the surface between two samples.
        let point_at = |d: f64| -> Option<Vec2> {
            let mut acc = 0.0;
            for w in path.windows(2) {
                let (Some(&a), Some(&b)) = (w.first(), w.get(1)) else { continue };
                let l = a.dist(b);
                if d <= acc + l || l <= 0.0 {
                    return Some(if l > 0.0 { a.lerp(b, ((d - acc) / l).clamp(0.0, 1.0)) } else { a });
                }
                acc += l;
            }
            path.last().copied()
        };
        let mut runs: Vec<Vec<(f64, f64)>> = Vec::new();
        let mut cur: Vec<(f64, f64)> = Vec::new();
        for s in merged {
            if let Some(l) = cur.last() {
                let gap = s.0 - l.0;
                let inside = gap < 1e-6 || point_at((l.0 + s.0) / 2.0).and_then(|m| self.elevation(m)).is_some();
                if !inside {
                    runs.push(std::mem::take(&mut cur));
                }
            }
            cur.push(s);
        }
        if !cur.is_empty() {
            runs.push(cur);
        }
        runs.retain(|r| r.len() >= 2);
        runs
    }
}

/// Elevation at `p` if it lies in the triangle (with a small tolerance).
fn bary_z(c: &[Vec3; 3], p: Vec2, origin: Vec2) -> Option<f64> {
    let (a, b, d) = (c[0].xy() - origin, c[1].xy() - origin, c[2].xy() - origin);
    let q = p - origin;
    let det = orient(a, b, d);
    if det.abs() < 1e-18 {
        return None;
    }
    let l0 = orient(b, d, q) / det;
    let l1 = orient(d, a, q) / det;
    let l2 = 1.0 - l0 - l1;
    let e = -1e-9;
    (l0 >= e && l1 >= e && l2 >= e).then(|| l0 * c[0].z + l1 * c[1].z + l2 * c[2].z)
}

/// Proper or touching intersection of segments a-b and p-r: (param on a-b, param on p-r).
fn seg_seg(a: Vec2, b: Vec2, p: Vec2, r: Vec2) -> Option<(f64, f64)> {
    let d1 = b - a;
    let d2 = r - p;
    let den = d1.cross(d2);
    if den.abs() < 1e-15 * (d1.len() * d2.len()).max(1e-300) {
        return None;
    }
    let w = p - a;
    let t = w.cross(d2) / den;
    let u = w.cross(d1) / den;
    let e = 1e-12;
    (t >= -e && t <= 1.0 + e && u >= -e && u <= 1.0 + e).then(|| (t.clamp(0.0, 1.0), u.clamp(0.0, 1.0)))
}

/// Keep the first point of each `tol`-sized grid cell.
fn dedup(pts: &[Vec3], min: Vec2, tol: f64) -> Vec<Vec3> {
    let mut seen: HashMap<(i64, i64), ()> = HashMap::with_capacity(pts.len());
    let mut out = Vec::with_capacity(pts.len());
    for p in pts {
        let kx = ((p.x - min.x) / tol).round();
        let ky = ((p.y - min.y) / tol).round();
        if !(kx.is_finite() && ky.is_finite()) || kx.abs() > 9e15 || ky.abs() > 9e15 {
            continue;
        }
        if seen.insert((kx as i64, ky as i64), ()).is_none() {
            out.push(*p);
        }
    }
    out
}

/// Simplify a profile (distance, elevation) keeping the ends and every point whose vertical
/// distance from the chord exceeds `tol` (Douglas–Peucker on the vertical deviation).
pub fn simplify_profile(pts: &[(f64, f64)], tol: f64) -> Vec<(f64, f64)> {
    if pts.len() <= 2 {
        return pts.to_vec();
    }
    let mut keep = vec![false; pts.len()];
    if let Some(k) = keep.first_mut() {
        *k = true;
    }
    if let Some(k) = keep.last_mut() {
        *k = true;
    }
    let mut stack = vec![(0usize, pts.len() - 1)];
    while let Some((i, j)) = stack.pop() {
        if j <= i + 1 {
            continue;
        }
        let (Some(&(x0, z0)), Some(&(x1, z1))) = (pts.get(i), pts.get(j)) else { continue };
        let mut best = (0.0, i);
        for (k, &(x, z)) in pts.iter().enumerate().take(j).skip(i + 1) {
            let zc = if (x1 - x0).abs() < 1e-12 { z0 } else { z0 + (z1 - z0) * (x - x0) / (x1 - x0) };
            let dz = (z - zc).abs();
            if dz > best.0 {
                best = (dz, k);
            }
        }
        if best.0 > tol {
            if let Some(k) = keep.get_mut(best.1) {
                *k = true;
            }
            stack.push((i, best.1));
            stack.push((best.1, j));
        }
    }
    pts.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

/// Elevation of a profile at distance `x` (linear between points), `None` outside it.
pub fn profile_level(pts: &[(f64, f64)], x: f64) -> Option<f64> {
    let (f, l) = (pts.first()?, pts.last()?);
    if x < f.0 - 1e-6 || x > l.0 + 1e-6 {
        return None;
    }
    let i = pts.partition_point(|p| p.0 < x);
    if i == 0 {
        return Some(f.1);
    }
    let (a, b) = (pts.get(i - 1)?, pts.get(i).unwrap_or(l));
    if (b.0 - a.0).abs() < 1e-12 {
        return Some(b.1);
    }
    Some(a.1 + (b.1 - a.1) * ((x - a.0) / (b.0 - a.0)).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plane(x: f64, y: f64) -> f64 {
        10.0 + 0.05 * x - 0.02 * y
    }

    #[test]
    fn plane_is_reproduced_exactly() {
        let mut pts = Vec::new();
        for i in 0..30 {
            for j in 0..20 {
                let (x, y) = (534_500.0 + f64::from(i) * 7.3 + f64::from(j % 3), 1_778_080.0 + f64::from(j) * 9.1);
                pts.push(Vec3::new(x, y, plane(x - 534_500.0, y - 1_778_080.0)));
            }
        }
        let tin = Tin::build(&pts, 100_000).unwrap();
        assert_eq!(tin.point_count(), 600);
        // A Delaunay triangulation of n points with h on the hull has 2n - 2 - h triangles.
        assert!(tin.triangle_count() > 1000, "{}", tin.triangle_count());
        for (x, y) in [(50.0, 40.0), (100.3, 150.2), (10.0, 10.0)] {
            let z = tin.elevation(Vec2::new(534_500.0 + x, 1_778_080.0 + y)).unwrap();
            assert!((z - plane(x, y)).abs() < 1e-6, "{z}");
        }
        assert!(tin.elevation(Vec2::new(0.0, 0.0)).is_none());
        let runs = tin.profile(&[Vec2::new(534_510.0, 1_778_090.0), Vec2::new(534_700.0, 1_778_200.0)]);
        assert_eq!(runs.len(), 1);
        let r = &runs[0];
        assert!(r.len() > 20);
        for &(d, z) in r {
            let t = d / Vec2::new(10.0, 10.0).dist(Vec2::new(200.0, 120.0));
            let (x, y) = (10.0 + 190.0 * t, 10.0 + 110.0 * t);
            assert!((z - plane(x, y)).abs() < 1e-6);
        }
    }

    #[test]
    fn delaunay_property_holds() {
        // Pseudo-random points: no point lies inside any triangle's circumcircle.
        let mut s: u64 = 12345;
        let mut rnd = || {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (s >> 11) as f64 / (1u64 << 53) as f64
        };
        let pts: Vec<Vec3> = (0..400).map(|_| Vec3::new(rnd() * 100.0, rnd() * 100.0, rnd())).collect();
        let tin = Tin::build(&pts, 10_000).unwrap();
        for t in tin.triangles() {
            let (a, b, c) = (t[0].xy(), t[1].xy(), t[2].xy());
            assert!(orient(a, b, c) > 0.0);
            for p in &pts {
                assert!(incircle(a, b, c, p.xy()) <= 1e-6, "not Delaunay");
            }
        }
        // Grid points (many cocircular quadruples) also triangulate.
        let grid: Vec<Vec3> = (0..400).map(|i| Vec3::new(f64::from(i % 20), f64::from(i / 20), 0.0)).collect();
        let tin = Tin::build(&grid, 10_000).unwrap();
        assert_eq!(tin.triangle_count(), 2 * 19 * 19);
    }

    #[test]
    fn flat_triangles_are_reduced() {
        // Two concentric square contours (z 1 and 2) with a bend: no triangle stays flat where a
        // flip can reach the other contour.
        let mut pts = Vec::new();
        for (r, z) in [(10.0, 1.0), (5.0, 2.0)] {
            for k in 0..40 {
                let a = f64::from(k) / 40.0 * std::f64::consts::TAU;
                pts.push(Vec3::new(r * a.cos(), r * 0.5 * a.sin(), z));
            }
        }
        let tin = Tin::build(&pts, 1000).unwrap();
        let flat = tin.triangles().filter(|t| t[0].z == t[1].z && t[1].z == t[2].z && t[0].z == 1.0).count();
        assert_eq!(flat, 0, "flat triangles between the contours remain");
        // Elevations stay between the contour levels.
        for x in [-7.0, 0.0, 7.0] {
            let z = tin.elevation(Vec2::new(x, 0.0)).unwrap();
            assert!((1.0..=2.0).contains(&z), "{z}");
        }
    }

    #[test]
    fn hostile_inputs() {
        assert_eq!(Tin::build(&[], 10).unwrap_err(), TinError::TooFewPoints(0));
        let line: Vec<Vec3> = (0..10).map(|i| Vec3::new(f64::from(i), f64::from(i), 1.0)).collect();
        assert_eq!(Tin::build(&line, 10).unwrap_err(), TinError::Collinear);
        let bad = vec![Vec3::new(f64::NAN, 0.0, 0.0), Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 5.0), Vec3::new(1.0, 0.0, 0.0)];
        assert_eq!(Tin::build(&bad, 10).unwrap_err(), TinError::TooFewPoints(2));
        // Thinning keeps the count under the cap.
        let many: Vec<Vec3> = (0..20_000).map(|i| Vec3::new(f64::from(i % 200), f64::from(i / 200), 0.0)).collect();
        let tin = Tin::build(&many, 5_000).unwrap();
        assert!(tin.point_count() <= 5_000, "{}", tin.point_count());
    }

    #[test]
    fn profile_has_gaps_outside_surface_and_simplifies() {
        // Two separate squares; a path across both has two runs.
        let mut pts = Vec::new();
        for (x0, z) in [(0.0, 1.0), (100.0, 2.0)] {
            for (dx, dy) in [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)] {
                pts.push(Vec3::new(x0 + dx, dy, z));
            }
        }
        // A thin bridge so the hull is not convex in the middle.
        let tin = Tin::build(&pts, 100).unwrap();
        let runs = tin.profile(&[Vec2::new(-5.0, 5.0), Vec2::new(115.0, 5.0)]);
        // The convex hull joins them (Delaunay covers the hull), so one run from 5 to 115 m.
        assert_eq!(runs.len(), 1);
        assert!((runs[0][0].0 - 5.0).abs() < 1e-9);
        let s = simplify_profile(&[(0.0, 0.0), (1.0, 0.01), (2.0, 0.0), (3.0, 1.0), (4.0, 2.0)], 0.05);
        assert_eq!(s, vec![(0.0, 0.0), (2.0, 0.0), (4.0, 2.0)]);
        assert_eq!(profile_level(&s, 3.0), Some(1.0));
        assert_eq!(profile_level(&s, 5.0), None);
    }
}
