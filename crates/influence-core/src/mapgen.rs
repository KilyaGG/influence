use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::f32::consts::PI;

use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;

use crate::board::Board;
use crate::cell::{Cell, CellKindId, CellRegistry};
use crate::player::{calculate_power_and_cells, calculate_upgrade_points_from_power, Player};
use crate::topology::{topology_for, GridCoord, LatticeNode};
use crate::types::{
    CellId, GameSettings, MapShape, PlayerId, TopologyKind, MAX_MAP_RADIUS, MIN_MAP_RADIUS,
    PLAYER_PALETTE,
};

/// Deterministic 2D Perlin gradient noise with fBm support.
pub struct Perlin2D {
    perm: [u8; 512],
}

impl Perlin2D {
    pub fn new(seed: u64) -> Self {
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        let mut p = [0u8; 256];
        for (i, v) in p.iter_mut().enumerate() {
            *v = i as u8;
        }
        p.shuffle(&mut rng);
        let mut perm = [0u8; 512];
        for i in 0..512 {
            perm[i] = p[i & 255];
        }
        Self { perm }
    }

    #[inline]
    fn fade(t: f32) -> f32 {
        t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
    }

    #[inline]
    fn lerp(a: f32, b: f32, t: f32) -> f32 {
        a + t * (b - a)
    }

    #[inline]
    fn grad(hash: u8, x: f32, y: f32) -> f32 {
        match hash & 7 {
            0 => x + y,
            1 => -x + y,
            2 => x - y,
            3 => -x - y,
            4 => x,
            5 => -x,
            6 => y,
            _ => -y,
        }
    }

    /// Samples normalized 2D noise in `[0.0, 1.0]`.
    pub fn noise(&self, x: f32, y: f32) -> f32 {
        let xi = x.floor() as i32;
        let yi = y.floor() as i32;
        let xf = x - xi as f32;
        let yf = y - yi as f32;

        let x0 = (xi & 255) as usize;
        let y0 = (yi & 255) as usize;

        let u = Self::fade(xf);
        let v = Self::fade(yf);

        let aa = self.perm[self.perm[x0] as usize + y0];
        let ab = self.perm[self.perm[x0] as usize + y0 + 1];
        let ba = self.perm[self.perm[x0 + 1] as usize + y0];
        let bb = self.perm[self.perm[x0 + 1] as usize + y0 + 1];

        let x1 = Self::lerp(Self::grad(aa, xf, yf), Self::grad(ba, xf - 1.0, yf), u);
        let x2 = Self::lerp(
            Self::grad(ab, xf, yf - 1.0),
            Self::grad(bb, xf - 1.0, yf - 1.0),
            u,
        );

        (Self::lerp(x1, x2, v) * 0.7 + 1.0) * 0.5
    }

    /// Multi-octave fractional Brownian motion normalized to `[0.0, 1.0]`.
    pub fn fbm(&self, x: f32, y: f32, octaves: u32, persistence: f32, lacunarity: f32) -> f32 {
        let mut total = 0.0_f32;
        let mut freq = 1.0_f32;
        let mut amp = 1.0_f32;
        let mut norm = 0.0_f32;

        for _ in 0..octaves {
            total += self.noise(x * freq, y * freq) * amp;
            norm += amp;
            amp *= persistence;
            freq *= lacunarity;
        }

        if norm > 0.0 {
            (total / norm).clamp(0.0, 1.0)
        } else {
            0.5
        }
    }
}

/// Procedural map generator with guaranteed graph connectivity and fair spawn placement.
pub struct MapGenerator;

impl MapGenerator {
    /// Generates a full playable match (neutral map + fairly spawned players).
    pub fn generate(settings: &GameSettings, registry: &CellRegistry) -> (Board, Vec<Player>) {
        let settings = settings.clone().clamped();
        let mut board = Self::generate_neutral_board(&settings, registry);
        let players = Self::spawn_players_on_board(&mut board, &settings, registry, settings.seed);
        (board, players)
    }

