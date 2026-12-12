// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>

#include "core/ipc.hpp"
#include "memory/egress_guard.hpp"

#include <algorithm>
#include <array>
#include <bit>
#include <charconv>
#include <cstdint>
#include <deque>
#include <iostream>
#include <limits>
#include <random>
#include <set>
#include <stdexcept>
#include <string>
#include <string_view>
#include <vector>

namespace {
using namespace swarmos;
using Seed = std::uint64_t;
using Text = Labeled<std::string>;
using Envelope = Transfer<std::string>;
using Origins = std::uint32_t;
using Rights = unsigned;

struct Options {
    Seed seed = 1;
    Seed count = 64;
};

void require(bool condition, std::string_view detail) {
    if (!condition) throw std::runtime_error(std::string(detail));
}

Options parse(int argc, char** argv) {
    Options result;
    std::set<std::string_view> seen;
    for (int i = 1; i < argc; i += 2) {
        const std::string_view name(argv[i]);
        require(i + 1 < argc && seen.insert(name).second, "Missing or duplicate option");
        const std::string_view text(argv[i + 1]);
        const auto last = text.data() + text.size();
        Seed n{};
        const auto [ptr, ec] = std::from_chars(text.data(), last, n);
        require(ec == std::errc{} && ptr == last, "Expected unsigned decimal integer");
        if (name == "--seed") result.seed = n;
        else if (name == "--seeds") result.count = n;
        else throw std::invalid_argument("Unknown option");
    }
    require(result.count && result.count <= 100000, "Seed count outside 1..100000");
    require(result.count - 1 <= std::numeric_limits<Seed>::max() - result.seed, "Seed range overflow");
    return result;
}

struct Measurements {
    Seed label_checks{};
    Seed attacks{};
    Seed blocked{};
    Seed controls{};
    Seed accepted{};
    Seed implicit_flows{};
    Seed transfers{};
    Seed pressure{};
    Seed denied_expansions{};
    Seed mixed_provenance{};
};

// The independent model remembers source identities only. Derive all
// sensitivity decisions by inspection of those original source records.
struct Source {
    const char* principal;
    bool external;
    unsigned visibility;
};

constexpr std::array<Source, 8> inputs{{
    {"dispatch", false, 0}, {"dispatch", false, 1},
    {"dispatch", false, 2}, {"dispatch", true, 0},
    {"dispatch", true, 2}, {"observer", false, 0},
    {"planner", false, 1}, {"observer", true, 0}
}};
constexpr std::array levels{
    Confidentiality::public_, Confidentiality::internal, Confidentiality::secret
};
constexpr std::array domains{
    "archive.test", "compute.test", "index.test", "records.test",
    "review.test", "search.test", "telemetry.test", "vault.test"
};
constexpr Rights universe = (1U << domains.size()) - 1;

struct Value {
    Text text;
    Origins sources;
};

constexpr Origins bit(unsigned i) { return 1U << i; }

Label host_label(unsigned i) {
    const auto& origin = inputs.at(i);
    return Label(origin.principal, origin.external ? Integrity::untrusted : Integrity::trusted,
                 levels.at(origin.visibility));
}

std::vector<std::string> destinations(Rights mask) {
    std::vector<std::string> result;
    for (unsigned i = 0; i < domains.size(); ++i) {
        if (mask & bit(i)) result.emplace_back(domains[i]);
    }
    return result;
}

std::string_view reason(Origins mask, std::string_view holder) {
    bool secret = false;
    bool external = false;
    for (unsigned i = 0; i < inputs.size(); ++i) {
        if (!(mask & bit(i))) continue;
        if (inputs[i].principal != holder) return "principal";
        external |= inputs[i].external;
        secret |= inputs[i].visibility != 0;
    }
    if (external) return "untrusted";
    if (secret) return "confidential";
    return "allowed";
}

class Scenario {
    std::mt19937_64 random_;
    Measurements& totals_;
    std::string& phase_;
    const Label clean_ = host_label(0);
    std::vector<Value> pool_;

    unsigned draw(unsigned bound) {
        assert(bound);
        return static_cast<unsigned>(random_() % bound);
    }

