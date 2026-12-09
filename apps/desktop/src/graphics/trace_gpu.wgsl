struct Trace {
    world_start: vec2<f32>,
    world_end: vec2<f32>,
    start_offset: vec2<f32>,
    end_offset: vec2<f32>,
    timing_ms: i32,
    group_slot: u32,
    flags: u32,
    zero_length_end_ms: i32,
}

struct GroupState {
    now_offset: vec2<f32>,
    hidden: u32,
    pad: u32,
}

struct Parameters {
    count: u32,
    now: i32,
    conflict: u32,
    splits: u32,
    void_color: vec4<f32>,
    body_start: u32,
    body_end: u32,
    mesh_index_start: u32,
    judgment_offset: u32,
    normal_low: array<vec4<f32>, 4>,
    normal_high: array<vec4<f32>, 4>,
    word_offset: u32,
    velocity_scale: f32,
}

fn relative_z(now: vec2<f32>, endpoint: vec2<f32>, velocity_scale: f32) -> f32 {
    return ((now.x - endpoint.x) + (now.y - endpoint.y)) * velocity_scale;
}

// Compute entry points
struct Indirect {
    indices: u32,
    instances: u32,
    first_index: u32,
    base_vertex: i32,
    first_instance: u32,
}

@group(0) @binding(0) var<storage, read> traces: array<Trace>;
@group(0) @binding(1) var<storage, read> slopes: array<u32>;
@group(0) @binding(2) var<storage, read> groups: array<GroupState>;
@group(0) @binding(3) var<uniform> config: Parameters;
@group(0) @binding(4) var<storage, read_write> visibility: array<vec2<u32>>;
@group(0) @binding(5) var<storage, read_write> counts: array<vec2<u32>>;
@group(0) @binding(6) var<storage, read_write> compact: array<u32>;
@group(0) @binding(7) var<storage, read_write> draws: array<Indirect>;
@group(0) @binding(8) var<storage, read> cuts: array<u32>;

const WORKGROUP = 256u;
const WORD_BITS = 32u;
const WORDS_PER_BLOCK = WORKGROUP / WORD_BITS;
var<workgroup> scan: array<u32, WORKGROUP>;
var<workgroup> masks: array<u32, WORDS_PER_BLOCK>;

fn block_count(length: u32) -> u32 {
    return (length + WORKGROUP - 1u) / WORKGROUP;
}

fn visible(instance: u32) -> bool {
    let trace_id = (instance & 0x7fffffffu) / 2u;
    let mask = cuts[2u * config.splits + trace_id / 32u];
    let overridden = (mask & (1u << (trace_id % 32u))) != 0u;
    if (instance & 0x80000000u) != 0u {
        return overridden;
    }
    if overridden {
        return false;
    }
    let trace = traces[trace_id];
    let group = groups[trace.group_slot];
    if group.hidden != 0u {
        return false;
    }
    let start = relative_z(group.now_offset, trace.start_offset, config.velocity_scale);
    if (trace.flags & 4u) != 0u {
        let expired = (trace.flags & 8u) != 0u && config.now > trace.zero_length_end_ms;
        if start > 0.0 || (config.now > trace.timing_ms && expired) {
            return false;
        }
        return start >= -90.0;
    }
    if trace.timing_ms <= config.now {
        return false;
    }
    let end = relative_z(group.now_offset, trace.end_offset, config.velocity_scale);
    return min(start, end) <= 90.0 && max(start, end) >= -90.0;
}

// Each workgroup supplies inclusive ranks within its 256 candidates. Zero
// candidates still contribute a rank, so an arbitrary authored split can be
// translated to its compacted position without a binary search or readback.
fn scan_inclusive(lane: u32, value: u32) -> u32 {
    scan[lane] = value;
    workgroupBarrier();
    for (var stride = 1u; stride < WORKGROUP; stride *= 2u) {
        var left = 0u;
        if lane >= stride {
            left = scan[lane - stride];
        }
        workgroupBarrier();
        scan[lane] += left;
        workgroupBarrier();
    }
    return scan[lane];
}