    /// Generates a connected neutral board without placing any players (used by Map Editor).
    pub fn generate_neutral_board(settings: &GameSettings, registry: &CellRegistry) -> Board {
        let settings = settings.clone().clamped();
        let mut rng = ChaCha8Rng::seed_from_u64(settings.seed);
        if settings.map_shape == MapShape::Islands {
            return generate_islands_board(&settings, registry, &mut rng);
        }
        let topo = topology_for(settings.topology);
        let nodes = topo.generate_lattice(settings.map_radius);

        let coord_to_idx: HashMap<GridCoord, usize> = nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.coord, i))
            .collect();

        // Build adjacency on full candidate lattice for bridge carving.
        let full_adj: Vec<Vec<usize>> = nodes
            .iter()
            .map(|n| {
                n.neighbors
                    .iter()
                    .filter_map(|c| coord_to_idx.get(c).copied())
                    .collect()
            })
            .collect();

        let perlin = Perlin2D::new(settings.seed ^ 0x9E37_79B9_7F4A_7C15);
        let hole_perlin =
            Perlin2D::new(settings.seed.wrapping_mul(6364136223846793005).wrapping_add(1));

        let mut active = vec![false; nodes.len()];
        let radius_f = (settings.map_radius as f32).max(1.0);
        let offset_x = rng.gen_range(-50.0..50.0);
        let offset_y = rng.gen_range(-50.0..50.0);
        let radius_detail_boost = if settings.map_radius > 10 {
            (settings.map_radius as f32 / 10.0).powf(0.45)
        } else {
            1.0
        };
        let noise_scale = (settings.noise.scale_x10 as f32 / 10.0) * radius_detail_boost;
        let octaves = settings.noise.octaves;
        let density_shift = (54.0 - settings.noise.density_pct as f32) * 0.008;

        for (i, node) in nodes.iter().enumerate() {
            let norm_dist = topo.normalized_distance(node.pos, settings.map_radius);
            let nx = node.pos.x / radius_f;
            let ny = node.pos.y / radius_f;

            let keep = match settings.map_shape {
                MapShape::OrganicIsland => {
                    let n = perlin.fbm(
                        nx * noise_scale + offset_x,
                        ny * noise_scale + offset_y,
                        octaves,
                        0.5,
                        2.0,
                    );
                    let falloff = (1.0 - norm_dist.powf(1.65)).max(0.0);
                    n * 0.58 + falloff * 0.52 > (0.50 + density_shift)
                }
                MapShape::RingArchipelago => {
                    let n = perlin.fbm(
                        nx * (noise_scale * 1.12) + offset_x,
                        ny * (noise_scale * 1.12) + offset_y,
                        octaves,
                        0.5,
                        2.1,
                    );
                    let ring_center = 0.62;
                    let ring_band = (1.0 - ((norm_dist - ring_center).abs() / 0.44)).max(0.0);
                    let hole_guard = if norm_dist < 0.22 { 0.0 } else { 1.0 };
                    (n * 0.45 + ring_band * 0.68) * hole_guard > (0.46 + density_shift)
                }
                MapShape::SymmetricalArena => {
                    let sectors = (settings.players_count as f32).max(2.0);
                    let sector_angle = (2.0 * PI) / sectors;
                    let angle = node.pos.y.atan2(node.pos.x).rem_euclid(sector_angle);
                    // Mirror each half-sector so neighbors match smoothly at boundaries.
                    let folded = (angle - sector_angle * 0.5).abs();
                    let r = (nx * nx + ny * ny).sqrt();
                    let sx = r * folded.cos();
                    let sy = r * folded.sin();
                    let n = perlin.fbm(
                        sx * (noise_scale * 1.25) + 11.3,
                        sy * (noise_scale * 1.25) + 7.7,
                        octaves,
                        0.5,
                        2.0,
                    );
                    let band = (1.0 - norm_dist.powf(2.0)).max(0.0);
                    let center_void = if norm_dist < 0.16 { 0.25 } else { 1.0 };
                    (n * 0.48 + band * 0.56) * center_void > (0.44 + density_shift)
                }
                MapShape::Clusters => {
                    let sectors = settings.players_count.max(2);
                    let mut peak = (1.0 - (norm_dist / 0.36).powf(2.0)).max(0.0) * 0.72;
                    for s in 0..sectors {
                        let ang = (s as f32 / sectors as f32) * 2.0 * PI;
                        let cx = ang.cos() * 0.65;
                        let cy = ang.sin() * 0.65;
                        let d = ((nx - cx).powi(2) + (ny - cy).powi(2)).sqrt();
                        peak = peak.max((1.0 - (d / 0.42).powf(2.0)).max(0.0));
                    }
                    let n = perlin.fbm(
                        nx * (noise_scale * 1.18) + offset_x,
                        ny * (noise_scale * 1.18) + offset_y,
                        octaves,
                        0.5,
                        2.0,
                    );
                    peak * 0.7 + n * 0.38 > (0.48 + density_shift)
                }
                MapShape::ClassicCut => {
                    let base = perlin.fbm(
                        nx * noise_scale + offset_x,
                        ny * noise_scale + offset_y,
                        octaves,
                        0.5,
                        2.0,
                    );
                    let edge_cut = (settings.cut_strength as f32) * 0.11;
                    let edge_penalty = (norm_dist - 0.60).max(0.0) * (1.2 + edge_cut);
                    base - edge_penalty > (0.38 + density_shift)
                }
                MapShape::Islands => unreachable!("handled by generate_islands_board"),
            };

            if keep {
                if settings.noise.holes_pct > 0 {
                    let hole = hole_perlin.fbm(
                        nx * (noise_scale * 1.85) + 3.1,
                        ny * (noise_scale * 1.85) + 5.7,
                        2,
                        0.5,
                        2.0,
                    );
                    let cutoff = (settings.noise.holes_pct as f32 / 100.0) * 0.78;
                    active[i] = hole > cutoff || norm_dist < 0.14;
                } else {
                    active[i] = true;
                }
            }
        }

        // Ensure minimum viable cell count for the requested player count.
        let min_viable = (settings.players_count * 6).max(16).min(nodes.len());
        if active.iter().filter(|&&a| a).count() < min_viable {
            for (i, node) in nodes.iter().enumerate() {
                if topo.normalized_distance(node.pos, settings.map_radius) <= 0.85 {
                    active[i] = true;
                }
            }
        }

        // Remove tiny 1-3 cell isolated fragments before bridging main islands.
        prune_small_fragments(&mut active, &full_adj, 4, min_viable);

        // Connect any remaining disconnected islands via shortest lattice paths (MST-style).
        connect_all_components(&mut active, &full_adj);

        // Materialize Board with dense CellIds.
        let mut board = materialize_board(settings.topology, &active, &nodes, &full_adj);

        // Assign cell kinds & initial levels, restricting void-only cells (like Ports) to coastal tiles.
        for idx in 0..board.cells.len() {
            let cid = board.cells[idx].id;
            let touches_void = board.cell_touches_void_with(
                cid,
                board.occupied_coords_cached(),
                topo.as_ref(),
            );
            let kind = registry.pick_random_kind_for_cell(&mut rng, &settings, touches_void);
            let lvl = registry.get(kind.as_str()).initial_level();
            board.cells[idx].kind = kind;
            board.cells[idx].level = lvl;
        }

        board
    }

    /// Generates a full, uncarved neutral lattice board (useful for sculpting from scratch).
    pub fn generate_full_lattice_board(topology: TopologyKind, radius: u32) -> Board {
        let radius = radius.clamp(MIN_MAP_RADIUS, MAX_MAP_RADIUS);
        let topo = topology_for(topology);
        let nodes = topo.generate_lattice(radius);
        let coord_to_idx: HashMap<GridCoord, usize> = nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.coord, i))
            .collect();
        let full_adj: Vec<Vec<usize>> = nodes
            .iter()
            .map(|n| {
                n.neighbors
                    .iter()
                    .filter_map(|c| coord_to_idx.get(c).copied())
                    .collect()
            })
            .collect();
        let active = vec![true; nodes.len()];
        materialize_board(topology, &active, &nodes, &full_adj)
    }

    /// Clears any prior ownership on `board` and places `settings.players_count` players randomly
    /// using fair graph BFS spacing.
    pub fn spawn_players_on_board(
        board: &mut Board,
        settings: &GameSettings,
        registry: &CellRegistry,
        seed: u64,
    ) -> Vec<Player> {
        let settings = settings.clone().clamped();
        for cell in &mut board.cells {
            if cell.owner.is_some() {
                cell.owner = None;
                cell.level = registry.get(cell.kind.as_str()).initial_level();
            }
        }
        let mut rng = ChaCha8Rng::seed_from_u64(seed ^ 0xD1B5_4A32_D192_ED03);
        place_players_fairly(board, &settings, registry, &mut rng)
    }
}

