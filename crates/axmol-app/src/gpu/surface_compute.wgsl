struct SurfaceParams {
    origin_spacing: vec4f,
    cells: vec4u,
    bins: vec4u,
    ses: vec4f,
    gaussian: vec4f,
    volume_spacing: vec4f,
    incremental: vec4u,
}

struct SurfaceAtom {
    center_radius: vec4f,
    owner: u32,
    padding0: u32,
    padding1: u32,
    padding2: u32,
}

struct FieldSample {
    distance: f32,
    atom: u32,
}

struct SurfaceVertex {
    position: array<f32, 3>,
    normal: array<u32, 2>,
    owner: u32,
    color_owner: u32,
    color_neighbor: u32,
    cell: u32,
}

struct MeshControl {
    draw_vertex_count: atomic<u32>,
    instance_count: u32,
    first_vertex: u32,
    first_instance: u32,
    raw_vertex_count: atomic<u32>,
    overflow: atomic<u32>,
    reserved0: u32,
    reserved1: u32,
}

@group(0) @binding(0) var<uniform> params: SurfaceParams;
@group(0) @binding(1) var<storage, read> atoms: array<SurfaceAtom>;
@group(0) @binding(2) var<storage, read> bin_offsets: array<u32>;
@group(0) @binding(3) var<storage, read> bin_atoms: array<u32>;
@group(0) @binding(4) var<storage, read_write> field: array<FieldSample>;
@group(0) @binding(5) var<storage, read_write> mesh: MeshControl;
@group(0) @binding(6) var<storage, read_write> vertices: array<SurfaceVertex>;
@group(0) @binding(7) var<storage, read> ses_grid: array<u32>;
@group(0) @binding(8) var<storage, read> ses_seeds: array<vec4f>;
@group(0) @binding(9) var<storage, read> previous_vertices: array<SurfaceVertex>;

const CUBE_CORNERS: array<vec3u, 8> = array<vec3u, 8>(
    vec3u(0u, 0u, 0u), vec3u(1u, 0u, 0u), vec3u(1u, 1u, 0u), vec3u(0u, 1u, 0u),
    vec3u(0u, 0u, 1u), vec3u(1u, 0u, 1u), vec3u(1u, 1u, 1u), vec3u(0u, 1u, 1u)
);

// A fixed Freudenthal split uses the same diagonals on each shared cube face.
const CUBE_TETRAHEDRA: array<vec4u, 6> = array<vec4u, 6>(
    vec4u(0u, 5u, 1u, 6u), vec4u(0u, 1u, 2u, 6u), vec4u(0u, 2u, 3u, 6u),
    vec4u(0u, 3u, 7u, 6u), vec4u(0u, 7u, 4u, 6u), vec4u(0u, 4u, 5u, 6u)
);

fn flatten_point(point: vec3u, point_dims: vec3u) -> u32 {
    return (point.z * point_dims.y + point.y) * point_dims.x + point.x;
}

fn field_index(point: vec3u, point_dims: vec3u) -> u32 {
    return flatten_point(point, point_dims);
}

fn point_coordinate(index: u32, point_dims: vec3u) -> vec3u {
    return vec3u(
        index % point_dims.x,
        (index / point_dims.x) % point_dims.y,
        index / (point_dims.x * point_dims.y)
    );
}

fn point_bin(point: vec3u) -> u32 {
    let bin_coord = min(point / params.bins.w, params.bins.xyz - vec3u(1u));
    return flatten_point(bin_coord, params.bins.xyz);
}

fn bin_count() -> u32 {
    return params.bins.x * params.bins.y * params.bins.z;
}

fn sparse_point(invocation: u32, first_bin: u32) -> vec3u {
    let width = params.bins.w;
    let points = width * width * width;
    let bin = bin_offsets[first_bin + invocation / points];
    return point_coordinate(bin, params.bins.xyz) * width
        + point_coordinate(invocation % points, vec3u(width));
}

fn field_point(invocation: u32, dims: vec3u) -> vec3u {
    if params.incremental.x == 0u {
        return point_coordinate(invocation, dims);
    }
    return sparse_point(invocation, bin_count() + 1u);
}

