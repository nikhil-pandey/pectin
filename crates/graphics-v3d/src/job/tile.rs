//! Generic per-tile command lists. Translated from mfv3d_job.c, based on
//! Mesa 26.3.2 v3dvx_cmd_buffer.c and v3dx_rcl.c. See third_party/licenses/mesa.txt.

use super::format::*;
use super::pack::Commands;
use super::render::{Job, LOAD};
use super::setup::MAX_TARGETS;
use super::target::image_format;
use super::{RASTER, Surface, UIF_NO_XOR, UIF_XOR, swap_rb};

const LOAD_TILE: u8 = 30;
const STORE_TILE: u8 = 29;
const ALL_SAMPLES: u8 = 3;
const RESOLVE_4X: u8 = 1;

#[derive(Clone, Copy, Default)]
enum Image {
    #[default]
    Color,
    Second,
    Copy,
    DepthStencil(usize),
    Target(usize),
    Resolve(usize),
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Transfer {
    image: Image,
    pub address: u32,
}

impl Transfer {
    pub(crate) fn surface<'a>(&self, job: &'a Job) -> &'a Surface {
        match self.image {
            Image::Color => &job.color,
            Image::Second => &job.color1,
            Image::Copy => &job.copy,
            Image::DepthStencil(i) => &job.zs[i].surf,
            Image::Target(i) => &job.rt[i].surf,
            Image::Resolve(i) => &job.rt[i].resolve,
        }
    }

    fn emit(&self, cl: &mut Commands<'_>, job: &Job, layer: u32, opcode: u8) {
        let surface = self.surface(job);
        let mut samples = if job.msaa { ALL_SAMPLES } else { 0 };
        let mut swap = swap_rb(surface.format);
        let (buffer, stride) = match self.image {
            Image::Color | Image::Copy => (0, 0),
            Image::Second => {
                // The compositor's second attachment loads without a channel swap.
                swap &= opcode == STORE_TILE;
                (1, 0)
            }
            Image::DepthStencil(i) => {
                swap = false;
                let aspect = match surface.format {
                    S8 => 10,
                    D24S8 => 11,
                    _ => 9,
                };
                (aspect, job.zs[i].layer_stride)
            }
            Image::Target(i) => (i as u8, job.rt[i].layer_stride),
            Image::Resolve(i) => {
                samples = RESOLVE_4X;
                (i as u8, 0)
            }
        };
        let memory = match surface.tiling {
            UIF_NO_XOR => 4,
            UIF_XOR => 5,
            _ => 0,
        };
        let pitch = if surface.tiling == RASTER {
            surface.stride
        } else {
            surface.padded_height_ub
        };
        let image = image_format(surface.format);
        let address = self.address.wrapping_add(layer.wrapping_mul(stride));
        let mut packet = [0; 13];
        packet[0] = opcode;
        packet[1] = buffer | (memory << 4);
        packet[2] = (image << 4) | (samples << 2);
        packet[3] = (image >> 4) | (u8::from(swap) << 4);
        packet[4..7].copy_from_slice(&(pitch << 4).to_le_bytes()[..3]);
        packet[9..].copy_from_slice(&address.to_le_bytes());
        cl.emit(&packet);
    }
}

// At most one load, store and resolve for each color attachment, plus
// one load and one store each for depth and stencil.
#[derive(Default)]
pub(crate) struct TileList {
    transfers: [Transfer; MAX_TARGETS * 3 + 4],
    count: usize,
    loads: usize,
    clear: bool,
}

impl TileList {
    fn push(&mut self, image: Image) {
        self.transfers[self.count].image = image;
        self.count += 1;
    }

    pub(crate) fn transfers(&mut self) -> &mut [Transfer] {
        &mut self.transfers[..self.count]
    }

    pub(crate) fn new(job: &Job) -> Self {
        let mut list = Self::default();
        let targets = &job.rt[..job.nrt as usize];
        if job.general {
            for (i, rt) in targets.iter().enumerate() {
                if !rt.surf.bo.is_null() {
                    if rt.load == LOAD {
                        list.push(Image::Target(i));
                    } else {
                        list.clear = true;
                    }
                }
            }
        } else if job.has_color {
            if job.load == LOAD {
                list.push(Image::Color);
                if job.has_color1 && !job.color1_out {
                    list.push(Image::Second);
                }
            } else {
                list.clear = true;
            }
        }
        for (i, zs) in job.zs.iter().enumerate() {
            if !zs.surf.bo.is_null() && zs.load {
                list.push(Image::DepthStencil(i));
            }
        }
        list.loads = list.count;
        for (i, zs) in job.zs.iter().enumerate() {
            if !zs.surf.bo.is_null() && zs.store {
                list.push(Image::DepthStencil(i));
            }
        }
        // Early clear is shared by depth and stencil. Reset any aspect
        // which won't be reloaded for the next tile.
        let [z, s] = &job.zs;
        list.clear |= z.load != s.load || (!z.load && (z.store || s.store));
        if job.general {
            for (i, rt) in targets.iter().enumerate() {
                if rt.surf.bo.is_null() {
                    continue;
                }
                if rt.store {
                    list.push(Image::Target(i));
                }
                if job.msaa && !rt.resolve.bo.is_null() {
                    list.push(Image::Resolve(i));
                }
            }
        } else if job.has_color {
            if !job.copy_only {
                list.push(Image::Color);
            }
            if job.has_copy {
                list.push(Image::Copy);
            }
            if job.has_color1 && (!job.color1_out || job.color1_store) {
                list.push(Image::Second);
            }
        }
        list
    }

    pub(super) fn emit(&self, job: &Job, cl: &mut Commands<'_>, layer: u32, covered: bool) -> u32 {
        let start = cl.align_state();
        cl.emit(&[125]); // TILE_COORDINATES_IMPLICIT
        if !covered {
            for transfer in &self.transfers[..self.loads] {
                transfer.emit(cl, job, layer, LOAD_TILE);
            }
        }
        cl.emit(&[26]); // END_OF_LOADS
        if job.draw_count != 0 {
            cl.emit(&[56, 2]); // PRIM_LIST_FORMAT, the binner starts with triangles
            cl.emit(&[54, 0, 0, 0, 0]); // SET_INSTANCEID
            cl.emit(&[21, 0]); // BRANCH_TO_IMPLICIT_TILE_LIST
            if job.counted {
                cl.emit(&[92, 0, 0, 0, 0]); // turn off the occlusion counter
            }
        }
        if self.loads == self.count {
            cl.empty_store();
        }
        for transfer in &self.transfers[self.loads..self.count] {
            transfer.emit(cl, job, layer, STORE_TILE);
        }
        if self.clear {
            cl.emit(&[25]); // CLEAR_RENDER_TARGETS
        }
        cl.emit(&[27]); // END_OF_TILE_MARKER
        cl.return_from_sub_list();
        start
    }
}

impl Commands<'_> {
    pub(super) fn empty_store(&mut self) {
        self.emit(&[STORE_TILE, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]); // NONE
    }
}
