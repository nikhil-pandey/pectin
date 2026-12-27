// Run the same scripted user client against kern_v3d.c and the Rust exports.
#include "kern_iokit.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

_Static_assert(sizeof(struct mhk) == 4 && _Alignof(struct mhk) == 4 && offsetof(struct mhk, conn) == 0, "client");
_Static_assert(sizeof(struct mhk_buffer) == 32 && _Alignof(struct mhk_buffer) == 8, "buffer");
_Static_assert(offsetof(struct mhk_buffer, handle) == 0 && offsetof(struct mhk_buffer, map) == 8, "mapping");
_Static_assert(offsetof(struct mhk_buffer, size) == 16 && offsetof(struct mhk_buffer, mapped) == 24, "sizes");
#define FIELD(type, field, offset) _Static_assert(offsetof(struct type, field) == offset, #type "." #field)
_Static_assert(_Alignof(struct mh_caps) == 4, "mh_caps");
FIELD(mh_caps, version, 0);
FIELD(mh_caps, available, 4);
FIELD(mh_caps, max_width, 8);
FIELD(mh_caps, max_height, 12);
FIELD(mh_caps, max_luma, 16);
FIELD(mh_caps, max_depth, 20);
FIELD(mh_caps, max_sessions, 24);
FIELD(mh_caps, reserved, 28);
_Static_assert(_Alignof(struct mh_open) == 4, "mh_open");
FIELD(mh_open, version, 0);
FIELD(mh_open, width, 4);
FIELD(mh_open, height, 8);
FIELD(mh_open, depth, 12);
FIELD(mh_open, frames, 16);
FIELD(mh_open, bitstreams, 20);
FIELD(mh_open, frame_bo, 24);
FIELD(mh_open, bitstream_bo, 104);
_Static_assert(_Alignof(struct mh_job) == 4, "mh_job");
FIELD(mh_job, version, 0);
FIELD(mh_job, session, 4);
FIELD(mh_job, bitstream, 8);
FIELD(mh_job, bitstream_bytes, 12);
FIELD(mh_job, fifo_entries, 16);
FIELD(mh_job, poc, 20);
FIELD(mh_job, config2, 24);
FIELD(mh_job, segments, 28);
FIELD(mh_job, ref_long, 32);
FIELD(mh_job, frame, 36);
FIELD(mh_job, write_motion, 37);
FIELD(mh_job, has_collocated, 38);
FIELD(mh_job, collocated, 39);
FIELD(mh_job, ref_count, 40);
FIELD(mh_job, log2_ctb, 41);
FIELD(mh_job, reserved, 42);
FIELD(mh_job, ref_frame, 44);
FIELD(mh_job, ref_poc, 60);
_Static_assert(sizeof(enum mhk_result) == 4 && sizeof(enum mh_state) == 4, "return types");

extern __typeof__(mhk_connect) reference_mhk_connect;
extern __typeof__(mhk_disconnect) reference_mhk_disconnect;
extern __typeof__(mhk_query) reference_mhk_query;
extern __typeof__(mhk_create) reference_mhk_create;
extern __typeof__(mhk_destroy) reference_mhk_destroy;
extern __typeof__(mhk_sync) reference_mhk_sync;
extern __typeof__(mhk_open) reference_mhk_open;
extern __typeof__(mhk_close) reference_mhk_close;
extern __typeof__(mhk_submit) reference_mhk_submit;
extern __typeof__(mhk_wait) reference_mhk_wait;

static void connections(void) {
    for (unsigned i = 0; i < 4; ++i) {
        reply = (struct response){
            .service = i == 0 ? 0 : SERVICE,
            .status = i == 1 ? -1 : 0,
            .connection = i == 2 ? 0 : CONNECTION,
        };
        struct mhk c = {99}, rust = {99};
        const char *calls = i == 0 ? "match lookup" : "match lookup open release";
        bool result = reference_mhk_connect(&c);
        check_calls(calls);
        assert(mhk_connect(&rust) == result && result == (i == 3));
        check_calls(calls);
        assert(c.conn == rust.conn && rust.conn == (result ? CONNECTION : 0));

        reply.status = -1;
        reference_mhk_disconnect(&c);
        check_calls(result ? "disconnect" : "");
        mhk_disconnect(&rust);
        check_calls(result ? "disconnect" : "");
        assert(!c.conn && !rust.conn);
    }
}

static const struct mhk client = {CONNECTION};

static void capabilities(void) {
    reply = (struct response){.caps = {MH_VERSION, 1, 3840, 2160, 8294400, 10, 2, 0}};
    for (unsigned i = 0; i < 5; ++i) {
        reply.caps.version = i == 1 ? MH_VERSION + 1 : MH_VERSION;
        reply.caps.available = i == 2 ? 2 : 1;
        reply.caps_bytes = i == 3 ? 8 : sizeof reply.caps;
        reply.status = i == 4 ? -1 : 0;
        struct mh_caps c, rust;
        memset(&c, 0x55, sizeof c);
        memset(&rust, 0xaa, sizeof rust);
        bool result = reference_mhk_query(&client, &c);
        check_calls("query");
        assert(mhk_query(&client, &rust) == result && result == (i == 0));
        check_calls("query");
        assert(!memcmp(&c, &rust, sizeof c));
    }
}

static void empty(const struct mhk_buffer *buffer) {
    assert(!buffer->handle && !buffer->map && !buffer->size && !buffer->mapped);
}

