use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, OnceLock, RwLock};

use serde::{Deserialize, Serialize};

use crate::cell::{Cell, CellRegistry};
use crate::topology::{topology_for, GridCoord, GridTopology};
use crate::types::{CellId, PlayerId, TopologyKind, Vec2f};

const SPATIAL_CHUNK_SIZE: f32 = 6.0;
const MAX_DENSE_CHUNKS: usize = 4096;

#[derive(Clone, Debug)]
enum SpatialStorage {
    Dense {
        min_cx: i32,
        min_cy: i32,
        cols: usize,
        rows: usize,
        buckets: Vec<Vec<CellId>>,
    },
    Sparse(HashMap<(i32, i32), Vec<CellId>>),
}

#[derive(Clone, Debug)]
struct SpatialGrid {
    chunk_size: f32,
    total_cells: usize,
    storage: SpatialStorage,
}

impl SpatialGrid {
    #[inline]
    fn chunk_of(pos: Vec2f, chunk_size: f32) -> (i32, i32) {
        (
            (pos.x / chunk_size).floor() as i32,
            (pos.y / chunk_size).floor() as i32,
        )
    }

    fn build(cells: &[Cell], chunk_size: f32) -> Self {
        if cells.is_empty() {
            return Self {
                chunk_size,
                total_cells: 0,
                storage: SpatialStorage::Dense {
                    min_cx: 0,
                    min_cy: 0,
                    cols: 0,
                    rows: 0,
                    buckets: Vec::new(),
                },
            };
        }

        let mut min_cx = i32::MAX;
        let mut min_cy = i32::MAX;
        let mut max_cx = i32::MIN;
        let mut max_cy = i32::MIN;
        for c in cells {
            let (cx, cy) = Self::chunk_of(c.pos, chunk_size);
            min_cx = min_cx.min(cx);
            min_cy = min_cy.min(cy);
            max_cx = max_cx.max(cx);
            max_cy = max_cy.max(cy);
        }

        let cols_i = (max_cx as i64 - min_cx as i64 + 1).max(1);
        let rows_i = (max_cy as i64 - min_cy as i64 + 1).max(1);
        let area = cols_i.saturating_mul(rows_i);

        if area <= MAX_DENSE_CHUNKS as i64 {
            let cols = cols_i as usize;
            let rows = rows_i as usize;
            let mut buckets = vec![Vec::new(); cols * rows];
            for c in cells {
                let (cx, cy) = Self::chunk_of(c.pos, chunk_size);
                let idx = (cy - min_cy) as usize * cols + (cx - min_cx) as usize;
                buckets[idx].push(c.id);
            }
            Self {
                chunk_size,
                total_cells: cells.len(),
                storage: SpatialStorage::Dense {
                    min_cx,
                    min_cy,
                    cols,
                    rows,
                    buckets,
                },
            }
        } else {
            let mut map: HashMap<(i32, i32), Vec<CellId>> = HashMap::with_capacity(cells.len());
            for c in cells {
                let key = Self::chunk_of(c.pos, chunk_size);
                map.entry(key).or_default().push(c.id);
            }
            Self {
                chunk_size,
                total_cells: cells.len(),
                storage: SpatialStorage::Sparse(map),
            }
        }
    }

    fn for_each_in_aabb(&self, min: Vec2f, max: Vec2f, mut f: impl FnMut(CellId)) {
        if self.total_cells == 0 || min.x > max.x || min.y > max.y {
            return;
        }
        let (cx0, cy0) = Self::chunk_of(min, self.chunk_size);
        let (cx1, cy1) = Self::chunk_of(max, self.chunk_size);

        match &self.storage {
            SpatialStorage::Dense {
                min_cx,
                min_cy,
                cols,
                rows,
                buckets,
            } => {
                if *cols == 0 || *rows == 0 {
                    return;
                }
                let max_cx = *min_cx + *cols as i32 - 1;
                let max_cy = *min_cy + *rows as i32 - 1;
                let x_start = cx0.max(*min_cx);
                let x_end = cx1.min(max_cx);
                let y_start = cy0.max(*min_cy);
                let y_end = cy1.min(max_cy);
                if x_start > x_end || y_start > y_end {
                    return;
                }
                for cy in y_start..=y_end {
                    let row_off = (cy - *min_cy) as usize * *cols;
                    for cx in x_start..=x_end {
                        let idx = row_off + (cx - *min_cx) as usize;
                        for &cid in &buckets[idx] {
                            f(cid);
                        }
                    }
                }
            }
            SpatialStorage::Sparse(map) => {
                let span_x = (cx1 as i64 - cx0 as i64 + 1).max(0);
                let span_y = (cy1 as i64 - cy0 as i64 + 1).max(0);
                if span_x.saturating_mul(span_y) <= map.len() as i64 {
                    for cy in cy0..=cy1 {
                        for cx in cx0..=cx1 {
                            if let Some(bucket) = map.get(&(cx, cy)) {
                                for &cid in bucket {
                                    f(cid);
                                }
                            }
                        }
                    }
                } else {
                    for (&(cx, cy), bucket) in map {
                        if cx >= cx0 && cx <= cx1 && cy >= cy0 && cy <= cy1 {
                            for &cid in bucket {
                                f(cid);
                            }
                        }
                    }
                }
            }
        }
    }
}

