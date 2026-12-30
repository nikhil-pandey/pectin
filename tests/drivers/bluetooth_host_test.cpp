#ifdef PECTIN_CPP_REFERENCE
#include "h4.hpp"
#else
#include "../../crates/driver-bluetooth/native/h4.hpp"
#endif
#include <cassert>
#include <cstdio>
#include <vector>

using namespace pectin::bt;
using Bytes = std::vector<uint8_t>;

static const Bytes query{1, 0x79, 0xfc, 0};
static const Bytes response{4, 14, 10, 1, 0x79, 0xfc, 0, 0x6b, 9, 8, 7, 6, 5};
static const Bytes mapped{4, 14, 10, 1, 0x79, 0xfc, 0, 0x5c, 9, 8, 7, 6, 5};

struct Link {
    H4Commands tx{};
    H4Receive rx{};
    ChipReports counts{};
    Bytes output;

#ifdef PECTIN_CPP_REFERENCE
    void send(const Bytes &packet) {
        for (auto b : packet) counts.sent(tx.command(b));
    }
    void read(const Bytes &packet) {
        for (auto b : packet)
            rx.receive(b, counts, [&](const uint8_t *p, unsigned n) {
                output.insert(output.end(), p, p+n);
            });
    }
    bool idle() const { return rx.idle(); }
#else
    // Feed the same packet fragments to the locked driver operations.
    // The fixture UART always accepts writes and offers one input at a time.
    Bytes rx_buffer = Bytes(16384), tx_buffer = Bytes(8192);
    uint32_t rx_head{}, rx_tail{}, rx_count{}, tx_head{}, tx_tail{}, tx_count{};
    uint32_t flags{}, used{};
    uint64_t last_rx{}, last_io{};
    PortSession session{.acquired = true, .active = true};
    bool deliver{};
    uint8_t command[264]{};
    const uint8_t *input{};
    size_t left{};

    LockedPort view() {
        return {
            {
                {rx_buffer.data(), &rx_head, &rx_tail, &rx_count},
                {tx_buffer.data(), &tx_head, &tx_tail, &tx_count},
                &flags, &last_rx, &deliver, &rx, &tx, &counts, &command, &used, &session,
            },
            {
                this,
                [](void *ctx) noexcept { return static_cast<Link *>(ctx)->left ? 0x21u : 0x20u; },
                [](void *ctx) noexcept {
                    auto &link = *static_cast<Link *>(ctx);
                    --link.left;
                    return *link.input++;
                },
                [](void *, uint8_t) noexcept {},
                []() noexcept -> uint64_t { return 0; },
                [](void *, Channel) noexcept {},
                [](void *, bool) noexcept {},
                [](uint16_t) noexcept {},
                [](void *, bool) noexcept {},
            },
        };
    }

    void send(const Bytes &packet) {
        auto port = view();
        size_t sent = 0;
        while (sent < packet.size()) {
            sent += pectin_bluetooth_enqueue(&port, packet.data() + sent, packet.size() - sent, false).count;
            while (tx_count) pectin_bluetooth_pump(&port, false, true, &last_io);
        }
    }

    void read(const Bytes &packet) {
        auto port = view();
        input = packet.data();
        left = packet.size();
        while (left) {
            pectin_bluetooth_pump(&port, false, true, &last_io);
            if (rx_count) {
                const auto start = output.size();
                output.resize(start + rx_count);
                pectin_bluetooth_dequeue(&port, output.data() + start, rx_count, 0, false);
            }
        }
    }

    bool idle() const {
        return !rx.used && !rx.passthrough && !rx.data.header && !rx.data.remaining;
    }
#endif
};