fn generate_islands_board(
    settings: &GameSettings,
    registry: &CellRegistry,
    rng: &mut ChaCha8Rng,
) -> Board {
    let effective_radius = (settings.map_radius + 3).clamp(9, MAX_MAP_RADIUS + 2);
    let topo = topology_for(settings.topology);
    let nodes = topo.generate_lattice(effective_radius);

    let coord_to_idx: HashMap<GridCoord, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.coord, i))
        .collect();

    let full_adj: Vec<Vec<usize>> = nodes
        .iter()
        .map(|n| {
            n.neighbors
                .iter()
                .filter_map(|c| coord_to_idx.get(c).copied())
                .collect()
        })
        .collect();

    let void_adj: Vec<Vec<usize>> = nodes
        .iter()
        .map(|n| {
            topo.void_neighbor_coords(n.coord)
                .into_iter()
                .filter_map(|c| coord_to_idx.get(&c).copied())
                .collect()
        })
        .collect();

    let perlin = Perlin2D::new(settings.seed ^ 0x6A09_E667_F3BC_C908);
    let radius_detail_boost = if settings.map_radius > 10 {
        (settings.map_radius as f32 / 10.0).powf(0.45)
    } else {
        1.0
    };
    let noise_scale = (settings.noise.scale_x10 as f32 / 10.0) * radius_detail_boost;
    let radius_f = (effective_radius as f32).max(1.0);
    let density_scale = (settings.noise.density_pct as f32 / 54.0).clamp(0.65, 1.45);

    let node_noise: Vec<f32> = nodes
        .iter()
        .map(|node| {
            perlin.fbm(
                (node.pos.x / radius_f) * noise_scale + 4.1,
                (node.pos.y / radius_f) * noise_scale + 7.3,
                settings.noise.octaves,
                0.5,
                2.0,
            )
        })
        .collect();

    let target_islands = if effective_radius <= 15 {
        ((effective_radius as usize).saturating_sub(1))
            .max(settings.players_count + 3)
            .clamp(6, 14)
    } else {
        let area_factor = (effective_radius as f32 / 15.0).powi(2);
        let scaled = (14.0 * area_factor).round() as usize;
        scaled.max(settings.players_count + 3).clamp(14, 60)
    };
    let size_scale = if effective_radius > 15 {
        (effective_radius as f32 / 15.0).powf(0.45)
    } else {
        1.0
    };
    let big_island_quota = settings.players_count.max(3).min(target_islands);

    let mut island_of: Vec<Option<usize>> = vec![None; nodes.len()];
    let mut active_land: Vec<usize> = Vec::new();
    let mut created_islands = 0usize;
    let max_seed_void_dist = settings.topology.scale_port_range(4).min(5);
    let mut bfs_dist = vec![u32::MAX; nodes.len()];
    let mut bfs_touched: Vec<usize> = Vec::with_capacity(512);
    let mut bfs_q = VecDeque::with_capacity(512);

    let can_assign = |u: usize, island_id: usize, assigned: &[Option<usize>]| -> bool {
        assigned[u].is_none()
            && full_adj[u]
                .iter()
                .all(|&v| assigned[v].is_none() || assigned[v] == Some(island_id))
    };

    let grow_island = |seed_idx: usize,
                           island_id: usize,
                           target_size: usize,
                           assigned: &mut [Option<usize>],
                           rng: &mut ChaCha8Rng|
     -> Vec<usize> {
        assigned[seed_idx] = Some(island_id);
        let mut members = vec![seed_idx];
        let mut frontier: Vec<usize> = full_adj[seed_idx].clone();

        while members.len() < target_size && !frontier.is_empty() {
            let mut valid_positions = Vec::new();
            for (pos, &cand) in frontier.iter().enumerate() {
                if can_assign(cand, island_id, assigned) {
                    valid_positions.push(pos);
                }
            }
            if valid_positions.is_empty() {
                break;
            }

            let mut best_pos = valid_positions[0];
            let mut best_score = f32::NEG_INFINITY;
            for pos in valid_positions {
                let cand = frontier[pos];
                let p = nodes[cand].pos;
                let n = node_noise[cand];
                let dist_to_seed = p.distance(nodes[seed_idx].pos);
                let compactness = -dist_to_seed * 0.22;
                let score = n + compactness + rng.gen_range(0.0..0.45);
                if score > best_score {
                    best_score = score;
                    best_pos = pos;
                }
            }

            let chosen = frontier.swap_remove(best_pos);
            if !can_assign(chosen, island_id, assigned) {
                continue;
            }
            assigned[chosen] = Some(island_id);
            members.push(chosen);
            for &nbr in &full_adj[chosen] {
                if can_assign(nbr, island_id, assigned) && !frontier.contains(&nbr) {
                    frontier.push(nbr);
                }
            }
        }
        members
    };

    for island_idx in 0..target_islands {
        let is_big = island_idx < big_island_quota || rng.gen_bool(0.45);
        let raw_size = if is_big {
            rng.gen_range(8..=15)
        } else {
            rng.gen_range(3..=6)
        };
        let target_size = ((raw_size as f32 * density_scale * size_scale).round() as usize)
            .clamp(3, (18.0 * size_scale).round() as usize);

        let seed_opt = if created_islands == 0 {
            let mut center_cands: Vec<(usize, f32)> = (0..nodes.len())
                .filter(|&u| can_assign(u, island_idx, &island_of))
                .map(|u| (u, nodes[u].pos.length() + rng.gen_range(0.0..2.5)))
                .collect();
            center_cands.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
            center_cands.first().map(|&(u, _)| u)
        } else {
            // Multi-source BFS over void_adj from all existing land to guarantee port-reachable gaps.
            for &u in &bfs_touched {
                bfs_dist[u] = u32::MAX;
            }
            bfs_touched.clear();
            bfs_q.clear();
            for &u in &active_land {
                bfs_dist[u] = 0;
                bfs_touched.push(u);
                bfs_q.push_back(u);
            }

            let mut near_candidates: Vec<(usize, u32)> = Vec::new();
            while let Some(u) = bfs_q.pop_front() {
                let d = bfs_dist[u];
                if d >= 2 && d <= max_seed_void_dist && can_assign(u, island_idx, &island_of) {
                    near_candidates.push((u, d));
                }
                if d >= max_seed_void_dist {
                    continue;
                }
                for &v in &void_adj[u] {
                    if bfs_dist[v] == u32::MAX {
                        bfs_dist[v] = d + 1;
                        bfs_touched.push(v);
                        bfs_q.push_back(v);
                    }
                }
            }

            let preferred_dist = if settings.topology == TopologyKind::Triangular {
                4
            } else {
                3
            };
            let mut scored_seeds: Vec<(usize, f32)> = Vec::with_capacity(near_candidates.len());
            for (u, d) in near_candidates {
                let gap_pref = -((d as i32 - preferred_dist).abs() as f32) * 1.8;
                let room = full_adj[u]
                    .iter()
                    .filter(|&&v| can_assign(v, island_idx, &island_of))
                    .count() as f32;
                let edge_margin = (1.0 - topo.normalized_distance(nodes[u].pos, effective_radius))
                    .clamp(-0.3, 1.0)
                    * 2.2;
                let score = gap_pref + room * 0.7 + edge_margin + rng.gen_range(0.0..2.6);
                scored_seeds.push((u, score));
            }
            scored_seeds.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            let top = scored_seeds.len().min(6);
            if top == 0 {
                None
            } else {
                Some(scored_seeds[rng.gen_range(0..top)].0)
            }
        };

        let Some(seed_idx) = seed_opt else {
            continue;
        };

        let members = grow_island(seed_idx, island_idx, target_size, &mut island_of, rng);
        if members.len() < 3 {
            for m in members {
                island_of[m] = None;
            }
            continue;
        }
        active_land.extend_from_slice(&members);
        created_islands += 1;
    }

    let active: Vec<bool> = island_of.iter().map(|o| o.is_some()).collect();
    let mut board = materialize_board(settings.topology, &active, &nodes, &full_adj);

    // Assign base non-port cell kinds & initial levels first.
    let mut base_settings = settings.clone();
    base_settings.mods.set("ports", false);
    for cell in &mut board.cells {
        let kind = registry.pick_random_kind_for_cell(rng, &base_settings, false);
        let lvl = registry.get(kind.as_str()).initial_level();
        cell.kind = kind;
        cell.level = lvl;
    }

    // Place at least one coastal Port on every island and ensure full inter-island reachability.
    let port_range = registry
        .get("port")
        .port_range(board.cells.first().unwrap_or(&Cell {
            id: CellId(0),
            coord: GridCoord::new(0, 0, 0),
            pos: crate::types::Vec2f::ZERO,
            polygon_sides: 6,
            polygon_rotation: 0.0,
            halo_sides: 6,
            halo_rotation: 0.0,
            kind: CellKindId::new("port"),
            owner: None,
            level: 0,
            neighbors: Vec::new(),
            custom_data: BTreeMap::new(),
        }))
        .max(4);

    let place_initial_ports = |b: &mut Board| {
        let islands = b.connected_components();
        let mut cell_to_island = vec![0usize; b.cells.len()];
        for (idx, comp) in islands.iter().enumerate() {
            for &cid in comp {
                cell_to_island[cid.0 as usize] = idx;
            }
        }

        for (island_idx, comp) in islands.iter().enumerate() {
            let mut candidates: Vec<(CellId, HashSet<usize>)> = Vec::new();
            for &cid in comp {
                if !b.cell_touches_void_with(cid, b.occupied_coords_cached(), topo.as_ref()) {
                    continue;
                }
                let reached: HashSet<usize> = b
                    .port_reachable_cells_cached(cid, port_range)
                    .iter()
                    .map(|tid| cell_to_island[tid.0 as usize])
                    .filter(|&ti| ti != island_idx)
                    .collect();
                candidates.push((cid, reached));
            }
            candidates.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0)));

            if let Some((best_cid, best_reached)) = candidates.first() {
                let best_cid = *best_cid;
                let second_cid_opt = if comp.len() >= 10 {
                    candidates
                        .iter()
                        .skip(1)
                        .find(|(_, r)| r.iter().any(|ti| !best_reached.contains(ti)))
                        .map(|(cid, _)| *cid)
                } else {
                    None
                };
                if let Some(c) = b.get_mut(best_cid) {
                    c.kind = CellKindId::new("port");
                    c.level = 0;
                }
                if let Some(second_cid) = second_cid_opt {
                    if let Some(c) = b.get_mut(second_cid) {
                        c.kind = CellKindId::new("port");
                        c.level = 0;
                    }
                }
            }
        }
    };

    place_initial_ports(&mut board);

    // Verification & repair loop: guarantee every island reaches at least one neighbor
    // and the whole archipelago is strongly connected via port jumps.
    for _ in 0..32 {
        let (islands, adj) = board.island_reachability(registry);
        if islands.len() <= 1 || Board::is_island_graph_strongly_connected(&adj) {
            break;
        }

        // Repair A: convert a coastal cell on an isolated / one-way island to a Port if it adds a new link.
        let mut cell_to_island = vec![0usize; board.cells.len()];
        for (idx, comp) in islands.iter().enumerate() {
            for &cid in comp {
                cell_to_island[cid.0 as usize] = idx;
            }
        }

        // Compute which islands can reach island 0 and be reached from island 0.
        let reachable_from = |start: usize, graph: &[Vec<usize>]| -> Vec<bool> {
            let mut seen = vec![false; islands.len()];
            let mut q = VecDeque::new();
            seen[start] = true;
            q.push_back(start);
            while let Some(u) = q.pop_front() {
                for &v in &graph[u] {
                    if !seen[v] {
                        seen[v] = true;
                        q.push_back(v);
                    }
                }
            }
            seen
        };
        let mut rev = vec![Vec::new(); islands.len()];
        for (u, nbrs) in adj.iter().enumerate() {
            for &v in nbrs {
                rev[v].push(u);
            }
        }
        let fwd_ok = reachable_from(0, &adj);
        let rev_ok = reachable_from(0, &rev);

        let mut best_upgrade: Option<(CellId, usize)> = None;
        for (island_idx, comp) in islands.iter().enumerate() {
            for &cid in comp {
                let Some(cell) = board.get(cid) else {
                    continue;
                };
                if cell.kind.as_str() == "port"
                    || !board.cell_touches_void_with(cid, board.occupied_coords_cached(), topo.as_ref())
                {
                    continue;
                }
                let mut new_links = 0usize;
                let mut bridges_scc = 0usize;
                for &tid in board.port_reachable_cells_cached(cid, port_range).iter() {
                    let ti = cell_to_island[tid.0 as usize];
                    if ti != island_idx && !adj[island_idx].contains(&ti) {
                        new_links += 1;
                        if (fwd_ok[island_idx] != fwd_ok[ti])
                            || (rev_ok[island_idx] != rev_ok[ti])
                            || adj[island_idx].is_empty()
                        {
                            bridges_scc += 10;
                        }
                    }
                }
                let gain = bridges_scc + new_links;
                if gain > 0 && best_upgrade.is_none_or(|(_, bg)| gain > bg) {
                    best_upgrade = Some((cid, gain));
                }
            }
        }

        if let Some((cid, _)) = best_upgrade {
            if let Some(c) = board.get_mut(cid) {
                c.kind = CellKindId::new("port");
                c.level = 0;
            }
            continue;
        }

        // Repair B: add a small stepping-stone island between a disconnected component and the main group.
        let mut disconnected_comp = None;
        for i in 0..islands.len() {
            if !fwd_ok[i] || !rev_ok[i] || adj[i].is_empty() {
                disconnected_comp = Some(i);
                break;
            }
        }
        let Some(bad_idx) = disconnected_comp else {
            break;
        };

        // Multi-source BFS over full_adj from all lattice nodes in `islands[bad_idx]` to find
        // the shortest lattice path to any other island in O(N).
        let occupied = board.occupied_coords_cached();
        let mut parent = vec![usize::MAX; nodes.len()];
        let mut seen = vec![false; nodes.len()];
        let mut q = VecDeque::new();
        for &cid in &islands[bad_idx] {
            if let Some(cell) = board.get(cid) {
                if let Some(&n_idx) = coord_to_idx.get(&cell.coord) {
                    seen[n_idx] = true;
                    q.push_back(n_idx);
                }
            }
        }

        let mut goal_node = None;
        'bfs_other: while let Some(u) = q.pop_front() {
            for &v in &full_adj[u] {
                if seen[v] {
                    continue;
                }
                seen[v] = true;
                parent[v] = u;
                if let Some(&cid) = occupied.get(&nodes[v].coord) {
                    if cell_to_island[cid.0 as usize] != bad_idx {
                        goal_node = Some(v);
                        break 'bfs_other;
                    }
                } else {
                    q.push_back(v);
                }
            }
        }

        let Some(goal_idx) = goal_node else {
            break;
        };
        let mut path = Vec::new();
        let mut cur = goal_idx;
        while cur != usize::MAX {
            path.push(cur);
            cur = parent[cur];
        }
        let start_idx = *path.last().unwrap_or(&goal_idx);
        let mid_pos = nodes[start_idx].pos.lerp(nodes[goal_idx].pos, 0.5);

        let is_valid_stone = |idx: usize| -> bool {
            !occupied.contains_key(&nodes[idx].coord)
                && !full_adj[idx]
                    .iter()
                    .any(|&n_idx| occupied.contains_key(&nodes[n_idx].coord))
        };

        let mut best_node: Option<(usize, f32)> = None;
        for &p_idx in &path {
            if is_valid_stone(p_idx) {
                let d = nodes[p_idx].pos.distance(mid_pos);
                if best_node.is_none_or(|(_, bd)| d < bd) {
                    best_node = Some((p_idx, d));
                }
            }
        }
        if best_node.is_none() {
            for (idx, node) in nodes.iter().enumerate() {
                if !is_valid_stone(idx) {
                    continue;
                }
                let d = node.pos.distance(mid_pos);
                if best_node.is_none_or(|(_, bd)| d < bd) {
                    best_node = Some((idx, d));
                }
            }
        }

        if let Some((mid_idx, _)) = best_node {
            let mut stone_nodes = vec![mid_idx];
            for &n_idx in &full_adj[mid_idx] {
                if stone_nodes.len() >= 3 {
                    break;
                }
                if is_valid_stone(n_idx) {
                    stone_nodes.push(n_idx);
                }
            }
            let mut new_ids = Vec::with_capacity(stone_nodes.len());
            for (k, &n_idx) in stone_nodes.iter().enumerate() {
                let n = &nodes[n_idx];
                let kind = if k == 0 {
                    CellKindId::new("port")
                } else {
                    CellKindId::new("small")
                };
                let cid = board.push_cell(Cell {
                    id: CellId(0),
                    coord: n.coord,
                    pos: n.pos,
                    polygon_sides: n.polygon_sides,
                    polygon_rotation: n.polygon_rotation,
                    halo_sides: n.halo_sides,
                    halo_rotation: n.halo_rotation,
                    kind,
                    owner: None,
                    level: 0,
                    neighbors: Vec::new(),
                    custom_data: BTreeMap::new(),
                });
                new_ids.push(cid);
            }
            for i in 0..stone_nodes.len() {
                for j in (i + 1)..stone_nodes.len() {
                    if full_adj[stone_nodes[i]].contains(&stone_nodes[j]) {
                        board.add_bridge(new_ids[i], new_ids[j]);
                    }
                }
            }
        } else {
            break;
        }
    }

    board
}

