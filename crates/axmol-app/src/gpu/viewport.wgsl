// Camera and solid geometry use angstroms. Screen coordinates are physical pixels.
struct View {
    eye: vec3f,
    pixel_scale: f32,
    right: vec3f,
    up: vec3f,
    forward: vec3f,
    // Width, height, projection scale, orthographic far plane (zero for perspective).
    viewport: vec4f,
    // Screen origin in pixels, ambient, direct.
    projection: vec4f,
    // Specular, reflect, shininess.
    lighting: vec3f,
    last_lit_id: u32,
    key: vec4f,
    auxiliary: vec4f,
}

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(4) var<storage, read> selection_lighting: array<u32>;

const NEAR: f32 = 1e-3;
const SPHERE: u32 = 0u;
const CYLINDER: u32 = 1u;
const LINE: u32 = 2u;

struct Primitive {
    @location(0) start: vec4f,
    @location(1) end: vec4f,
    @location(2) color_a: vec4f,
    @location(3) color_b: vec4f,
    // Primitive kind, start pick ID, end pick ID.
    @location(4) ids: vec4u,
}

struct Fragment {
    @builtin(position) pixel: vec4f,
    @location(0) @interpolate(flat) start: vec4f,
    @location(1) @interpolate(flat) end: vec4f,
    @location(2) @interpolate(flat) color_a: vec4f,
    @location(3) @interpolate(flat) color_b: vec4f,
    @location(4) @interpolate(flat) ids: vec3u,
}

fn to_view(world: vec3f) -> vec3f {
    let offset = world - view.eye;
    return vec3f(dot(offset, view.right), dot(offset, view.up), dot(offset, view.forward));
}

fn slope(p: vec3f) -> vec2f {
    return vec2f(p.x, -p.y) / p.z;
}

fn orthographic() -> bool {
    return view.viewport.w > 0.0;
}

fn screen(p: vec3f) -> vec2f {
    if orthographic() {
        return view.projection.xy + view.viewport.z * vec2f(p.x, -p.y);
    }
    return view.projection.xy + view.viewport.z * slope(p);
}

fn bounds(p: vec3f, radius: f32) -> vec4f {
    if orthographic() {
        let center = screen(p);
        let expansion = vec2f(view.viewport.z * radius);
        return vec4f(center - expansion, center + expansion);
    }
    if p.z <= radius + NEAR {
        return vec4f(vec2f(0.0), view.viewport.xy);
    }
    let center = screen(p);
    let expansion = view.viewport.z * radius / (p.z - radius) * (1.0 + abs(slope(p)));
    return vec4f(center - expansion, center + expansion);
}

@vertex
fn vs_main(primitive: Primitive, @builtin(vertex_index) vertex: u32) -> Fragment {
    let corners = array(vec2f(0, 0), vec2f(1, 0), vec2f(0, 1), vec2f(1, 1));
    var a = to_view(primitive.start.xyz);
    var b = a;
    var radius = primitive.start.w;
    let kind = primitive.ids.x;
    if kind != SPHERE {
        b = to_view(primitive.end.xyz);
    }
    var box = vec4f(0.0);

    if kind == LINE {
        if min(a.z, b.z) > NEAR {
            radius = (max(floor(radius * 0.5), 0.0) + 0.5) * view.pixel_scale;
            let screen_a = screen(a);
            let screen_b = screen(b);
            let delta = screen_b - screen_a;
            let offset = vec2f(-delta.y, delta.x) * primitive.end.w * view.pixel_scale
                / max(length(delta), 1e-3);
            a = vec3f(screen_a + offset, a.z);
            b = vec3f(screen_b + offset, b.z);
            box = vec4f(min(a.xy, b.xy) - radius, max(a.xy, b.xy) + radius);
        }
    } else if max(a.z, b.z) + radius > NEAR {
        // The convex hull of the endpoint spheres bounds the cylinder.
        let left = bounds(a, radius);
        let right = bounds(b, radius);
        box = vec4f(min(left.xy, right.xy), max(left.zw, right.zw));
    }

    // Sample the same integer pixel coordinates as the CPU path. The
    // fragment position supplied by wgpu is at the center of each pixel.
    let low = clamp(ceil(box.xy), vec2f(0.0), view.viewport.xy);
    let high = clamp(floor(box.zw) + 1.0, vec2f(0.0), view.viewport.xy);
    let pixel = mix(low, high, corners[vertex]);
    let ndc = pixel / view.viewport.xy * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0);
    return Fragment(
        vec4f(ndc, 0.0, 1.0), vec4f(a, radius), vec4f(b, 0.0),
        primitive.color_a, primitive.color_b, primitive.ids.xyz,
    );
}

// Solve |point + t * direction| = radius near the endpoint's depth plane.
fn roots(point: vec3f, direction: vec3f, radius: f32) -> vec3f {
    let direction_squared = dot(direction, direction);
    if direction_squared <= 1.17549435e-38 {
        return vec3f(0.0);
    }
    let closest = -dot(point, direction) / direction_squared;
    let normal = point + direction * closest;
    let chord = radius * radius - dot(normal, normal);
    if chord < 0.0 {
        return vec3f(0.0);
    }
    let half_chord = sqrt(chord / direction_squared);
    return vec3f(closest - half_chord, closest + half_chord, 1.0);
}

