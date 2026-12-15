struct Params { scale: u32, radius: u32, focal: f32, far: f32, aa: u32, shadow: u32, key: vec2f }
@group(0) @binding(0) var color: texture_2d<f32>;
@group(0) @binding(1) var depth: texture_depth_2d;
@group(0) @binding(2) var result: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(3) var<uniform> params: Params;

fn linear_depth(pixel: vec2i) -> f32 {
    if any(pixel < vec2i(0)) || any(pixel >= vec2i(textureDimensions(depth))) { return 0.0; }
    let z = textureLoad(depth, pixel, 0);
    if z == 0.0 { return 0.0; }
    // Reverse depth, matching viewport.wgsl.
    if params.far > 0.0 { return params.far - z * (params.far - 0.001); }
    return 0.001 / z;
}

fn horizon(pixel: vec2i, center: f32, distance: f32) -> f32 {
    let neighbor = linear_depth(pixel);
    if neighbor == 0.0 { return 0.0; }
    let slope = (center - neighbor) / distance;
    return slope * inverseSqrt(1.0 + slope * slope) * (1.0 - smoothstep(2.0, 6.0, abs(slope)));
}

// Trace towards the key light in viewport.wgsl, fading distant contacts.
fn contact(pixel: vec2i, z: f32, unit: f32) -> f32 {
    let span = length(params.key);
    if params.shadow == 0u || span < 0.0001 { return 1.0; }
    var shade = 0.0;
    for(var i = 2u; i <= params.shadow; i += 2u) {
        let delta = round(normalize(params.key * vec2f(1,-1)) * f32(i));
        let neighbor = linear_depth(pixel + vec2i(delta) * i32(params.scale));
        if neighbor == 0.0 { continue; }
        let gap = (z - neighbor) / unit - length(delta) * 0.7 / span;
        let hit = smoothstep(0.6, 2.0, gap) * (1.0 - smoothstep(4.0, 12.0, gap));
        shade = max(shade, hit * (1.0 - f32(i) / f32(params.shadow + 2u)));
    }
    return 1.0 - 0.38 * shade;
}

fn visibility(pixel: vec2i) -> f32 {
    if params.radius == 0u && params.shadow == 0u { return 1.0; }
    let z = linear_depth(pixel);
    if z == 0.0 { return 1.0; }
    let unit = select(z, 1.0, params.far > 0.0) / params.focal;
    // Opposite samples cancel on a tilted plane and reinforce in creases.
    let directions = array(vec2f(1,0), vec2f(0,1), vec2f(0.707,0.707), vec2f(-0.707,0.707));
    var sum = 0.0;
    for (var i = 0u; i < 4u; i++) {
        for (var r = 2u; r <= params.radius; r *= 2u) {
            let delta = round(directions[i] * f32(r));
            let offset = vec2i(delta) * i32(params.scale);
            let d = unit * length(delta);
            let pair = horizon(pixel + offset, z, d) + horizon(pixel - offset, z, d);
            sum += max(pair - 0.06, 0.0);
        }
    }
    return (1.0 - min(0.55, sum * 0.06)) * contact(pixel,z,unit);
}

// Only blend corners with two adjacent contrasting neighbors. Preserve
// straight edges and isolated lines. All colors are premultiplied.
fn smooth_edge(p: vec2i, c: vec4f) -> vec4f {
    let hi = vec2i(textureDimensions(color)) - 1;
    let offsets = array(vec2i(1,0),vec2i(0,1),vec2i(-1,0),vec2i(0,-1));
    var neighbors = vec4f(0.0);
    var direction = vec2i(0);
    var count = 0u;
    for (var i=0u; i<4u; i++) {
        let d = offsets[i];
        let q = textureLoad(color,clamp(p+d, vec2i(0), hi),0);
        let diff = abs(c-q);
        if max(diff.a, dot(diff.rgb,vec3f(0.213,0.715,0.072))) > 0.12 {
            direction += d;
            neighbors += q;
            count++;
        }
    }
    if count == 2u && all(direction != vec2i(0)) { return mix(c, neighbors * 0.5, 0.25); }
    return c;
}

@compute @workgroup_size(8, 8)
fn resolve(@builtin(global_invocation_id) id: vec3u) {
    if any(id.xy >= textureDimensions(result)) { return; }
    var sum = vec4f(0.0);
    for (var y = 0u; y < params.scale; y++) {
        for (var x = 0u; x < params.scale; x++) {
            let p = vec2i(id.xy * params.scale + vec2u(x, y));
            var c = textureLoad(color, p, 0);
            if params.aa != 0u { c = smooth_edge(p,c); }
            if c.a > 0.0 {
                let rgb = clamp(c.rgb / c.a, vec3f(0.0), vec3f(1.0));
                let linear = select(pow((rgb + 0.055) / 1.055, vec3f(2.4)), rgb / 12.92, rgb <= vec3f(0.04045));
                sum += vec4f(linear * visibility(p), 1.0) * c.a;
            }
        }
    }
    let alpha = sum.a / f32(params.scale * params.scale);
    let linear = sum.rgb / max(sum.a, 1e-8);
    let rgb = select(1.055 * pow(linear, vec3f(1.0 / 2.4)) - 0.055, linear * 12.92, linear <= vec3f(0.0031308));
    textureStore(result, id.xy, vec4f(rgb, 1.0) * alpha);
}