static void fragmented() {
    for (unsigned split = 0; split < response.size(); ++split) {
        Link l;
        l.send({1, 0x79});
        assert(!l.counts.queries);
        l.send({0xfc, 0});
        l.read({response.begin(), response.begin()+split});
        assert(l.output.empty() && !l.counts.replies);
        l.read({response.begin()+split, response.end()});
        assert(l.counts.queries == 1 && l.counts.replies == 1);
        assert(l.output == mapped && l.counts.chip == 0x6b && l.counts.length == 10);
        assert(!l.counts.substituted && !l.counts.status);
        l.output.clear();
        l.read({response.begin(), response.begin()+split});
        l.rx = {}; // the chip went silent mid-event
        l.read(response);
        assert(l.output == mapped && l.counts.replies == 2);
    }
}

static void payloads() {
    for (unsigned kind : {2,3,5}) {
        unsigned max = kind == 2 ? 65535 : kind == 3 ? 255 : 16383;
        for (unsigned n : {0u, 1u, 17u, 255u, max}) {
            Link l;
            Bytes packet{uint8_t(kind), 0x79, 0xfc, uint8_t(n)};
            if (kind != 3) packet.push_back(uint8_t(n >> 8));
            for (unsigned i = 0; i < n; ++i)
                packet.push_back(i < query.size() ? query[i] : response[(i-query.size()) % response.size()]);
            l.read(packet);
            l.send(packet);
            assert(l.output == packet && !l.counts.queries && !l.counts.replies);
            l.output.clear();
            l.send(query);
            l.read(response);
            assert(l.counts.queries == 1 && l.counts.replies == 1 && l.output == mapped);
        }
    }
}

static void events() {
    for (unsigned code : {14, 15, 255}) {
        for (unsigned len = 0; len <= 255; ++len) {
            Link l;
            Bytes packet{4, uint8_t(code), uint8_t(len)};
            for (unsigned i = 0; i < len; ++i) packet.push_back(response[i % response.size()]);
            l.read(packet);
            assert(l.output == packet && !l.counts.replies);
            l.output.clear();
            l.read(response);
            assert(l.output == mapped && l.counts.replies == 1);
        }
    }
    Link l;
    l.send({1, 3, 12, 4, 1, 0x79, 0xfc, 0});
    assert(l.counts.queries == 0);
    l.send({1, 0x79});
    l.tx = {};
    l.send(query);
    l.read({4, 14, 4, 1, 0x79, 0xfc, 1});
    assert(l.counts.queries == 1 && l.counts.replies == 1 && l.counts.substituted == 1);
    assert(l.counts.status == 1 && l.counts.length == 4 && !l.counts.chip);
    assert(l.output == Bytes({4,14,10,1,0x79,0xfc,0,0x5c,0,0,0,0,0}));
}

static void cancels() {
    const Bytes cancel{1, 0x0e, 0x20, 0}, done{4, 14, 4, 1, 0x0e, 0x20, 0};
    const Bytes connected{4, 0x3e, 19, 1, 0, 0x40, 0, 0, 0, 1, 2, 3, 4, 5, 6, 12, 0, 0, 0, 72, 0, 0};
    Link l;
    l.send(cancel);
    l.read(done);
    assert(l.output == done && !l.counts.withheld);
    // One reply too many, right after the connection.
    l.output.clear();
    l.read(connected);
    l.read(done);
    assert(l.output == connected && l.counts.withheld == 1);
    // The connection came first, but the command is still open.
    l.output.clear();
    l.send(cancel);
    l.read(connected);
    l.read(done);
    Bytes both = connected;
    both.insert(both.end(), done.begin(), done.end());
    assert(l.output == both && l.counts.withheld == 1);
    // A reset ends open commands. Other replies always pass.
    l.output.clear();
    l.send(cancel);
    l.send({1, 3, 12, 0});
    l.read({4, 14, 4, 1, 3, 12, 0});
    l.read(done);
    assert(l.output == Bytes({4, 14, 4, 1, 3, 12, 0}) && l.counts.withheld == 2);
    assert(l.counts.cancels == 3 && l.counts.cancelReplies == 4);
}