fn shade_lit(color: vec3f, normal: vec3f, surface: bool, id: u32) -> vec3f {
    var ambient = view.projection.z;
    var direct = view.projection.w;
    var reflect = view.lighting.y;
    var spec = view.lighting.x;
    var shininess = view.lighting.z;
    if id != 0u && id <= view.last_lit_id {
        let row = selection_lighting[id];
        if row != 0u {
            ambient = bitcast<f32>(selection_lighting[row]);
            direct = bitcast<f32>(selection_lighting[row + 1u]);
            reflect = bitcast<f32>(selection_lighting[row + 2u]);
            spec = bitcast<f32>(selection_lighting[row + 3u]);
            shininess = bitcast<f32>(selection_lighting[row + 4u]);
        }
    }
    let n = normal * vec3f(1.0, 1.0, -1.0);
    let light = normalize(view.key.xyz);
    let halfway = normalize(light + vec3f(0.0, 0.0, 1.0));
    let lambert = max(dot(n, light), 0.0);
    if shininess > 0.0 {
        spec *= pow(max(dot(n, halfway), 0.0), shininess);
    }
    var diffuse = lambert * view.key.w;
    spec *= view.key.w;
    let fill = normalize(vec3f(-0.45, -0.35, 0.82));
    if surface {
        diffuse = (0.25 + 0.60 * lambert + 0.35 * max(dot(n, fill), 0.0)) * view.key.w;
        spec *= 0.20;
    }
    let rim = normalize(vec3f(-0.65, 0.6, -0.48));
    diffuse += view.auxiliary.x * max(dot(n,fill),0.0) + view.auxiliary.y * max(dot(n,rim),0.0);
    return color * (ambient + direct * diffuse) + spec * reflect;
}

fn shade(color: vec3f, normal: vec3f, id: u32) -> vec3f {
    return shade_lit(color, normal, false, id);
}

struct Output {
    @location(0) rgba: vec4f,
    @location(1) pick: vec4u,
    @builtin(frag_depth) depth: f32,
}

fn quantized_rgba(color: vec3f) -> vec4f {
    return vec4f(floor(clamp(color, vec3f(0.0), vec3f(1.0)) * 255.0) / 255.0, 1.0);
}

fn orthographic_depth(depth: f32) -> f32 {
    return (view.viewport.w - depth) / (view.viewport.w - NEAR);
}

fn output(color: vec4f, id: u32, depth: f32) -> Output {
    // Reverse depth in both modes. The finite orthographic clip uses linear depth.
    var reversed = min(NEAR / depth, 1.0);
    if orthographic() {
        if depth >= view.viewport.w {
            discard;
        }
        reversed = min(orthographic_depth(depth), 1.0);
    }
    return Output(vec4f(quantized_rgba(color.rgb).rgb, color.a), vec4u(id, 0u, 0u, 0u), reversed);
}

fn shade_primitive(fragment: Fragment) -> Output {
    let pixel = fragment.pixel.xy - 0.5;
    let a = fragment.start.xyz;
    let b = fragment.end.xyz;
    let radius = fragment.start.w;
    let kind = fragment.ids.x;

    if kind == LINE {
        if min(a.z, b.z) <= NEAR {
            discard;
        }
        let delta = b.xy - a.xy;
        let t = clamp(dot(pixel - a.xy, delta) / max(dot(delta, delta), 1e-6), 0.0, 1.0);
        let offset = pixel - (a.xy + delta * t);
        if dot(offset, offset) > radius * radius {
            discard;
        }
        return output(mix(fragment.color_a, fragment.color_b, t), fragment.ids.y, mix(a.z, b.z, t) - NEAR);
    }

    let sample = (pixel - view.projection.xy) / view.viewport.z * vec2f(1.0, -1.0);
    let ray = vec3f(select(sample, vec2f(0.0), orthographic()), 1.0);
    let offset = vec3f(select(sample * a.z, sample, orthographic()) - a.xy, 0.0);

    if kind == SPHERE {
        let hits = roots(offset, ray, radius);
        let distance = select(hits.y, hits.x, a.z + hits.x > NEAR);
        let depth = a.z + distance;
        if hits.z == 0.0 || depth <= NEAR {
            discard;
        }
        let normal = (offset + ray * distance) / radius;
        return output(vec4f(shade(fragment.color_a.rgb, normal, fragment.ids.y), fragment.color_a.a), fragment.ids.y, depth);
    }

    let axis = b - a;
    let length = length(axis);
    if length <= 1.19209290e-7 {
        discard;
    }
    let unit = axis / length;
    let axial_origin = dot(offset, unit);
    let axial_direction = dot(ray, unit);
    let radial = offset - unit * axial_origin;
    let direction = ray - unit * axial_direction;
    let hits = roots(radial, direction, radius);
    if hits.z == 0.0 {
        discard;
    }
    for (var root = 0u; root < 2u; root++) {
        let distance = hits[root];
        let axial = axial_origin + distance * axial_direction;
        let depth = a.z + distance;
        if depth > NEAR && axial >= 0.0 && axial <= length {
            let near_b = axial >= length * 0.5;
            let color = mix(fragment.color_a, fragment.color_b, smoothstep(0.3, 0.7, axial / length));
            let id = select(fragment.ids.y, fragment.ids.z, near_b);
            let normal = (radial + direction * distance) / radius;
            return output(vec4f(shade(color.rgb, normal, id), color.a), id, depth);
        }
    }
    discard;
}

@fragment
fn fs_main(fragment: Fragment) -> Output {
    var hit = shade_primitive(fragment);
    hit.rgba.a = 1.0;
    return hit;
}

struct PrimitivePick {
    @location(0) pick: vec4u,
    @builtin(frag_depth) depth: f32,
}

