// Exercise the live native descriptor stores, ownership barriers and packet release.
#include "gem.hpp"
#include <cassert>
#include <cstdio>

using namespace pectin::eth::gem;

struct FixtureTx {
    uint32_t rd32(uint32_t) { return 0; }
    void wr32(uint32_t, uint32_t) {}
    void stall() {}
    void mark_pending() {}
    void sent() {}
};

// Submit the fixture's mapped fragments as one packet on an empty ring.
struct FixtureRing : Ring<512> {
    Receive received[512]{};
    uint32_t status[512]{};
    void park(uint32_t, uint32_t) {}
    void reset_tx(unsigned slot, uint32_t idle) { status[slot] = idle; }
    void finish_tx() {}
    uint64_t allocate_rx(unsigned) { return 0x1033221100; }
    void arm_rx(unsigned slot, Receive words) { received[slot] = words; }

    template<unsigned Capacity, class Fence>
    static unsigned transmit(Descriptor *ring, unsigned head, const Fragment (&parts)[Capacity],
                             unsigned count, Fence store) {
        struct Port : FixtureTx {
            Descriptor *ring;
            Fence &store;
            Fragment *end;
            Fragment *next(Fragment *part) { return part + 1 == end ? nullptr : part + 1; }
            size_t length(Fragment *part) { return part->bytes; }
            uint64_t map(Fragment *part, size_t) { return part->address; }
            uint64_t copy(Fragment *, unsigned) { return 0; } // shared buffer marked busy
            void write(Transmit words, bool first) { write_tx(ring, words, first, store); }
            void commit(unsigned, bool, unsigned) { store(); }
        };
        Fragment chain[Capacity], mapped[Capacity];
        unsigned length = 0;
        for (unsigned i = 0; i < count; ++i) {
            chain[i] = parts[i];
            length += parts[i].bytes;
        }
        Port port{{}, ring, store, chain + count};
        const auto result = submit(port, tx_control(port), chain, length, mapped, head, head, mask, true);
        return result.next;
    }
};

static void rings() {
    using R = FixtureRing;
    FixtureRing startup{};
    initialize(startup, R::mask, R::mask);
    Descriptor ring[512]{};
    for (unsigned head = 0; head < 512; head++) {
        ring[head].low = 1;
        ring[head].status = 123;
        int fences = 0;
        auto store = [&] {
            assert(ring[head].high == 0x10 && !ring[head].status);
            assert(ring[head].low == (fences ? (head == 511 ? 0x33221102u : 0x33221100u) : 1u));
            ++fences;
        };
        write_rx(ring[head], startup.received[head], store);
        assert(fences == 2);
    }
    const Fragment fragments[] = {{0x1033221100, 100}, {0x1122334400, 200}, {0x1200000000, 300}};
    ring[510].status = startup.status[510];
    unsigned fences = 0;
    const auto next = R::transmit(ring, 510, fragments, 3, [&] {
        assert(ring[510].high == 0x10 && ring[510].low == 0x33221100);
        assert(ring[510].status == (fences ? 100u : 0x80000000u));
        assert(ring[511].status == (0x40000000u | 200u));
        assert(ring[0].status == (0x8000u | 300u));
        ++fences;
    });
    assert(fences == 2 && next == 1);
    assert(R::transmit(ring, 511, fragments, 1, [] {}) == 0);
    assert(ring[511].status == 0x40008064);
}

static void release_packets() {
    struct Packet {} head, tail;
    struct Meta { Packet *mbuf; unsigned desc_count; bool uses_tx_lin; };
    Meta records[8]{};
    Descriptor ring[8]{};
    records[7] = {&head, 3, false};
    records[2] = {&tail, 1, true};
    unsigned cursor = 7, freed = 0;
    bool busy = true;
    auto free_packet = [&](Packet *p) { assert(p == (freed ? &tail : &head)); ++freed; };
    TxCompletion release{free_packet, nullptr, []() noexcept {}, []() noexcept {}};
    assert(!reclaim(ring, records, cursor, 3, Ring<8>::mask, busy, release));
    ring[7].status = tx_owned;
    assert(reclaim(ring, records, cursor, 3, Ring<8>::mask, busy, release) == 1);
    assert(freed == 1 && cursor == 2 && busy && !records[7].mbuf);
    assert(ring[7].status == 0xc0000000u && ring[0].status == 0x80000000u);
    ring[2].status = tx_owned;
    assert(reclaim(ring, records, cursor, 3, Ring<8>::mask, busy, release) == 1);
    assert(freed == 2 && cursor == 3 && !busy);
}

int main() {
    release_packets();
    rings();
    puts("PASS GEM descriptor publication, ring wrap and packet release");
}
