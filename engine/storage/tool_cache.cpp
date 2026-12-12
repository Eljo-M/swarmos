// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "storage/tool_cache.hpp"

#include "core/wire_json.hpp"

#include <openssl/evp.h>

#include <algorithm>
#include <array>
#include <exception>
#include <future>
#include <list>
#include <map>
#include <mutex>
#include <stdexcept>
#include <string_view>
#include <utility>

namespace swarmos {
namespace {

bool valid_hash(std::string_view value) {
    return value.size() == 64 && std::all_of(value.begin(), value.end(), [](char c) {
        return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f');
    });
}

class Fingerprint {
    std::unique_ptr<EVP_MD_CTX, decltype(&EVP_MD_CTX_free)>
        context_{EVP_MD_CTX_new(), EVP_MD_CTX_free};
public:
    Fingerprint() {
        if (!context_ || EVP_DigestInit_ex(context_.get(), EVP_sha256(), nullptr) != 1)
            throw std::runtime_error("Cannot initialize SHA-256");
    }

    // Length prefixes keep boundaries unambiguous, even for embedded NULs.
    void field(std::string_view value) {
        std::array<unsigned char, 8> length{};
        auto n = static_cast<std::uint64_t>(value.size());
        for (auto pos = length.rbegin(); pos != length.rend(); ++pos) {
            *pos = static_cast<unsigned char>(n & 0xffu);
            n >>= 8;
        }
        if (EVP_DigestUpdate(context_.get(), length.data(), length.size()) != 1 ||
            EVP_DigestUpdate(context_.get(), value.data(), value.size()) != 1)
            throw std::runtime_error("Cannot update SHA-256");
    }

    std::string finish() {
        std::array<unsigned char, 32> digest{};
        unsigned size = 0;
        if (EVP_DigestFinal_ex(context_.get(), digest.data(), &size) != 1 || size != digest.size())
            throw std::runtime_error("Cannot finalize SHA-256");
        constexpr std::string_view digits = "0123456789abcdef";
        std::string hex;
        hex.reserve(2 * size);
        for (auto byte : digest) {
            hex.push_back(digits[byte >> 4]);
            hex.push_back(digits[byte & 15]);
        }
        return hex;
    }
};

bool eligible(const ToolCall& call) {
    if (!call.label.valid()) throw std::invalid_argument("Missing tool input provenance");
    return call.pure && call.label.principals().size() == 1;
}

std::string scoped_key(const ToolCall& call) {
    auto key = ToolCache::digest(call);
    key.push_back(static_cast<char>(call.label.integrity()));
    key.push_back(static_cast<char>(call.label.confidentiality()));
    key.append(call.label.principals().front());
    return key;
}

thread_local bool executing_tool = false;

class DispatchScope {
    bool previous_ = std::exchange(executing_tool, true);
public:
    ~DispatchScope() { executing_tool = previous_; }
};

ToolOutput evaluate(const Label& input, const ToolCache::Compute& compute) {
    // Preserve an invocation label even when an application callback mutates
    // its captured state. Tool data never becomes trusted on a cache hit.
    auto dependency = input.join(Label(input.principals().front(),
                                       Integrity::untrusted, Confidentiality::public_));
    DispatchScope scope;
    auto result = compute();
    return {result.exit_code, std::move(result.payload).influenced_by(dependency)};
}

using Result = std::shared_ptr<const ToolOutput>;

struct Flight {
    std::promise<Result> promise;
    std::shared_future<Result> outcome = promise.get_future().share();
};

struct Entry {
    Result result;
    std::size_t weight;
    std::list<std::string>::iterator position;
};

} // namespace

class ToolCache::Impl {
    const std::size_t max_entries_;
    const std::size_t max_bytes_;
    const std::size_t max_flights_;
    mutable std::mutex mutex_;
    std::map<std::string, Entry> entries_;
    std::list<std::string> recent_;
    std::map<std::string, std::shared_ptr<Flight>> pending_;
    Stats counters_;

    Result find(const std::string& key) {
        const auto it = entries_.find(key);
        if (it == entries_.end()) return {};
        recent_.splice(recent_.begin(), recent_, it->second.position);
        return it->second.result;
    }