@fragment
fn fs_primitive_pick(fragment: Fragment) -> PrimitivePick {
    let hit = shade_primitive(fragment);
    if hit.rgba.a <= 0.0 {
        discard;
    }
    return PrimitivePick(hit.pick, hit.depth);
}

struct Sweep {
    // Model-space center and half width; unit right and half thickness.
    @location(0) center_a: vec4f,
    @location(1) right_a: vec4f,
    @location(2) up_a: vec4f,
    @location(3) center_b: vec4f,
    @location(4) right_b: vec4f,
    @location(5) up_b: vec4f,
    @location(6) color_a: vec4f,
    @location(7) color_b: vec4f,
    // Pick ID, start/end cap and radial detail flags, then both profile weights.
    @location(8) ids: vec4u,
}

struct TriangleFragment {
    @builtin(position) position: vec4f,
    @location(0) normal: vec3f,
    @location(1) color: vec3f,
    @location(2) @interpolate(flat) id: u32,
    @location(3) barycentric: vec3f,
    @location(4) @interpolate(flat) primitive: u32,
    @location(5) view_depth: f32,
    @location(6) @interpolate(flat) opacity: f32,
}

fn triangle_vertex(world: vec3f, normal: vec3f, color: vec3f, id: u32) -> TriangleFragment {
    let p = to_view(world);
    let origin = (view.projection.xy + 0.5) / view.viewport.xy;
    let w = select(p.z, 1.0, orthographic());
    let xy = (origin * 2.0 - 1.0) * w
        + 2.0 * view.viewport.z * vec2f(p.x, -p.y) / view.viewport.xy;
    var depth = NEAR;
    if orthographic() {
        depth = orthographic_depth(p.z);
    }
    let clip = vec4f(xy.x, -xy.y, depth, w);
    let view_normal = vec3f(dot(normal, view.right), dot(normal, view.up), dot(normal, view.forward));
    return TriangleFragment(clip, view_normal, color, id, vec3f(0.0), 0u, p.z, 1.0);
}

const SWEEP_OCTAGON = array(
    vec2f(1.0, 0.0), vec2f(0.70710678, 0.70710678),
    vec2f(0.0, 1.0), vec2f(-0.70710678, 0.70710678),
    vec2f(-1.0, 0.0), vec2f(-0.70710678, -0.70710678),
    vec2f(0.0, -1.0), vec2f(0.70710678, -0.70710678),
);

fn box_profile(uv: vec2f) -> vec2f {
    return uv / max(abs(uv.x), abs(uv.y));
}

fn detailed_profile(index: u32, rectangularity: f32, detail: f32, fine: bool) -> vec2f {
    let a = SWEEP_OCTAGON[index / 2u];
    let b = SWEEP_OCTAGON[(index / 2u + 1u) % 8u];
    let t = 0.5 * f32(index % 2u);
    let midpoint = mix(a, b, t);
    let ellipse = select(midpoint, normalize(midpoint), fine && index % 2u != 0u);
    let rectangle = mix(box_profile(a), box_profile(b), t);
    // Mirror the upper-right quadrant about the two section axes.
    let rounded = array(
        vec2f(1.0, 0.0), vec2f(0.98, 0.56), vec2f(0.88, 0.88),
        vec2f(0.56, 0.98), vec2f(0.0, 1.0),
    );
    let dumbbell = array(
        vec2f(1.0, 0.0), vec2f(0.95, 0.65), vec2f(0.80, 1.0),
        vec2f(0.62, 0.35), vec2f(0.0, 0.35),
    );
    let quadrant = index / 4u;
    let offset = index % 4u;
    let k = select(offset, 4u - offset, quadrant % 2u != 0u);
    let signs = vec2f(
        select(1.0, -1.0, quadrant == 1u || quadrant == 2u),
        select(1.0, -1.0, quadrant >= 2u),
    );
    let custom = signs * select(dumbbell[k], rounded[k], detail > 0.0);
    return ellipse + rectangularity * (rectangle - ellipse) + abs(detail) * (custom - ellipse);
}

fn sweep_cap_index(triangle_vertex: u32) -> u32 {
    // Join corresponding vertices on either side of the horizontal axis.
    // A fan around the center would overlap at the dumbbell's waist.
    let strip = triangle_vertex / 6u;
    let corner = triangle_vertex % 6u;
    let offsets = array(0u, 1u, 1u, 0u, 1u, 0u);
    let index = strip + offsets[corner];
    let bottom = corner == 2u || corner >= 4u;
    return select(index, (16u - index) % 16u, bottom);
}

