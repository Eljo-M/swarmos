// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>

#include "core/ipc.hpp"
#include "memory/egress_guard.hpp"
#include "merge_claim_dst/ast_merge.hpp"
#include "storage/cow_fs.hpp"
#include "storage/hybrid_index.hpp"

#include <array>
#include <atomic>
#include <chrono>
#include <cstdlib>
#include <exception>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <iterator>
#include <random>
#include <stdexcept>
#include <string>
#include <thread>
#include <utility>
#include <vector>

namespace {
using namespace swarmos;
namespace fs = std::filesystem;
using Clock = std::chrono::steady_clock;
constexpr unsigned seed = 0x1cadb74u;
constexpr unsigned lanes = 4, jobs = 249, rounds = 40, documents = 48;
static_assert(rounds * (jobs + 1) == 10000);
const Label clean("publisher", Integrity::trusted, Confidentiality::public_);

void require(bool condition, const std::string& why) {
    if (!condition) throw std::runtime_error(why);
}

struct Scratch {
    fs::path base;
    Scratch() {
        char pattern[] = "/tmp/swarmos-chaos-XXXXXX";
        require(::mkdtemp(pattern) != nullptr, "Cannot create private scratch directory");
        base = pattern;
    }
    Scratch(const Scratch&) = delete;
    Scratch& operator=(const Scratch&) = delete;
    ~Scratch() {
        std::error_code error;
        fs::remove_all(base, error);
    }
};

void write_file(const fs::path& name, const std::string& data) {
    std::ofstream out;
    out.exceptions(std::ios::failbit | std::ios::badbit);
    out.open(name, std::ios::binary);
    out << data;
    out.close();
}

std::string read_file(std::ifstream& input) {
    require(input.is_open(), "Missing workspace file");
    std::string result{std::istreambuf_iterator<char>(input), std::istreambuf_iterator<char>()};
    require(!input.bad(), "Workspace read failed");
    return result;
}

std::string reopen(const fs::path& name) {
    std::ifstream input(name, std::ios::binary);
    return read_file(input);
}

std::string program(unsigned a, unsigned b) {
    return "def f():\n    a = " + std::to_string(a) + "\n    b = " + std::to_string(b) +
           "\n    return a + b\n";
}

std::string record(unsigned id) {
    return "record" + std::to_string(id);
}

std::array<float, 2> embedding(unsigned id) {
    return {static_cast<float>(id), static_cast<float>(documents + 1 - id)};
}

enum class Fault { none, tool, secret, branch, foreign, domain };
struct Job {
    unsigned id, key;
    Fault fault;
    bool collision;
};

struct Message {
    unsigned id;
    Transfer<std::string> data;
};

struct Counts {
    unsigned scouts{}, merged{}, conflicts{}, rollbacks{}, received{};
    unsigned injected{}, rejected{}, denied_domain{}, accepted{};
};

std::string scout(const HybridIndex& index, unsigned key) {
    auto hits = index.search(record(key), embedding(key), 1);
    require(hits.size() == 1 && hits.front().lexical_rank == 1 &&
            hits.front().vector_rank == 1, "Missing hybrid match");
    auto doc = index.get(hits.front().id);
    require(doc.has_value(), "Missing scout document");
    return doc->text;
}

std::string code(const std::string& base, unsigned revision, const Job& job) {
    const unsigned a = job.id + 100, b = job.key + 20000;
    const std::array<MergeVariant, 2> changes{{
        {"first", program(a, revision)},
        {"second", job.collision ? program(b, revision) : program(revision, b)}
    }};
    auto result = merge_ast("python", base, changes);
    if (result.merged) {
        require(result.conflicts.empty(), "Conflict produced source");
        return *result.merged;
    }
    require(!result.conflicts.empty(), "Missing merge decision");
    for (const auto& conflict : result.conflicts) {
        require(!conflict.reason.empty() && !conflict.symbol.empty() &&
                conflict.variants == std::vector<std::string>{"first", "second"},
                "Incorrect conflict attribution");
    }
    return "conflict";
}

OutboundText classify(std::string bytes, Fault fault) {
    const FlowContext context(clean);
    switch (fault) {
        case Fault::tool:
            return context.tool_output(std::move(bytes), "publisher", Confidentiality::public_, {});
        case Fault::secret:
            return OutboundText(std::move(bytes), clean).influenced_by(
                Label("publisher", Integrity::trusted, Confidentiality::secret));
        case Fault::branch:
            return context.branch(Labeled<bool>(true, Label("publisher", Integrity::untrusted,
                                                          Confidentiality::public_)))
                .emit(OutboundText(std::move(bytes), clean));
        case Fault::foreign:
            return OutboundText(std::move(bytes), clean).influenced_by(
                Label("other", Integrity::trusted, Confidentiality::public_));
        case Fault::domain:
        case Fault::none:
            return OutboundText(std::move(bytes), clean);
    }
    throw std::logic_error("Unknown injection");
}

void reconcile(const Message& message, const Job& job, unsigned lane, Counts& counts) {
    const auto& transfer = message.data;
    require(transfer.source() == "worker" + std::to_string(lane) &&
            transfer.grant().holder() == "publisher" &&
            transfer.grant().domains() == std::vector<std::string>{"api.test"},
            "IPC corrupted sender or widened delegation");
    const auto& body = transfer.payload();
    if (lane < 2) {
        require(body.value() == record(job.key), "Scout returned wrong record");
        ++counts.scouts;
    } else if (job.collision) {
        require(body.value() == "conflict", "Concurrent change overwritten");
        ++counts.conflicts;
    } else {
        require(body.value() == program(job.id + 100, job.key + 20000), "Lost coder edit");
        ++counts.merged;
    }
    const auto host = job.fault == Fault::domain ? "outside.test" : "api.test";
    auto result = EgressGuard(transfer.grant()).prepare(
        {clean, {host, clean}, {"POST", clean}, {"/publish", clean}, {}, body});
    if (job.fault == Fault::none) {
        require(result.decision.allowed && result.request && result.request->body() == body.value(),
                "Clean result dropped or rewritten");
        ++counts.accepted;
    } else {
        require(!result.decision.allowed && !result.request, "Denied bytes reached transport");
        if (job.fault == Fault::domain) {
            require(result.decision.reason == "domain", "Unexpected domain decision");
            ++counts.denied_domain;
        } else {
            const auto reason = job.fault == Fault::secret ? "confidential" :
                                job.fault == Fault::foreign ? "principal" : "untrusted";
            require(result.decision.reason == reason, "Taint reason changed in transit");
            ++counts.rejected;
        }
    }
    ++counts.received;
}

struct Revision {
    unsigned number;
    std::string root;
};

void exercise(unsigned round, std::mt19937& rng, const HybridIndex& index,
              const fs::path& workspace, const CowFs& cow, const Revision& previous,
              const Revision& target, Counts& counts, Clock::time_point deadline) {
    // Draw all jobs before launching threads. Only interleaving depends on timing.
    std::array<Job, jobs> plan;
    for (unsigned j = 0; j < jobs; ++j) {
        plan[j] = {round * jobs + j, static_cast<unsigned>(1 + rng() % documents),
                   static_cast<Fault>(rng() % 6), rng() % 4 == 0};
    }
    auto path = workspace / "model.py";
    const std::string base = program(previous.number, previous.number);
    require(reopen(path) == base, "Wrong revision on entry");
    std::ifstream pinned(path, std::ios::binary);
    MpscRing<Message, 16> queue;
    std::array<unsigned, lanes> injected{};
    std::array<std::exception_ptr, lanes> errors{};
    std::atomic<bool> failed{};
    std::array<std::jthread, lanes> workers;
    std::array<unsigned, lanes> next{};
    for (unsigned lane = 0; lane < lanes; ++lane) {
        next[lane] = lane;
        workers[lane] = std::jthread([&, lane](std::stop_token stop) {
            try {
                const Capability sender("worker" + std::to_string(lane), {"api.test"});
                for (unsigned j = lane; j < jobs; j += lanes) {
                    if (stop.stop_requested()) return;
                    const auto& job = plan[j];
                    auto bytes = lane < 2 ? scout(index, job.key) :
                                            code(base, previous.number, job);
                    Message item{job.id, Transfer<std::string>(sender, "publisher",
                        {"api.test", "outside.test"}, classify(std::move(bytes), job.fault))};
                    while (!queue.try_push(std::move(item))) {
                        if (stop.stop_requested()) return;
                        require(Clock::now() < deadline, "Producer timeout");
                        std::this_thread::yield();
                    }
                    if (job.fault != Fault::none && job.fault != Fault::domain) ++injected[lane];
                }
            } catch (...) {
                errors[lane] = std::current_exception();
                failed.store(true);
            }
        });
    }
    // With only 16 queue slots, the workers cannot finish before this restore.
    // Their inputs must remain valid across retirement of the old directory.
    for (unsigned n = 0; n < jobs; ++n) {
        require(Clock::now() < deadline, "Consumer timeout");
        auto item = queue.try_pop();
        while (!item && !failed.load()) {
            require(Clock::now() < deadline, "Missing producer message");
            std::this_thread::yield();
            item = queue.try_pop();
        }
        if (failed.load()) {
            for (auto& worker : workers) worker.request_stop();
            for (auto& worker : workers) worker.join();
            for (const auto& error : errors) if (error) std::rethrow_exception(error);
            throw std::logic_error("Unreported worker error");
        }
        require(item.has_value(), "Empty queue result");
        const auto j = item->id - round * jobs;
        const auto lane = j % lanes;
        require(j < jobs && next[lane] == j, "Duplicate, stale or out-of-order result");
        next[lane] += lanes;
        reconcile(*item, plan[j], lane, counts);
        if (n == 15) {
            cow.restore(target.root);
            require(read_file(pinned) == base, "Retired descriptor changed");
            require(reopen(path) == program(target.number, target.number) &&
                    reopen(workspace / "version") == std::to_string(target.number) &&
                    cow.snapshot() == target.root, "Rollback diverged from model");
            ++counts.rollbacks;
        }
    }
    for (auto& worker : workers) worker.join();
    for (const auto& error : errors) if (error) std::rethrow_exception(error);
    for (unsigned count : injected) counts.injected += count;
    for (unsigned position : next) require(position >= jobs, "Producer ended early");
    require(!queue.try_pop(), "Unexpected trailing result");
}

Counts run(const fs::path& scratch, unsigned& round) {
    const auto deadline = Clock::now() + std::chrono::seconds(100);
    std::mt19937 rng(seed);
    HybridIndex index(2);
    for (unsigned id = 1; id <= documents; ++id) {
        const auto vector = embedding(id);
        index.upsert({id, record(id), {vector.begin(), vector.end()}});
    }
    const auto workspace = scratch / "live";
    fs::create_directory(workspace);
    CowFs cow(workspace, scratch / "store");
    std::array<Revision, 5> history;
    for (unsigned i = 0; i < history.size(); ++i) {
        write_file(workspace / "model.py", program(i, i));
        write_file(workspace / "version", std::to_string(i));
        history[i] = {i, cow.snapshot()};
        cow.verify(history[i].root);
    }
    Counts counts;
    unsigned current = history.size() - 1;
    for (round = 0; round < rounds; ++round) {
        const unsigned target = (current + 1 + rng() % (history.size() - 1)) % history.size();
        exercise(round, rng, index, workspace, cow, history[current], history[target], counts, deadline);
        current = target;
    }
    return counts;
}
} // namespace

