#pragma once
#include <stddef.h>
#include <stdint.h>
#include "jobs.h"

namespace pectin::v3d {

enum class JobOutcome : uint8_t { Pending, Succeeded, Failed, Cancelled, Expired };
// Why a job failed on the GPU, as PECTIN_QUEUE_FAULT reports it.
enum class JobFault : uint8_t { None = PECTIN_FAULT_NONE, Timeout = PECTIN_FAULT_TIMEOUT,
                                PageFault = PECTIN_FAULT_PAGE, OutOfMemory = PECTIN_FAULT_MEMORY,
                                Other = PECTIN_FAULT_OTHER };

#ifndef PECTIN_CPP_REFERENCE
struct JobException {
    uint64_t sequence;
    JobOutcome outcome;
    JobFault fault;
};
struct HistoryState {
    uint64_t completed, expiredThrough;
    uint32_t next;
};
struct JobResult {
    JobOutcome outcome;
    JobFault fault;
};
static_assert(sizeof(JobException) == 16 && alignof(JobException) == 8);
static_assert(offsetof(JobException, outcome) == 8 && offsetof(JobException, fault) == 9);
static_assert(sizeof(HistoryState) == 24 && alignof(HistoryState) == 8);
static_assert(offsetof(HistoryState, expiredThrough) == 8 && offsetof(HistoryState, next) == 16);
static_assert(sizeof(JobResult) == 2 && alignof(JobResult) == 1 && offsetof(JobResult, fault) == 1);

extern "C" void pectin_gpu_retire(HistoryState *, JobException *, uint32_t capacity,
                                  uint64_t seq, bool ok, bool cancelled, JobFault fault) noexcept;
extern "C" JobResult pectin_gpu_result(const HistoryState *, const JobException *, uint32_t capacity,
                                       uint64_t seq) noexcept;

// Keep completed at its native address. It doubles as the queue wait channel.
template<unsigned Capacity>
struct CompletionHistory {
    static_assert(Capacity > 0);
    uint64_t completed, expiredThrough;
    JobException exceptions[Capacity];
    unsigned next;

    void retire(uint64_t seq, bool ok, bool cancelled, JobFault fault = JobFault::Other) noexcept {
        HistoryState state{completed, expiredThrough, next};
        pectin_gpu_retire(&state, exceptions, Capacity, seq, ok, cancelled, fault);
        completed = state.completed;
        expiredThrough = state.expiredThrough;
        next = state.next;
    }

    JobOutcome result(uint64_t seq) const noexcept { return lookup(seq).outcome; }
    JobFault fault(uint64_t seq) const noexcept { return lookup(seq).fault; }

private:
    JobResult lookup(uint64_t seq) const noexcept {
        const HistoryState state{completed, expiredThrough, next};
        return pectin_gpu_result(&state, exceptions, Capacity, seq);
    }
};
#else
// The worker retires jobs in sequence under the queue lock. Only exceptions
// need storage. Successful frames never evict a failure, even in a long run.
template<unsigned Capacity>
struct CompletionHistory {
    static_assert(Capacity > 0);
    uint64_t completed, expiredThrough;
    struct Exception {
        uint64_t sequence;
        JobOutcome outcome;
        JobFault fault;
    } exceptions[Capacity];
    unsigned next;

    void retire(uint64_t seq, bool ok, bool cancelled, JobFault fault = JobFault::Other) noexcept {
        completed = seq;
        if (ok && !cancelled) return;
        expiredThrough = exceptions[next].sequence;
        exceptions[next] = {seq, cancelled ? JobOutcome::Cancelled : JobOutcome::Failed,
                            cancelled ? JobFault::None : fault};
        next = (next + 1) % Capacity;
    }

    JobOutcome result(uint64_t seq) const noexcept {
        if (seq > completed) return JobOutcome::Pending;
        if (!seq) return JobOutcome::Succeeded; // empty fence
        if (seq <= expiredThrough) return JobOutcome::Expired;
        const auto *entry = find(seq);
        return entry ? entry->outcome : JobOutcome::Succeeded;
    }

    JobFault fault(uint64_t seq) const noexcept {
        const auto *entry = seq && seq <= completed && seq > expiredThrough ? find(seq) : nullptr;
        return entry ? entry->fault : JobFault::None;
    }

  private:
    const Exception *find(uint64_t seq) const noexcept {
        unsigned i = next;
        do {
            i = i ? i - 1 : Capacity - 1;
            const auto &entry = exceptions[i];
            if (entry.sequence < seq) break;
            if (entry.sequence == seq) return &entry;
        } while (i != next);
        return nullptr;
    }
};
#endif

} // namespace pectin::v3d
