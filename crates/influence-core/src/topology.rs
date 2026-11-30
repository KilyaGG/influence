use std::collections::HashMap;
use std::f32::consts::PI;

use serde::{Deserialize, Serialize};

use crate::types::{TopologyKind, Vec2f};

/// Discrete coordinate on a grid lattice.
///
/// `sub` distinguishes sub-cells within the same `(q, r)` cell (such as up/down triangles).
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Ord, PartialOrd, Serialize, Deserialize)]
pub struct GridCoord {
    pub q: i32,
    pub r: i32,
    pub sub: i32,
}

impl GridCoord {
    pub const fn new(q: i32, r: i32, sub: i32) -> Self {
        Self { q, r, sub }
    }
}

/// Single candidate node produced by a [`GridTopology`].
#[derive(Clone, Debug)]
pub struct LatticeNode {
    pub coord: GridCoord,
    pub pos: Vec2f,
    pub polygon_sides: u8,
    pub polygon_rotation: f32,
    pub halo_sides: u8,
    pub halo_rotation: f32,
    pub neighbors: Vec<GridCoord>,
}

/// Abstraction over regular or custom grid geometries.
///
/// Gameplay logic never relies on coordinate offsets directly — it queries `Cell::neighbors`
/// populated from this topology (plus any dynamic bridges added by generator/mods).
pub trait GridTopology: Send + Sync {
    fn kind(&self) -> TopologyKind;
    fn generate_lattice(&self, radius: u32) -> Vec<LatticeNode>;
    fn normalized_distance(&self, pos: Vec2f, radius: u32) -> f32;

    /// Returns all theoretical lattice neighbor coordinates of `coord`.
    fn neighbor_coords(&self, coord: GridCoord) -> Vec<GridCoord>;

    /// Returns edge-sharing lattice neighbor coordinates for void-hole traversal.
    fn void_neighbor_coords(&self, coord: GridCoord) -> Vec<GridCoord> {
        self.neighbor_coords(coord)
    }
}

/// Returns the topology implementation matching `kind`.
pub fn topology_for(kind: TopologyKind) -> Box<dyn GridTopology> {
    match kind {
        TopologyKind::Hexagonal => Box::new(HexTopology),
        TopologyKind::Square4 => Box::new(SquareTopology { diagonal: false }),
        TopologyKind::Square8 => Box::new(SquareTopology { diagonal: true }),
        TopologyKind::Triangular => Box::new(TriangularTopology),
    }
}

/// Standard 6-neighbor hexagonal lattice matching the classic Influence aesthetic.
pub struct HexTopology;

impl GridTopology for HexTopology {
    fn kind(&self) -> TopologyKind {
        TopologyKind::Hexagonal
    }

    fn neighbor_coords(&self, coord: GridCoord) -> Vec<GridCoord> {
        let dirs = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, -1), (-1, 1)];
        dirs.iter()
            .map(|&(dq, dr)| GridCoord::new(coord.q + dq, coord.r + dr, 0))
            .collect()
    }

    fn generate_lattice(&self, radius: u32) -> Vec<LatticeNode> {
        let r_max = radius as i32;
        let sqrt3_half = 3.0_f32.sqrt() * 0.5;
        let mut nodes = Vec::new();

        for r in -r_max..=r_max {
            let q_min = (-r_max).max(-r - r_max);
            let q_max = r_max.min(-r + r_max);
            for q in q_min..=q_max {
                let x = q as f32 + r as f32 * 0.5;
                let y = r as f32 * sqrt3_half;
                let coord = GridCoord::new(q, r, 0);
                let neighbors = self.neighbor_coords(coord);

                nodes.push(LatticeNode {
                    coord,
                    pos: Vec2f::new(x, y),
                    // Flat-top inner hex: vertices at 0, 60, 120, 180, 240, 300 deg align directly with bridges.
                    polygon_sides: 6,
                    polygon_rotation: 0.0,
                    // Pointy-top outer halo: tiles edge-to-edge across all 6 neighbor directions.
                    halo_sides: 6,
                    halo_rotation: PI / 6.0,
                    neighbors,
                });
            }
        }
        nodes
    }

    fn normalized_distance(&self, pos: Vec2f, radius: u32) -> f32 {
        let r = (radius as f32).max(1.0);
        (pos.length() / r).clamp(0.0, 1.5)
    }
}

/// Square grid supporting either 4 orthogonal neighbors or 8 (orthogonal + diagonal) neighbors.
pub struct SquareTopology {
    pub diagonal: bool,
}

impl GridTopology for SquareTopology {
    fn kind(&self) -> TopologyKind {
        if self.diagonal {
            TopologyKind::Square8
        } else {
            TopologyKind::Square4
        }
    }