    void retain(const std::string& key, const Result& result) {
        const auto& value = result->payload;
        if (result->exit_code != 0 || value.label().principals().size() != 1) {
            ++counters_.rejected;
            return;
        }
        const auto overhead = 2 * key.size() + value.label().principals().front().size();
        if (overhead > max_bytes_ || value.value().size() > max_bytes_ - overhead) {
            ++counters_.rejected;
            return;
        }
        const auto weight = overhead + value.value().size();
        // Complete both allocations before changing any existing entry.
        recent_.push_front(key);
        try {
            const auto inserted = entries_.emplace(key, Entry{result, weight, recent_.begin()}).second;
            if (!inserted) throw std::logic_error("Duplicate tool result admission");
        } catch (...) {
            recent_.pop_front();
            throw;
        }
        while (entries_.size() > max_entries_ || counters_.bytes > max_bytes_ - weight) {
            const auto old = entries_.find(recent_.back());
            counters_.bytes -= old->second.weight;
            ++counters_.evictions;
            entries_.erase(old);
            recent_.pop_back();
        }
        counters_.bytes += weight;
    }

public:
    Impl(std::size_t entries, std::size_t bytes, std::size_t flights)
        : max_entries_(entries), max_bytes_(bytes), max_flights_(flights) {
        if (!entries || !bytes || !flights) throw std::invalid_argument("Zero tool cache limit");
    }

    std::optional<ToolOutput> lookup(const ToolCall& call) {
        if (!eligible(call)) return std::nullopt;
        auto key = scoped_key(call);
        Result result;
        {
            std::lock_guard lock(mutex_);
            result = find(key);
        }
        if (!result) return std::nullopt;
        return *result;
    }

    CacheReply execute(const ToolCall& call, const Compute& compute) {
        if (!compute) throw std::invalid_argument("Missing tool operation");
        if (!eligible(call)) {
            {
                std::lock_guard lock(mutex_);
                ++counters_.bypasses;
            }
            return {evaluate(call.label, compute), CacheSource::bypass};
        }
        const auto key = scoped_key(call);
        std::shared_ptr<Flight> flight;
        {
            std::unique_lock lock(mutex_);
            if (const auto hit = find(key)) {
                ++counters_.hits;
                lock.unlock();
                return {*hit, CacheSource::hit};
            }
            if (const auto it = pending_.find(key); it != pending_.end()) {
                if (executing_tool) throw std::logic_error("Nested tool flight dependency");
                flight = it->second;
                ++counters_.joins;
                lock.unlock();
                return {*flight->outcome.get(), CacheSource::joined};
            }
            if (counters_.flights == max_flights_)
                throw std::length_error("Tool flight capacity exhausted");
            flight = std::make_shared<Flight>();
            pending_.emplace(key, flight);
            ++counters_.flights;
            ++counters_.misses;
        }

        Result result;
        try {
            const auto evaluated = evaluate(call.label, compute);
            // Copy the actual bytes to avoid retaining a large, mostly empty
            // caller allocation through a small cached response.
            result = std::make_shared<const ToolOutput>(evaluated);
            std::lock_guard lock(mutex_);
            const auto current = pending_.find(key);
            if (current != pending_.end() && current->second == flight) {
                retain(key, result);
                pending_.erase(current);
            }
            --counters_.flights;
        } catch (...) {
            const auto failure = std::current_exception();
            {
                std::lock_guard lock(mutex_);
                const auto current = pending_.find(key);
                if (current != pending_.end() && current->second == flight) pending_.erase(current);
                --counters_.flights;
                ++counters_.errors;
            }
            flight->promise.set_exception(failure);
            std::rethrow_exception(failure);
        }
        flight->promise.set_value(result);
        return {*result, CacheSource::computed};
    }

    Stats stats() const {
        std::lock_guard lock(mutex_);
        auto snapshot = counters_;
        snapshot.entries = entries_.size();
        return snapshot;
    }

    void clear() {
        std::lock_guard lock(mutex_);
        entries_.clear();
        recent_.clear();
        pending_.clear();
        counters_.bytes = 0;
    }
};

ToolCache::ToolCache(std::size_t entries, std::size_t bytes, std::size_t flights)
    : impl_(std::make_unique<Impl>(entries, bytes, flights)) {}

ToolCache::~ToolCache() = default;

std::string ToolCache::digest(const ToolCall& call) {
    if (call.tool_id.empty() || call.tool_id.size() > 1024 ||
        call.tool_id.find('\0') != std::string::npos ||
        !valid_hash(call.workspace_merkle_root) || !valid_hash(call.env_hash))
        throw std::invalid_argument("Invalid tool identity or dependency digest");
    const auto args = canonical_arguments(call.args_json);
    Fingerprint hash;
    hash.field("swarmos/tool-cache/v1");
    hash.field(call.tool_id);
    hash.field(args);
    hash.field(call.workspace_merkle_root);
    hash.field(call.env_hash);
    return hash.finish();
}

std::optional<ToolOutput> ToolCache::lookup(const ToolCall& call) { return impl_->lookup(call); }
CacheReply ToolCache::execute(const ToolCall& call, const Compute& compute) {
    return impl_->execute(call, compute);
}
ToolCache::Stats ToolCache::stats() const { return impl_->stats(); }
void ToolCache::clear() { impl_->clear(); }
} // namespace swarmos
