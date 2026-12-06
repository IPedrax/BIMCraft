//! A scene as one camera sees it: its triangles and edges in a grid of cells on the screen, so what is near a pixel (the
//! corner a picked point snaps to, the edge a dimension measures, the face in front) is found among what lies there, not by
//! projecting every triangle of the model again at every move of the pointer. Made when a camera first asks, and kept while
//! the camera is the same; [`Scene::corner_near`], [`Scene::edge_near`] and the pick behind them ask it.

use std::sync::Arc;

use super::{Camera, NEAR, Scene, render_pool};

/// A cell's side, px.
const CELL: f64 = 32.0;
/// How far past the picture the grid reaches, px: a pick at its edge reaches out that far.
const MARGIN: f64 = 128.0;
/// The most cells one triangle or edge goes in; a bigger one is near every pixel.
const MOST: i64 = 64;
/// Scenes of fewer triangles are looked through whole, which costs less than a grid; in tests every scene has one.
const FEWEST: usize = if cfg!(test) { 1 } else { 4096 };

/// What a camera sees of a scene where: each cell's triangles and edges, by index, and those near every pixel.
pub(crate) struct Screen {
    cam: Camera,
    across: i64,
    down: i64,
    tris: Vec<Vec<u32>>,
    wide_tris: Vec<u32>,
    edges: Vec<Vec<u32>>,
    wide_edges: Vec<u32>,
}

/// Where a box of the screen lies in the grid: its cells, all of them in it; none where it lies off it.
type Cells = [i64; 4];

/// Where one triangle or edge goes: nowhere (it can't show near any pixel of the grid), near every pixel, or in its cells.
enum Place {
    Off,
    Wide,
    In(Cells),
}

impl Screen {
    fn cells(&self, lo: (f64, f64), hi: (f64, f64)) -> Option<Cells> {
        let c = [lo.0, lo.1, hi.0, hi.1].map(|v| ((v + MARGIN) / CELL).floor());
        if !c.iter().all(|v| v.is_finite()) {
            return None;
        }
        let c = c.map(|v| v.clamp(-1.0, 1e9) as i64);
        if c[2] < 0 || c[3] < 0 || c[0] >= self.across || c[1] >= self.down {
            return None;
        }
        Some([c[0].max(0), c[1].max(0), c[2].min(self.across - 1), c[3].min(self.down - 1)])
    }

    /// The box `lo`..`hi` of the screen wholly in the grid: its cells.
    fn inside(&self, lo: (f64, f64), hi: (f64, f64)) -> Option<Cells> {
        let grid = |v: f64, n: i64| v.is_finite() && v + MARGIN >= 0.0 && v + MARGIN < n as f64 * CELL;
        (grid(lo.0, self.across) && grid(hi.0, self.across) && grid(lo.1, self.down) && grid(hi.1, self.down))
            .then(|| self.cells(lo, hi))
            .flatten()
    }

    /// Where something whose corners project to `pts` goes, grown a pixel each way; `behind`, it may lie behind the eye,
    /// where its projection says nothing.
    fn place(&self, pts: &[(f64, f64)], behind: bool) -> Place {
        if behind || pts.iter().any(|p| !p.0.is_finite() || !p.1.is_finite()) {
            return Place::Wide;
        }
        let (mut lo, mut hi) = ((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY));
        for p in pts {
            lo = (lo.0.min(p.0), lo.1.min(p.1));
            hi = (hi.0.max(p.0), hi.1.max(p.1));
        }
        match self.cells((lo.0 - 1.0, lo.1 - 1.0), (hi.0 + 1.0, hi.1 + 1.0)) {
            None => Place::Off,
            Some(c) if (c[2] - c[0] + 1).saturating_mul(c[3] - c[1] + 1) > MOST => Place::Wide,
            Some(c) => Place::In(c),
        }
    }

    fn new(scene: &Scene, cam: Camera) -> Screen {
        let across = ((f64::from(cam.width) + 2.0 * MARGIN) / CELL).ceil() as i64;
        let down = ((f64::from(cam.height) + 2.0 * MARGIN) / CELL).ceil() as i64;
        let cells = usize::try_from(across.saturating_mul(down)).unwrap_or(0);
        let mut screen = Screen {
            cam,
            across,
            down,
            tris: vec![Vec::new(); cells],
            wide_tris: Vec::new(),
            edges: vec![Vec::new(); cells],
            wide_edges: Vec::new(),
        };
        let k = cam.projector();
        let tri = |i: usize| -> Place {
            let Some(t) = scene.tris.get(i) else { return Place::Off };
            let behind = t.p.iter().any(|q| k.ahead(*q) < NEAR);
            screen.place(
                &t.p.map(|q| {
                    let (x, y, _) = k.at(q);
                    (x, y)
                }),
                behind,
            )
        };
        let edges = scene.edges();
        let edge = |i: usize| -> Place {
            let Some((_, [a, b])) = edges.get(i) else { return Place::Off };
            match cam.in_front(*a, *b) {
                None => Place::Off,
                Some(seen) if seen != [*a, *b] => Place::Wide,
                Some(_) => {
                    let ((ax, ay, _), (bx, by, _)) = (k.at(*a), k.at(*b));
                    screen.place(&[(ax, ay), (bx, by)], false)
                }
            }
        };
        let (tri_places, edge_places): (Vec<Place>, Vec<Place>) = match render_pool() {
            Some(pool) => {
                use rayon::prelude::*;
                pool.install(|| {
                    rayon::join(
                        || (0..scene.tris.len()).into_par_iter().map(tri).collect(),
                        || (0..edges.len()).into_par_iter().map(edge).collect(),
                    )
                })
            }
            None => ((0..scene.tris.len()).map(tri).collect(), (0..edges.len()).map(edge).collect()),
        };
        let across = screen.across;
        let fill = |places: Vec<Place>, cells: &mut Vec<Vec<u32>>, wide: &mut Vec<u32>| {
            for (i, place) in places.into_iter().enumerate() {
                let Ok(i) = u32::try_from(i) else { break };
                match place {
                    Place::Off => {}
                    Place::Wide => wide.push(i),
                    Place::In([x0, y0, x1, y1]) => {
                        for y in y0..=y1 {
                            for x in x0..=x1 {
                                if let Some(cell) = usize::try_from(y * across + x).ok().and_then(|c| cells.get_mut(c)) {
                                    cell.push(i);
                                }
                            }
                        }
                    }
                }
            }
        };
        fill(tri_places, &mut screen.tris, &mut screen.wide_tris);
        fill(edge_places, &mut screen.edges, &mut screen.wide_edges);
        screen
    }