fn find_active_components(active: &[bool], full_adj: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut visited = vec![false; active.len()];
    let mut comps = Vec::new();

    for i in 0..active.len() {
        if !active[i] || visited[i] {
            continue;
        }
        let mut comp = Vec::new();
        let mut q = VecDeque::new();
        visited[i] = true;
        q.push_back(i);

        while let Some(u) = q.pop_front() {
            comp.push(u);
            for &v in &full_adj[u] {
                if active[v] && !visited[v] {
                    visited[v] = true;
                    q.push_back(v);
                }
            }
        }
        comps.push(comp);
    }

    comps
}

fn prune_small_fragments(
    active: &mut [bool],
    full_adj: &[Vec<usize>],
    min_fragment_size: usize,
    min_total_cells: usize,
) {
    let mut total_active: usize = active.iter().filter(|&&a| a).count();
    let comps = find_active_components(active, full_adj);
    if comps.len() <= 1 {
        return;
    }

    for comp in comps {
        if comp.len() < min_fragment_size && total_active - comp.len() >= min_total_cells {
            for idx in comp {
                active[idx] = false;
                total_active -= 1;
            }
        }
    }
}

fn connect_all_components(active: &mut [bool], full_adj: &[Vec<usize>]) {
    let n = active.len();
    let mut parent = vec![usize::MAX; n];
    let mut seen = vec![false; n];
    let mut in_main = vec![false; n];
    let mut q = VecDeque::new();

    loop {
        let mut comps = find_active_components(active, full_adj);
        if comps.len() <= 1 {
            break;
        }
        comps.sort_by_key(|c| std::cmp::Reverse(c.len()));
        let main_comp = &comps[0];

        in_main.fill(false);
        seen.fill(false);
        q.clear();
        for &u in main_comp {
            in_main[u] = true;
            seen[u] = true;
            parent[u] = usize::MAX;
            q.push_back(u);
        }

        // Multi-source BFS from all nodes of `main_comp`: first active non-main node reached
        // yields the shortest lattice bridge in O(N).
        let mut goal = None;
        'bfs: while let Some(u) = q.pop_front() {
            for &v in &full_adj[u] {
                if seen[v] {
                    continue;
                }
                seen[v] = true;
                parent[v] = u;
                if active[v] && !in_main[v] {
                    goal = Some(v);
                    break 'bfs;
                }
                q.push_back(v);
            }
        }

        let Some(goal_idx) = goal else {
            break;
        };
        let mut curr = goal_idx;
        while curr != usize::MAX {
            active[curr] = true;
            curr = parent[curr];
        }
    }
}