    fn neighbor_coords(&self, coord: GridCoord) -> Vec<GridCoord> {
        let ortho = [(1, 0), (-1, 0), (0, 1), (0, -1)];
        let diag = [(1, 1), (1, -1), (-1, 1), (-1, -1)];
        let mut neighbors: Vec<GridCoord> = ortho
            .iter()
            .map(|&(dx, dy)| GridCoord::new(coord.q + dx, coord.r + dy, 0))
            .collect();
        if self.diagonal {
            neighbors.extend(
                diag.iter()
                    .map(|&(dx, dy)| GridCoord::new(coord.q + dx, coord.r + dy, 0)),
            );
        }
        neighbors
    }

    fn void_neighbor_coords(&self, coord: GridCoord) -> Vec<GridCoord> {
        let ortho = [(1, 0), (-1, 0), (0, 1), (0, -1)];
        ortho
            .iter()
            .map(|&(dx, dy)| GridCoord::new(coord.q + dx, coord.r + dy, 0))
            .collect()
    }

    fn generate_lattice(&self, radius: u32) -> Vec<LatticeNode> {
        let r_max = radius as i32;
        let mut nodes = Vec::new();

        for y in -r_max..=r_max {
            for x in -r_max..=r_max {
                let coord = GridCoord::new(x, y, 0);
                let neighbors = self.neighbor_coords(coord);

                let (polygon_sides, polygon_rotation) = if self.diagonal {
                    (8, PI / 8.0)
                } else {
                    (4, PI / 4.0)
                };

                nodes.push(LatticeNode {
                    coord,
                    pos: Vec2f::new(x as f32, y as f32),
                    polygon_sides,
                    polygon_rotation,
                    halo_sides: 4,
                    halo_rotation: PI / 4.0,
                    neighbors,
                });
            }
        }
        nodes
    }

    fn normalized_distance(&self, pos: Vec2f, radius: u32) -> f32 {
        let r = (radius as f32).max(1.0);
        (pos.length() / r).clamp(0.0, 1.5)
    }
}

/// 3-neighbor alternating triangular tiling.
pub struct TriangularTopology;

impl GridTopology for TriangularTopology {
    fn kind(&self) -> TopologyKind {
        TopologyKind::Triangular
    }

    fn neighbor_coords(&self, coord: GridCoord) -> Vec<GridCoord> {
        if coord.sub == 0 {
            vec![
                GridCoord::new(coord.q, coord.r, 1),
                GridCoord::new(coord.q - 1, coord.r, 1),
                GridCoord::new(coord.q, coord.r - 1, 1),
            ]
        } else {
            vec![
                GridCoord::new(coord.q, coord.r, 0),
                GridCoord::new(coord.q + 1, coord.r, 0),
                GridCoord::new(coord.q, coord.r + 1, 0),
            ]
        }
    }

    fn generate_lattice(&self, radius: u32) -> Vec<LatticeNode> {
        // Scale range slightly because triangles are narrower horizontally than hexes.
        let r_max = (radius as i32) + 1;
        let row_h = 3.0_f32.sqrt() * 0.5;
        let mut nodes = Vec::new();

        for r in -r_max..=r_max {
            for q in -r_max..=r_max {
                for sub in [0, 1] {
                    // Position centroids of alternating up (sub=0) and down (sub=1) triangles
                    // in a skewed lattice that fills a roughly circular region.
                    let base_x = (q as f32) * 0.68 + (r as f32) * 0.34;
                    let base_y = (r as f32) * row_h * 0.78;
                    let offset = if sub == 0 {
                        Vec2f::new(0.0, -0.19)
                    } else {
                        Vec2f::new(0.34, 0.19)
                    };
                    let pos = Vec2f::new(base_x + offset.x, base_y + offset.y);
                    if pos.length() > radius as f32 + 0.75 {
                        continue;
                    }

                    let coord = GridCoord::new(q, r, sub);
                    let neighbors = self.neighbor_coords(coord);

                    nodes.push(LatticeNode {
                        coord,
                        pos,
                        polygon_sides: 3,
                        polygon_rotation: if sub == 0 { -PI / 2.0 } else { PI / 2.0 },
                        halo_sides: 3,
                        halo_rotation: if sub == 0 { -PI / 2.0 } else { PI / 2.0 },
                        neighbors,
                    });
                }
            }
        }

        // Keep only symmetric neighbor references within generated bounds
        let present: HashMap<GridCoord, ()> = nodes.iter().map(|n| (n.coord, ())).collect();
        for node in &mut nodes {
            node.neighbors.retain(|c| present.contains_key(c));
        }
        nodes
    }

    fn normalized_distance(&self, pos: Vec2f, radius: u32) -> f32 {
        let r = (radius as f32).max(1.0);
        (pos.length() / r).clamp(0.0, 1.5)
    }
}