    fn near(&self, cells: &[Vec<u32>], wide: &[u32], [x0, y0, x1, y1]: Cells) -> Vec<usize> {
        let mut out: Vec<u32> = wide.to_vec();
        for y in y0..=y1 {
            for x in x0..=x1 {
                if let Some(cell) = usize::try_from(y * self.across + x).ok().and_then(|c| cells.get(c)) {
                    out.extend_from_slice(cell);
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        out.into_iter().map(|i| i as usize).collect()
    }

    /// In order, every triangle that may reach within `reach` px of pixel `at`; none where that reaches past the grid.
    pub(crate) fn tris_near(&self, at: (f64, f64), reach: f64) -> Option<Vec<usize>> {
        let cells = self.inside((at.0 - reach - 1.0, at.1 - reach - 1.0), (at.0 + reach + 1.0, at.1 + reach + 1.0))?;
        Some(self.near(&self.tris, &self.wide_tris, cells))
    }

    /// In order, every edge (of [`Scene::edges`]) that may pass within `reach` px of pixel `at`; none where that reaches past
    /// the grid.
    pub(crate) fn edges_near(&self, at: (f64, f64), reach: f64) -> Option<Vec<usize>> {
        let cells = self.inside((at.0 - reach - 1.0, at.1 - reach - 1.0), (at.0 + reach + 1.0, at.1 + reach + 1.0))?;
        Some(self.near(&self.edges, &self.wide_edges, cells))
    }
}

impl Scene {
    /// The scene as `cam` sees it, in a grid of the screen: made the first time this camera asks, and kept until another
    /// does. None for a scene small enough to look through whole.
    pub(crate) fn screen(&self, cam: &Camera) -> Option<Arc<Screen>> {
        if self.tris.len() < FEWEST {
            return None;
        }
        let mut kept = self.screen.lock().ok()?;
        if let Some(s) = kept.as_ref().filter(|s| s.cam == *cam) {
            return Some(Arc::clone(s));
        }
        let s = Arc::new(Screen::new(self, *cam));
        *kept = Some(Arc::clone(&s));
        Some(s)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Camera, Look, Scene};
    use crate::engine::Session;

    /// Every pixel's corner, edge and face found through the grid is the one found among all of the scene, from far and from
    /// within, in parallel and in perspective, on the house and on a tower.
    #[test]
    fn what_is_near_a_pixel_through_the_grid_is_what_the_whole_scene_has_there() {
        let mut house = Session::new();
        house
            .script(
                r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
                   door {"at": [2000, 0]}
                   window {"at": [8000, 3000]}
                   floor {}
                   wall {"points": [[4000,0],[4000,6000]]}"#,
            )
            .unwrap();
        let tower = crate::sample::tower::tower_on(crate::sample::tower::Plate::SMALL, 1).unwrap();
        let look = Look::default();
        let mut asked = 0;
        // The house at every 7th pixel; the tower, whose twins look through all of it at each, at every 31st.
        for (model, step) in [(&house.model, 7), (&std::sync::Arc::new(tower), 31)] {
            let scene = Scene::new(model);
            let fit = scene.fit(30.0, 25.0, 320, 200);
            let cams = [
                fit,
                Camera { lens: Some(35.0), ..fit },
                Camera { lens: Some(24.0), scale: fit.scale * 6.0, ..fit },
                Camera { azimuth: 200.0, elevation: -10.0, ..fit },
            ];
            for cam in cams {
                let _ = scene.screen(&cam).expect("a scene in tests has a grid");
                for y in (0..200).step_by(step) {
                    for x in (0..320).step_by(step) {
                        let at = (f64::from(x) + 0.3, f64::from(y) + 0.6);
                        assert_eq!(
                            scene.corner_near(&cam, at, 12.0, &look),
                            scene.corner_near_every(&cam, at, 12.0, &look),
                            "corner at {at:?}"
                        );
                        assert_eq!(scene.edge_near(&cam, at, 8.0, &look), scene.edge_near_every(&cam, at, 8.0, &look), "edge at {at:?}");
                        assert_eq!(scene.hit(&cam, at, &look), scene.hit_every(&cam, at, &look), "face at {at:?}");
                        asked += 1;
                    }
                }
            }
        }
        assert!(asked > 1000);
    }
}