fn materialize_board(
    topology: crate::types::TopologyKind,
    active: &[bool],
    nodes: &[LatticeNode],
    full_adj: &[Vec<usize>],
) -> Board {
    let mut lattice_to_cell: Vec<Option<CellId>> = vec![None; nodes.len()];
    let mut cells = Vec::new();

    for (idx, is_active) in active.iter().enumerate() {
        if *is_active {
            let id = CellId(cells.len() as u32);
            lattice_to_cell[idx] = Some(id);
            let n = &nodes[idx];
            cells.push(Cell {
                id,
                coord: n.coord,
                pos: n.pos,
                polygon_sides: n.polygon_sides,
                polygon_rotation: n.polygon_rotation,
                halo_sides: n.halo_sides,
                halo_rotation: n.halo_rotation,
                kind: CellKindId::new("small"),
                owner: None,
                level: 0,
                neighbors: Vec::new(),
                custom_data: BTreeMap::new(),
            });
        }
    }

    for (idx, is_active) in active.iter().enumerate() {
        if !*is_active {
            continue;
        }
        let cid = lattice_to_cell[idx].unwrap();
        let mut nbrs = Vec::new();
        for &n_idx in &full_adj[idx] {
            if let Some(n_cid) = lattice_to_cell[n_idx] {
                if n_cid != cid && !nbrs.contains(&n_cid) {
                    nbrs.push(n_cid);
                }
            }
        }
        cells[cid.0 as usize].neighbors = nbrs;
    }

    Board::new(topology, cells)
}

