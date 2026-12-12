// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>

#include "sandbox/receipt_crypto.hpp"
#include <charconv>
#include <memory>
#include <openssl/evp.h>
#include <stdexcept>
#include <string_view>
#include <thread>
#include <vector>

namespace {
using namespace swarmos::receipt;
using Bytes = std::span<const std::uint8_t>;

template <std::size_t N>
std::array<std::uint8_t, N> hex(std::string_view value) {
    assert(value.size() == N * 2);
    std::array<std::uint8_t, N> bytes{};
    for (auto& byte : bytes) {
        auto [end, ec] = std::from_chars(value.data(), value.data() + 2, byte, 16);
        assert(ec == std::errc{} && end == value.data() + 2);
        value.remove_prefix(2);
    }
    return bytes;
}

// RFC 8032 section 7.1, test 1. Public test material, never used in production.
const auto seed = hex<32>("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60");
const auto trusted = hex<32>("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
constexpr std::uint64_t timestamp = 0x0102030405060708ULL;
constexpr Key digest = [] {
    Key bytes{};
    for (std::size_t i = 0; i < bytes.size(); ++i) bytes[i] = static_cast<std::uint8_t>(i);
    return bytes;
}();

void standard_vector() {
    assert(public_key(seed) == trusted);
    auto expected = hex<64>("e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155"
                            "5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b");
    std::unique_ptr<EVP_PKEY, decltype(&EVP_PKEY_free)> key(
        EVP_PKEY_new_raw_public_key(EVP_PKEY_ED25519, nullptr, trusted.data(), trusted.size()),
        EVP_PKEY_free);
    std::unique_ptr<EVP_MD_CTX, decltype(&EVP_MD_CTX_free)> ctx(EVP_MD_CTX_new(), EVP_MD_CTX_free);
    assert(key && ctx);
    assert(EVP_DigestVerifyInit(ctx.get(), nullptr, nullptr, nullptr, key.get()) == 1);
    assert(EVP_DigestVerify(ctx.get(), expected.data(), expected.size(), nullptr, 0) == 1);
    assert(!verify(trusted, 1, timestamp, digest, expected));
}

void interoperable_receipts() {
    // Independent Go crypto/ed25519 signatures over the wire transcript.
    const Signature answers[] = {
        hex<64>("57f5de951b5e6073115a1cb4e7409de7e6629fa7adf365f74726b07a88c5f1d9"
                "4b0828b24bc75273911f8d64aca5f6afb0354bd7f13ac5b741eb3d554c12c007"),
        hex<64>("9e6f0c6d54bc2a360b541fb6a8cb35f95ca804c6ebe73e01482d33882d843b32"
                "84ef20ed05f9b0b3709954618549cc600da34c974d52eabd5c4508bd7a08ca0b"),
        hex<64>("941dfe14962d996bf698eba87184e5d23294012a28e0935c892ab591a629f79e"
                "86f7e5f6cb230c882be9ec577c4b8896fcb5cd23b29b6d4d3812343cab9e830e"),
        hex<64>("5e94a41577092008997033ef2311aeaa333a07e8014b8ee23b8171c7279378ac"
                "da5a25acfa04f2e34120604ac3f7aa2c8a56093b7ed4d4d16fd6e6051a302b0f")};
    constexpr std::string_view request = R"({"evidence":[],"claims":[]})";
    const Bytes claim(reinterpret_cast<const std::uint8_t*>(request.data()), request.size());
    for (std::uint32_t kind = 1; kind <= 4; ++kind) {
        const auto payload = kind == 3 ? claim : Bytes(digest);
        const auto& expected = answers[kind - 1];
        assert(sign(seed, kind, timestamp, payload) == expected);
        assert(verify(trusted, kind, timestamp, payload, expected));
        assert(!verify(public_key(digest), kind, timestamp, payload, expected));
        assert(!verify(trusted, kind, timestamp + 1, payload, expected));
        for (std::uint32_t other = 1; other <= 4; ++other)
            if (other != kind) assert(!verify(trusted, other, timestamp, payload, expected));
    }
}

void invalid(std::uint32_t kind, std::uint64_t when, Bytes payload) {
    assert(!verify(trusted, kind, when, payload, sign(seed, 1, timestamp, digest)));
    try {
        (void)sign(seed, kind, when, payload);
        assert(false);
    } catch (const std::invalid_argument&) {
        return;
    }
}

void boundaries() {
    invalid(0, timestamp, digest);
    invalid(5, timestamp, digest);
    invalid(257, timestamp, digest);
    invalid(1, 0, digest);
    invalid(3, timestamp, {});
    std::vector<std::uint8_t> data(16U * 1024 * 1024 + 1, ' ');
    invalid(3, timestamp, data);
    for (auto kind : {1, 2, 4}) {
        invalid(kind, timestamp, Bytes(data).first(31));
        invalid(kind, timestamp, Bytes(data).first(33));
    }
    data.pop_back();
    data[0] = '{';
    data[1] = '}';
    const auto signature = sign(seed, 3, UINT64_MAX, data);
    assert(verify(trusted, 3, UINT64_MAX, data, signature));
    // Removing insignificant trailing JSON whitespace changes the evidence bytes.
    data.pop_back();
    assert(!verify(trusted, 3, UINT64_MAX, data, signature));
    assert(!verify(trusted, 1, timestamp, digest, Signature{}));
    auto noncanonical = sign(seed, 1, timestamp, digest);
    noncanonical.back() |= 0x80;
    assert(!verify(trusted, 1, timestamp, digest, noncanonical));
    const Signature identity{1};
    assert(!verify(Key{1}, 1, timestamp, digest, identity));
    assert(!verify(Key{}, 1, timestamp, digest, identity));
    // The base point with S=1 still cannot authorize an identity trust anchor.
    Signature base{};
    base[0] = 0x58;
    for (unsigned i = 1; i < 32; ++i) base[i] = 0x66;
    base[32] = 1;
    assert(!verify(Key{1}, 1, timestamp, digest, base));
}

void parallel_signers() {
    std::vector<std::jthread> workers;
    for (unsigned lane = 0; lane < 8; ++lane) {
        workers.emplace_back([lane] {
            auto local_seed = seed;
            local_seed.front() ^= static_cast<std::uint8_t>(lane);
            const auto local_key = public_key(local_seed);
            for (unsigned i = 1; i <= 32; ++i) {
                const auto signature = sign(local_seed, 4, i, digest);
                assert(verify(local_key, 4, i, digest, signature));
                assert(verify(trusted, 4, i, digest, signature) == (lane == 0));
            }
        });
    }
}
} // namespace

int main() {
    standard_vector();
    interoperable_receipts();
    boundaries();
    parallel_signers();
}