static Bytes operator+(Bytes a, const Bytes &b) {
    a.insert(a.end(), b.begin(), b.end());
    return a;
}

static Bytes completion(uint8_t status, uint8_t kind = 1) {
    Bytes b{4, 0x3e, uint8_t(kind == 1 ? 19 : 31), kind, status};
    b.resize(3 + b[2]);
    return b;
}

static void completions() {
    const Bytes cancel{1, 0x0e, 0x20, 0}, done{4, 14, 4, 1, 0x0e, 0x20, 0}, reset{1, 3, 12, 0};
    for (uint8_t kind : {1, 0x0a}) {
        const Bytes connected = completion(0, kind), cancelled = completion(2, kind);
        // As recorded: a cancel, a new attempt, a scan, the connection, both
        // unasked messages, and the next attempt, which connects.
        Bytes attempt(29), attempting{4, 15, 4, 0, 1, 0x0d, 0x20};
        attempt[0] = 1; attempt[1] = 0x0d; attempt[2] = 0x20; attempt[3] = 25;
        const Bytes scan{1, 0x0c, 0x20, 2, 1, 0}, scanning{4, 14, 4, 1, 0x0c, 0x20, 0};
        Link l;
        l.send(cancel); l.read(done); l.read(cancelled);
        l.send(attempt); l.read(attempting);
        l.send(scan); l.read(scanning);
        l.read(connected); l.read(done); l.read(cancelled);
        l.send(attempt); l.read(attempting); l.read(connected);
        assert(l.output == done + cancelled + attempting + scanning + connected + attempting + connected);
        assert(l.counts.withheld == 1 && l.counts.completionsWithheld == 1);
        // Only one per withheld reply, and a later cancel gets both its messages.
        l.output.clear();
        l.read(cancelled); l.send(cancel); l.read(done); l.read(cancelled);
        assert(l.output == cancelled + done + cancelled && l.counts.completionsWithheld == 1);
        // macOS cancels before the second message. It may belong to that cancel.
        for (bool replied : {false, true}) {
            Link m;
            m.read(done);
            m.send(cancel);
            if (replied) m.read(done);
            m.read(cancelled);
            assert(m.output == (replied ? done + cancelled : cancelled));
            assert(m.counts.withheld == 1 && !m.counts.completionsWithheld);
        }
        // A reset or another end of a connection attempt ends the wait.
        Link r;
        r.read(done); r.send(reset); r.read(cancelled);
        assert(r.output == cancelled);
        r.output.clear();
        r.read(done); r.read(connected); r.read(cancelled);
        assert(r.output == connected + cancelled && !r.counts.completionsWithheld);
    }
    // Other LE events pass while one is due, and always at once otherwise.
    const Bytes report{4, 0x3e, 5, 2, 2, 0x0e, 0x20, 0}, query{4, 0x3e, 5, 0x79, 0x79, 0xfc, 0, 0}, empty{4, 0x3e, 0}, one{4, 0x3e, 1, 1};
    Link l;
    l.read({report.begin(), report.begin() + 4});
    assert(l.output.size() == 4);
    l.read({report.begin() + 4, report.end()});
    l.read(done);
    l.read(report); l.read(query); l.read(empty); l.read(one);
    assert(l.output == report + report + query + empty + one && l.idle() && !l.counts.replies);
    l.read(completion(2));
    assert(l.output == report + report + query + empty + one && l.counts.completionsWithheld == 1);
    // A reset in the middle of a held event does not lose its bytes.
    Link m;
    m.read(done);
    const Bytes cancelled = completion(2);
    m.read({cancelled.begin(), cancelled.begin() + 9});
    m.send(reset);
    m.read({cancelled.begin() + 9, cancelled.end()});
    assert(m.output == cancelled && m.idle());
}

int main() {
    fragmented();
    payloads();
    events();
    cancels();
    completions();
    puts("Bluetooth H4 framing, replies to cancelled connections, chip query accounting and reopen passed");
}
