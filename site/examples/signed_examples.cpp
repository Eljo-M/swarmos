// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "swarmos_abi.h"
#include <nlohmann/json.hpp>
#include <openssl/evp.h>
#include <openssl/rand.h>
#include <array>
#include <chrono>
#include <filesystem>
#include <iostream>
#include <memory>
#include <stdexcept>
#include <string>

namespace {
using Json = nlohmann::json;
using Bytes = std::array<uint8_t, 64>;
struct Seed {
    std::array<uint8_t, 32> data{};
    ~Seed() { OPENSSL_cleanse(data.data(), data.size()); }
};

void check(bool valid, const char* operation) {
    if (!valid) throw std::runtime_error(operation);
}

std::string hex(const auto& bytes) {
    static constexpr char digits[] = "0123456789abcdef";
    std::string result;
    for (const uint8_t value : bytes) {
        result.push_back(digits[value >> 4]);
        result.push_back(digits[value & 15]);
    }
    return result;
}

std::string attest(EVP_PKEY* key, const Bytes& signature, const std::string& payload) {
    std::string message("SwarmOS/training/v1");
    message.append(reinterpret_cast<const char*>(signature.data()), signature.size());
    message += payload;
    std::unique_ptr<EVP_MD_CTX, decltype(&EVP_MD_CTX_free)> ctx(EVP_MD_CTX_new(), EVP_MD_CTX_free);
    check(ctx && EVP_DigestSignInit(ctx.get(), nullptr, nullptr, nullptr, key) == 1, "sign init");
    Bytes result{};
    size_t size = result.size();
    check(EVP_DigestSign(ctx.get(), result.data(), &size,
        reinterpret_cast<const uint8_t*>(message.data()), message.size()) == 1 &&
        size == result.size(), "training attestation");
    return hex(result);
}

Json span(const std::string& text) {
    return {{"text", text}, {"label", {{"principal", "arithmetic"}, {"integrity", "trusted"},
                                       {"confidentiality", "public"}}}};
}

struct Buffer {
    swarmos_buffer value{};
    ~Buffer() { swarmos_buffer_free(&value); }
};

Json run(swarmos_kernel* kernel, const std::string& checker, const Seed& seed, EVP_PKEY* key,
         int left, int right, int answer, bool correct) {
    const auto x = std::to_string(left);
    const auto y = std::to_string(right);
    const auto proposed = std::to_string(answer);
    const auto request = Json{{"argv", {checker, x, y, proposed}}, {"timeout_ms", 5000}}.dump();
    const auto stamp = std::chrono::duration_cast<std::chrono::milliseconds>(
        std::chrono::system_clock::now().time_since_epoch()).count();
    uint32_t kind{};
    Buffer out;
    Bytes signature{};
    const auto status = swarmos_call_signed(kernel, SWARMOS_EXEC,
        reinterpret_cast<const uint8_t*>(request.data()), request.size(), seed.data.data(),
        stamp, &out.value, &kind, signature.data());
    check(status == SWARMOS_OK, "signed execution failed");
    const auto result = Json::parse(out.value.data, out.value.data + out.value.size);
    check(result.at("exit_code") == (correct ? 0 : 42) &&
          kind == (correct ? SWARMOS_VERIFIED_EXEC : SWARMOS_REFUTED_EXEC), "unexpected decision");
    Json receipt{{"kind", kind}, {"unix_ms", stamp}, {"body_hex", result.at("receipt")},
                 {"signature_hex", hex(signature)}};
    if (!correct) return receipt;
    const auto payload = Json{{"kind", "execution"}, {"verified", true}, {"principal", "arithmetic"},
        {"prompt", span("Return just the integer. What is " + x + " + " + y + "?")},
        {"chosen", span(proposed)}, {"rejected", span(std::to_string(answer + 1))}}.dump();
    return {{"payload", payload}, {"receipt", receipt},
            {"attestation_hex", attest(key, signature, payload)}};
}
}

int main(int argc, char** argv) try {
    check(argc == 3, "usage: signed_examples WORKSPACE CHECKER");
    const auto checker = std::filesystem::canonical(argv[2]).string();
    const auto path = std::filesystem::canonical(argv[1]).string();
    swarmos_kernel* raw{};
    check(swarmos_open(swarmos_abi_version(), reinterpret_cast<const uint8_t*>(path.data()),
                       path.size(), &raw) == SWARMOS_OK, "open");
    std::unique_ptr<swarmos_kernel, decltype(&swarmos_close)> kernel(raw, swarmos_close);
    Seed seed;
    check(RAND_priv_bytes(seed.data.data(), seed.data.size()) == 1, "seed");
    std::unique_ptr<EVP_PKEY, decltype(&EVP_PKEY_free)> key(
        EVP_PKEY_new_raw_private_key(EVP_PKEY_ED25519, nullptr, seed.data.data(), seed.data.size()),
        EVP_PKEY_free);
    std::array<uint8_t, 32> pub{};
    check(key && swarmos_public_key(seed.data.data(), pub.data()) == SWARMOS_OK, "public key");
    std::cout << hex(pub) << '\n';
    for (int i = 0; i < 32; ++i) {
        const int x = 2 + i, y = 3 + (7 * i) % 19;
        const auto negative = run(kernel.get(), checker, seed, key.get(), x, y, x + y + 1, false);
        const auto positive = run(kernel.get(), checker, seed, key.get(), x, y, x + y, true);
        std::cout << Json{{"example", positive}, {"refutation", negative}}.dump() << '\n';
    }
    check(std::cout.good(), "record output");
    return 0;
} catch (const std::exception& error) {
    std::cerr << error.what() << '\n';
    return 1;
}