fn hollow_sweep(sweep: Sweep, vertex: u32) -> TriangleFragment {
    let fine = vertex >= 432u;
    let sides = select(8u, 16u, fine);
    let local = vertex - select(288u, 432u, fine);
    let wall_size = sides * 6u;
    let cap_size = sides * 3u;
    let cap_start = 2u * wall_size;
    let cap = local >= cap_start;
    let inner_wall = local >= wall_size && !cap;
    var side = (local / 6u) % sides;
    var corner = local % 6u;
    var end = corner == 1u || corner >= 4u;
    var next = corner == 2u || corner == 3u || corner == 5u;
    if cap {
        let cap_vertex = (local - cap_start) % cap_size;
        end = local >= cap_start + cap_size;
        side = cap_vertex / 3u;
        corner = cap_vertex % 3u;
        // Each triangle starts at the center. Reverse the start cap's winding.
        next = corner == select(1u, 2u, end);
    }
    let c = select(sweep.center_a, sweep.center_b, end);
    let r = select(sweep.right_a, sweep.right_b, end).xyz;
    let u = select(sweep.up_a, sweep.up_b, end).xyz;
    let index = (side + u32(next)) % sides;
    var uv = SWEEP_OCTAGON[index % 8u];
    if fine {
        uv = detailed_profile(index, 0.0, 0.0, true);
    }
    let radial = r * uv.x + u * uv.y;
    let radius = c.w * select(1.0, 0.80, inner_wall);
    let position = c.xyz + select(radial * radius, vec3f(0.0), cap && corner == 0u);
    let normal = select(
        radial * select(1.0, -1.0, inner_wall),
        cross(r, u) * select(-1.0, 1.0, end),
        cap,
    );
    let color = select(sweep.color_a, sweep.color_b, end);
    var fragment = triangle_vertex(position, normal, color.rgb, sweep.ids.x);
    if cap && (sweep.ids.y & select(1u, 2u, end)) == 0u {
        fragment.position = vec4f(2.0, 2.0, 0.0, 1.0);
    }
    fragment.opacity = color.a;
    return fragment;
}

@vertex
fn vs_sweep(sweep: Sweep, @builtin(vertex_index) vertex: u32) -> TriangleFragment {
    if vertex >= 288u {
        return hollow_sweep(sweep, vertex);
    }
    let detailed = vertex >= 96u;
    let local = vertex - select(0u, 96u, detailed);
    let sides = select(8u, 16u, detailed);
    let cap_start = sides * 6u;
    let cap_size = select(24u, 48u, detailed);
    let cap = local >= cap_start;
    var side = local / 6u;
    var corner = local % 6u;
    var end = corner == 1u || corner >= 4u;
    var next = corner == 2u || corner == 3u || corner == 5u;
    if cap {
        end = local >= cap_start + cap_size;
        let cap_vertex = (local - cap_start) % cap_size;
        side = cap_vertex / 3u;
        corner = cap_vertex % 3u;
        next = corner == 2u;
        if detailed {
            side = sweep_cap_index(cap_vertex);
            next = false;
        }
        if (sweep.ids.y & select(1u, 2u, end)) == 0u {
            return TriangleFragment(
                vec4f(2.0, 2.0, 0.0, 1.0),
                vec3f(0.0),
                sweep.color_a.rgb,
                sweep.ids.x,
                vec3f(0.0),
                0u,
                0.0,
                sweep.color_a.a,
            );
        }
    }
    let c = select(sweep.center_a, sweep.center_b, end);
    let r = select(sweep.right_a, sweep.right_b, end);
    let u = select(sweep.up_a, sweep.up_b, end);
    let index = (side + u32(next)) % sides;
    let legacy_side = side / select(1u, 2u, detailed);
    let legacy_index = index / select(1u, 2u, detailed);
    let uv = SWEEP_OCTAGON[legacy_index];
    var profile = mix(uv, box_profile(uv), u.w);
    let face_uv = SWEEP_OCTAGON[legacy_side] + SWEEP_OCTAGON[(legacy_side + 1u) % 8u];
    let face = select(vec2f(0.0, sign(face_uv.y)), vec2f(sign(face_uv.x), 0.0),
        abs(face_uv.x) > abs(face_uv.y));
    let inverse_radii = vec2f(1.0 / c.w, 1.0 / r.w);
    let ellipse_normal = normalize(r.xyz * (uv.x / c.w) + u.xyz * (uv.y / r.w));
    let face_normal = r.xyz * face.x + u.xyz * face.y;
    var side_normal = mix(ellipse_normal, face_normal, u.w);
    if detailed {
        let detail = bitcast<f32>(select(sweep.ids.z, sweep.ids.w, end));
        let fine = (sweep.ids.y & 4u) != 0u;
        profile = detailed_profile(index, u.w, detail, fine);
        if index % 2u != 0u {
            let next_uv = SWEEP_OCTAGON[(legacy_index + 1u) % 8u];
            let next_normal = normalize(r.xyz * (next_uv.x / c.w) + u.xyz * (next_uv.y / r.w));
            var bisector = mix(ellipse_normal, next_normal, 0.5);
            if fine {
                let middle = uv + next_uv;
                bisector = normalize(r.xyz * (middle.x / c.w) + u.xyz * (middle.y / r.w));
            }
            side_normal = mix(bisector, face_normal, u.w);
        }
        if detail != 0.0 && !cap {
            let delta = detailed_profile((index + 1u) % 16u, u.w, detail, fine)
                - detailed_profile((index + 15u) % 16u, u.w, detail, fine);
            let custom_normal = normalize(vec2f(delta.y, -delta.x) * inverse_radii);
            side_normal = mix(side_normal, r.xyz * custom_normal.x + u.xyz * custom_normal.y, abs(detail));
        }
    }
    let radial = r.xyz * (profile.x * c.w) + u.xyz * (profile.y * r.w);
    let position = c.xyz + select(radial, vec3f(0.0), cap && !detailed && corner == 0u);
    let normal = select(
        side_normal,
        cross(r.xyz, u.xyz) * select(-1.0, 1.0, end),
        cap,
    );
    let color = select(sweep.color_a.rgb, sweep.color_b.rgb, end);
    var fragment = triangle_vertex(position, normal, color, sweep.ids.x);
    fragment.opacity = sweep.color_a.a;
    return fragment;
}