struct BoardGeometryCache {
    edges: Vec<(CellId, CellId)>,
    occupied_coords: HashMap<GridCoord, CellId>,
    bounds: (Vec2f, Vec2f),
    spatial: SpatialGrid,
    port_cache: RwLock<HashMap<(CellId, u32), Arc<[CellId]>>>,
}

impl BoardGeometryCache {
    fn build(board: &Board) -> Self {
        let mut edges = Vec::new();
        let mut occupied_coords = HashMap::with_capacity(board.cells.len());

        let (bounds, _) = if board.cells.is_empty() {
            ((Vec2f::ZERO, Vec2f::ZERO), ())
        } else {
            let mut min_x = f32::INFINITY;
            let mut min_y = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            let mut max_y = f32::NEG_INFINITY;

            for cell in &board.cells {
                occupied_coords.insert(cell.coord, cell.id);
                min_x = min_x.min(cell.pos.x);
                min_y = min_y.min(cell.pos.y);
                max_x = max_x.max(cell.pos.x);
                max_y = max_y.max(cell.pos.y);
                for &n in &cell.neighbors {
                    if cell.id.0 < n.0 {
                        edges.push((cell.id, n));
                    }
                }
            }
            ((Vec2f::new(min_x, min_y), Vec2f::new(max_x, max_y)), ())
        };

        let spatial = SpatialGrid::build(&board.cells, SPATIAL_CHUNK_SIZE);

        Self {
            edges,
            occupied_coords,
            bounds,
            spatial,
            port_cache: RwLock::new(HashMap::new()),
        }
    }
}

#[derive(Default)]
struct BoardCacheSlot(OnceLock<BoardGeometryCache>);

impl Clone for BoardCacheSlot {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl std::fmt::Debug for BoardCacheSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BoardCacheSlot")
            .field("initialized", &self.0.get().is_some())
            .finish()
    }
}

/// Graph-based game board.
///
/// Cells are stored in a dense `Vec<Cell>` indexed directly by `CellId.0 as usize`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Board {
    pub topology: TopologyKind,
    pub cells: Vec<Cell>,
    #[serde(skip)]
    cache: BoardCacheSlot,
}

impl Board {
    pub fn new(topology: TopologyKind, cells: Vec<Cell>) -> Self {
        Self {
            topology,
            cells,
            cache: BoardCacheSlot::default(),
        }
    }

    /// Invalidates all derived geometry, spatial, and port-reachability caches.
    #[inline]
    pub fn invalidate_cache(&mut self) {
        self.cache = BoardCacheSlot::default();
    }

