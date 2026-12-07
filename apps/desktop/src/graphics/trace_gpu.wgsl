struct Trace {
    world_start: vec2<f32>,
    world_end: vec2<f32>,
    start_offset: vec2<f32>,
    end_offset: vec2<f32>,
    timing_ms: i32,
    group_slot: u32,
    flags: u32,
    event_order: u32,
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
    cuts: array<vec4<u32>, 8>,
}

fn relative_z(now: vec2<f32>, endpoint: vec2<f32>) -> f32 {
    return (now.x - endpoint.x) + (now.y - endpoint.y);
}

// Compute entry points
struct Indirect {
    vertices: u32,
    instances: u32,
    first_vertex: u32,
    first_instance: u32,
}

@group(0) @binding(0) var<storage, read> traces: array<Trace>;
@group(0) @binding(1) var<storage, read> slopes: array<u32>;
@group(0) @binding(2) var<storage, read> groups: array<GroupState>;
@group(0) @binding(3) var<uniform> config: Parameters;
@group(0) @binding(4) var<storage, read_write> ranks: array<u32>;
@group(0) @binding(5) var<storage, read_write> counts: array<vec2<u32>>;
@group(0) @binding(6) var<storage, read_write> compact: array<u32>;
@group(0) @binding(7) var<storage, read_write> draws: array<Indirect>;

const WORKGROUP = 256u;
const BUCKETS = 32u;
const VISIBLE = 0x80000000u;
var<workgroup> scan: array<u32, WORKGROUP>;

fn stream_length(stream: u32) -> u32 {
    return select(config.count, 2u * config.count, stream == 1u);
}

fn stream_base(stream: u32) -> u32 {
    return config.count * (stream + select(0u, 1u, stream == 2u));
}

fn block_count(length: u32) -> u32 {
    return (length + WORKGROUP - 1u) / WORKGROUP;
}

fn block_base(stream: u32) -> u32 {
    return stream * block_count(2u * config.count);
}

fn instance_id(stream: u32, index: u32) -> u32 {
    if stream == 1u {
        return slopes[index];
    }
    return 2u * index;
}

fn visible(stream: u32, instance: u32) -> bool {
    let trace = traces[instance / 2u];
    let group = groups[trace.group_slot];
    if trace.timing_ms <= config.now || group.hidden != 0u {
        return false;
    }
    let start = relative_z(group.now_offset, trace.start_offset);
    if stream == 2u {
        return (trace.flags & 2u) != 0u && start >= -90.15 && start <= 90.0;
    }
    let end = relative_z(group.now_offset, trace.end_offset);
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
    let stream = block.y;
    let length = stream_length(stream);
    if block.x >= block_count(length) { return; }
    let index = block.x * WORKGROUP + lane;
    var live = false;
    if index < length {
        live = visible(stream, instance_id(stream, index));
    }
    let rank = scan_inclusive(lane, u32(live));
    if index < length {
        ranks[stream_base(stream) + index] = rank | select(0u, VISIBLE, live);
    }
    if lane == WORKGROUP - 1u {
        counts[block_base(stream) + block.x] = vec2<u32>(rank, 0u);
    }
}

@compute @workgroup_size(256)
fn prefix_counts(@builtin(workgroup_id) block: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    let stream = block.y;
    let blocks = block_count(stream_length(stream));
    let width = block_count(blocks);
    let base = block_base(stream);
    let first = lane * width;
    let last = min(first + width, blocks);
    var total = 0u;
    for (var i = first; i < last; i++) {
        total += counts[base + i].x;
    }
    var prefix = scan_inclusive(lane, total) - total;
    for (var i = first; i < last; i++) {
        let n = counts[base + i].x;
        counts[base + i].y = prefix;
        prefix += n;
    }
}

fn before(stream: u32, i: u32) -> u32 {
    if i == 0u { return 0u; }
    let previous = i - 1u;
    return counts[block_base(stream) + previous / WORKGROUP].y
        + (ranks[stream_base(stream) + previous] & ~VISIBLE);
}

fn cut(i: u32) -> u32 {
    return config.cuts[i / 4u][i % 4u];
}

