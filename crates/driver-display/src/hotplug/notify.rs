// SPDX-License-Identifier: MIT
//! IOMobileFramebuffer notification registrations from display_hotplug.hpp at e004004e.
//! H is an opaque client or send-right handle. Its default value is null.
#![forbid(unsafe_code)]

const HOTPLUG: usize = 0;
const VSYNC: usize = 5;
const TYPES: usize = 12;

// IOKit/IOReturn.h, also checked in display_bcm2712.cpp.
const SUCCESS: i32 = 0;
const NO_RESOURCES: i32 = 0xe000_02be_u32 as i32;
const BAD_ARGUMENT: i32 = 0xe000_02c2_u32 as i32;
const NOT_READY: i32 = 0xe000_02d8_u32 as i32;

#[repr(C)]
#[derive(Default)]
pub struct Client<H> {
    pub user: H,
    pub ports: [H; TYPES],
    pub callback: u64,
    pub refcon: u64,
    pub hotplug_ref: [u64; 8],
    pub vsync_ref: [u64; 8],
    pub hotplug_armed: bool,
    pub vsync_armed: bool,
}

#[repr(C)]
#[derive(Default)]
pub struct Table<H> {
    clients: [Client<H>; 16],
}

impl<H: Copy + Default + Eq> Table<H> {
    pub fn find(&mut self, user: H) -> Option<&mut Client<H>> {
        self.clients
            .iter_mut()
            .find(|c| c.user != H::default() && c.user == user)
    }

    // On failure MIG retains the new right. A replaced right is released by
    // the native owner only after it updates the interrupt mask and unlocks.
    pub fn register(&mut self, user: H, kind: u32, port: H, old: &mut H) -> i32 {
        let index = kind as usize;
        let null = H::default();
        if index >= TYPES || user == null {
            return BAD_ARGUMENT;
        }
        // An earlier free slot must never hide a later registration.
        let client = if let Some(client) = self.find(user) {
            client
        } else {
            let Some(slot) = self.clients.iter_mut().find(|client| client.user == null) else {
                return NO_RESOURCES;
            };
            *slot = Client {
                user,
                ..Client::default()
            };
            slot
        };
        let Some(right) = client.ports.get_mut(index) else {
            return BAD_ARGUMENT;
        };
        if *right != port {
            if *right != null {
                *old = *right;
            }
            // A changed port invalidates the callout's old async reference.
            match index {
                HOTPLUG => client.hotplug_armed = false,
                VSYNC => client.vsync_armed = false,
                _ => {}
            }
        }
        *right = port;
        SUCCESS
    }

    // External method 72, SetNotify. Power (type 1) and the other in-range
    // types are accepted but have no callouts. The caller builds the async
    // reference synchronously in the task making the SetNotify request.
    pub fn set_notify(
        &mut self,
        user: H,
        callback: u64,
        refcon: u64,
        kind: u32,
        make_ref: impl FnOnce(&mut [u64; 8], H, u64, u64),
    ) -> i32 {
        let index = kind as usize;
        if index >= TYPES {
            return BAD_ARGUMENT;
        }
        if !matches!(index, HOTPLUG | VSYNC) {
            return SUCCESS;
        }
        let Some(client) = self.find(user) else {
            return if callback == 0 { SUCCESS } else { NOT_READY };
        };
        let (port, armed, reference) = if index == HOTPLUG {
            (
                client.ports[HOTPLUG],
                &mut client.hotplug_armed,
                &mut client.hotplug_ref,
            )
        } else {
            (
                client.ports[VSYNC],
                &mut client.vsync_armed,
                &mut client.vsync_ref,
            )
        };
        if callback == 0 {
            *armed = false;
            return SUCCESS;
        }
        if port == H::default() {
            return NOT_READY;
        }
        if index == HOTPLUG {
            client.callback = callback;
            client.refcon = refcon;
        }
        *reference = [0; 8];
        make_ref(reference, port, callback, refcon);
        *armed = true;
        SUCCESS
    }

    // The caller holds the same lock while walking the mask in slot order.
    pub fn armed(&self, kind: u32) -> u16 {
        let mut mask = 0;
        for (i, client) in self.clients.iter().enumerate() {
            if client.user == H::default() {
                continue;
            }
            let active = match kind as usize {
                HOTPLUG => client.hotplug_armed && client.ports[HOTPLUG] != H::default(),
                VSYNC => client.vsync_armed && client.ports[VSYNC] != H::default(),
                _ => false,
            };
            if active {
                mask |= 1 << i;
            }
        }
        mask
    }

    // Client close or free. Return rights in type order for release after unlocking.
    pub fn remove(&mut self, user: H, drop: &mut [H; TYPES]) -> u32 {
        let Some(client) = self.find(user) else {
            return 0;
        };
        let mut count = 0;
        let rights = client.ports.iter().filter(|&&port| port != H::default());
        for (out, &port) in drop.iter_mut().zip(rights) {
            *out = port;
            count += 1;
        }
        *client = Client::default();
        count
    }
}