    #[inline]
    fn geometry_cache(&self) -> &BoardGeometryCache {
        self.cache.0.get_or_init(|| BoardGeometryCache::build(self))
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.cells.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    #[inline]
    pub fn get(&self, id: CellId) -> Option<&Cell> {
        self.cells.get(id.0 as usize)
    }

    #[inline]
    pub fn get_mut(&mut self, id: CellId) -> Option<&mut Cell> {
        self.cells.get_mut(id.0 as usize)
    }

    #[inline]
    pub fn neighbors(&self, id: CellId) -> &[CellId] {
        self.get(id)
            .map(|c| c.neighbors.as_slice())
            .unwrap_or(&[])
    }

    pub fn are_neighbors(&self, a: CellId, b: CellId) -> bool {
        self.neighbors(a).contains(&b)
    }

    /// Returns all unique undirected bridges `(a, b)` where `a < b` from the geometry cache.
    #[inline]
    pub fn edges_cached(&self) -> &[(CellId, CellId)] {
        &self.geometry_cache().edges
    }

    /// Returns all unique undirected bridges `(a, b)` where `a < b`.
    pub fn edges(&self) -> Vec<(CellId, CellId)> {
        self.edges_cached().to_vec()
    }

    /// Adds a symmetric bridge between `a` and `b` if both exist and aren't already linked.
    pub fn add_bridge(&mut self, a: CellId, b: CellId) -> bool {
        if a == b || self.get(a).is_none() || self.get(b).is_none() {
            return false;
        }
        let mut changed = false;
        if let Some(ca) = self.get_mut(a) {
            if !ca.neighbors.contains(&b) {
                ca.neighbors.push(b);
                changed = true;
            }
        }
        if let Some(cb) = self.get_mut(b) {
            if !cb.neighbors.contains(&a) {
                cb.neighbors.push(a);
                changed = true;
            }
        }
        if changed {
            self.invalidate_cache();
        }
        changed
    }

    /// Removes the symmetric bridge between `a` and `b`.
    pub fn remove_bridge(&mut self, a: CellId, b: CellId) -> bool {
        let mut changed = false;
        if let Some(ca) = self.get_mut(a) {
            let before = ca.neighbors.len();
            ca.neighbors.retain(|&id| id != b);
            changed |= ca.neighbors.len() != before;
        }
        if let Some(cb) = self.get_mut(b) {
            let before = cb.neighbors.len();
            cb.neighbors.retain(|&id| id != a);
            changed |= cb.neighbors.len() != before;
        }
        if changed {
            self.invalidate_cache();
        }
        changed
    }

    /// Computes world-space axis-aligned bounding box `(min, max)` (cached).
    #[inline]
    pub fn bounds(&self) -> (Vec2f, Vec2f) {
        self.geometry_cache().bounds
    }

    /// Computes world-space axis-aligned bounding box `(min, max)` across all cells owned by `player`.
    pub fn player_bounds(&self, player: PlayerId) -> Option<(Vec2f, Vec2f)> {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut any = false;

        for c in &self.cells {
            if c.owner == Some(player) {
                any = true;
                min_x = min_x.min(c.pos.x);
                min_y = min_y.min(c.pos.y);
                max_x = max_x.max(c.pos.x);
                max_y = max_y.max(c.pos.y);
            }
        }
        any.then(|| (Vec2f::new(min_x, min_y), Vec2f::new(max_x, max_y)))
    }

    /// Returns cached map from every occupied lattice coordinate on this board to its [`CellId`].
    #[inline]
    pub fn occupied_coords_cached(&self) -> &HashMap<GridCoord, CellId> {
        &self.geometry_cache().occupied_coords
    }

    /// Maps every occupied lattice coordinate on this board to its [`CellId`].
    pub fn occupied_coords(&self) -> HashMap<GridCoord, CellId> {
        self.occupied_coords_cached().clone()
    }

    /// Returns `true` if `id` borders at least one empty void coordinate in edge-sharing lattice adjacency.
    pub fn cell_touches_void(&self, id: CellId) -> bool {
        let occupied = self.occupied_coords_cached();
        let topo = topology_for(self.topology);
        self.cell_touches_void_with(id, occupied, topo.as_ref())
    }

    pub fn cell_touches_void_with(
        &self,
        id: CellId,
        occupied: &HashMap<GridCoord, CellId>,
        topo: &dyn GridTopology,
    ) -> bool {
        let Some(cell) = self.get(id) else {
            return false;
        };
        topo.void_neighbor_coords(cell.coord)
            .into_iter()
            .any(|nc| !occupied.contains_key(&nc))
    }

    /// Returns cached sorted [`CellId`]s reachable from `from_id` across adjacent void holes within `base_range`.
    pub fn port_reachable_cells_cached(&self, from_id: CellId, base_range: u32) -> Arc<[CellId]> {
        if base_range == 0 || self.get(from_id).is_none() {
            return Arc::from([]);
        }
        let cache = self.geometry_cache();
        let key = (from_id, base_range);
        if let Ok(guard) = cache.port_cache.read() {
            if let Some(hit) = guard.get(&key) {
                return Arc::clone(hit);
            }
        }
        let topo = topology_for(self.topology);
        let computed = self.port_reachable_cells_with(
            from_id,
            base_range,
            &cache.occupied_coords,
            topo.as_ref(),
        );
        let arc: Arc<[CellId]> = Arc::from(computed);
        if let Ok(mut guard) = cache.port_cache.write() {
            guard.insert(key, Arc::clone(&arc));
        }
        arc
    }

    /// Returns sorted [`CellId`]s reachable from `from_id` across adjacent void holes within `base_range`.
    pub fn port_reachable_cells(&self, from_id: CellId, base_range: u32) -> Vec<CellId> {
        self.port_reachable_cells_cached(from_id, base_range).to_vec()
    }

    pub fn port_reachable_cells_with(
        &self,
        from_id: CellId,
        base_range: u32,
        occupied: &HashMap<GridCoord, CellId>,
        topo: &dyn GridTopology,
    ) -> Vec<CellId> {
        if base_range == 0 {
            return Vec::new();
        }
        let Some(from_cell) = self.get(from_id) else {
            return Vec::new();
        };

        let max_steps = self.topology.scale_port_range(base_range);
        let mut visited_void: HashSet<GridCoord> = HashSet::new();
        let mut queue: VecDeque<(GridCoord, u32)> = VecDeque::new();
        let mut reachable: HashSet<CellId> = HashSet::new();

        for nc in topo.void_neighbor_coords(from_cell.coord) {
            if !occupied.contains_key(&nc) && visited_void.insert(nc) {
                queue.push_back((nc, 1));
            }
        }

        while let Some((v_coord, steps)) = queue.pop_front() {
            for nc in topo.void_neighbor_coords(v_coord) {
                if let Some(&target_id) = occupied.get(&nc) {
                    if target_id != from_id && !self.are_neighbors(from_id, target_id) {
                        reachable.insert(target_id);
                    }
                } else if steps < max_steps && visited_void.insert(nc) {
                    queue.push_back((nc, steps + 1));
                }
            }
        }

        let mut out: Vec<CellId> = reachable.into_iter().collect();
        out.sort_unstable();
        out
    }

    /// Collects all [`CellId`]s whose world-space center lies inside `[min, max]` using the spatial index.
    pub fn query_aabb(&self, min: Vec2f, max: Vec2f, out: &mut Vec<CellId>) {
        out.clear();
        let cache = self.geometry_cache();
        cache.spatial.for_each_in_aabb(min, max, |cid| {
            let p = self.cells[cid.0 as usize].pos;
            if p.x >= min.x && p.x <= max.x && p.y >= min.y && p.y <= max.y {
                out.push(cid);
            }
        });
    }

    /// Picks the closest cell within `hit_radius` of `world_pos`.
    pub fn find_cell_at(&self, world_pos: Vec2f, hit_radius: f32) -> Option<CellId> {
        if hit_radius < 0.0 || self.cells.is_empty() {
            return None;
        }
        let max_sq = hit_radius * hit_radius;
        let min = Vec2f::new(world_pos.x - hit_radius, world_pos.y - hit_radius);
        let max = Vec2f::new(world_pos.x + hit_radius, world_pos.y + hit_radius);
        let cache = self.geometry_cache();
        let mut best: Option<(CellId, f32)> = None;
        cache.spatial.for_each_in_aabb(min, max, |cid| {
            let cell = &self.cells[cid.0 as usize];
            let d_sq = (cell.pos - world_pos).length_sq();
            if d_sq <= max_sq {
                match best {
                    None => best = Some((cid, d_sq)),
                    Some((best_id, best_sq))
                        if d_sq < best_sq || (d_sq == best_sq && cid.0 < best_id.0) =>
                    {
                        best = Some((cid, d_sq))
                    }
                    _ => {}
                }
            }
        });
        best.map(|(id, _)| id)
    }

    /// Computes shortest graph hop distances from `start` to every cell.
    pub fn bfs_distances(&self, start: CellId) -> Vec<Option<u32>> {
        let mut dist = vec![None; self.cells.len()];
        if self.get(start).is_none() {
            return dist;
        }
        let mut queue = VecDeque::new();
        dist[start.0 as usize] = Some(0);
        queue.push_back(start);

        while let Some(curr) = queue.pop_front() {
            let d = dist[curr.0 as usize].unwrap_or(0);
            for &next in self.neighbors(curr) {
                let idx = next.0 as usize;
                if idx < dist.len() && dist[idx].is_none() {
                    dist[idx] = Some(d + 1);
                    queue.push_back(next);
                }
            }
        }
        dist
    }

    /// Computes shortest graph hop distances from `start` to every cell, including port void jumps.
    pub fn bfs_distances_with_ports(
        &self,
        start: CellId,
        registry: &CellRegistry,
    ) -> Vec<Option<u32>> {
        let mut dist = vec![None; self.cells.len()];
        if self.get(start).is_none() {
            return dist;
        }
        let mut queue = VecDeque::new();
        dist[start.0 as usize] = Some(0);
        queue.push_back(start);

        while let Some(curr) = queue.pop_front() {
            let d = dist[curr.0 as usize].unwrap_or(0);
            for &next in self.neighbors(curr) {
                let idx = next.0 as usize;
                if idx < dist.len() && dist[idx].is_none() {
                    dist[idx] = Some(d + 1);
                    queue.push_back(next);
                }
            }
            if let Some(cell) = self.get(curr) {
                let port_range = registry.get(cell.kind.as_str()).port_range(cell);
                if port_range > 0 {
                    for &next in self.port_reachable_cells_cached(curr, port_range).iter() {
                        let idx = next.0 as usize;
                        if idx < dist.len() && dist[idx].is_none() {
                            dist[idx] = Some(d + 1);
                            queue.push_back(next);
                        }
                    }
                }
            }
        }
        dist
    }

    /// Computes land islands (`connected_components`) and directed port reachability adjacency
    /// between distinct islands.
    pub fn island_reachability(
        &self,
        registry: &CellRegistry,
    ) -> (Vec<Vec<CellId>>, Vec<Vec<usize>>) {
        let islands = self.connected_components();
        let mut cell_to_island = vec![0usize; self.cells.len()];
        for (idx, comp) in islands.iter().enumerate() {
            for &cid in comp {
                if let Some(slot) = cell_to_island.get_mut(cid.0 as usize) {
                    *slot = idx;
                }
            }
        }

        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); islands.len()];

