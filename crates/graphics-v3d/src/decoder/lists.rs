//! V3D 7.1 command-list validation from tests/graphics/command_decoder.c.
//! Inspect the packets Mesa recognizes, independently of the job emitter.
#![forbid(unsafe_code)]
use super::{
    Validator,
    mesa::{self, Fault, Packet, Submission},
};
use std::vec::Vec;

const FLUSH: u16 = 4;
const START_BINNING: u16 = 6;
const END_RENDERING: u16 = 13;
const BRANCH: u16 = 17;
const RETURN: u16 = 18;
const GENERIC: u16 = 20;
const IMPLICIT_BRANCH: u16 = 21;
const SUPERTILE: u16 = 23;
const END_LOADS: u16 = 26;
const END_TILE: u16 = 27;
const STORE: u16 = 29;
const LOAD: u16 = 30;
const SHADER: u16 = 64;
const GEOMETRY: u16 = 66;
const DEPTH_LIMITS: u16 = 93;
const CFG_BITS: u16 = 96;
const LAYERS: u16 = 119;
const BINNING_CONFIG: u16 = 120;
const SUPERTILE_CONFIG: u16 = 122;
const TILE_BASE: u16 = 123;
const IMPLICIT_COORDINATES: u16 = 125;
const INITIAL_BLOCK: u16 = 126;
// Opcode 121 is distinguished by the low three bits of byte one.
const COMMON: u16 = 0x100;
const ZS: u16 = 0x101;
const TARGET: u16 = 0x102;

fn primitive(op: u16) -> bool {
    // Indexed or array primitives, ordinary and instanced.
    matches!(op, 32 | 34 | 36 | 38)
}

#[derive(Default)]
struct Walk<'a> {
    packets: Vec<Packet<'a>>,
    end: u32,
}

impl Walk<'_> {
    fn first(&self, op: u16) -> Option<usize> {
        self.packets.iter().position(|p| p.id() == op)
    }
    fn last_is(&self, op: u16) -> bool {
        self.packets.last().is_some_and(|p| p.id() == op)
    }
    fn last_name(&self) -> &str {
        self.packets.last().map_or("", |p| p.name)
    }
    fn count(&self, op: u16) -> u32 {
        self.packets.iter().filter(|p| p.id() == op).count() as u32
    }
}