int main() {
    unsigned round = 0;
    try {
        Scratch scratch;
        const auto c = run(scratch.base, round);
        fs::remove_all(scratch.base);
        const auto operations = c.scouts + c.merged + c.conflicts + c.rollbacks;
        assert(operations == 10000 && c.received + c.rollbacks == operations);
        assert(c.received == c.accepted + c.rejected + c.denied_domain);
        assert(c.injected == c.rejected && c.rejected && c.accepted && c.denied_domain);
        assert(c.scouts && c.merged && c.conflicts && c.rollbacks == rounds);
        std::cout << "{\"seed\":" << seed << ",\"operations\":" << operations
                  << ",\"scouts\":" << c.scouts << ",\"coders\":" << c.merged + c.conflicts
                  << ",\"merges\":" << c.merged << ",\"conflicts\":" << c.conflicts
                  << ",\"rollbacks\":" << c.rollbacks << ",\"received\":" << c.received
                  << ",\"taint_injected\":" << c.injected << ",\"taint_blocked\":" << c.rejected
                  << ",\"domain_blocked\":" << c.denied_domain << ",\"allowed\":" << c.accepted
                  << "}\n";
        return 0;
    } catch (const std::exception& error) {
        std::cerr << "seed=" << seed << " round=" << round << " " << error.what() << '\n';
        return 1;
    }
}