        for (island_idx, comp) in islands.iter().enumerate() {
            let mut targets = HashSet::new();
            for &cid in comp {
                if let Some(cell) = self.get(cid) {
                    let port_range = registry.get(cell.kind.as_str()).port_range(cell);
                    if port_range > 0 {
                        for &target in self.port_reachable_cells_cached(cid, port_range).iter() {
                            let target_island = cell_to_island[target.0 as usize];
                            if target_island != island_idx {
                                targets.insert(target_island);
                            }
                        }
                    }
                }
            }
            let mut sorted: Vec<usize> = targets.into_iter().collect();
            sorted.sort_unstable();
            adj[island_idx] = sorted;
        }

        (islands, adj)
    }

    /// Returns `true` if a precomputed directed island graph is strongly connected.
    pub fn is_island_graph_strongly_connected(adj: &[Vec<usize>]) -> bool {
        let n = adj.len();
        if n <= 1 {
            return true;
        }
        if adj.iter().any(|neighbors| neighbors.is_empty()) {
            return false;
        }

        let bfs_all = |graph: &[Vec<usize>]| -> bool {
            let mut seen = vec![false; n];
            let mut q = VecDeque::new();
            seen[0] = true;
            q.push_back(0);
            let mut count = 1usize;
            while let Some(u) = q.pop_front() {
                for &v in &graph[u] {
                    if !seen[v] {
                        seen[v] = true;
                        count += 1;
                        q.push_back(v);
                    }
                }
            }
            count == n
        };

        if !bfs_all(adj) {
            return false;
        }

        let mut rev = vec![Vec::new(); n];
        for (u, neighbors) in adj.iter().enumerate() {
            for &v in neighbors {
                rev[v].push(u);
            }
        }
        bfs_all(&rev)
    }

    /// Returns `true` if every island can reach and be reached from every other island via ports.
    pub fn islands_strongly_connected(&self, registry: &CellRegistry) -> bool {
        let (_, adj) = self.island_reachability(registry);
        Self::is_island_graph_strongly_connected(&adj)
    }

    /// Finds all connected components in the cell graph.
    pub fn connected_components(&self) -> Vec<Vec<CellId>> {
        let mut visited = vec![false; self.cells.len()];
        let mut components = Vec::new();

        for idx in 0..self.cells.len() {
            if visited[idx] {
                continue;
            }
            let start = CellId(idx as u32);
            let mut comp = Vec::new();
            let mut queue = VecDeque::new();
            visited[idx] = true;
            queue.push_back(start);

            while let Some(curr) = queue.pop_front() {
                comp.push(curr);
                for &next in self.neighbors(curr) {
                    let n_idx = next.0 as usize;
                    if n_idx < visited.len() && !visited[n_idx] {
                        visited[n_idx] = true;
                        queue.push_back(next);
                    }
                }
            }
            components.push(comp);
        }

        components
    }

    /// Computes all cells visible to `player` based on owned cells' `visibility_radius`
    /// and port void-jump targets.
    pub fn compute_visibility(&self, player: PlayerId, registry: &CellRegistry) -> HashSet<CellId> {
        let mut visible = HashSet::new();
        let mut queue: VecDeque<(CellId, u32)> = VecDeque::new();
        let mut best_remaining: Vec<i32> = vec![-1; self.cells.len()];
        let mut port_sources: Vec<(CellId, u32)> = Vec::new();

        for cell in &self.cells {
            if cell.owner == Some(player) {
                let beh = registry.get(cell.kind.as_str());
                let radius = beh.visibility_radius(cell);
                visible.insert(cell.id);
                if let Some(slot) = best_remaining.get_mut(cell.id.0 as usize) {
                    *slot = (*slot).max(radius as i32);
                }
                if radius > 0 {
                    queue.push_back((cell.id, radius));
                }
                let p_range = beh.port_range(cell);
                if p_range > 0 {
                    port_sources.push((cell.id, p_range));
                }
            }
        }

        while let Some((curr, rem)) = queue.pop_front() {
            if rem == 0 {
                continue;
            }
            let next_rem = rem - 1;
            let next_rem_i = next_rem as i32;
            for &next in self.neighbors(curr) {
                visible.insert(next);
                let idx = next.0 as usize;
                if idx < best_remaining.len() && next_rem_i > best_remaining[idx] {
                    best_remaining[idx] = next_rem_i;
                    if next_rem > 0 {
                        queue.push_back((next, next_rem));
                    }
                }
            }
        }

        for (cid, p_range) in port_sources {
            for &target in self.port_reachable_cells_cached(cid, p_range).iter() {
                visible.insert(target);
            }
        }

        visible
    }

    /// Removes cells failing `keep` predicate and cleanly re-indexes `CellId`s and neighbor lists.
    pub fn retain_cells<F>(&mut self, mut keep: F)
    where
        F: FnMut(&Cell) -> bool,
    {
        let mut old_to_new: Vec<Option<CellId>> = vec![None; self.cells.len()];
        let mut new_cells = Vec::new();

        for (old_idx, cell) in self.cells.iter().enumerate() {
            if keep(cell) {
                let new_id = CellId(new_cells.len() as u32);
                old_to_new[old_idx] = Some(new_id);
                let mut cloned = cell.clone();
                cloned.id = new_id;
                new_cells.push(cloned);
            }
        }

        for cell in &mut new_cells {
            let mut updated_neighbors = Vec::with_capacity(cell.neighbors.len());
            for old_n in &cell.neighbors {
                if let Some(Some(new_n)) = old_to_new.get(old_n.0 as usize) {
                    if *new_n != cell.id && !updated_neighbors.contains(new_n) {
                        updated_neighbors.push(*new_n);
                    }
                }
            }
            cell.neighbors = updated_neighbors;
        }

        self.cells = new_cells;
        self.invalidate_cache();
    }

    /// Appends a new cell and returns its assigned [`CellId`].
    pub fn push_cell(&mut self, mut cell: Cell) -> CellId {
        let id = CellId(self.cells.len() as u32);
        cell.id = id;
        self.cells.push(cell);
        self.invalidate_cache();
        id
    }
}
