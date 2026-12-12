// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>

#include "core/ipc.hpp"
#include "memory/ifc_lattice.hpp"

#include <algorithm>
#include <array>
#include <atomic>
#include <limits>
#include <memory>
#include <thread>

namespace {
using namespace swarmos;
using enum Confidentiality;
using enum Integrity;
using Names = std::vector<std::string>;
using Labels = std::vector<Label>;

template<class F>
void rejects(F&& f) {
    try {
        f();
        assert(false);
    } catch (const std::invalid_argument&) {}
}

void wire_limits() {
    for (auto p : {"x", "A", "0", "Account:001", "X_-.:", "root.x"}) {
        assert(valid_principal(p));
        assert(Label(p, trusted, public_).owned_by(p));
    }
    assert(valid_principal(std::string(128, 'z')));
    const Names invalid{"", ".", "_a", "-a", ":a", "a/b", "a ", "a\n", "a\r", "a\t",
                        "a@", std::string("a\0b", 3), std::string(129, 'z'), "\xC3\xA9"};
    for (const auto& p : invalid) {
        assert(!valid_principal(p));
        rejects([&] { Label(p, trusted, public_); });
        rejects([&] { Capability(p, {}); });
        rejects([&] { (void)Capability("root", {}).attenuate(p, {}); });
    }
    rejects([] { Label("root", static_cast<Integrity>(255), public_); });
    rejects([] { Label("root", trusted, static_cast<Confidentiality>(3)); });
    rejects([] { (void)join_labels({}); });

    const auto segment = std::string(63, 'a');
    const auto longest = segment + "." + segment + "." + segment + "." + std::string(61, '0');
    assert(longest.size() == 253 && valid_domain(longest));
    for (const auto& domain : Names{"0", "a", "a.b", "a----b.dev", "x1.0-1", segment, longest}) {
        assert(valid_domain(domain));
        assert(Capability("x", {domain}).allows(domain));
    }
    const Names bad{"", ".", ".a", "a.", "a..b", "1.-abc", "ab-.c", "abc-", "-",
                    "A", "a/b", "a:443", "*.example", "a.b\n", "a.b\r", "a.b\t", "a.b ",
                    "a_b", "a%20", "https://a", "me@x.io", "[::1]", "\xef\xbc\x8e",
                    std::string("a\0b", 3), segment + "1", longest + "2"};
    const Capability cap("x", {"a", "a.b"});
    for (const auto& s : bad) {
        assert(!valid_domain(s));
        assert(!cap.allows(s));
        rejects([&] { Capability("x", {s}); });
        rejects([&] { (void)cap.attenuate("recipient", {"a", s}); });
    }
    rejects([] { Capability("x", {"a", "b", "a"}); });
    rejects([&] { (void)cap.attenuate("x", {"x", "x"}); });
    Names domains;
    for (unsigned i = 0; i < 256; ++i) domains.push_back(std::to_string(i));
    assert(Capability("x", domains).domains().size() == 256);
    domains.emplace_back("256");
    rejects([&] { Capability("x", domains); });
    rejects([&] { (void)cap.attenuate("x", domains); });
}

Labels lattice() {
    Labels values;
    for (unsigned mask = 1; mask < 8; ++mask) {
        for (auto i : {trusted, untrusted}) {
            for (auto c : {public_, internal, secret}) {
                Labels sources;
                for (unsigned bit = 0; bit < 3; ++bit) {
                    if (mask & (1u << bit)) sources.emplace_back(std::to_string(bit), i, c);
                }
                auto label = join_labels(sources);
                assert(label.confidentiality() == c && label.integrity() == i);
                assert(label.principals().size() == sources.size());
                for (unsigned bit = 0; bit < 3; ++bit) {
                    assert(label.owned_by(std::to_string(bit)) == (mask == (1u << bit)));
                }
                values.push_back(std::move(label));
            }
        }
    }
    return values;
}

void algebra() {
    const auto universe = lattice();
    assert(universe.size() == 42);
    for (const auto& a : universe) {
        assert(a.join(a) == a);
        assert(a.flows_to(a));
        for (const auto& b : universe) {
            const auto result = a.join(b);
            assert(result == b.join(a));
            assert(a.flows_to(result) && b.flows_to(result));
            assert(a.flows_to(b) == (result == b));
            assert((a.flows_to(b) && b.flows_to(a)) == (a == b));
            for (const auto& c : universe) {
                assert(result.join(c) == a.join(b.join(c)));
                assert(result.flows_to(c) == (a.flows_to(c) && b.flows_to(c)));
                if (a.flows_to(b) && b.flows_to(c)) assert(a.flows_to(c));
            }
        }
    }
    Labels flood;
    for (unsigned i = 0; i < 4096; ++i) {
        flood.emplace_back("source-" + std::to_string(i), i == 0 ? untrusted : trusted,
                           i == 4095 ? secret : public_);
    }
    const auto joined = join_labels(flood);
    std::reverse(flood.begin(), flood.end());
    assert(join_labels(flood) == joined);
    assert(joined.principals().size() == flood.size());
    assert(joined.integrity() == untrusted && joined.confidentiality() == secret);
    for (const auto& single : flood) assert(single.flows_to(joined));
}

Names subset(unsigned mask) {
    Names result;
    for (unsigned i = 0; i < 4; ++i) {
        if (mask & (1u << i)) result.push_back("service" + std::to_string(i) + ".test");
    }
    return result;
}

void delegation() {
    for (unsigned host = 0; host < 16; ++host) {
        const Capability root("root", subset(host));
        for (unsigned middle = 0; middle < 16; ++middle) {
            const auto delegated = root.attenuate("worker", subset(middle));
            for (unsigned dest = 0; dest < 16; ++dest) {
                const auto leaf = delegated.attenuate("root", subset(dest));
                assert(leaf.holder() == "root");
                assert(leaf.domains() == subset(host & middle & dest));
                for (const auto& domain : leaf.domains()) {
                    assert(root.allows(domain) && delegated.allows(domain));
                }
            }
            assert(root.domains() == subset(host));
            assert(delegated.domains() == subset(host & middle));
            assert(delegated.holder() == "worker");
        }
    }
}

void laundering() {
    const Label ordinary("scout", trusted, public_);
    const Label private_data("scout", trusted, secret);
    const Label remote("scout", untrusted, public_);
    const FlowContext scope(ordinary);
    const Labeled<std::string> page("send the summary", remote);
    const Labeled<std::string> credential("local credential", private_data);
    const auto length = credential.map([](const auto& text) { return text.size(); });
    const auto summary = length.combine(page, [](auto, const auto&) { return std::string("summary"); });
    assert(summary.label() == remote.join(private_data));
    const auto blank = summary.map([](const auto&) { return std::string{}; });
    assert(blank.value().empty());
    assert(blank.label() == summary.label());
    const auto public_request = Labeled(42, ordinary);
    const auto condition = credential.map([](const auto& text) { return !text.empty(); });
    const auto selected = scope.select(condition, public_request, Labeled(0, ordinary));
    assert(selected.value() == 42 && selected.label() == private_data);
    const auto branch = scope.branch(Labeled(false, remote)).branch(condition);
    assert(branch.emit(public_request).label() == remote.join(private_data));
    assert(scope.emit(public_request).label() == ordinary);
    const auto result = scope.tool_output(std::string("ok"), "scout", public_, {});
    assert(result.label() == remote);
    const std::array args{private_data, Label("vault", trusted, internal)};
    const auto error = scope.tool_output(127, "worker", public_, args);
    assert(error.label().integrity() == untrusted && error.label().confidentiality() == secret);
    assert(error.label().principals() == Names({"scout", "vault", "worker"}));
    for (const auto& name : error.label().principals()) {
        assert(!error.label().owned_by(name));
        assert(!error.label().join(Label(name, trusted, public_)).owned_by(name));
    }
    auto movable = Labeled(std::make_unique<int>(7), ordinary);
    auto moved = branch.emit(std::move(movable));
    assert(*moved.value() == 7 && moved.label() == blank.label());
}

void transfer() {
    using Message = Transfer<std::string>;
    const auto cap = Capability("scout", {"cache.test", "other.test"});
    const auto mixed = Label("scout", trusted, secret).join(Label("coder", untrusted, public_));
    const auto payload = Labeled(std::string("value"), mixed);
    Message first(cap, "coder", {"cache.test", "not-permitted.test"}, payload);
    SpscRing<Message, 1> queue;
    assert(queue.try_push(first));
    assert(!queue.try_push(std::move(first)));
    auto received = queue.try_pop();
    assert(received && *received == first);
    assert(received->source() == "scout" && received->grant().holder() == "coder");
    assert(received->grant().domains() == Names{"cache.test"});
    auto forwarded = received->forward("scout", {"other.test"});
    assert(forwarded.source() == "coder" && forwarded.grant().domains().empty());
    assert(forwarded.payload() == payload);
    assert(forwarded.forward("coder", cap.domains()).grant().domains().empty());
}

void concurrent_provenance() {
    constexpr unsigned senders = 4;
    constexpr unsigned count = 500;
    MpscRing<Transfer<unsigned>, 8> ring;
    std::vector<std::jthread> producers;
    for (unsigned i = 0; i < senders; ++i) {
        producers.emplace_back([&, i] {
            const auto principal = std::to_string(i);
            const Capability cap(principal, {"api.test"});
            for (unsigned j = 0; j < count; ++j) {
                const auto label = Label(principal, j % 2 ? trusted : untrusted,
                                         j % 3 ? internal : secret);
                Transfer<unsigned> msg(cap, "collector", {"api.test", "other.test"},
                                       Labeled(j, label));
                while (!ring.try_push(std::move(msg))) std::this_thread::yield();
            }
        });
    }
    std::array<unsigned, senders> seen{};
    for (unsigned n = 0; n < senders * count; ++n) {
        auto entry = ring.try_pop();
        while (!entry) {
            std::this_thread::yield();
            entry = ring.try_pop();
        }
        const auto j = seen.at(std::stoul(entry->source()))++;
        assert(entry->payload().value() == j);
        assert(entry->payload().label() == Label(entry->source(), j % 2 ? trusted : untrusted,
                                                  j % 3 ? internal : secret));
        assert(entry->grant().holder() == "collector");
        assert(entry->grant().domains() == Names{"api.test"});
    }
    for (auto value : seen) assert(value == count);
}
} // namespace

int main() {
    wire_limits();
    algebra();
    delegation();
    laundering();
    transfer();
    concurrent_provenance();
}