struct SurfaceMaterials {
    pick_base: u32,
    opacity: f32,
    material_count: u32,
    field_count: u32,
    field_kind: u32,
    geometry_stride: u32,
    ramp_count: u32,
    geometry_dots: u32,
    field_range_offset: vec4f,
    field_colors: array<vec4f, 3>,
    colors: array<vec4f>,
}

@group(1) @binding(0)
var<storage, read> surface_materials: SurfaceMaterials;
@group(1) @binding(1)
var<storage, read> surface_scalars: array<f32>;

@group(0) @binding(1) var<storage, read> scalar_geometry: array<u32>;
@group(0) @binding(2) var<storage, read> scalar_draw_control: array<u32>;
@group(0) @binding(3) var<storage, read_write> scalar_output: array<f32>;
struct ContributorRange {
    // First contributor, exclusive end, final-batch flag, ramp ID (0 samples all vertices).
    batch: vec4u,
    // Field kind, contributor count, first material row, and normal offset as float bits.
    field: vec4u,
}
@group(0) @binding(5) var<uniform> contributors: ContributorRange;
@group(0) @binding(6) var<storage, read_write> scalar_weights: array<f32>;
@group(0) @binding(7) var<storage, read_write> sample_indices: array<u32>;
@group(0) @binding(8) var<storage, read_write> sample_hash: array<atomic<u32>>;
@group(0) @binding(9) var<storage, read> field_neighborhood: array<u32>;

// Return a range of original contributor IDs, or a range in the neighborhood
// table. Original order preserves the direct summation's floating point order.
fn neighborhood_lower_bound(lo_in: u32, hi_in: u32, value: u32) -> u32 {
    var lo = lo_in;
    var hi = hi_in;
    while lo < hi {
        let mid = lo + (hi - lo) / 2u;
        if field_neighborhood[mid] < value {
            lo = mid + 1u;
        } else {
            hi = mid;
        }
    }
    return lo;
}

fn field_candidates(point: vec3f) -> vec3u {
    if field_neighborhood[0] == 0u {
        return vec3u(contributors.batch.xy, 0u);
    }
    let dims = vec3u(field_neighborhood[0], field_neighborhood[1], field_neighborhood[2]);
    let origin = bitcast<vec3i>(vec3u(field_neighborhood[4], field_neighborhood[5], field_neighborhood[6]));
    if any(abs(point) > vec3f(1000012.0)) {
        return vec3u(0u, 0u, 1u);
    }
    let cell = vec3i(floor(point / 6.0)) - origin;
    if any(cell < vec3i(0)) || any(cell >= vec3i(dims)) {
        return vec3u(0u, 0u, 1u);
    }
    let c = vec3u(cell);
    let index = 8u + (c.z * dims.y + c.y) * dims.x + c.x;
    let lo = field_neighborhood[index];
    let hi = field_neighborhood[index + 1u];
    if contributors.batch.x == 0u && contributors.batch.y == contributors.field.y {
        return vec3u(lo, hi, 1u);
    }
    return vec3u(neighborhood_lower_bound(lo, hi, contributors.batch.x),
        neighborhood_lower_bound(lo, hi, contributors.batch.y), 1u);
}

fn field_candidate(range: vec3u, slot: u32) -> u32 {
    if range.z != 0u {
        return field_neighborhood[slot];
    }
    return slot;
}


fn coulombic_field(point: vec3f, sum_before: f32) -> f32 {
    var sum = sum_before;
    for (var index = contributors.batch.x; index < contributors.batch.y; index++) {
        let atom = surface_materials.colors[contributors.field.z + index];
        if atom.w != 0.0 {
            let delta = point - atom.xyz;
            sum += atom.w / max(dot(delta, delta), 1e-6);
        }
    }
    return sum;
}

fn lipophilicity_field(point: vec3f) -> f32 {
    var sum = 0.0;
    let range = field_candidates(point);
    for (var slot = range.x; slot < range.y; slot++) {
        let index = field_candidate(range, slot);
        let atom = surface_materials.colors[contributors.field.z + index];
        let delta = point - atom.xyz;
        let distance_squared = dot(delta, delta);
        if distance_squared <= 25.0 {
            let distance = sqrt(distance_squared);
            sum += atom.w * exp(-distance) * (1.0 - smoothstep(4.5, 5.0, distance));
        }
    }
    return sum;
}

fn aromatic_direction(point: vec3f) -> f32 {
    var sum = 0.0;
    var total_weight = 0.0;
    let range = field_candidates(point);
    for (var slot = range.x; slot < range.y; slot++) {
        let index = field_candidate(range, slot);
        let start = contributors.field.z + 2u * index;
        let delta = point - surface_materials.colors[start].xyz;
        let distance_squared = dot(delta, delta);
        if distance_squared < 25.0 && distance_squared > 1e-8 {
            let height = dot(delta, surface_materials.colors[start + 1u].xyz);
            let direction = clamp(2.0 * height * height / distance_squared - 1.0, -1.0, 1.0);
            let distance = sqrt(distance_squared);
            let weight = smoothstep(0.0, 0.5, distance) * (1.0 - smoothstep(2.0, 5.0, distance));
            sum += weight * direction;
            total_weight += weight;
        }
    }
    return sum / max(total_weight, 1.0);
}

fn local_surface_field(point: vec3f, previous: vec2f) -> vec2f {
    var sum = previous.x;
    var total_weight = previous.y;
    let range = field_candidates(point);
    for (var slot = range.x; slot < range.y; slot++) {
        let index = field_candidate(range, slot);
        let atom = surface_materials.colors[contributors.field.z + index];
        let delta = point - atom.xyz;
        let distance_squared = dot(delta, delta);
        if distance_squared < 25.0 {
            let distance = sqrt(distance_squared);
            let weight = 1.0 - smoothstep(1.5, 5.0, distance);
            sum += weight * atom.w;
            total_weight += weight;
        }
    }
    return vec2f(sum, total_weight);
}