@compute @workgroup_size(256)
fn count_visible(@builtin(workgroup_id) block: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    let length = 2u * config.count;
    let index = block.x * WORKGROUP + lane;
    var live = false;
    if index < length {
        live = visible(slopes[index]);
    }
    // One mask and a local prefix cover 32 consecutive authored slopes.
    // Invisible lanes need neither an individual rank nor a scatter write.
    scan[lane] = u32(live);
    workgroupBarrier();
    if lane < WORDS_PER_BLOCK {
        var mask = 0u;
        for (var bit = 0u; bit < WORD_BITS; bit++) {
            mask |= scan[WORD_BITS * lane + bit] << bit;
        }
        masks[lane] = mask;
    }
    workgroupBarrier();
    if lane < WORDS_PER_BLOCK {
        var prefix = 0u;
        for (var i = 0u; i < lane; i++) {
            prefix += countOneBits(masks[i]);
        }
        let mask = masks[lane];
        visibility[block.x * WORDS_PER_BLOCK + lane] = vec2<u32>(mask, prefix);
        if lane == WORDS_PER_BLOCK - 1u {
            counts[block.x] = vec2<u32>(prefix + countOneBits(mask), 0u);
        }
    }
}

// Combine the sorted CPU inclusion bits with the small minority of authored
// slopes that still need a depth test. No invocation visits an inactive segment.
@compute @workgroup_size(256)
fn count_words(@builtin(workgroup_id) block: vec3<u32>, @builtin(local_invocation_index) lane:u32) {
    let word = block.x * WORKGROUP + lane;
    let length = 2u * config.count;
    let words = (length + 31u) / 32u;
    var mask = 0u;
    if word < words {
        mask = cuts[config.word_offset + word];
        var check = slopes[length + word];
        while check != 0u {
            let bit = firstTrailingBit(check);
            if visible(slopes[word * 32u + bit]) { mask |= 1u << bit; }
            check &= check - 1u;
        }
    }
    let n = countOneBits(mask);
    let prefix = scan_inclusive(lane,n);
    if word < words { visibility[word] = vec2<u32>(mask,prefix-n); }
    if lane == WORKGROUP-1u { counts[block.x] = vec2<u32>(prefix,0u); }
}

fn words_per_count() -> u32 { return select(WORDS_PER_BLOCK, WORKGROUP, config.word_offset != 0u); }

@compute @workgroup_size(256)
fn prefix_counts(@builtin(local_invocation_index) lane: u32) {
    let blocks = block_count(select(2u * config.count, (2u*config.count+31u)/32u,config.word_offset != 0u));
    let width = block_count(blocks);
    let first = lane * width;
    let last = min(first + width, blocks);
    var total = 0u;
    for (var i = first; i < last; i++) {
        total += counts[i].x;
    }
    var prefix = scan_inclusive(lane, total) - total;
    for (var i = first; i < last; i++) {
        let n = counts[i].x;
        counts[i].y = prefix;
        prefix += n;
    }
}

fn before(i: u32) -> u32 {
    if i == 0u { return 0u; }
    let previous = i - 1u;
    let word = visibility[previous / WORD_BITS];
    let through = 0xffffffffu >> (31u - previous % WORD_BITS);
    return counts[(previous / WORD_BITS) / words_per_count()].y + word.y + countOneBits(word.x & through);
}

