struct Bounds {
    owner: u32,
    left: atomic<u32>,
    top: atomic<u32>,
    right: atomic<u32>,
    bottom: atomic<u32>,
}

@group(0) @binding(0) var opaque: texture_2d<u32>;
@group(0) @binding(1) var transparent: texture_2d<u32>;
@group(0) @binding(2) var<storage, read_write> watched: array<Bounds>;

fn slot_for(owner: u32) -> u32 {
    if owner == 0u {
        return 0u;
    }
    var low = 1u;
    var high = arrayLength(&watched);
    while low < high {
        let mid = low + (high - low) / 2u;
        let key = watched[mid].owner;
        if key == owner {
            return mid;
        }
        if key < owner {
            low = mid + 1u;
        } else {
            high = mid;
        }
    }
    return 0u;
}

fn grow(owner: u32, left: u32, right: u32, y: u32) {
    let slot = slot_for(owner);
    if slot != 0u {
        atomicMin(&watched[slot].left, left);
        atomicMin(&watched[slot].top, y);
        atomicMax(&watched[slot].right, right);
        atomicMax(&watched[slot].bottom, y + 1u);
    }
}

// One invocation reduces a short run of pixels, so a broad visible face needs one update per run.
@compute @workgroup_size(8, 8)
fn bounds(@builtin(global_invocation_id) at: vec3<u32>) {
    let size = textureDimensions(opaque);
    if at.y >= size.y {
        return;
    }
    let use_transparent = watched[0].owner != 0u;
    var first = at.x * 8u;
    let stop = min(first + 8u, size.x);
    var run = 0u;
    for (var x = first; x < stop; x += 1u) {
        let pixel = vec2<i32>(i32(x), i32(at.y));
        var owner = 0u;
        if use_transparent {
            owner = textureLoad(transparent, pixel, 0).x;
        }
        if owner == 0u {
            owner = textureLoad(opaque, pixel, 0).y;
        }
        if owner != run {
            grow(run, first, x, at.y);
            first = x;
            run = owner;
        }
    }
    grow(run, first, stop, at.y);
}