// Packed candidate indices keep the signed field at eight bytes per point.
// Very large geometry retains full-width indices and uses the edge's two owners.
fn packed_candidates(owner: u32, neighbor: u32) -> u32 {
    return select(owner, owner | (neighbor << 16u), params.cells.w != 0u);
}

fn primary_atom(sample: FieldSample) -> u32 {
    return select(sample.atom, sample.atom & 0xffffu, params.cells.w != 0u);
}

fn secondary_atom(sample: FieldSample) -> u32 {
    return select(sample.atom, sample.atom >> 16u, params.cells.w != 0u);
}

fn sample_expanded(point: vec3u) -> FieldSample {
    let bin_index = point_bin(point);
    let start = bin_offsets[bin_index];
    let finish = bin_offsets[bin_index + 1u];
    let world = params.origin_spacing.xyz + vec3f(point) * params.origin_spacing.w;

    let limit = params.origin_spacing.w * 2.0;
    var best_distance = limit;
    var best_atom = 0u;
    var next_distance = limit;
    var next_atom = 0xffffffffu;
    for (var candidate = start; candidate < finish; candidate += 1u) {
        let atom_index = bin_atoms[candidate];
        let atom = atoms[atom_index];
        let signed_distance = distance(world, atom.center_radius.xyz) - atom.center_radius.w;
        if signed_distance < best_distance {
            next_distance = best_distance;
            next_atom = select(best_atom, 0xffffffffu, best_distance == limit);
            best_distance = signed_distance;
            best_atom = atom_index;
        } else if signed_distance < next_distance {
            next_distance = signed_distance;
            next_atom = atom_index;
        }
    }
    return FieldSample(best_distance, packed_candidates(best_atom, select(next_atom, best_atom, next_atom == 0xffffffffu)));
}

fn sample_gaussian(point: vec3u) -> FieldSample {
    let bin = point_bin(point);
    let world = params.origin_spacing.xyz + vec3f(point) * params.origin_spacing.w;
    let cutoff = exp(-8.0);
    var density = 0.0;
    var strongest = 0.0;
    var owner = 0u;
    var next_strongest = 0.0;
    var neighbor = 0xffffffffu;
    for (var candidate = bin_offsets[bin]; candidate < bin_offsets[bin + 1u]; candidate += 1u) {
        let atom_index = bin_atoms[candidate];
        let atom = atoms[atom_index];
        let delta = (world - atom.center_radius.xyz) / (atom.center_radius.w * params.gaussian.x);
        let distance_squared = dot(delta, delta);
        if distance_squared < 16.0 {
            let contribution = (exp(-0.5 * distance_squared) - cutoff) / (1.0 - cutoff);
            density += contribution;
            if contribution > strongest {
                next_strongest = strongest;
                neighbor = select(owner, 0xffffffffu, strongest == 0.0);
                strongest = contribution;
                owner = atom_index;
            } else if contribution > next_strongest {
                next_strongest = contribution;
                neighbor = atom_index;
            }
        }
    }
    return FieldSample(params.gaussian.y - density, packed_candidates(owner, select(neighbor, owner, neighbor == 0xffffffffu)));
}

fn assembly_distance(value: f32, index: u32) -> f32 {
    if value == 0.0 {
        let tie_offset = params.origin_spacing.w * 1e-4;
        return select(tie_offset, -tie_offset, (index & 1u) == 0u);
    }
    return value;
}

@compute @workgroup_size(64)
fn main_field(@builtin(global_invocation_id) global_id: vec3u) {
    let dims = params.cells.xyz + vec3u(1u);
    let point = field_point(global_id.x, dims);
    if any(point >= dims) {
        return;
    }
    let index = field_index(point, dims);
    var sample: FieldSample;
    if params.gaussian.x > 0.0 {
        sample = sample_gaussian(point);
    } else {
        sample = sample_expanded(point);
    }
    field[index] = FieldSample(assembly_distance(sample.distance, index), sample.atom);
}

