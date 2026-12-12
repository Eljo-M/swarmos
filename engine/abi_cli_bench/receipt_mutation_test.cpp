// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>

#include "swarmos_abi.h"
#include <nlohmann/json.hpp>

#include <algorithm>
#include <array>
#include <charconv>
#include <cstdint>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <map>
#include <random>
#include <string>
#include <string_view>
#include <vector>

namespace {
using Json = nlohmann::json;
using Key = std::array<uint8_t, SWARMOS_PUBLIC_KEY_BYTES>;
using Bytes = std::vector<uint8_t>;
using Signature = std::array<uint8_t, SWARMOS_SIGNATURE_BYTES>;
namespace fs = std::filesystem;
constexpr uint32_t seed = 0x52637432;
constexpr std::string_view digest = "6ca34a99658c4248ac47cf76daf18c9405dcf668934b412bb6dc9ad166973187";
// The quote covers the entire six-byte UTF-8 document, so its byte span
// has the same SHA-256 as the source. Preserve original spaces and escapes.
constexpr std::string_view bundle = R"({
  "evidence":[{"id":"e1","source_url":"https://example.org/utf8",
    "fetch_timestamp":"2026-02-23T22:01:30Z","source":"ab\u00e9cd",
    "sha256":"6ca34a99658c4248ac47cf76daf18c9405dcf668934b412bb6dc9ad166973187",
    "byte_start":0,"byte_end":6,"quote":"ab\u00e9cd"}],
  "claims":[{"id":"c1","text":"The evidence contains a multibyte character.",
    "evidence":["e1"],"requires":[],"contradicts":[]}],"invalidated":[]
})";

Bytes raw_digest(const std::string& text) {
    assert(text.size() == 64);
    Bytes bytes(32);
    for (size_t i = 0; i < bytes.size(); ++i) {
        const char* start = text.data() + i*2;
        const auto [end, ec] = std::from_chars(start, start + 2, bytes[i], 16);
        assert(ec == std::errc{} && end == start + 2);
    }
    return bytes;
}

struct Receipt {
    uint32_t kind{};
    uint64_t timestamp{};
    Key trusted{};
    Bytes payload;
    Signature signature{};

    swarmos_status verify() const {
        return swarmos_receipt_verify(trusted.data(), kind, timestamp, payload.data(),
                                      payload.size(), signature.data());
    }
};

struct Matrix {
    unsigned controls{}, accepted{}, mutations{}, false_accepts{};
    std::map<std::string, unsigned> fields;

    void control(const Receipt& sample) {
        ++controls;
        accepted += sample.verify() == SWARMOS_OK;
        assert(accepted == controls);
    }

    template<class Integer>
    void flip(Receipt& sample, Integer& word, const char* field, unsigned bits = 8) {
        const auto original = word;
        for (unsigned i = 0; i < bits; ++i) {
            word = static_cast<Integer>(original ^ (uint64_t{1} << i));
            const auto status = sample.verify();
            ++fields[field];
            ++mutations;
            false_accepts += status == SWARMOS_OK;
            // Only a corrupted kind can make the fixed payload shape invalid.
            assert(status == SWARMOS_DENIED ||
                   (status == SWARMOS_INVALID && std::string_view(field) == "domain"));
        }
        word = original;
    }

    void exercise(Receipt sample) {
        control(sample);
        constexpr auto hash = bundle.find(digest);
        constexpr auto first = bundle.find(R"("byte_start":0)") + std::string_view(R"("byte_start":)").size();
        constexpr auto last = bundle.find(R"("byte_end":6)") + std::string_view(R"("byte_end":)").size();
        static_assert(hash != bundle.npos && bundle[first] == '0' && bundle[last] == '6');
        for (size_t i = 0; i < sample.payload.size(); ++i) {
            const char* field = "payload";
            if (sample.kind == SWARMOS_COW_ROOT) field = "cow_root";
            if (sample.kind == SWARMOS_CLAIM_DAG) {
                if (i >= hash && i < hash + digest.size()) field = "span_hash";
                if (i == first || i == last) field = "span_offsets";
            }
            flip(sample, sample.payload[i], field);
        }
        flip(sample, sample.timestamp, "timestamp", 64);
        flip(sample, sample.kind, "domain");
        for (auto& byte : sample.signature) flip(sample, byte, "signature");
        for (auto& byte : sample.trusted) flip(sample, byte, "public_key");
        control(sample);
    }
};

Receipt produce(swarmos_kernel* kernel, const Key& secret, uint64_t time, uint32_t op,
                std::string_view request, uint32_t expected_kind) {
    Receipt r;
    r.timestamp = time;
    assert(swarmos_public_key(secret.data(), r.trusted.data()) == SWARMOS_OK);
    swarmos_buffer output{};
    const auto status = swarmos_call_signed(kernel, op, reinterpret_cast<const uint8_t*>(request.data()),
        request.size(), secret.data(), time, &output, &r.kind, r.signature.data());
    assert(status == SWARMOS_OK && r.kind == expected_kind);
    const auto response = Json::parse(output.data, output.data + output.size);
    swarmos_buffer_free(&output);
    if (op == SWARMOS_CLAIMS) {
        assert(response.at("invalidated").empty() && response.at("mus").empty());
        r.payload.assign(request.begin(), request.end());
    } else if (op == SWARMOS_EXEC) {
        assert(response.at("exit_code") == (expected_kind == SWARMOS_VERIFIED_EXEC ? 0 : 42));
        r.payload = raw_digest(response.at("receipt"));
    } else {
        r.payload = raw_digest(response.at("root"));
    }
    return r;
}

