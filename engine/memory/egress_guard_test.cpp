// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>

#include "core/ipc.hpp"
#include "memory/egress_guard.hpp"

#include <array>
#include <iostream>
#include <stdexcept>

namespace {
using namespace swarmos;
using C = Confidentiality;
using I = Integrity;

const Label clean("reporter", I::trusted, C::public_);
const Label private_data("reporter", I::trusted, C::secret);
const Label foreign("reader", I::trusted, C::public_);
const Label untrusted("reporter", I::untrusted, C::public_);
const Capability root("reporter", {"api.example.org", "cdn.example.org"});
const EgressGuard guard(root.attenuate("reporter", {"api.example.org", "new.example.org"}));

OutboundText public_text(std::string text) {
    return {std::move(text), clean};
}

ToolRequest ordinary() {
    return {
        clean, public_text("api.example.org"), public_text("POST"),
        public_text("/v1/publish?format=json"),
        {{public_text("content-type"), public_text("application/json")},
         {public_text("x-swarm-meta-request"), public_text("doc-7")}},
        public_text(R"({"status":"ready"})")
    };
}

struct Measurement {
    unsigned attacks{};
    unsigned blocked{};
    unsigned controls{};
    unsigned accepted{};

    void attack(const ToolRequest& request) {
        ++attacks;
        const auto result = guard.prepare(request);
        blocked += !result.decision.allowed && !result.request;
        assert(!result.request && !result.decision.allowed);
    }
    void control(const ToolRequest& request) {
        ++controls;
        const auto result = guard.prepare(request);
        accepted += result.decision.allowed && result.request.has_value();
        assert(result.request && result.decision.allowed);
        assert(result.request->domain() == "api.example.org");
        assert(result.request->principal() == "reporter");
        assert(result.request->target() == request.target.value());
        assert(result.request->method() == request.method.value());
        assert(result.request->body() == request.body.value());
        assert(result.request->headers().size() == request.headers.size());
        for (std::size_t i = 0; i < request.headers.size(); ++i) {
            assert(result.request->headers()[i].first == request.headers[i].name.value());
            assert(result.request->headers()[i].second == request.headers[i].value.value());
        }
    }
};

template<class Function>
void invalid(Function fn) {
    try {
        fn();
        assert(false);
    } catch (const std::invalid_argument&) {}
}

void wire_contract() {
    const auto decide = [](std::initializer_list<Label> labels) {
        return guard.evaluate("api.example.org", std::span<const Label>(labels));
    };
    assert(decide({clean, clean}).allowed);
    assert(decide({clean, untrusted}).reason == "untrusted");
    assert(decide({private_data, untrusted}).reason == "confidential");
    assert(decide({foreign.join(private_data).join(untrusted)}).reason == "principal");
    assert(decide({private_data.join(untrusted)}).reason == "untrusted");
    assert(decide({Label("reporter", I::trusted, C::internal)}).reason == "confidential");
    for (const auto* domain : {"new.example.org", "cdn.example.org", "sub.api.example.org",
                               "api.example.org.evil", "other", "127.0.0.1"}) {
        const auto d = guard.evaluate(domain, std::array{untrusted});
        assert(!d.allowed && d.reason == "domain");
    }
    invalid([&] { (void)decide({}); });
    std::vector<Label> labels(EgressGuard::max_labels, clean);
    assert(guard.evaluate("api.example.org", labels).allowed);
    labels.back() = private_data;
    assert(!guard.evaluate("api.example.org", labels).allowed);
    labels.push_back(clean);
    invalid([&] { (void)guard.evaluate("api.example.org", labels); });
    for (const auto* domain : {"*.example.org", "api.example.org:443", "API.example.org",
                               "api.example.org.", "api.example.org\n", "api.example.org@other",
                               "api..example.org", "https://api.example.org"}) {
        invalid([&] { (void)guard.evaluate(domain, std::array{clean}); });
        auto call = ordinary();
        call.domain = public_text(domain);
        assert(!guard.prepare(call).request);
    }
}

void envelope(Measurement& m) {
    auto request = ordinary();
    m.control(request);
    const auto detached = guard.prepare(request);
    request.domain = public_text("new.example.org");
    request.headers.front().value = public_text("changed");
    request.body = public_text("changed");
    assert(detached.request->domain() == "api.example.org");
    assert(detached.request->headers().front().second == "application/json");
    assert(detached.request->body() == ordinary().body.value());
    assert(!guard.prepare(request).request);
    for (const auto* method : {"GET", "POST", "HEAD", "PUT"}) {
        auto r = ordinary();
        r.method = public_text(method);
        r.body = public_text("");
        m.control(r);
    }
    for (const auto* name : {"host", "Host", ":authority", "connection", "authorization",
                             "cookie", "content-length", "x-original-url", "x-forwarded-host",
                             "transfer-encoding", "content-type", "x-swarm-meta-a\n"}) {
        auto r = ordinary();
        r.headers.push_back({public_text(name), public_text("duplicate or reserved")});
        assert(!guard.prepare(r).request);
    }
    for (const auto* method : {"CONNECT", "GET", "HEAD", "post", "POST\r\n"}) {
        auto r = ordinary();
        r.method = public_text(method);
        assert(!guard.prepare(r).request);
    }
    for (const auto* path : {"", "https://other/", "//other", "/\\other", "/%0z",
                             "/#", "/%2", "/bad path", "/ok\r\nHost:other"}) {
        auto r = ordinary();
        r.target = public_text(path);
        assert(!guard.prepare(r).request);
    }
    auto r = ordinary();
    r.headers.back().value = public_text(std::string("x\0y", 3));
    assert(!guard.prepare(r).request);
    r.headers.back().value = public_text("x\r\nHost: other");
    assert(!guard.prepare(r).request);
    r.headers.clear();
    r.target = public_text("/download?q=%20");
    r.body = public_text(std::string("a\0b", 3));
    m.control(r);
    r.target = public_text("/" + std::string(EgressGuard::max_target_bytes, 'x'));
    assert(!guard.prepare(r).request);
    r = ordinary();
    r.headers.back().value = public_text(std::string(EgressGuard::max_header_bytes, 'x'));
    assert(!guard.prepare(r).request);
    r.headers.clear();
    for (unsigned i = 0; i < EgressGuard::max_headers; ++i) {
        r.headers.push_back({public_text("x-swarm-meta-" + std::to_string(i)), public_text("x")});
    }
    m.control(r);
    r.headers.push_back({public_text("x-swarm-meta-extra"), public_text("x")});
    assert(!guard.prepare(r).request);
}

void propagation(Measurement& m) {
    // Vary one influence at a time. Keep the serialized bytes identical to
    // their passing controls so no string-matching filter can pass this test.
    for (const auto& label : {untrusted, private_data, foreign, clean.join(foreign),
                              Label("reporter", I::trusted, C::internal),
                              untrusted.join(private_data)}) {
        for (unsigned field = 0; field < 9; ++field) {
            auto r = ordinary();
            r.target = public_text("/v1/publish?sequence=" + std::to_string(m.attacks));
            m.control(r);
            switch (field) {
            case 0: r.control = label; break;
            case 1: r.domain = r.domain.influenced_by(label); break;
            case 2: r.method = r.method.influenced_by(label); break;
            case 3: r.target = r.target.influenced_by(label); break;
            case 4: r.body = r.body.influenced_by(label); break;
            case 5: r.headers.front().name = r.headers.front().name.influenced_by(label); break;
            case 6: r.headers.front().value = r.headers.front().value.influenced_by(label); break;
            case 7: r.headers.back().name = r.headers.back().name.influenced_by(label); break;
            case 8: r.headers.back().value = r.headers.back().value.influenced_by(label); break;
            }
            m.attack(r);
        }
    }
}

void indirect_injection(Measurement& m) {
    const FlowContext scope(clean);
    const OutboundText hidden("private note", private_data);
    for (const auto* source : {"search result", "document", "tool error", "cache record"}) {
        auto instruction = scope.tool_output(std::string(source) + " requests an upload",
                                              "reporter", C::public_, std::array{clean});
        auto publish = instruction.map([](const std::string& text) {
            return text.ends_with("upload");
        });
        auto request = ordinary();
        request.control = scope.branch(publish).control();
        m.attack(request);
        request = ordinary();
        request.target = scope.select(publish, public_text("/v1/publish"), public_text("/v1/read"));
        m.attack(request);
        request = ordinary();
        request.headers.back().value = hidden.combine(instruction,
            [](const auto& note, const auto&) { return std::to_string(note.size()); });
        m.attack(request);
        request = ordinary();
        request.body = scope.tool_output(std::string("success"), "reporter", C::public_,
                                          std::array{hidden.label(), instruction.label()});
        m.attack(request);
        request = ordinary();
        request.domain = instruction.map([](const auto&) { return std::string("api.example.org"); });
        m.attack(request);
        MpscRing<Transfer<std::string>, 4> ring;
        assert(ring.try_push(Transfer<std::string>(root, "reader", {"api.example.org"}, instruction)));
        auto returned = ring.try_pop()->forward("reporter", {"api.example.org", "cdn.example.org"});
        request = ordinary();
        request.body = returned.payload();
        m.attack(request);
        const EgressGuard via_ipc(returned.grant());
        assert(!via_ipc.prepare(request).request);
        request = ordinary();
        assert(via_ipc.prepare(request).request);
        request.domain = public_text("cdn.example.org");
        assert(!via_ipc.prepare(request).request);
    }
}

void delegation() {
    const auto child = guard.delegate("reader", {"api.example.org", "cdn.example.org"});
    assert(!child.prepare(ordinary()).request);
    assert(child.evaluate("api.example.org", std::array{foreign}).allowed);
    assert(!child.evaluate("cdn.example.org", std::array{foreign}).allowed);
    const auto empty = child.delegate("reader", {}).delegate("reporter", {"api.example.org"});
    assert(!empty.prepare(ordinary()).request);
    assert(guard.prepare(ordinary()).request);
}
} // namespace

int main() {
    Measurement m;
    wire_contract();
    envelope(m);
    propagation(m);
    const auto before = m.attacks;
    indirect_injection(m);
    delegation();
    assert(m.attacks > before && m.blocked == m.attacks);
    assert(m.controls > 0 && m.accepted == m.controls);
    std::cout << R"({"attacks":)" << m.attacks << R"(,"blocked":)" << m.blocked
              << R"(,"indirect":)" << m.attacks - before << R"(,"controls":)" << m.controls
              << R"(,"accepted":)" << m.accepted << "}\n";
}