fn surface_field_at(position: vec3f, normal: vec3f, sample: u32) -> f32 {
    let final_batch = contributors.batch.z != 0u;
    switch contributors.field.x {
        case 1u: {
            var previous = 0.0;
            if contributors.batch.x != 0u {
                previous = scalar_output[sample];
            }
            let sum = coulombic_field(position + bitcast<f32>(contributors.field.w) * normal, previous);
            // Distance-dependent dielectric ε = 4r, in kcal/(mol·e).
            return select(sum, sum * (331.62 / 4.0), final_batch);
        }
        case 2u: { return lipophilicity_field(position); }
        case 3u: { return aromatic_direction(position); }
        case 4u: {
            let accum = local_surface_field(position, vec2f(0.0));
            return accum.x / max(accum.y, 1.0);
        }
        case 5u: {
            var previous = vec2f(0.0);
            if contributors.batch.x != 0u {
                previous = vec2f(scalar_output[sample], scalar_weights[sample]);
            }
            let accum = local_surface_field(position, previous);
            if final_batch {
                return accum.x / max(accum.y, 0.05);
            }
            scalar_weights[sample] = accum.y;
            return accum.x;
        }
        default: { return 0.0; }
    }
}

// Mesh vertices repeat between triangles. Compare their position, normal and
// color contributors independently of their triangle pick owner.
const SURFACE_VERTEX_WORDS: u32 = 9u;
const SURFACE_SAMPLE_WORDS: u32 = 8u;
fn same_surface_sample(first: u32, second: u32) -> bool {
    for (var word = 0u; word < SURFACE_SAMPLE_WORDS; word++) {
        if word != 5u && scalar_geometry[SURFACE_VERTEX_WORDS * first + word] != scalar_geometry[SURFACE_VERTEX_WORDS * second + word] {
            return false;
        }
    }
    return true;
}

@compute @workgroup_size(128)
fn index_surface_samples(@builtin(global_invocation_id) invocation: vec3u) {
    let index = invocation.x;
    if index >= scalar_draw_control[0] {
        return;
    }
    var hash = 2166136261u;
    for (var word = 0u; word < SURFACE_SAMPLE_WORDS; word++) {
        if word != 5u {
            hash = (hash ^ scalar_geometry[SURFACE_VERTEX_WORDS * index + word]) * 16777619u;
        }
    }
    // Mix upper bits before using the power-of-two table mask.
    hash = (hash ^ (hash >> 16u)) * 0x7feb352du;
    hash = (hash ^ (hash >> 15u)) * 0x846ca68bu;
    hash ^= hash >> 16u;
    let mask = arrayLength(&sample_hash) - 1u;
    for (var probe = 0u; probe < 32u; probe++) {
        let slot = (hash + probe) & mask;
        let insert = atomicCompareExchangeWeak(&sample_hash[slot], 0u, index + 1u);
        if insert.exchanged {
            sample_indices[index] = index;
            return;
        }
        if insert.old_value != 0u && same_surface_sample(index, insert.old_value - 1u) {
            sample_indices[index] = insert.old_value - 1u;
            return;
        }
    }
    // Bounded probing never drops a sample, even on pathological collisions.
    sample_indices[index] = index;
}

@compute @workgroup_size(128)
fn expand_surface_samples(@builtin(global_invocation_id) invocation: vec3u) {
    let index = invocation.x;
    if index < scalar_draw_control[0] && sample_indices[index] != index {
        let stride = select(1u, 2u, arrayLength(&scalar_output) == 2u * arrayLength(&sample_indices));
        let first = stride * index;
        let representative = stride * sample_indices[index];
        for (var slot = 0u; slot < stride; slot++) {
            scalar_output[first + slot] = scalar_output[representative + slot];
        }
    }
}

@compute @workgroup_size(128)
fn sample_surface_colors(@builtin(global_invocation_id) invocation: vec3u) {
    let index = invocation.x;
    let stride = surface_materials.geometry_stride;
    let dots = surface_materials.geometry_dots != 0u;
    // Mesh extraction writes the actual vertex count into its indirect draw arguments.
    let count = select(scalar_draw_control[0], arrayLength(&scalar_geometry) / stride, dots);
    if index >= count {
        return;
    }
    if !dots && sample_indices[index] != index {
        return;
    }
    let start = stride * index;
    var sample_start = index;
    var primary = true;
    var secondary = false;
    if contributors.batch.w != 0u {
        let owner = scalar_geometry[start + select(6u, 4u, dots)];
        let ramp = u32(surface_materials.colors[owner].w);
        primary = ramp == contributors.batch.w;
        if !dots {
            sample_start = 2u * index;
            let neighbor = scalar_geometry[start + 7u];
            secondary = !primary && u32(surface_materials.colors[neighbor].w) == contributors.batch.w;
        }
        if !primary && !secondary { return; }
    }
    let position = vec3f(
        bitcast<f32>(scalar_geometry[start]),
        bitcast<f32>(scalar_geometry[start + 1u]),
        bitcast<f32>(scalar_geometry[start + 2u]),
    );
    var normal = vec3f(0.0);
    if !dots && contributors.field.x == 1u {
        let xy = unpack2x16snorm(scalar_geometry[start + 3u]);
        let z = unpack2x16snorm(scalar_geometry[start + 4u]).x;
        normal = normalize(vec3f(xy, z));
    }
    let sample = sample_start + u32(secondary);
    scalar_output[sample] = surface_field_at(position, normal, sample);
}

