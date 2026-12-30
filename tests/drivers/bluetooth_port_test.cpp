// SPDX-License-Identifier: MIT
// Runs the port and worker of the real driver against a model of UARTA and the
// chip behind it.
#include "../../drivers/bluetooth/bluetooth_cyw43455.cpp"
#include <algorithm>
#include <cstdio>
#include <deque>
#include <vector>

using namespace pectin;
using namespace pectin::bt;
using Bytes = std::vector<uint8_t>;

namespace pectin::eth { bool get_mac_address(uint8_t *) noexcept { return false; } }
namespace pectin::vmm_identity { void enable_bluetooth() noexcept {} }

static const Bytes reset{1, 3, 12, 0}, reset_reply{4, 14, 4, 1, 3, 12, 0};
static const Bytes query{1, 0x79, 0xfc, 0};
static const Bytes query_reply{4, 14, 10, 1, 0x79, 0xfc, 0, 0x6b, 9, 8, 7, 6, 5};
static const Bytes mapped_reply{4, 14, 10, 1, 0x79, 0xfc, 0, 0x5c, 9, 8, 7, 6, 5};

// RTS stops the chip once the FIFO is full. The chip keeps the rest and
// continues in the middle of the packet as soon as there is room.
static struct Chip {
    static constexpr size_t kFifo = 32;
    std::deque<uint8_t> waiting, fifo;
    Bytes command;
    unsigned resets, queries, confused;
    bool cts = true;
#ifndef PECTIN_CPP_REFERENCE
    unsigned pause_after = 0;
#endif

    void send(const Bytes &b) { waiting.insert(waiting.end(), b.begin(), b.end()); }
    void refill() {
        while (fifo.size() < kFifo && !waiting.empty()) {
            fifo.push_back(waiting.front());
            waiting.pop_front();
        }
    }
    void receive(uint8_t b) {
        command.push_back(b);
        if (command[0] != 1) { ++confused; command.clear(); return; }
        if (command.size() < 4 || command.size() < 4u + command[3]) return;
        if (command == reset) { ++resets; send(reset_reply); }
        if (command == query) { ++queries; send(query_reply); }
        command.clear();
    }
} chip;

void pectin::time_passes() { chip.refill(); clock_ns += 100000; }

uint32_t MmioRegion::rd32(uint32_t offset) const noexcept {
    if (offset == kUartLsr) return (chip.fifo.empty() ? 0 : kLsrDr) | (chip.cts ? kLsrThre | kLsrTemt : 0);
    if (offset != kUartRbrThrDll || chip.fifo.empty()) return 0;
    const auto b = chip.fifo.front();
    chip.fifo.pop_front();
    return b;
}
void MmioRegion::wr32(uint32_t offset, uint32_t value) const noexcept {
    if (offset == kUartRbrThrDll) chip.receive(uint8_t(value));
#ifndef PECTIN_CPP_REFERENCE
    if (offset == kUartRbrThrDll && chip.pause_after && --chip.pause_after == 0) chip.cts = false;
#endif
}

struct Port {
    IOLock lock{};
    IOSimpleLock irq_lock{};
    std::vector<uint8_t> rx = Bytes(kRxRingSize), tx = Bytes(kTxRingSize);
    BtUartService s{};

    explicit Port(bool irq = true) {
        chip = {};
        s.lock = &lock;
        s.irq_lock = &irq_lock;
        s.irq_enabled = irq;
        s.rx_buf = rx.data();
        s.tx_buf = tx.data();
        s.port_state = kPdSTxqEmpty | kPdSTxqLowWater | kPdSRxqEmpty;
    }
    // Run the worker until it has nothing left to do.
    void work() {
        for (int i = 0; i < 4; ++i) {
            try { bt_io_worker(&s); } catch (Blocked) {}
            irq_lock.held = false;
            time_passes();
        }
    }
    void open(const char *who = "bluetoothd") {
        process = who;
        assert(bt_acquire_port(&s, false) == kIOReturnSuccess);
        assert(bt_execute_event(&s, kPdEActive, 1) == kIOReturnSuccess);
    }
    void close() {
        assert(bt_execute_event(&s, kPdEActive, 0) == kIOReturnSuccess);
        assert(bt_release_port(&s) == kIOReturnSuccess);
    }
    void write(Bytes b) {
        uint32_t n = 0;
        assert(bt_enqueue_data(&s, b.data(), b.size(), &n, false) == kIOReturnSuccess && n == b.size());
    }
    Bytes read(uint32_t most = kRxRingSize) {
        Bytes b(most);
        uint32_t n = 0;
        assert(bt_dequeue_data(&s, b.data(), most, &n, 0) == kIOReturnSuccess);
        b.resize(n);
        return b;
    }
};