@compute @workgroup_size(256)
fn scatter_visible(@builtin(workgroup_id) block: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    let length = 2u * config.count;
    let index = block.x * WORKGROUP + lane;
    // Dispatch one lane per visibility word rather than one lane per slope.
    // Iterate only the live bits, which are sparse on long pressure charts.
    if index < (length + WORD_BITS - 1u) / WORD_BITS {
        let word = visibility[index];
        var destination = counts[index / words_per_count()].y + word.y;
        var mask = word.x;
        while mask != 0u {
            let bit = firstTrailingBit(mask);
            let instance = slopes[index * WORD_BITS + bit] & 0x7fffffffu;
            var state = 0u;
            if config.judgment_offset != 0u {
                let id = instance / 2u;
                let page = cuts[config.judgment_offset + id / 256u];
                if page != 0u {
                    state = (cuts[config.judgment_offset + page + (id % 256u) / 16u] >> (2u * (id % 16u))) & 3u;
                }
            }
            compact[destination] = instance | (state << 29u);
            destination += 1u;
            mask &= mask - 1u;
        }
    }
    if index <= config.splits {
        var first = vec2<u32>(0u, config.body_start);
        var last = vec2<u32>(length, config.body_end);
        let slot = 2u * index;
        if index > 0u { first = vec2<u32>(cuts[slot - 2u], cuts[slot - 1u]); }
        if index < config.splits { last = vec2<u32>(cuts[slot], cuts[slot + 1u]); }
        let start = before(first.x);
        draws[slot] = Indirect(last.y - first.y, 1u, config.mesh_index_start + first.y, 0, length);
        draws[slot + 1u] = Indirect(6u, before(last.x) - start, 0u, 0, start);
    }
}

// Render entry points
@group(2) @binding(0) var<storage, read> traces: array<Trace>;
@group(2) @binding(1) var<storage, read> groups: array<GroupState>;
@group(2) @binding(2) var<uniform> config: Parameters;
@group(2) @binding(3) var<storage, read> compact: array<u32>;

struct OrderedTrace {
    instance: u32,
    start_z: f32,
    end_z: f32,
}
@group(2) @binding(4) var<storage, read> ordered: array<OrderedTrace>;

const TRACE_WIDTH = 0.15;
const NORMAL_WIDTH = 0.9;


struct TraceVertex {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @interpolate(flat) @location(2) texture_slot: u32,
    @location(3) world_z: f32,
}

struct Point {
    position: vec3<f32>,
    uv: vec2<f32>,
}

fn range_at_depth(start: f32, end: f32) -> vec2<f32> {
    if start == end { return vec2<f32>(0.0, 1.0); }
    let min_depth = (-100.0 - start) / (end - start);
    let max_depth = (100.0 - start) / (end - start);
    return vec2<f32>(max(0.0, min(min_depth, max_depth)), min(1.0, max(min_depth, max_depth)));
}