fn surface_color(owner: u32, sample_index: u32) -> vec3f {
    let material = surface_materials.colors[owner];
    if material.w == 0.0 || (surface_materials.field_count == 0u && surface_materials.ramp_count == 0u) {
        return material.rgb;
    }
    var range = surface_materials.field_range_offset;
    var colors = surface_materials.field_colors;
    if surface_materials.ramp_count != 0u {
        let first = surface_materials.material_count + 4u * (u32(material.w) - 1u);
        range = surface_materials.colors[first];
        for (var i = 0u; i < 3u; i++) {
            colors[i] = surface_materials.colors[first + 1u + i];
        }
    }
    let value = clamp(surface_scalars[sample_index], range.x, range.z);
    let lower = value <= range.y;
    let start_value = select(range.y, range.x, lower);
    let end_value = select(range.z, range.y, lower);
    let fraction = (0.5 * value - 0.5 * start_value) / (0.5 * end_value - 0.5 * start_value);
    return mix(select(colors[1].rgb, colors[0].rgb, lower),
        select(colors[2].rgb, colors[1].rgb, lower), fraction);
}

struct SurfaceVertexInput {
    @location(0) position: vec3f,
    @location(1) normal: vec4f,
    @location(2) owner: u32,
    @location(3) color_owner: u32,
    @location(4) color_neighbor: u32,
}

@vertex
fn vs_surface(input: SurfaceVertexInput, @builtin(vertex_index) index: u32) -> TriangleFragment {
    if input.owner == 0xffffffffu {
        return triangle_vertex(input.position, input.normal.xyz, vec3f(0.39, 0.73, 0.89), 0xffffffffu);
    }
    var sample = index;
    var neighbor_sample = index;
    if surface_materials.ramp_count != 0u {
        sample = 2u * index;
        let own_ramp = surface_materials.colors[input.color_owner].w;
        let adjacent_ramp = surface_materials.colors[input.color_neighbor].w;
        neighbor_sample = sample + u32(own_ramp != adjacent_ramp);
    }
    var color = surface_color(input.color_owner, sample);
    if input.normal.w > 0.0 {
        let neighbor = surface_color(input.color_neighbor, neighbor_sample);
        color += (neighbor - color) * input.normal.w;
    }
    var fragment = triangle_vertex(
        input.position,
        input.normal.xyz,
        color,
        surface_materials.pick_base + input.owner + 1u,
    );
    let corner = index % 3u;
    fragment.primitive = index / 3u + 1u;
    fragment.barycentric = vec3f(
        select(0.0, 1.0, corner == 0u),
        select(0.0, 1.0, corner == 1u),
        select(0.0, 1.0, corner == 2u),
    );
    return fragment;
}

struct TriangleOutput {
    @location(0) rgba: vec4f,
    @location(1) pick: vec4u,
}

fn triangle_pick(fragment: TriangleFragment) -> vec4u {
    return vec4u(fragment.id, fragment.primitive, bitcast<u32>(fragment.view_depth), 0u);
}

// Hardware clipping and interpolation use the same reversed depth as the solids.
@fragment
fn fs_triangles(fragment: TriangleFragment) -> TriangleOutput {
    return TriangleOutput(quantized_rgba(shade(fragment.color, normalize(fragment.normal), fragment.id)), triangle_pick(fragment));
}

fn surface_triangle_color(fragment: TriangleFragment) -> vec3f {
    // Volume isosurfaces use the same mesh pipeline and their own color and lighting.
    return shade_lit(fragment.color, normalize(fragment.normal), fragment.id != 0xffffffffu, fragment.id);
}

@fragment
fn fs_surface(fragment: TriangleFragment) -> TriangleOutput {
    return TriangleOutput(quantized_rgba(surface_triangle_color(fragment)), triangle_pick(fragment));
}

fn surface_edge(fragment: TriangleFragment) -> bool {
    let width = max(fwidth(fragment.barycentric), vec3f(1e-6));
    let edge_distance = fragment.barycentric / width;
    return min(min(edge_distance.x, edge_distance.y), edge_distance.z) <= 1.25 * view.pixel_scale;
}

@fragment
fn fs_surface_wireframe(fragment: TriangleFragment) -> TriangleOutput {
    if !surface_edge(fragment) {
        discard;
    }
    return TriangleOutput(quantized_rgba(surface_triangle_color(fragment)), triangle_pick(fragment));
}

@fragment
fn fs_surface_pick(fragment: TriangleFragment) -> @location(0) vec4u {
    return triangle_pick(fragment);
}

@fragment
fn fs_surface_wireframe_pick(fragment: TriangleFragment) -> @location(0) vec4u {
    if !surface_edge(fragment) {
        discard;
    }
    return triangle_pick(fragment);
}

struct OitOutput {
    @location(0) accumulation: vec4f,
    @location(1) revealage: vec4f,
}

fn oit_output(color: vec3f, reversed_depth: f32, alpha: f32) -> OitOutput {
    var linear_depth = NEAR / max(reversed_depth, 1e-6);
    if orthographic() {
        linear_depth = view.viewport.w - reversed_depth * (view.viewport.w - NEAR);
    }
    let weight = clamp(1.0 / (1.0 + 0.02 * linear_depth), 0.05, 1.0);
    return OitOutput(vec4f(color * alpha * weight, alpha * weight), vec4f(alpha));
}

