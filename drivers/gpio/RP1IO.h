#pragma once
#include <stdint.h>
#include <stddef.h>

// IOServiceOpen type 0. IOConnectCallStructMethod with one complete request
// and one complete reply. Addresses and GPIO numbers are never MMIO offsets.
#define RP1_GPIO_SERVICE "PectinRP1GPIO"
#define RP1_I2C_SERVICE "PectinRP1I2C"
#define RP1_SPI_SERVICE "PectinRP1SPI"
enum RP1Operation {
    RP1Inventory, RP1Claim, RP1Read, RP1Write, RP1Release, RP1Edges,
    RP1I2CTransfer, RP1SPITransfer, RP1Watch
};
enum RP1Bias { RP1NoPull, RP1PullUp, RP1PullDown };
enum RP1Direction { RP1Input, RP1Output };
enum RP1Edge { RP1Falling = 1, RP1Rising = 2 };
enum { RP1MaxBytes = 256, RP1Version = 1 };

typedef struct {
    uint32_t version;
    uint32_t target;       // GPIO number, 7-bit I2C address, or SPI chip select
    uint32_t direction, bias, level;
    uint32_t mode, hz;     // SPI mode 0..3, maximum clock
    uint32_t writeCount, readCount;
    uint32_t timeoutMs;     // RP1Edges only, zero returns immediately
    uint8_t bytes[RP1MaxBytes];
} RP1Request;

typedef struct {
    uint32_t version;
    uint32_t reserved, claimed; // GPIO bitmaps. Claimed includes all connections.
    uint32_t i2cHz, spiMask; // Only the opened controller supplies inventory.
    uint32_t level, edges;
    uint32_t hz, count;
    uint32_t interrupts, rising, falling;
    uint8_t bytes[RP1MaxBytes];
} RP1Reply;

#ifdef __cplusplus
static_assert(RP1Inventory == 0 && RP1Claim == 1 && RP1Read == 2 && RP1Write == 3);
static_assert(RP1Release == 4 && RP1Edges == 5 && RP1I2CTransfer == 6 && RP1SPITransfer == 7 && RP1Watch == 8);
static_assert(RP1Version == 1 && RP1MaxBytes == 256);
static_assert(RP1Input == 0 && RP1Output == 1 && RP1NoPull == 0 && RP1PullUp == 1 && RP1PullDown == 2);
static_assert(alignof(RP1Request) == 4 && offsetof(RP1Request, bytes) == 40);
static_assert(offsetof(RP1Request, version) == 0 && offsetof(RP1Request, target) == 4);
static_assert(offsetof(RP1Request, direction) == 8 && offsetof(RP1Request, bias) == 12);
static_assert(offsetof(RP1Request, level) == 16 && offsetof(RP1Request, mode) == 20);
static_assert(offsetof(RP1Request, hz) == 24 && offsetof(RP1Request, writeCount) == 28);
static_assert(offsetof(RP1Request, readCount) == 32 && offsetof(RP1Request, timeoutMs) == 36);

static_assert(RP1Falling == 1 && RP1Rising == 2);
static_assert(sizeof(RP1Request) == 296 && alignof(RP1Request) == 4);
static_assert(sizeof(RP1Reply) == 304 && alignof(RP1Reply) == 4);
static_assert(offsetof(RP1Reply, version) == 0 && offsetof(RP1Reply, reserved) == 4);
static_assert(offsetof(RP1Reply, claimed) == 8 && offsetof(RP1Reply, i2cHz) == 12);
static_assert(offsetof(RP1Reply, spiMask) == 16 && offsetof(RP1Reply, level) == 20);
static_assert(offsetof(RP1Reply, edges) == 24 && offsetof(RP1Reply, hz) == 28);
static_assert(offsetof(RP1Reply, count) == 32 && offsetof(RP1Reply, interrupts) == 36);
static_assert(offsetof(RP1Reply, rising) == 40 && offsetof(RP1Reply, falling) == 44);
static_assert(offsetof(RP1Reply, bytes) == 48);
#endif