@compute @workgroup_size(256)
fn scatter_visible(@builtin(workgroup_id) block: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    let stream = block.y;
    let length = stream_length(stream);
    let base = stream_base(stream);
    let index = block.x * WORKGROUP + lane;
    if index < length {
        let rank = ranks[base + index];
        if (rank & VISIBLE) != 0u {
            let destination = counts[block_base(stream) + block.x].y + (rank & ~VISIBLE) - 1u;
            compact[base + destination] = instance_id(stream, index);
        }
    }
    if block.x == 0u {
        if stream == 1u && lane <= config.splits {
            var first = 0u;
            var last = length;
            if lane > 0u { first = cut(lane - 1u); }
            if lane < config.splits { last = cut(lane); }
            let start = before(stream, first);
            draws[1u + lane] = Indirect(6u, before(stream, last) - start, 0u, base + start);
        } else if stream != 1u && lane == 0u {
            let slot = select(0u, BUCKETS + 1u, stream == 2u);
            draws[slot] = Indirect(6u, before(stream, length), 0u, base);
        }
    }
}

// Render entry points
@group(2) @binding(0) var<storage, read> traces: array<Trace>;
@group(2) @binding(1) var<storage, read> groups: array<GroupState>;
@group(2) @binding(2) var<uniform> config: Parameters;
@group(2) @binding(3) var<storage, read> compact: array<u32>;

const TRACE_WIDTH = 0.15;
const QUAD_CORNERS = array<u32, 6>(0u, 1u, 2u, 0u, 2u, 3u);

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
fn trace_vertex(@builtin(vertex_index) vertex: u32, @builtin(instance_index) index: u32) -> TraceVertex {
    let instance = compact[index];
    let trace = traces[instance / 2u];
    let offset = groups[trace.group_slot].now_offset;
    let start = vec3<f32>(trace.world_start, relative_z(offset, trace.start_offset));
    let end = vec3<f32>(trace.world_end, relative_z(offset, trace.end_offset));
    let gold = (trace.flags & 1u) != 0u;
    var color = vec4<f32>(config.void_color.rgb, 0.4166667);
    var slot = 19u;
    if gold {
        color = vec4<f32>(1.0, 1.0, 1.0, 0.65 * (188.0 / 255.0));
        slot = 41u;
    }
    var point: Point;
    if index >= 3u * config.count {
        let ridge = vec3<f32>(start.x, start.y + TRACE_WIDTH * 0.5, start.z);
        let tip = vec3<f32>(start.x, start.y - TRACE_WIDTH * 0.5, start.z + TRACE_WIDTH);
        let left = vec3<f32>(start.x - TRACE_WIDTH, tip.y, start.z);
        let right = vec3<f32>(start.x + TRACE_WIDTH, tip.y, start.z);
        let positions = array(ridge, tip, left, ridge, right, tip);
        let uv = array(vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0));
        let uv_indices = array(0u, 1u, 2u, 0u, 1u, 1u);
        point = Point(positions[vertex], uv[uv_indices[vertex]]);
    } else {
        let range = range_at_depth(start.z, end.z);
        let seg_start = start + (end - start) * range.x;
        let seg_end = start + (end - start) * range.y;
        let corner = QUAD_CORNERS[vertex];
        let far = corner == 1u || corner == 2u;
        let right = corner >= 2u;
        let endpoint = select(seg_start, seg_end, far);
        if index < config.count {
            let scale = select(125.0 / 255.0, 188.0 / 255.0, gold);
            let shadow = f32(config.conflict);
            color = vec4<f32>(vec3<f32>(shadow), select(30.0 / 255.0, 10.0 / 255.0, config.conflict != 0u) * scale);
            slot = 0u;
            point = Point(vec3<f32>(endpoint.x + select(-TRACE_WIDTH, TRACE_WIDTH, right), 0.028, endpoint.z), vec2<f32>(0.0));
        } else {
            let side = select(-TRACE_WIDTH, TRACE_WIDTH, (instance & 1u) != 0u);
            let position = endpoint + vec3<f32>(select(0.0, side, right), select(TRACE_WIDTH * 0.5, -TRACE_WIDTH * 0.5, right), 0.0);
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
