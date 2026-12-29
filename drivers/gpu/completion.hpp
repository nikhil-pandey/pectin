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
struct FinishedJobs {
    uint64_t sequence, partner;
    bool paired, ok, cancelled;
    JobFault fault;
};
struct QueueCounters {
    uint64_t last_failed, failed_jobs, paired;
};
static_assert(sizeof(JobException) == 16 && alignof(JobException) == 8);
static_assert(offsetof(JobException, outcome) == 8 && offsetof(JobException, fault) == 9);
static_assert(sizeof(HistoryState) == 24 && alignof(HistoryState) == 8);
static_assert(offsetof(HistoryState, expiredThrough) == 8 && offsetof(HistoryState, next) == 16);
static_assert(sizeof(JobResult) == 2 && alignof(JobResult) == 1 && offsetof(JobResult, fault) == 1);
static_assert(sizeof(FinishedJobs) == 24 && alignof(FinishedJobs) == 8);
static_assert(offsetof(FinishedJobs, sequence) == 0 && offsetof(FinishedJobs, partner) == 8);
static_assert(offsetof(FinishedJobs, paired) == 16 && offsetof(FinishedJobs, ok) == 17);
static_assert(offsetof(FinishedJobs, cancelled) == 18 && offsetof(FinishedJobs, fault) == 19);
static_assert(sizeof(QueueCounters) == 24 && alignof(QueueCounters) == 8);
static_assert(offsetof(QueueCounters, last_failed) == 0 && offsetof(QueueCounters, failed_jobs) == 8);
static_assert(offsetof(QueueCounters, paired) == 16);

extern "C" void pectin_gpu_finish_batch(HistoryState *, JobException *, uint32_t capacity,
                                        const FinishedJobs *, QueueCounters *) noexcept;
extern "C" JobResult pectin_gpu_snapshot(const HistoryState *, const JobException *, uint32_t capacity,
                                         uint64_t seq, uint64_t last_failed) noexcept;

// Keep completed at its native address. It doubles as the queue wait channel.
template<unsigned Capacity>
struct CompletionHistory {
    static_assert(Capacity > 0);
    uint64_t completed, expiredThrough;
    JobException exceptions[Capacity];
    unsigned next;

    void finish(const FinishedJobs &jobs, QueueCounters &counters) noexcept {
        HistoryState state{completed, expiredThrough, next};
        pectin_gpu_finish_batch(&state, exceptions, Capacity, &jobs, &counters);
        completed = state.completed;
        expiredThrough = state.expiredThrough;
        next = state.next;
    }

    JobResult snapshot(uint64_t seq, uint64_t last_failed) const noexcept {
        const HistoryState state{completed, expiredThrough, next};
        return pectin_gpu_snapshot(&state, exceptions, Capacity, seq, last_failed);
    }

    void retire(uint64_t seq, bool ok, bool cancelled, JobFault fault = JobFault::Other) noexcept {
        QueueCounters counters{};
        finish({seq, 0, false, ok, cancelled, fault}, counters);
    }
    JobOutcome result(uint64_t seq) const noexcept { return snapshot(seq, seq).outcome; }
    JobFault fault(uint64_t seq) const noexcept { return snapshot(seq, seq).fault; }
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