static void buffers(void) {
    uint8_t mapping;
    const char *calls[] = {
        "create", "create", "create map free", "create map unmap free", "create map unmap free", "create map",
    };
    for (unsigned i = 0; i < 6; ++i) {
        reply = (struct response){
            .status = i == 0 ? -1 : 0,
            .handle = i == 1 ? 0 : BUFFER,
            .address = i == 2 ? NULL : &mapping,
            .mapped = i == 3 ? REQUEST_BYTES - 1 : REQUEST_BYTES + 8192,
            .map_status = i == 4 ? -1 : 0,
        };
        struct mhk_buffer c, rust;
        memset(&c, 0x55, sizeof c);
        memset(&rust, 0xaa, sizeof rust);
        bool result = reference_mhk_create(&client, REQUEST_BYTES, &c);
        check_calls(calls[i]);
        assert(mhk_create(&client, REQUEST_BYTES, &rust) == result && result == (i == 5));
        check_calls(calls[i]);
        if (result) {
            assert(rust.handle == c.handle && rust.map == c.map && rust.size == c.size && rust.mapped == c.mapped);
            assert(rust.handle == BUFFER && rust.map == &mapping && rust.size == REQUEST_BYTES && rust.mapped == reply.mapped);
            for (int status = 0; status >= -1; --status) {
                reply.status = status;
                bool synced = reference_mhk_sync(&client, &c);
                check_calls("sync");
                assert(mhk_sync(&client, &rust) == synced && synced == !status);
                check_calls("sync");
            }
        } else {
            empty(&c);
            empty(&rust);
        }
        reference_mhk_destroy(&client, &c);
        check_calls(result ? "unmap free" : "");
        mhk_destroy(&client, &rust);
        check_calls(result ? "unmap free" : "");
        empty(&c);
        empty(&rust);
    }
}

static void sessions(void) {
    struct mh_open open = {.version = MH_VERSION, .width = 3840, .height = 2160, .depth = 10,
                           .frames = 1, .bitstreams = 1, .frame_bo = {BUFFER}, .bitstream_bo = {42}};
    reply = (struct response){.message = &open, .message_size = sizeof open, .output = {SERIAL}};
    for (unsigned i = 0; i < 3; ++i) {
        reply.count = i == 0 ? 0 : 1;
        reply.status = i == 1 ? -1 : 0;
        uint32_t c = 99, rust = 99;
        bool result = reference_mhk_open(&client, &open, &c);
        check_calls("session");
        assert(mhk_open(&client, &open, &rust) == result && result == (i == 2));
        check_calls("session");
        assert(rust == c && rust == (result ? (uint32_t)SERIAL : 99));
    }
    reference_mhk_close(&client, SESSION);
    check_calls("close");
    mhk_close(&client, SESSION);
    check_calls("close");
}

static void submissions(void) {
    struct {
        struct mh_job job;
        uint8_t fifo[MH_MAX_FIFO * sizeof(uint64_t)];
    } packed = {.job = {.version = MH_VERSION, .session = SESSION, .poc = -12}};
    _Static_assert(offsetof(__typeof__(packed), fifo) == 124, "FIFO must immediately follow job");
    for (size_t i = 0; i < sizeof packed.fifo; ++i) packed.fifo[i] = (uint8_t)i;
    const uint32_t entries[] = {0, 3, MH_MAX_FIFO};
    const int32_t statuses[] = {0, 0, -1, busy_codes[0], busy_codes[1], busy_codes[2]};
    reply = (struct response){.message = &packed, .output = {SERIAL}};
    for (unsigned i = 0; i < 3; ++i) {
        packed.job.fifo_entries = entries[i];
        reply.message_size = sizeof packed.job + entries[i] * sizeof(uint64_t);
        for (unsigned j = 0; j < 6; ++j) {
            reply.status = statuses[j];
            reply.count = j == 1 ? 0 : 1;
            uint64_t c = 0, rust = 0;
            enum mhk_result result = reference_mhk_submit(&client, &packed.job, &c);
            check_calls("submit");
            assert(mhk_submit(&client, &packed.job, &rust) == result);
            check_calls("submit");
            assert(result == (j == 0 ? MHK_OK : j >= 3 ? MHK_BUSY : MHK_FAILED));
            assert(c == rust && rust == SERIAL);
        }
    }
}

static void waits(void) {
    const int32_t statuses[] = {0, -1, pending_codes[0], pending_codes[1]};
    for (unsigned i = 0; i < 4; ++i) {
        for (uint32_t count = 0; count <= 2; ++count) {
            for (uint64_t state = MH_PENDING; state <= MH_DEAD + 1; ++state) {
                reply = (struct response){
                    .status = statuses[i], .output = {state, SERIAL}, .count = count, .timeout = count ? UINT32_MAX : 0,
                };
                uint32_t c = 99, rust = 99;
                enum mh_state result = reference_mhk_wait(&client, SESSION, SERIAL, reply.timeout, &c);
                check_calls("wait");
                assert(mhk_wait(&client, SESSION, SERIAL, reply.timeout, &rust) == result && c == rust);
                check_calls("wait");
                assert(mhk_wait(&client, SESSION, SERIAL, reply.timeout, NULL) == result);
                check_calls("wait");
            }
        }
    }
}

int main(void) {
    connections();
    capabilities();
    buffers();
    sessions();
    submissions();
    waits();
    puts("C and Rust V3D decoder clients matched all ten methods");
    return 0;
}