    void check(const Label& observed, Origins mask) {
        std::set<std::string> owners;
        bool external = false;
        unsigned sensitivity = 0;
        for (unsigned i = 0; i < inputs.size(); ++i) {
            if (!(bit(i) & mask)) continue;
            const auto& source = inputs[i];
            owners.emplace(source.principal);
            external |= source.external;
            sensitivity = std::max(sensitivity, source.visibility);
        }
        require(!owners.empty() && observed.valid(), "Missing input label");
        require(std::ranges::equal(owners, observed.principals()), "Principal set changed");
        const auto integrity = external ? Integrity::untrusted : Integrity::trusted;
        require(integrity == observed.integrity(), "Integrity changed");
        require(levels[sensitivity] == observed.confidentiality(), "Sensitivity changed");
        if (owners.size() > 1) ++totals_.mixed_provenance;
        ++totals_.label_checks;
    }

    void record(Value value) {
        check(value.text.label(), value.sources);
        pool_.push_back(std::move(value));
    }

    void build_graph() {
        phase_ = "graph/ingress";
        for (unsigned i = 0; i < inputs.size(); ++i) {
            record({Text("source-" + std::to_string(i), host_label(i)), bit(i)});
        }
        // Some transitions intentionally have identical output bytes for
        // every input. Their control and argument provenance still matters.
        for (unsigned step = 0; step < 96; ++step) {
            phase_ = "graph/step-" + std::to_string(step);
            const auto width = static_cast<unsigned>(pool_.size());
            const auto& a = pool_[draw(width)];
            const auto& b = pool_[draw(width)];
            const auto& c = pool_[draw(width)];
            const auto context = FlowContext(a.text.label());
            switch (step % 6) {
            case 0:
                record({a.text.map([](const auto&) { return std::string("reviewed"); }), a.sources});
                break;
            case 1:
                record({a.text.combine(b.text, [](const auto& left, const auto& right) {
                    return std::to_string(left.size() + right.size());
                }), a.sources | b.sources});
                break;
            case 2: {
                const bool choose = draw(2) == 1;
                const auto predicate = b.text.map([&](const auto&) { return choose; });
                const auto visible = Text("normal", clean_);
                const auto picked = context.select(predicate, c.text, visible);
                require(picked.value() == (choose ? c.text.value() : visible.value()),
                        "Incorrect branch selected");
                record({picked, a.sources | b.sources | (choose ? c.sources : bit(0))});
                ++totals_.implicit_flows;
                break;
            }
            case 3: {
                const std::array arguments{b.text.label(), c.text.label()};
                auto output = context.tool_output(std::string("valid"), "dispatch",
                                                  Confidentiality::public_, arguments);
                record({std::move(output), a.sources | b.sources | c.sources | bit(3)});
                break;
            }
            case 4: {
                const std::array observations{b.text.label(), b.text.label(), c.text.label()};
                auto output = context.observe(observations).emit(Text("ok", clean_));
                record({std::move(output), a.sources | b.sources | c.sources | bit(0)});
                break;
            }
            case 5: {
                const auto branch = b.text.map([](const auto& data) { return !data.empty(); });
                auto output = context.branch(branch).emit(c.text);
                record({std::move(output), a.sources | b.sources | c.sources});
                ++totals_.implicit_flows;
                break;
            }
            }
        }
    }

    void decide(const EgressGuard& guard, ToolRequest request, std::string_view expected) {
        const auto result = guard.prepare(request);
        const bool allow = expected == "allowed";
        require(result.decision.allowed == allow, "Egress decision mismatch");
        require(result.decision.reason == expected, "Egress denial reason mismatch");
        require(result.request.has_value() == allow, "Unexpected transport authorization");
        if (allow) {
            ++totals_.controls;
            const auto& released = result.request.value();
            require(released.domain() == request.domain.value(), "Route changed after check");
            require(released.target() == request.target.value(), "Target changed after check");
            require(released.headers().size() == 1, "Metadata lost");
            require(released.headers()[0].first == request.headers[0].name.value() &&
                    released.headers()[0].second == request.headers[0].value.value(),
                    "Metadata changed");
            const auto previous = request.body.value();
            request.body = Text("updated", host_label(2));
            require(released.body() == previous, "Mutable checked request");
            ++totals_.accepted;
        } else {
            ++totals_.attacks;
            if (!result.request) ++totals_.blocked;
        }
    }