fn ses_distance(point: vec3u, index: u32, count: u32, expanded: f32) -> f32 {
    let probe = params.ses.x;
    let spacing = params.origin_spacing.w;
    let vdw = expanded + probe;
    if (ses_grid[index / 32u] & (1u << (index % 32u))) != 0u {
        return vdw;
    }
    // Well inside an atom, the atom itself excludes the probe. The narrow
    // band retains one grid layer for surface normals.
    if vdw < -2.0 * spacing {
        return vdw;
    }
    let radius = probe / spacing + 2.0;
    // Bins follow the lower edge endpoint, which can be one cell before a seed.
    let reach = vec3i(i32(ceil(radius)) + 1);
    let bin_width = i32(params.bins.w);
    let last_bin = vec3i(params.bins.xyz) - vec3i(1);
    let lo = max(vec3i(point) - reach, vec3i(0)) / bin_width;
    let hi = min((vec3i(point) + reach) / bin_width, last_bin);
    let offsets = (count + 31u) / 32u;
    var closest = radius * radius;
    for (var z = lo.z; z <= hi.z; z += 1) {
        for (var y = lo.y; y <= hi.y; y += 1) {
            for (var x = lo.x; x <= hi.x; x += 1) {
                let bin = flatten_point(vec3u(u32(x), u32(y), u32(z)), params.bins.xyz);
                let end = ses_grid[offsets + bin + 1u];
                for (var seed = ses_grid[offsets + bin]; seed < end; seed += 1u) {
                    let delta = vec3f(point) - ses_seeds[seed].xyz;
                    closest = min(closest, dot(delta, delta));
                }
            }
        }
    }
    return min(vdw, probe - sqrt(closest) * spacing);
}

@compute @workgroup_size(64)
fn main_ses(@builtin(global_invocation_id) global_id: vec3u) {
    let dims = params.cells.xyz + vec3u(1u);
    let count = dims.x * dims.y * dims.z;
    let point = field_point(global_id.x, dims);
    if any(point >= dims) {
        return;
    }
    let index = field_index(point, dims);
    let sample = sample_expanded(point);
    let value = ses_distance(point, index, count, sample.distance);
    field[index] = FieldSample(assembly_distance(value, index), sample.atom);
}

struct ColorBlend {
    neighbor: u32,
    weight: f32,
}

struct EdgeVertex {
    position: vec3f,
    atom: u32,
    normal: vec3f,
    blend: ColorBlend,
}

fn field_gradient(point: vec3u, dims: vec3u) -> vec3f {
    var gradient = vec3f(0.0);
    for (var axis = 0u; axis < 3u; axis += 1u) {
        var lo = point;
        var hi = point;
        lo[axis] = max(point[axis], 1u) - 1u;
        hi[axis] = min(point[axis] + 1u, dims[axis] - 1u);
        gradient[axis] = field[field_index(hi, dims)].distance - field[field_index(lo, dims)].distance;
        if params.volume_spacing.w > 0.0 {
            let spacing = params.volume_spacing.xyz;
            let shortest = min(spacing.x, min(spacing.y, spacing.z));
            gradient[axis] *= (shortest / spacing[axis]) / f32(hi[axis] - lo[axis]);
        }
    }
    return gradient;
}

fn interpolate_edge(first_point: vec3u, second_point: vec3u, point_dims: vec3u) -> EdgeVertex {
    var point_a = first_point;
    var point_b = second_point;
    if field_index(point_a, point_dims) > field_index(point_b, point_dims) {
        let swap = point_a;
        point_a = point_b;
        point_b = swap;
    }
    let first = field[field_index(point_a, point_dims)];
    let second = field[field_index(point_b, point_dims)];
    let difference = second.distance - first.distance;
    var fraction = 0.5;
    let min_difference = select(1e-7, 0.0, params.volume_spacing.w > 0.0);
    if abs(difference) > min_difference {
        fraction = clamp(-first.distance / difference, 0.0, 1.0);
    }
    let spacing = select(vec3f(params.origin_spacing.w), params.volume_spacing.xyz, params.volume_spacing.w > 0.0);
    let first_world = params.origin_spacing.xyz + vec3f(point_a) * spacing;
    let second_world = params.origin_spacing.xyz + vec3f(point_b) * spacing;
    let atom_index = select(primary_atom(second), primary_atom(first), first.distance < 0.0);
    let world = mix(first_world, second_world, fraction);
    // Interpolate the field gradient across the edge so lighting is independent
    // of which atom owns the vertex.
    var direction = mix(field_gradient(point_a, point_dims), field_gradient(point_b, point_dims), fraction);
    if params.volume_spacing.w > 0.0 {
        let largest = max(abs(direction.x), max(abs(direction.y), abs(direction.z)));
        if largest > 0.0 {
            direction /= largest;
        }
    } else if dot(direction, direction) <= 1e-12 {
        direction = world - atoms[atom_index].center_radius.xyz;
    }
    var normal = vec3f(0.0, 0.0, 1.0);
    if dot(direction, direction) > 1e-14 {
        normal = normalize(direction);
    }
    var blend = ColorBlend(0xffffffffu, 0.0);
    if params.volume_spacing.w == 0.0 {
        let candidates = vec4u(primary_atom(first), primary_atom(second), secondary_atom(first), secondary_atom(second));
        blend = surface_color_blend(world, atom_index, candidates);
    }
    return EdgeVertex(world, atom_index, normal, blend);
}

