// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>

#include "core/ipc.hpp"
#include "core/scheduler.hpp"
#include "storage/wal.hpp"

#include <array>
#include <chrono>
#include <filesystem>
#include <fstream>
#include <sstream>
#include <thread>
#include <vector>

namespace {
using namespace swarmos;
using Job = Scheduler::Job;
namespace fs = std::filesystem;

std::string encode(Job job) {
    std::ostringstream out;
    out << job.id << ' ' << job.account << ' ' << job.release << ' '
        << job.deadline << ' ' << job.cpu_ticks << ' ' << job.tokens_per_tick;
    return out.str();
}

Job decode(const std::string& frame) {
    Job job{};
    std::istringstream input(frame);
    input >> job.id >> job.account >> job.release >> job.deadline >> job.cpu_ticks >> job.tokens_per_tick;
    assert(input && input.eof());
    return job;
}

constexpr unsigned accounts = 4;
constexpr unsigned per_account = 32;
constexpr unsigned expected = accounts * per_account;

Scheduler ready() {
    Scheduler scheduler(32, 7);
    for (unsigned i = 1; i <= accounts; ++i) {
        scheduler.add_account(i, {12, 22, i});
    }
    return scheduler;
}

std::vector<Scheduler::Slice> run(Scheduler& scheduler) {
    std::vector<Scheduler::Slice> trace;
    std::array<unsigned, accounts + 1> cpu{}, tokens{};
    while (scheduler.pending()) {
        auto slice = scheduler.step_until(4096);
        assert(slice && slice->end > slice->begin);
        if (trace.empty() || trace.back().begin / 32 != slice->begin / 32) {
            cpu.fill(0);
            tokens.fill(0);
        }
        if (slice->job) {
            const auto info = scheduler.job(*slice->job);
            assert(slice->begin >= info.spec.release && slice->end <= info.spec.deadline);
            assert(slice->begin / 32 == (slice->end - 1) / 32);
            cpu.at(info.spec.account) += slice->end - slice->begin;
            tokens.at(info.spec.account) += slice->tokens;
            assert(cpu.at(info.spec.account) <= 12 && tokens.at(info.spec.account) <= 22);
        }
        trace.push_back(*slice);
    }
    const auto stats = scheduler.stats();
    assert(stats.completed + stats.missed == expected);
    assert(stats.busy_ticks + stats.idle_ticks == scheduler.now());
    assert(stats.completed > 0 && stats.missed > 0);
    return trace;
}

void ingest(Scheduler& scheduler, Wal& log) {
    MpscRing<Job, 8> ring;
    std::vector<std::jthread> workers;
    for (unsigned i = 1; i <= accounts; ++i) {
        workers.emplace_back([i, &ring] {
            for (unsigned j = 0; j < per_account; ++j) {
                const auto id = (i-1) * per_account + j + 1;
                const auto release = j * 5;
                const Job job{id, i, release, release + (j % 5 ? 200u : 2u), 3 + j % 4, 1 + j % 3};
                while (!ring.try_push(job)) {
                    std::this_thread::yield();
                }
            }
        });
    }
    for (unsigned sequence = 1; sequence <= expected; ++sequence) {
        Job job{};
        while (!ring.try_pop(job)) {
            std::this_thread::yield();
        }
        assert(log.append(encode(job)) == sequence);
        scheduler.submit(job);
    }
}
} // namespace

int main() {
    const auto nonce = std::chrono::steady_clock::now().time_since_epoch().count();
    const auto dir = fs::temp_directory_path() / ("dispatch-" + std::to_string(nonce));
    assert(fs::create_directory(dir));
    const auto file = dir / "events";
    auto original = ready();
    {
        Wal log(file);
        ingest(original, log);
    }
    const auto reference = run(original);
    {
        std::ofstream out(file, std::ios::app | std::ios::binary);
        out.write("SW", 2);
        assert(out.good());
    }
    {
        Wal log(file);
        assert(log.recovery().torn_bytes == 2);
        assert(log.size() == expected);
        auto recovered = ready();
        log.visit([&](const WalRecord& entry) { recovered.submit(decode(entry.payload)); });
        assert(run(recovered) == reference);
        assert(recovered.stats().tokens == original.stats().tokens);
    }
    assert(fs::remove(file));
    assert(fs::remove(dir));
}