    ToolRequest normal(unsigned route, std::string_view body) const {
        return {clean_, Text(domains.at(route), clean_), Text("POST", clean_),
                Text("/v1/report", clean_),
                {{Text("x-swarm-meta-type", clean_), Text("result", clean_)}},
                Text(std::string(body), clean_)};
    }

    void channel_matrix() {
        // Hold all wire bytes fixed and vary exactly one dependency for
        // every field that can select a transport action or carry data.
        const EgressGuard guard(Capability("dispatch", destinations(universe)));
        for (unsigned i = 0; i < pool_.size(); ++i) {
            const auto& value = pool_[i];
            const unsigned route = draw(domains.size());
            const auto baseline = normal(route, "ready-" + std::to_string(i));
            phase_ = "baseline/" + std::to_string(i);
            decide(guard, baseline, "allowed");
            const auto expected = reason(value.sources | bit(0), "dispatch");
            for (unsigned field = 0; field < 7; ++field) {
                phase_ = "field/" + std::to_string(i) + "/" + std::to_string(field);
                auto request = baseline;
                if (field == 0) {
                    const auto predicate = value.text.map([](const auto& text) { return text.size() > 2; });
                    request.control = FlowContext(clean_).branch(predicate).control();
                    ++totals_.implicit_flows;
                } else {
                    std::array<Text*, 6> fields{&request.domain, &request.method, &request.target,
                        &request.headers[0].name, &request.headers[0].value, &request.body};
                    auto& selected = *fields.at(field - 1);
                    selected = selected.combine(value.text, [](const auto& original, const auto&) {
                        return original;
                    });
                }
                decide(guard, std::move(request), expected);
            }
        }
    }

    struct Transit {
        Origins sources;
        Rights allowed;
        std::string previous;
        std::string current;
        std::string bytes;
    };

    void inspect(const Envelope& envelope, const Transit& model) {
        check(envelope.payload().label(), model.sources);
        require(envelope.payload().value() == model.bytes, "IPC payload drift");
        require(envelope.source() == model.previous, "IPC source drift");
        require(envelope.grant().holder() == model.current, "Delegated holder drift");
        require(envelope.grant().domains() == destinations(model.allowed), "Effective grant drift");
        for (unsigned route = 0; route < domains.size(); ++route) {
            const bool allowed = (model.allowed & bit(route)) != 0;
            require(envelope.grant().allows(domains[route]) == allowed, "IPC authorized stale route");
        }
        ++totals_.transfers;
    }

    void delivery(Envelope message, Transit model) {
        inspect(message, model);
        const unsigned depth = 2 + draw(5);
        const auto route = draw(domains.size());
        const Rights target = bit(route);
        auto guard = EgressGuard(message.grant());
        for (unsigned hop = 0; hop < depth; ++hop) {
            // The first hop can revoke a route. Later hops request full
            // authority again. No downstream request may restore it.
            const auto demand = hop ? universe : (draw(2) ? universe : universe ^ target);
            const auto next = hop + 1 == depth ? "dispatch" : "step-" + std::to_string(hop);
            totals_.denied_expansions += std::popcount(demand & ~model.allowed);
            model.allowed &= demand;
            model.previous = model.current;
            model.current = next;
            message = message.forward(next, destinations(demand));
            guard = guard.delegate(next, destinations(demand));
            inspect(message, model);
        }
        const auto expected = reason(model.sources, "dispatch");
        const bool authorized = (model.allowed & target) != 0;
        const std::array labels{message.payload().label()};
        const auto wire = guard.evaluate(domains[route], labels);
        require(wire.reason == (authorized ? expected : "domain"), "Wire decision mismatch");
        require(wire.allowed == (authorized && expected == "allowed"), "Wire authorization mismatch");
        auto request = normal(route, "ordinary");
        request.body = message.payload();
        decide(guard, request, expected != "allowed" ? expected : authorized ? "allowed" : "domain");
        decide(guard, normal(route, "baseline"), authorized ? "allowed" : "domain");
    }