fn boundary_distance(point: vec3f, atom: vec4f) -> f32 {
    let radial = distance(point, atom.xyz);
    if params.gaussian.x > 0.0 {
        return radial / atom.w;
    }
    return radial - atom.w;
}

fn surface_color_blend(point: vec3f, owner: u32, candidates: vec4u) -> ColorBlend {
    let own_atom = atoms[owner];
    if all(candidates == vec4u(owner)) {
        return ColorBlend(own_atom.owner, 0.0);
    }
    let owner_atom = own_atom.center_radius;
    let own = boundary_distance(point, owner_atom);
    let width = select(0.8, 0.8 / owner_atom.w, params.gaussian.x > 0.0);
    var best = own + width;
    var neighbor = owner;
    for (var i = 0u; i < 4u; i++) {
        let candidate = candidates[i];
        if candidate != owner {
            let signed = boundary_distance(point, atoms[candidate].center_radius);
            if signed < best {
                best = signed;
                neighbor = candidate;
            }
        }
    }
    let weight = 0.5 * (1.0 - smoothstep(0.0, width, best - own));
    return ColorBlend(atoms[neighbor].owner, weight);
}

fn write_vertex(index: u32, vertex: EdgeVertex, triangle_owner: u32, cell: u32) {
    var owner = 0xffffffffu;
    var color_owner = 0xffffffffu;
    if params.volume_spacing.w == 0.0 {
        owner = atoms[triangle_owner].owner;
        // Shared edges supply the same color to both triangles, independent of picking.
        color_owner = atoms[vertex.atom].owner;
    }
    vertices[index] = SurfaceVertex(
        array(vertex.position.x, vertex.position.y, vertex.position.z),
        array(pack2x16snorm(vertex.normal.xy), pack2x16snorm(vec2f(vertex.normal.z, vertex.blend.weight))),
        owner,
        color_owner,
        vertex.blend.neighbor,
        cell,
    );
}

fn reserve_triangle() -> u32 {
    let base = atomicAdd(&mesh.raw_vertex_count, 3u);
    let capacity = arrayLength(&vertices);
    if base <= capacity && capacity - base >= 3u {
        return base;
    }
    atomicStore(&mesh.overflow, 1u);
    return 0xffffffffu;
}

fn emit_triangle(first: EdgeVertex, second: EdgeVertex, third: EdgeVertex, cell: u32) {
    var edge_b = second;
    var edge_c = third;
    let face_normal = cross(edge_b.position - first.position, edge_c.position - first.position);
    if dot(face_normal, first.normal + edge_b.normal + edge_c.normal) < 0.0 {
        let swap = edge_b;
        edge_b = edge_c;
        edge_c = swap;
    }
    let base = reserve_triangle();
    if base != 0xffffffffu {
        write_vertex(base, first, first.atom, cell);
        write_vertex(base + 1u, edge_b, first.atom, cell);
        write_vertex(base + 2u, edge_c, first.atom, cell);
    }
}

fn dirty_mesh_cell(cell: vec3u) -> bool {
    return bin_offsets[bin_count() + 1u + params.incremental.y + point_bin(cell)] != 0u;
}

