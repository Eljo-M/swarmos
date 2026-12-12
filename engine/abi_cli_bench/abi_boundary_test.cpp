// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>
#include "swarmos_abi.h"

#include <array>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <limits.h>
#include <nlohmann/json.hpp>
#include <pthread.h>
#include <set>
#include <string>
#include <string_view>
#include <sys/mman.h>
#include <unistd.h>

namespace {
using Json = nlohmann::json;
namespace fs = std::filesystem;

// A borrowed span abuts an inaccessible page. There is no NUL terminator.
// Revoke access to the complete span as soon as the call returns.
class ReadOnlySpan {
    uint8_t* base_;
    uint8_t* data_;
    size_t mapping_size_;
    size_t size_;
public:
    explicit ReadOnlySpan(std::string_view text, bool at_end = true) : size_(text.size()) {
        const auto page = ::sysconf(_SC_PAGESIZE);
        assert(page > 0 && size_);
        const auto capacity = ((size_ + page - 1) / page) * page;
        mapping_size_ = capacity + 2 * page;
        base_ = static_cast<uint8_t*>(::mmap(nullptr, mapping_size_, PROT_NONE,
                                             MAP_PRIVATE | MAP_ANONYMOUS, -1, 0));
        assert(base_ != MAP_FAILED);
        auto* first = base_ + page;
        assert(::mprotect(first, capacity, PROT_READ | PROT_WRITE) == 0);
        data_ = at_end ? first + capacity - size_ : first;
        std::memcpy(data_, text.data(), size_);
        assert(::mprotect(first, capacity, PROT_READ) == 0);
    }
    ~ReadOnlySpan() { assert(::munmap(base_, mapping_size_) == 0); }
    ReadOnlySpan(const ReadOnlySpan&) = delete;
    ReadOnlySpan& operator=(const ReadOnlySpan&) = delete;
    const uint8_t* data() const { return data_; }
    size_t size() const { return size_; }
};

swarmos_kernel* open_path(std::string_view text, swarmos_status expected, bool end = true) {
    ReadOnlySpan input(text, end);
    swarmos_kernel* handle = nullptr;
    assert(swarmos_open(SWARMOS_ABI_VERSION, input.data(), input.size(), &handle) == expected);
    assert((handle != nullptr) == (expected == SWARMOS_OK));
    return handle;
}

void submit(swarmos_kernel* kernel, std::string_view text, swarmos_status expected,
            swarmos_buffer& output, bool end = true) {
    assert(!output.data && !output.size);
    ReadOnlySpan input(text, end);
    assert(swarmos_call(kernel, SWARMOS_CONFORMAL, input.data(), input.size(), &output) == expected);
    if (expected == SWARMOS_OK) {
        assert(output.data && output.size);
    } else {
        assert(!output.data && !output.size);
    }
}

void consume(swarmos_buffer& output, double threshold) {
    const Json expected{{"rank", 1}, {"threshold", threshold}, {"accepted", true}};
    assert(Json::parse(output.data, output.data + output.size) == expected);
    swarmos_buffer_free(&output);
    assert(!output.data && !output.size);
}

void size_limits(swarmos_kernel* kernel) {
    constexpr std::string_view valid = R"({"alpha":0.5,"calibration":[0.25],"score":1})";
    std::string text(SWARMOS_MAX_REQUEST_BYTES - valid.size(), ' ');
    text += valid;
    swarmos_buffer slot{};
    submit(kernel, text, SWARMOS_OK, slot);
    consume(slot, 0.25);
    text.push_back(' ');
    submit(kernel, text, SWARMOS_LIMIT, slot);
    text.pop_back();
    text.back() = '\0';
    submit(kernel, text, SWARMOS_INVALID, slot);
    // The decoded duplicate key would produce a valid object if silently overwritten.
    submit(kernel, R"({"alpha":0.5,"calibration":[0.25],"score":0,"\u0073core":1})",
           SWARMOS_INVALID, slot);
    for (size_t n = 1; n < valid.size(); ++n) {
        submit(kernel, valid.substr(0, n), SWARMOS_INVALID, slot);
    }
    submit(kernel, valid, SWARMOS_OK, slot, false);
    consume(slot, 0.25);
}

constexpr size_t workers = 8;
constexpr size_t per_worker = 64;
struct Batch {
    swarmos_kernel* handle{};
    size_t index{};
    std::array<swarmos_buffer, per_worker> slots{};

    double threshold(size_t i) const {
        return static_cast<double>(index * per_worker + i) / (workers * per_worker);
    }
};

void* produce(void* opaque) {
    auto& batch = *static_cast<Batch*>(opaque);
    for (size_t i = 0; i < per_worker; ++i) {
        const Json request{{"alpha", 0.5}, {"calibration", Json::array({batch.threshold(i)})},
                           {"score", 1}};
        submit(batch.handle, request.dump(), SWARMOS_OK, batch.slots[i], i % 2 == 0);
    }
    return nullptr;
}

void* release(void* opaque) {
    auto& batch = *static_cast<Batch*>(opaque);
    for (size_t i = per_worker; i > 0; --i) {
        consume(batch.slots[i - 1], batch.threshold(i - 1));
    }
    return nullptr;
}

void run_threads(std::array<Batch, workers>& batches, void* (*entry)(void*)) {
    std::array<pthread_t, workers> threads{};
    for (size_t i = 0; i < workers; ++i) {
        assert(::pthread_create(&threads[i], nullptr, entry, &batches[i]) == 0);
    }
    for (auto thread : threads) assert(::pthread_join(thread, nullptr) == 0);
}

void ownership(const std::string& path) {
    auto* kernel = open_path(path, SWARMOS_OK);
    size_limits(kernel);
    std::array<Batch, workers> batches{};
    for (size_t i = 0; i < workers; ++i) {
        batches[i].index = i;
        batches[i].handle = kernel;
    }
    run_threads(batches, produce);
    swarmos_close(kernel);
    // Reuse the workspace before touching any of the old responses. Every
    // producer thread has exited. Each slot remains at its original address.
    auto* next = open_path(path, SWARMOS_OK, false);
    std::set<const uint8_t*> addresses;
    for (const auto& batch : batches) {
        for (const auto& slot : batch.slots) assert(addresses.insert(slot.data).second);
    }
    run_threads(batches, release);
    swarmos_close(next);
}
} // namespace

int main() {
    char directory[] = "/tmp/swarmos-boundary-XXXXXX";
    assert(::mkdtemp(directory));
    const auto path = std::string(directory) + "/\xf0\x9f\x8c\x90";
    assert(fs::create_directory(path));
    for (size_t cut = 1; cut <= 3; ++cut) {
        open_path(std::string_view(path).substr(0, path.size() - cut), SWARMOS_INVALID);
    }
    open_path(std::string(PATH_MAX, '/'), SWARMOS_LIMIT);
    ownership(path);
    assert(fs::remove(path));
    assert(fs::remove(directory));
}