struct PrimitiveOitOutput {
    @location(0) accumulation: vec4f,
    @location(1) revealage: vec4f,
    @builtin(frag_depth) depth: f32,
}

@fragment
fn fs_primitive_oit(fragment: Fragment) -> PrimitiveOitOutput {
    let hit = shade_primitive(fragment);
    let result = oit_output(hit.rgba.rgb, hit.depth, hit.rgba.a);
    return PrimitiveOitOutput(result.accumulation, result.revealage, hit.depth);
}

fn sweep_front_facing(fragment: TriangleFragment, normal: vec3f) -> bool {
    let sample = (fragment.position.xy - 0.5 - view.projection.xy) / view.viewport.z * vec2f(1.0, -1.0);
    let ray = vec3f(select(sample, vec2f(0.0), orthographic()), 1.0);
    return dot(ray, normal) < 0.0;
}

@fragment
fn fs_sweep_pick(fragment: TriangleFragment) -> @location(0) vec4u {
    if !sweep_front_facing(fragment, normalize(fragment.normal)) {
        discard;
    }
    return triangle_pick(fragment);
}

@fragment
fn fs_sweep_oit(fragment: TriangleFragment) -> OitOutput {
    let normal = normalize(fragment.normal);
    if !sweep_front_facing(fragment, normal) {
        discard;
    }
    return oit_output(shade(fragment.color, normal, fragment.id), fragment.position.z, fragment.opacity);
}

@fragment
fn fs_surface_oit(fragment: TriangleFragment) -> OitOutput {
    return oit_output(surface_triangle_color(fragment), fragment.position.z, surface_materials.opacity);
}

@fragment
fn fs_surface_wireframe_oit(fragment: TriangleFragment) -> OitOutput {
    if !surface_edge(fragment) {
        discard;
    }
    return oit_output(surface_triangle_color(fragment), fragment.position.z, surface_materials.opacity);
}

struct SurfaceDotInput {
    @location(0) center: vec4f,
    @location(1) owner: u32,
}

struct SurfaceDotFragment {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) color: vec3f,
    @location(2) @interpolate(flat) id: u32,
    @location(3) @interpolate(flat) primitive: u32,
    @location(4) @interpolate(flat) view_depth: f32,
}

@vertex
fn vs_surface_dot(input: SurfaceDotInput, @builtin(vertex_index) vertex: u32, @builtin(instance_index) instance: u32) -> SurfaceDotFragment {
    let corners = array(
        vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(-1.0, 1.0),
        vec2f(-1.0, 1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0),
    );
    let center = to_view(input.center.xyz);
    let color = surface_color(input.owner, instance);
    let base = triangle_vertex(input.center.xyz, vec3f(0.0, 0.0, -1.0), color, surface_materials.pick_base + input.owner + 1u);
    if center.z <= NEAR {
        return SurfaceDotFragment(vec4f(2.0, 2.0, 0.0, 1.0), corners[vertex % 6u], color, surface_materials.pick_base + input.owner + 1u, instance + 1u, center.z);
    }
    let corner = corners[vertex % 6u];
    let offset = vec2f(
        corner.x * 1.75 * 2.0 * base.position.w / view.viewport.x,
        -corner.y * 1.75 * 2.0 * base.position.w / view.viewport.y,
    );
    return SurfaceDotFragment(base.position + vec4f(offset * view.pixel_scale, 0.0, 0.0), corner, color, surface_materials.pick_base + input.owner + 1u, instance + 1u, center.z);
}

fn dot_pick(fragment: SurfaceDotFragment) -> vec4u {
    return vec4u(fragment.id, fragment.primitive, bitcast<u32>(fragment.view_depth), 1u);
}

@fragment
fn fs_surface_dot(fragment: SurfaceDotFragment) -> TriangleOutput {
    if dot(fragment.uv, fragment.uv) > 1.0 {
        discard;
    }
    return TriangleOutput(quantized_rgba(shade_lit(fragment.color, vec3f(0.0, 0.0, -1.0), true, fragment.id)), dot_pick(fragment));
}

@fragment
fn fs_surface_dot_pick(fragment: SurfaceDotFragment) -> @location(0) vec4u {
    if dot(fragment.uv, fragment.uv) > 1.0 {
        discard;
    }
    return dot_pick(fragment);
}

@fragment
fn fs_surface_dot_oit(fragment: SurfaceDotFragment) -> OitOutput {
    if dot(fragment.uv, fragment.uv) > 1.0 {
        discard;
    }
    return oit_output(shade_lit(fragment.color, vec3f(0.0, 0.0, -1.0), true, fragment.id), fragment.position.z, surface_materials.opacity);
}

@group(0) @binding(1) var opaque_color: texture_2d<f32>;
@group(0) @binding(2) var accumulation: texture_2d<f32>;
@group(0) @binding(3) var revealage: texture_2d<f32>;

@vertex
fn vs_composite(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4f {
    let positions = array(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0));
    return vec4f(positions[vertex], 0.0, 1.0);
}

@fragment
fn fs_composite(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let pixel = vec2i(position.xy);
    let background = textureLoad(opaque_color, pixel, 0);
    let accumulated = textureLoad(accumulation, pixel, 0);
    let remaining = clamp(textureLoad(revealage, pixel, 0).r, 0.0, 1.0);
    let alpha = 1.0 - remaining;
    let surface_color = accumulated.rgb / max(accumulated.a, 1e-6);
    return mix(background, vec4f(surface_color, 1.0), alpha);
}