impl<'a> Validator<'a> {
    fn walk(
        &mut self,
        what: &str,
        [start, end]: [u32; 2],
        tile: bool,
        mut lists: Option<&mut Vec<[u32; 2]>>,
    ) -> Option<Walk<'a>> {
        let mut walk = Walk::default();
        let mut addr = start;
        let mut back = 0;
        while end == 0 || addr != end {
            let packet = match self.mesa.packet(addr) {
                Ok(packet) => packet,
                Err(fault) => {
                    match fault {
                        Fault::Missing => {
                            error!(self, "{what}: address 0x{addr:08x} outside the job BOs")
                        }
                        Fault::Unknown(op) => {
                            error!(self, "{what} @0x{addr:08x}: unknown opcode {op}")
                        }
                        Fault::Truncated => {
                            error!(self, "{what} @0x{addr:08x}: packet runs off its BO")
                        }
                    }
                    return None;
                }
            };
            let name = packet.name;
            packet.addresses(|field, value| {
                error!(self, "{name} @0x{addr:08x}: field '{field}' = {value}");
            });
            let op = packet.id();
            let next = addr.wrapping_add(packet.length);
            match op {
                SHADER | GEOMETRY => {
                    let [record, attributes, ..] = packet.words();
                    if op == SHADER {
                        self.shader_record(record, attributes, false);
                    } else {
                        self.geometry_record(record, attributes);
                    }
                }
                GENERIC => {
                    if let Some(lists) = lists.as_mut() {
                        if lists.len() < 256 {
                            let [start, end, ..] = packet.words();
                            lists.push([start, end]);
                        } else {
                            error!(self, "{what}: more than 256 generic tile lists");
                        }
                    }
                }
                CFG_BITS => self.depth_on = packet.words()[0] != 0,
                DEPTH_LIMITS => {
                    self.depth_set = true;
                    let [low, high, ..] = packet.words().map(f32::from_bits);
                    self.stats.depth_bounds_min = low;
                    self.stats.depth_bounds_max = high;
                    if low.is_nan() || high.is_nan() || low > high {
                        error!(
                            self,
                            "{what} @0x{addr:08x}: depth bounds {} are empty",
                            mesa::limits(low, high)
                        );
                    }
                }
                _ if primitive(op) => {
                    if back != 0 && self.stats.draws < 64 {
                        self.stats.called |= 1u64 << self.stats.draws;
                    }
                    self.stats.draws = self.stats.draws.wrapping_add(1);
                    if self.depth_on {
                        self.stats.depth_bounds_draws =
                            self.stats.depth_bounds_draws.wrapping_add(1);
                        if !self.depth_set {
                            error!(
                                self,
                                "{what} @0x{addr:08x}: a draw with the depth bounds test on and no DEPTH_BOUNDS_TEST_LIMITS"
                            );
                        }
                    }
                }
                _ => {}
            }
            let branch = (op == BRANCH).then(|| packet.words()[0]);
            // The original walk records only its first 1024 packets while
            // still decoding every instruction and checking all addresses.
            if walk.packets.len() < 1024 {
                walk.packets.push(packet);
            }
            if let Some(target) = branch {
                if back != 0 {
                    error!(
                        self,
                        "{what} @0x{addr:08x}: a called list calls another one"
                    );
                    return None;
                }
                back = next;
                addr = target;
            } else if back != 0 && op == RETURN {
                addr = back;
                back = 0;
            } else {
                addr = next;
                if tile && op == RETURN {
                    break;
                }
            }
        }
        walk.end = addr;
        Some(walk)
    }

    pub(super) fn check(&mut self, submission: Submission) {
        let [address, size] = submission.allocation;
        if !self.mesa.resident(address, size) || !self.mesa.resident(submission.state, 4) {
            error!(
                self,
                "tile alloc / tile state memory not inside the job BOs"
            );
        }
        let binning = submission.bcl[0] != submission.bcl[1];
        let mut config = [0; 4];
        let mut layers = 1;
        if binning && let Some(bcl) = self.walk("BCL", submission.bcl, false, None) {
            self.stats.bcl_packets = bcl.packets.len() as u32;
            let cfg = bcl.first(BINNING_CONFIG);
            let start = bcl.first(START_BINNING);
            let shader = bcl
                .packets
                .iter()
                .position(|p| matches!(p.id(), SHADER | GEOMETRY));
            if let Some(i) = bcl.first(LAYERS) {
                layers = bcl.packets[i].words()[0];
            }
            if cfg.is_none() {
                error!(self, "BCL has no Tile Binning Mode Cfg");
            }
            // Option order matches the native -1 index for a missing packet.
            if start.is_none() || start < cfg {
                error!(
                    self,
                    "BCL: Start Tile Binning missing or before the binning config"
                );
            }
            if shader.is_some() && shader < start {
                error!(self, "BCL: draw state before Start Tile Binning");
            }
            if !bcl.last_is(FLUSH) {
                error!(
                    self,
                    "BCL does not end with Flush (ends with '{}')",
                    bcl.last_name()
                );
            }
            if let Some(i) = cfg {
                config = bcl.packets[i].words();
            }
            let first = bcl.packets.iter().position(|p| primitive(p.id()));
            if first.is_some() && (shader.is_none() || shader > first) {
                error!(self, "BCL: primitive before any GL Shader State");
            }
        }
        let mut lists = Vec::new();
        if let Some(rcl) = self.walk("RCL", submission.rcl, false, Some(&mut lists)) {
            self.rendering(
                &rcl,
                submission.rcl[0],
                config,
                layers,
                binning,
                lists.len() as u32,
            );
        }
        if lists.is_empty() {
            error!(self, "RCL has no Start Address of Generic Tile List");
        }
        for [start, end] in lists {
            if let Some(tile) = self.walk("generic tile list", [start, 0], true, None) {
                self.tile(&tile, end, binning);
            }
        }
    }

    fn rendering(
        &mut self,
        rcl: &Walk<'_>,
        start: u32,
        config: [u32; 4],
        layers: u32,
        binning: bool,
        lists: u32,
    ) {
        self.stats.rcl_packets = rcl.packets.len() as u32;
        if rcl.first(COMMON) != Some(0) {
            let name = rcl.packets.first().map_or("", |p| p.name);
            error!(
                self,
                "RCL must start with Tile Rendering Mode Cfg (Common), starts with '{name}'"
            );
        }
        if !rcl.last_is(END_RENDERING) {
            error!(
                self,
                "RCL does not end with End of rendering (ends with '{}')",
                rcl.last_name()
            );
        }
        let zs = rcl.first(ZS);
        let initial = rcl.first(INITIAL_BLOCK);
        let target = rcl.first(TARGET);
        if target.is_none() || zs.is_none() || target > zs {
            error!(
                self,
                "RCL: render target config must precede ZS clear values"
            );
        }
        if initial.is_none() || initial < zs {
            error!(
                self,
                "RCL: Tile List Initial Block Size missing or before ZS clear values"
            );
        }
        let coords = rcl.count(SUPERTILE);
        if coords == 0 {
            error!(self, "RCL: no Supertile Coordinates (nothing rendered)");
        }
        self.stats.supertiles = coords;
        if let Some(i) = rcl.first(SUPERTILE_CONFIG) {
            let [width, height, ..] = rcl.packets[i].words();
            let frame = width.wrapping_mul(height);
            if coords == 0 || coords > frame.wrapping_mul(layers) {
                error!(
                    self,
                    "RCL: {coords} supertile coordinates for a {width}x{height} supertile frame of {layers} layer(s)"
                );
            }
            if binning && layers > 1 {
                let bases = rcl.count(TILE_BASE);
                if lists != layers || bases != layers {
                    error!(
                        self,
                        "RCL: {layers} layers binned, {lists} generic tile lists and {bases} tile list bases"
                    );
                }
            }
            if frame > 256 {
                error!(self, "RCL: more than 256 supertiles");
            }
        } else {
            error!(self, "RCL: no Multicore Rendering Supertile Cfg");
        }
        let [width, height, lw, lh] = config;
        if let Some(render) = self.mesa.rendering_config(start)
            && width != 0
            && render != config
        {
            let [w, h, x, y] = render;
            error!(
                self,
                "binning ({width}x{height}, tile log2 {lw}/{lh}) and rendering ({w}x{h}, {x}/{y}) configs disagree"
            );
        }
    }

    fn tile(&mut self, tile: &Walk<'_>, end: u32, binning: bool) {
        self.stats.gtl_packets += tile.packets.len() as u32;
        if tile.end != end {
            error!(
                self,
                "generic tile list: Return at 0x{:08x} but list end is 0x{end:08x}", tile.end
            );
        }
        let loads = tile.first(END_LOADS);
        let branch = tile.first(IMPLICIT_BRANCH);
        let store = tile.first(STORE);
        let marker = tile.first(END_TILE);
        for packet in &tile.packets {
            if packet.id() == LOAD && self.stats.loads < 8 {
                self.stats.load_addr[self.stats.loads as usize] = packet.words()[0];
                self.stats.loads += 1;
            } else if packet.id() == STORE && self.stats.stores < 8 {
                let [addr, buffer, ..] = packet.words();
                if buffer != 8 {
                    self.stats.store_addr[self.stats.stores as usize] = addr;
                    self.stats.stores += 1;
                }
            }
        }
        if tile.first(IMPLICIT_COORDINATES) != Some(0) {
            error!(
                self,
                "generic tile list must start with Tile Coordinates Implicit"
            );
        }
        if loads.is_none() {
            error!(self, "generic tile list has no End of Loads");
        }
        if branch.is_some() && branch < loads {
            error!(
                self,
                "generic tile list branches to the bin list before End of Loads"
            );
        }
        if binning && branch.is_none() {
            error!(
                self,
                "job has a binning list but the tile list never branches to it"
            );
        }
        if !binning && branch.is_some() {
            error!(
                self,
                "tile list branches to a bin list but the job has no binning list"
            );
        }
        if store.is_none() || store < loads {
            error!(self, "generic tile list: no store after End of Loads");
        }
        if marker.is_none() || marker < store {
            error!(
                self,
                "generic tile list: End of Tile Marker missing or before the store"
            );
        }
    }
}