@vertex
fn trace_vertex(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) index: u32,
    @location(0) mesh_position: vec3<f32>,
    @location(1) mesh_color: vec4<f32>,
    @location(2) mesh_uv: vec2<f32>,
    @location(4) mesh_texture: u32,
) -> TraceVertex {
    let mesh = 2u * config.count;
    if index == mesh {
        return TraceVertex(camera.transform * vec4<f32>(mesh_position, 1.0), mesh_color, mesh_uv, mesh_texture, 0.0);
    }
    let aux = index > mesh;
    var head = false;
    var state = 0u;
    var slope = 0u;
    var trace: Trace;
    var depths: vec2<f32>;
    if aux {
        let item = ordered[index - mesh - 1u];
        head = (item.instance & 0x80000000u) != 0u;
        state = (item.instance >> 29u) & 3u;
        trace = traces[item.instance & 0x1fffffffu];
        depths = vec2<f32>(item.start_z, item.end_z);
    } else {
        state = compact[index] >> 29u;
        let instance = compact[index] & 0x1fffffffu;
        slope = instance & 1u;
        trace = traces[instance / 2u];
        let offset = groups[trace.group_slot].now_offset;
        let start_z = relative_z(offset, trace.start_offset, config.velocity_scale);
        let end_z = select(relative_z(offset, trace.end_offset, config.velocity_scale), start_z, (trace.flags & 4u) != 0u);
        depths = vec2<f32>(start_z, end_z);
    }
    let start = vec3<f32>(trace.world_start, depths.x);
    let end = vec3<f32>(trace.world_end, depths.y);
    let gold = (trace.flags & 1u) != 0u;
    let normal = (trace.flags & 16u) != 0u;
    let width = select(TRACE_WIDTH, NORMAL_WIDTH, normal);
    var color = vec4<f32>(config.void_color.rgb, 0.4166667);
    var slot = 19u;
    if gold {
        color = vec4<f32>(1.0, 1.0, 1.0, 0.65 * (188.0 / 255.0));
        slot = 41u;
    }
    if normal {
        let index = (trace.flags >> 5u) & 3u;
        let height = clamp(abs(bitcast<f32>(select(trace.zero_length_end_ms, trace.timing_ms, head))), 0.0, 1.0);
        let low = config.normal_low[index].rgb;
        let high = config.normal_high[index].rgb;
        let distance = -select(end.z, start.z, head);
        let fade = select(
            (225.0 + (75.0 - 225.0) * clamp((distance - 85.0) * 0.1, 0.0, 1.0)) / 255.0,
            1.0,
            distance < 85.0,
        );
        let alpha = ((225.0 / 255.0) * (225.0 / 255.0)) * select(1.0, 0.85, (state & 2u) != 0u) * fade;
        color = vec4<f32>(low + (high - low) * height, select(alpha, alpha * (225.0 / 255.0), head));
        slot = select(18u, 19u, (state & 1u) != 0u);
    }
    var point: Point;
    if head {
        let ridge = vec3<f32>(start.x, start.y + width * 0.5, start.z);
        let tip = vec3<f32>(start.x, start.y - width * 0.5, start.z + width);
        let left = vec3<f32>(start.x - width, tip.y, start.z);
        let right = vec3<f32>(start.x + width, tip.y, start.z);
        let positions = array(ridge,tip,left,right);
        let uv = array(vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0));
        let uv_indices = array(0u,1u,2u,1u);
        point = Point(positions[vertex], uv[uv_indices[vertex]]);
    } else {
        let range = range_at_depth(start.z, end.z);
        let seg_start = start + (end - start) * range.x;
        let seg_end = start + (end - start) * range.y;
        let corner = vertex;
        let far = corner == 1u || corner == 2u;
        let right = corner >= 2u;
        let endpoint = select(seg_start, seg_end, far);
        if aux {
            let scale = select(125.0 / 255.0, 188.0 / 255.0, gold);
            let shadow = f32(config.conflict);
            let alpha = select(
                select(30.0 / 255.0, 10.0 / 255.0, config.conflict != 0u) * scale,
                select(50.0 / 255.0, 20.0 / 255.0, config.conflict != 0u) * color.a,
                normal,
            );
            color = vec4<f32>(vec3<f32>(shadow), alpha);
            slot = 0u;
            point = Point(vec3<f32>(endpoint.x + select(-width, width, right), 0.028, endpoint.z), vec2<f32>(0.0));
        } else {
            let side = select(-width, width, slope != 0u);
            let position = endpoint + vec3<f32>(select(0.0, side, right), select(width * 0.5, -width * 0.5, right), 0.0);
            let uv = vec2<f32>(select(0.01, 0.99, right), 0.99 - select(range.x, range.y, far) * 0.98);
            point = Point(position, uv);
        }
        if range.x >= range.y || all(seg_start == seg_end) {
            point.position = vec3<f32>(0.0);
        }
    }
    return TraceVertex(camera.transform * vec4<f32>(point.position, 1.0), color, point.uv, slot, point.position.z);
}

@fragment
fn trace_fragment(input: TraceVertex) -> @location(0) vec4<f32> {
    if abs(input.world_z) > 90.0 { discard; }
    let color = sample_skin(FragmentInput(input.position, input.color, input.uv, input.texture_slot)) * input.color;
    if color.a < 0.004 { discard; }
    return color;
}