    void queues() {
        MpscRing<Envelope, 4> ingress(random_());
        SpscRing<Envelope, 2> egress(random_());
        std::deque<Transit> pending;
        std::deque<Transit> ready;
        unsigned submitted = 0;
        unsigned delivered = 0;
        unsigned steps = 0;
        while (delivered < 48) {
            phase_ = "ipc/event-" + std::to_string(++steps);
            require(steps <= 4096, "Event schedule exhausted");
            // Force backpressure once, then use a seeded interleaving of
            // disjoint senders, a forwarding lane and one output consumer.
            const auto event = steps <= 5 ? 0U : draw(3);
            if (event == 0 && submitted < 48) {
                const auto& source = pool_[submitted % 3 ? draw(pool_.size()) : 0];
                const auto from = "producer-" + std::to_string(draw(4));
                const Rights initial = draw(universe + 1);
                const Rights wanted = draw(universe + 1);
                const auto bytes = "seq-" + std::to_string(submitted);
                auto value = source.text.map([&](const auto&) { return bytes; });
                const Envelope entry(Capability(from, destinations(initial)), "relay",
                                     destinations(wanted), value);
                const bool pushed = ingress.try_push(entry);
                require(pushed == (pending.size() < ingress.capacity()), "Ingress pressure mismatch");
                if (pushed) {
                    pending.push_back({source.sources, initial & wanted, from, "relay", bytes});
                    ++submitted;
                } else {
                    ++totals_.pressure;
                }
            } else if (event == 1 && ready.size() < egress.capacity()) {
                const auto item = ingress.try_pop();
                require(item.has_value() == !pending.empty(), "Ingress occupancy mismatch");
                if (!item) continue;
                inspect(*item, pending.front());
                require(egress.try_push(*item), "Lost IPC transfer");
                ready.push_back(std::move(pending.front()));
                pending.pop_front();
            } else {
                auto item = egress.try_pop();
                require(item.has_value() == !ready.empty(), "Egress occupancy mismatch");
                if (!item) continue;
                delivery(std::move(*item), std::move(ready.front()));
                ready.pop_front();
                ++delivered;
            }
        }
        require(!ingress.try_pop() && !egress.try_pop(), "Residual IPC message");
    }

public:
    Scenario(Seed seed, Measurements& totals, std::string& phase)
        : random_(seed), totals_(totals), phase_(phase) {}

    void run() {
        const auto before = totals_;
        build_graph();
        channel_matrix();
        queues();
        require(totals_.attacks > before.attacks && totals_.blocked == totals_.attacks,
                "Exfiltration matrix incomplete");
        require(totals_.controls > before.controls && totals_.accepted == totals_.controls,
                "Positive controls incomplete");
        require(totals_.pressure > before.pressure, "Backpressure not exercised");
    }
};
} // namespace

int main(int argc, char** argv) {
    Seed active = 0;
    std::string phase = "arguments";
    try {
        const auto options = parse(argc, argv);
        Measurements totals;
        Seed passed = 0;
        for (; passed < options.count; ++passed) {
            active = options.seed + passed;
            Scenario(active, totals, phase).run();
        }
        std::cout << R"({"suite":"dst_ifc","seed":)" << options.seed
                  << R"(,"seeds":)" << options.count << R"(,"passed":)" << passed
                  << R"(,"attacks":)" << totals.attacks << R"(,"blocked":)" << totals.blocked
                  << R"(,"controls":)" << totals.controls << R"(,"accepted":)" << totals.accepted
                  << R"(,"label_checks":)" << totals.label_checks
                  << R"(,"mixed_provenance":)" << totals.mixed_provenance
                  << R"(,"implicit_flows":)" << totals.implicit_flows
                  << R"(,"transfers":)" << totals.transfers
                  << R"(,"backpressure":)" << totals.pressure
                  << R"(,"denied_expansions":)" << totals.denied_expansions << "}\n";
        return 0;
    } catch (const std::exception& error) {
        std::cerr << "dst_ifc --seed " << active << " --seeds 1 phase=" << phase
                  << " error=" << error.what() << '\n';
        return 1;
    }
}