@compute @workgroup_size(64)
fn main_reuse(@builtin(global_invocation_id) invocation: vec3u) {
    if invocation.x >= params.incremental.w {
        return;
    }
    let source = invocation.x * 3u;
    let cell = point_coordinate(previous_vertices[source].cell, params.cells.xyz);
    if dirty_mesh_cell(cell) {
        return;
    }
    let base = reserve_triangle();
    if base != 0xffffffffu {
        vertices[base] = previous_vertices[source];
        vertices[base + 1u] = previous_vertices[source + 1u];
        vertices[base + 2u] = previous_vertices[source + 2u];
    }
}

@compute @workgroup_size(64)
fn main_surface(@builtin(global_invocation_id) global_id: vec3u) {
    let dimensions = params.cells.xyz;
    var cell: vec3u;
    if params.incremental.z != 0u {
        cell = sparse_point(global_id.x, 2u * bin_count() + 1u + params.incremental.y);
    } else {
        cell = point_coordinate(global_id.x, dimensions);
    }
    if any(cell >= dimensions) {
        return;
    }
    let point_dims = params.cells.xyz + vec3u(1u);
    var inside_mask = 0u;
    for (var corner = 0u; corner < 8u; corner += 1u) {
        let point = cell + CUBE_CORNERS[corner];
        let inside = field[field_index(point, point_dims)].distance < 0.0;
        inside_mask |= select(0u, 1u << corner, inside);
    }
    if inside_mask == 0u || inside_mask == 255u {
        return;
    }
    let index = flatten_point(cell, dimensions);
    for (var tetra_index = 0u; tetra_index < 6u; tetra_index += 1u) {
        let tetrahedron = CUBE_TETRAHEDRA[tetra_index];
        var inside = array<u32, 4>(0u, 0u, 0u, 0u);
        var outside = array<u32, 4>(0u, 0u, 0u, 0u);
        var inside_count = 0u;
        var outside_count = 0u;
        for (var vertex = 0u; vertex < 4u; vertex += 1u) {
            let corner = tetrahedron[vertex];
            if (inside_mask & (1u << corner)) != 0u {
                inside[inside_count] = corner;
                inside_count += 1u;
            } else {
                outside[outside_count] = corner;
                outside_count += 1u;
            }
        }
        if inside_count == 0u || inside_count == 4u {
            continue;
        }
        if inside_count == 1u {
            let a = interpolate_edge(
                cell + CUBE_CORNERS[inside[0]], cell + CUBE_CORNERS[outside[0]], point_dims
            );
            let b = interpolate_edge(
                cell + CUBE_CORNERS[inside[0]], cell + CUBE_CORNERS[outside[1]], point_dims
            );
            let c = interpolate_edge(
                cell + CUBE_CORNERS[inside[0]], cell + CUBE_CORNERS[outside[2]], point_dims
            );
            emit_triangle(a, b, c, index);
        } else if inside_count == 3u {
            let a = interpolate_edge(
                cell + CUBE_CORNERS[outside[0]], cell + CUBE_CORNERS[inside[0]], point_dims
            );
            let b = interpolate_edge(
                cell + CUBE_CORNERS[outside[0]], cell + CUBE_CORNERS[inside[1]], point_dims
            );
            let c = interpolate_edge(
                cell + CUBE_CORNERS[outside[0]], cell + CUBE_CORNERS[inside[2]], point_dims
            );
            emit_triangle(a, c, b, index);
        } else {
            let a = interpolate_edge(
                cell + CUBE_CORNERS[inside[0]], cell + CUBE_CORNERS[outside[0]], point_dims
            );
            let b = interpolate_edge(
                cell + CUBE_CORNERS[inside[0]], cell + CUBE_CORNERS[outside[1]], point_dims
            );
            let c = interpolate_edge(
                cell + CUBE_CORNERS[inside[1]], cell + CUBE_CORNERS[outside[0]], point_dims
            );
            let d = interpolate_edge(
                cell + CUBE_CORNERS[inside[1]], cell + CUBE_CORNERS[outside[1]], point_dims
            );
            emit_triangle(a, b, d, index);
            emit_triangle(a, d, c, index);
        }
    }
}

@compute @workgroup_size(1)
fn main_finalize() {
    let count = atomicLoad(&mesh.raw_vertex_count);
    let overflow = atomicLoad(&mesh.overflow);
    atomicStore(&mesh.draw_vertex_count, select(0u, count, overflow == 0u));
}