static Bytes acl(uint16_t length) {
    Bytes b{2, 0x0b, 0x20, uint8_t(length), uint8_t(length >> 8)};
    for (unsigned i = 0; i < length; ++i) b.push_back(uint8_t(i * 7));
    return b;
}

// Bluetooth goes off while the chip is sending, then on again. What it still
// had to say must neither reach the next session nor hide its chip query. macOS
// turns Bluetooth off again if it reads the chip's own ID.
static unsigned reopen(bool irq) {
    unsigned failed = 0, unknown = 0;
    const Bytes packet = acl(600);
    for (unsigned heard = 1; heard < packet.size(); ++heard) {
        Port p(irq);
        p.open();
        p.work();
        chip.send({packet.begin(), packet.begin() + heard});
        p.work();
        p.close();
        chip.send({packet.begin() + heard, packet.end()});
        p.work();
        clock_ns += 1000000000;
        p.open();
        p.write(reset);
        p.work();
        Bytes seen = p.read();
        p.write(query);
        p.work();
        const Bytes id = p.read();
        seen.insert(seen.end(), id.begin(), id.end());
        Bytes expected = reset_reply;
        expected.insert(expected.end(), mapped_reply.begin(), mapped_reply.end());
        if (seen != expected) ++failed;
        if (std::search(seen.begin(), seen.end(), query_reply.begin(), query_reply.end()) != seen.end()) ++unknown;
    }
    if (failed) std::printf("%u of %zu cuts fail, %u show macOS the chip's own ID\n", failed, packet.size() - 1, unknown);
    return failed;
}

// The chip waits for the rest of a command it has seen the start of. It would
// take the next reset for it.
static bool half_sent() {
    Port p;
    p.open();
    p.write({1, 9, 0x10, 0, 1, 1, 0xfc, 6, 1, 2, 3, 4, 5, 6});
#ifdef PECTIN_CPP_REFERENCE
    for (int i = 0; i < 7; ++i) {
        const auto b = p.s.tx_buf[p.s.tx_head++];
        --p.s.tx_count;
        p.s.sent.command(b);
        chip.receive(b);
    }
#else
    // Stop the production pump after the same seven bytes.
    chip.pause_after = 7;
    kpi_IOLockLock(&p.lock);
    uint64_t last_io = 0;
    (void)pump_locked(&p.s, last_io);
    kpi_IOLockUnlock(&p.lock);
    chip.cts = true;
#endif
    p.close();
    p.open();
    p.write(reset);
    p.work();
    return chip.resets == 1 && !chip.confused && p.read() == reset_reply;
}

// With the ring full, reading has to start the worker again.
static bool wakes_after_full_ring() {
    Port p;
    p.open();
    for (int i = 0; i < 40; ++i) chip.send(acl(500));
    p.work();
    assert(!chip.waiting.empty() && !p.s.irq_pending);
    p.read(1000);
    return p.s.irq_pending;
}

// A truncated packet must not cost more than one session.
static bool recovers() {
    Port p;
    p.open();
    chip.send({2, 0x0b, 0x20, 0xff, 0x03, 1, 2, 3});
    p.work();
    p.close();
    p.work();
    clock_ns += 1000000000;
    p.open();
    p.write(query);
    p.work();
    return p.read() == mapped_reply;
}

// BlueTool gets the driver's own answers. bluetoothd must not see the chip's.
static bool bluetool() {
    Port p;
    p.open("BlueTool");
    p.write(reset);
    p.write({1, 1, 0x10, 0});
    p.work();
    const Bytes own = p.read();
    chip.send(reset_reply);
    p.work();
    p.close();
    p.open();
    p.write(query);
    p.work();
    return own.size() == 22 && !chip.resets && p.read() == mapped_reply;
}

int main() {
    unsigned failed = 0;
    const auto check = [&](const char *name, bool ok) {
        std::printf("%s %s\n", ok ? "PASS" : "FAIL", name);
        failed += !ok;
    };
    const unsigned irq = reopen(true), polled = reopen(false);
    check("reopen in the middle of a packet", !irq && !polled);
    check("close with a command half sent", half_sent());
    check("wakeup after a full ring", wakes_after_full_ring());
    check("recovery from a truncated packet", recovers());
    check("BlueTool session", bluetool());
    return failed != 0;
}