void denied_output(swarmos_kernel* kernel, const Key& secret, uint64_t time) {
    constexpr std::string_view body = R"({"argv":["/usr/bin/false"],"timeout_ms":5000})";
    Signature signature;
    signature.fill(0xff);
    uint32_t kind = SWARMOS_REFUTED_EXEC;
    swarmos_buffer output{};
    assert(swarmos_call_signed(kernel, SWARMOS_EXEC, reinterpret_cast<const uint8_t*>(body.data()),
        body.size(), secret.data(), time, &output, &kind, signature.data()) == SWARMOS_DENIED);
    assert(!output.data && !output.size && !kind && signature == Signature{});
}

void rollback(swarmos_kernel* kernel, const fs::path& file, const Receipt& baseline,
              const Receipt& later) {
    const auto restore = [&](const Receipt& r, swarmos_status status, std::string_view expected) {
        assert(swarmos_restore_verified(kernel, r.payload.data(), r.trusted.data(),
                                        r.timestamp, r.signature.data()) == status);
        std::string observed;
        assert(std::ifstream(file) >> observed);
        assert(observed == expected);
    };
    assert(baseline.payload != later.payload);
    restore(baseline, SWARMOS_OK, "baseline");
    auto bad = later;
    bad.signature[12] ^= 8;
    restore(bad, SWARMOS_DENIED, "baseline");
    bad = later;
    bad.timestamp ^= 1;
    restore(bad, SWARMOS_DENIED, "baseline");
    bad = later;
    bad.payload.back() ^= 1;
    restore(bad, SWARMOS_DENIED, "baseline");
    restore(later, SWARMOS_OK, "later");
    bad = baseline;
    bad.payload = later.payload;
    restore(bad, SWARMOS_DENIED, "later");
    restore(baseline, SWARMOS_OK, "baseline");
}
} // namespace

int main() {
    char pattern[] = "/tmp/swarmos-receipt-XXXXXX";
    assert(::mkdtemp(pattern));
    const fs::path parent(pattern);
    const auto workspace = parent / "workspace";
    assert(fs::create_directory(workspace));
    swarmos_kernel* kernel = nullptr;
    const auto path = workspace.string();
    assert(swarmos_open(SWARMOS_ABI_VERSION, reinterpret_cast<const uint8_t*>(path.data()),
                        path.size(), &kernel) == SWARMOS_OK);
    const auto file = workspace / "revision";
    std::mt19937 rng(seed);
    Matrix matrix;
    for (unsigned trial = 0; trial < 2; ++trial) {
        // Deterministic test identities. No production signing material is read.
        Key secret;
        for (auto& byte : secret) byte = static_cast<uint8_t>(rng());
        const auto time = uint64_t{1750000000000} + rng();
        const auto verified = produce(kernel, secret, time, SWARMOS_EXEC,
            R"({"argv":["/usr/bin/true"],"timeout_ms":5000})", SWARMOS_VERIFIED_EXEC);
        const auto refuted = produce(kernel, secret, time, SWARMOS_EXEC,
            R"json({"argv":["/usr/bin/python3","-I","-B","-S","-c","raise SystemExit(42)"],"timeout_ms":5000})json",
            SWARMOS_REFUTED_EXEC);
        matrix.exercise(verified);
        matrix.exercise(refuted);
        auto switched = verified;
        switched.kind = SWARMOS_REFUTED_EXEC;
        assert(switched.verify() == SWARMOS_DENIED);
        switched.kind = SWARMOS_COW_ROOT;
        assert(switched.verify() == SWARMOS_DENIED);
        denied_output(kernel, secret, time);
        matrix.exercise(produce(kernel, secret, time, SWARMOS_CLAIMS, bundle, SWARMOS_CLAIM_DAG));
        assert(std::ofstream(file) << "baseline");
        const auto first = produce(kernel, secret, time, SWARMOS_SNAPSHOT, "{}", SWARMOS_COW_ROOT);
        assert(std::ofstream(file) << "later");
        const auto second = produce(kernel, secret, time, SWARMOS_SNAPSHOT, "{}", SWARMOS_COW_ROOT);
        matrix.exercise(first);
        matrix.exercise(second);
        rollback(kernel, file, first, second);
    }
    swarmos_close(kernel);
    fs::remove_all(parent);
    assert(matrix.mutations >= 10000 && matrix.false_accepts == 0);
    assert(matrix.controls && matrix.controls == matrix.accepted);
    const Json result{{"seed", seed}, {"mutations", matrix.mutations},
        {"false_accepts", matrix.false_accepts}, {"controls", matrix.controls},
        {"accepted", matrix.accepted}, {"by_field", matrix.fields}};
    std::cout << result.dump() << '\n';
}