fn place_players_fairly(
    board: &mut Board,
    settings: &GameSettings,
    registry: &CellRegistry,
    rng: &mut ChaCha8Rng,
) -> Vec<Player> {
    let count = settings.players_count.min(board.len()).max(1);
    let mut players = Vec::with_capacity(count);

    let islands = board.connected_components();
    let mut cell_to_island = vec![0usize; board.len()];
    let mut island_sizes = vec![0usize; islands.len()];
    for (idx, comp) in islands.iter().enumerate() {
        island_sizes[idx] = comp.len();
        for &cid in comp {
            if let Some(slot) = cell_to_island.get_mut(cid.0 as usize) {
                *slot = idx;
            }
        }
    }
    let multi_island = islands.len() >= count;

    let mut candidates: Vec<CellId> = board
        .cells
        .iter()
        .filter(|c| registry.get(c.kind.as_str()).allow_player_spawn() && c.neighbors.len() >= 2)
        .map(|c| c.id)
        .collect();

    if candidates.len() < count {
        candidates = board
            .cells
            .iter()
            .filter(|c| registry.get(c.kind.as_str()).allow_player_spawn())
            .map(|c| c.id)
            .collect();
    }
    if candidates.len() < count {
        candidates = board.cells.iter().map(|c| c.id).collect();
    }

    let mut chosen_spawns: Vec<CellId> = Vec::with_capacity(count);
    let mut used: HashSet<CellId> = HashSet::new();
    let mut used_islands: HashSet<usize> = HashSet::new();

    // First spawn: pick from outer ring of candidates (preferring sizable islands on Islands maps).
    if !candidates.is_empty() {
        let mut scored_first: Vec<(CellId, f32)> = candidates
            .iter()
            .map(|&id| {
                let isl_bonus = if multi_island && island_sizes[cell_to_island[id.0 as usize]] >= 5 {
                    100.0
                } else {
                    0.0
                };
                (id, isl_bonus + board.get(id).unwrap().pos.length())
            })
            .collect();
        scored_first.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        let top_k = (scored_first.len() / 3).max(1);
        let first = scored_first[rng.gen_range(0..top_k)].0;
        chosen_spawns.push(first);
        used.insert(first);
        used_islands.insert(cell_to_island[first.0 as usize]);
    }

    let mut min_dist = vec![u32::MAX; board.len()];
    let mut sum_dist = vec![0u32; board.len()];

    // Subsequent spawns: maximize minimum port-aware graph BFS distance and prefer distinct islands.
    while chosen_spawns.len() < count {
        if let Some(&last_spawn) = chosen_spawns.last() {
            let dm = board.bfs_distances_with_ports(last_spawn, registry);
            let last_pos = board.get(last_spawn).unwrap().pos;
            for (idx, cell) in board.cells.iter().enumerate() {
                let d = dm[idx].unwrap_or_else(|| {
                    (cell.pos.distance(last_pos).round() as u32).max(1)
                });
                min_dist[idx] = min_dist[idx].min(d);
                sum_dist[idx] = sum_dist[idx].saturating_add(d);
            }
        }

        let unused_island_pool: Vec<CellId> = if multi_island {
            candidates
                .iter()
                .copied()
                .filter(|&c| !used.contains(&c) && !used_islands.contains(&cell_to_island[c.0 as usize]))
                .collect()
        } else {
            Vec::new()
        };
        let pool: &[CellId] = if unused_island_pool.is_empty() {
            &candidates
        } else {
            &unused_island_pool
        };

        let mut scored: Vec<(CellId, u32, u32)> = Vec::new();
        for &cand in pool {
            if used.contains(&cand) {
                continue;
            }
            let idx = cand.0 as usize;
            let size_bonus = if multi_island && island_sizes[cell_to_island[idx]] >= 5 {
                2
            } else {
                0
            };
            scored.push((cand, min_dist[idx] + size_bonus, sum_dist[idx]));
        }

        if scored.is_empty() {
            break;
        }

        scored.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.2.cmp(&a.2)));
        let top_n = scored.len().min(3);
        let picked = scored[rng.gen_range(0..top_n)].0;
        chosen_spawns.push(picked);
        used.insert(picked);
        used_islands.insert(cell_to_island[picked.0 as usize]);
    }

    let base_start_lvl = ((4.0 / (0.5 * count as f32)) + (0.12 * settings.map_radius as f32))
        .round()
        .clamp(3.0, 6.0) as u32;
    let bots_count = settings.bots_count.min(count);
    let humans_count = count - bots_count;

    for (idx, &spawn_id) in chosen_spawns.iter().enumerate() {
        let pid = PlayerId(idx as u32 + 1);
        let color = PLAYER_PALETTE[idx % PLAYER_PALETTE.len()];
        let player = if idx < humans_count {
            Player::new(pid, format!("Игрок {}", idx + 1), color)
        } else {
            Player::new_bot(
                pid,
                format!("Бот {}", idx - humans_count + 1),
                color,
                settings.bot_kind.clone(),
            )
        };

        if let Some(cell) = board.get_mut(spawn_id) {
            cell.kind = CellKindId::new("small");
            cell.owner = Some(pid);
            let max_lvl = registry.get("small").max_level(cell);
            cell.level = base_start_lvl.min(max_lvl).max(2);
        }

        // Ensure spawn isn't boxed in by high-level neutral towers (never overwrite void-only ports).
        let neighbors: Vec<CellId> = board.neighbors(spawn_id).to_vec();
        let mut cleared = 0;
        for nid in neighbors {
            if cleared >= 2 {
                break;
            }
            if let Some(nc) = board.get_mut(nid) {
                if registry.get(nc.kind.as_str()).requires_void_adjacency() {
                    continue;
                }
                if nc.owner.is_none() && nc.level > 0 {
                    nc.kind = CellKindId::new("small");
                    nc.level = 0;
                }
                cleared += 1;
            }
        }

        players.push(player);
    }

    for player in &mut players {
        let (power, owned_cells) = calculate_power_and_cells(player.id, board, registry);
        player.power = power;
        player.upgrade_points = calculate_upgrade_points_from_power(power, owned_cells);
    }

    players
}
