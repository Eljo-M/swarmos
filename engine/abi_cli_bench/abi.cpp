// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "swarmos_abi.h"
#include "abi_cli_bench/abi_policy.hpp"
#include "core/wire_json.hpp"
#include "merge_claim_dst/ast_merge.hpp"
#include "merge_claim_dst/claim_dag.hpp"
#include "merge_claim_dst/conformal_gate.hpp"
#include "storage/cow_fs.hpp"

#include <nlohmann/json.hpp>

#include <algorithm>
#include <climits>
#include <cstring>
#include <filesystem>
#include <memory>
#include <mutex>
#include <set>
#include <stdexcept>
#include <string>
#include <string_view>
#include <system_error>
#include <utility>

struct swarmos_kernel final {
    explicit swarmos_kernel(std::filesystem::path path) : workspace(std::move(path)) {}

    const std::filesystem::path workspace;
    std::mutex filesystem;
};

namespace {
using Json = nlohmann::json;
namespace fs = std::filesystem;

// Pin the canonical pathname rather than the directory inode. Atomic restore
// replaces that inode. The registry only serializes opens and closes in this
// process. The store additionally locks each filesystem transaction on disk.
struct ActiveWorkspaces {
    std::mutex mutex;
    std::set<fs::path> paths;
};

ActiveWorkspaces& registry() {
    static ActiveWorkspaces active;
    return active;
}

swarmos_status failure(const std::error_code& code) noexcept {
    using Error = std::errc;
    if (code == Error::permission_denied || code == Error::operation_not_permitted ||
        code == Error::too_many_symbolic_link_levels) return SWARMOS_DENIED;
    if (code == Error::no_such_file_or_directory) return SWARMOS_NOT_FOUND;
    if (code == Error::not_a_directory || code == Error::invalid_argument) return SWARMOS_INVALID;
    if (code == Error::filename_too_long || code == Error::not_enough_memory ||
        code == Error::too_many_files_open || code == Error::file_too_large) return SWARMOS_LIMIT;
    return SWARMOS_IO;
}

template<class Task>
swarmos_status boundary(Task&& task) noexcept {
    try {
        return task();
    } catch (const std::bad_alloc&) {
        return SWARMOS_LIMIT;
    } catch (const std::length_error&) {
        return SWARMOS_LIMIT;
    } catch (const std::overflow_error&) {
        return SWARMOS_LIMIT;
    } catch (const std::invalid_argument&) {
        return SWARMOS_INVALID;
    } catch (const Json::exception&) {
        return SWARMOS_INVALID;
    } catch (const std::system_error& ex) {
        return failure(ex.code());
    } catch (...) {
        return SWARMOS_INTERNAL;
    }
}

fs::path workspace_path(const uint8_t* bytes, size_t size) {
    const std::string text(reinterpret_cast<const char*>(bytes), size);
    if (text.find('\0') != std::string::npos) {
        throw std::invalid_argument("Embedded NUL in workspace");
    }
    // dump uses strict UTF-8 error handling. Path bytes are never interpreted
    // as JSON escape sequences or normalized into another Unicode form.
    (void)Json(text).dump();
    fs::path input(text);
    while (input != input.root_path() && input.filename().empty()) input = input.parent_path();
    if (fs::is_symlink(fs::symlink_status(input))) {
        throw std::invalid_argument("Workspace cannot be a symbolic link");
    }
    const auto resolved = fs::canonical(input);
    if (resolved == resolved.root_path() || !fs::is_directory(resolved)) {
        throw std::invalid_argument("Expected a non-root workspace directory");
    }
    return resolved;
}

swarmos_status storage(swarmos_kernel& kernel, uint32_t operation, const Json& request, Json& out) {
    std::string_view root;
    if (operation == SWARMOS_SNAPSHOT) {
        if (!request.empty()) return SWARMOS_INVALID;
    } else {
        if (request.size() != 1 || !request.contains("root") || !request.at("root").is_string()) {
            return SWARMOS_INVALID;
        }
        root = request.at("root").get_ref<const std::string&>();
        if (root.size() != 64 || root.find_first_not_of("0123456789abcdef") != root.npos) {
            return SWARMOS_INVALID;
        }
    }
    // Lazily open the sibling store. Policy, merge and verification callers
    // do not need permission to create files in the workspace's parent.
    std::lock_guard guard(kernel.filesystem);
    try {
        const swarmos::CowFs snapshots(kernel.workspace);
        if (operation == SWARMOS_SNAPSHOT) {
            out = Json{{"root", snapshots.snapshot()}};
        } else {
            out = Json::object();
            snapshots.restore(root);
        }
    } catch (const std::system_error& ex) {
        return failure(ex.code());
    } catch (const std::runtime_error&) {
        // Damaged manifests and changes during capture are storage failures.
        return SWARMOS_IO;
    }
    return SWARMOS_OK;
}

swarmos_status dispatch(swarmos_kernel& kernel, uint32_t operation, const Json& input, Json& out) {
    switch (operation) {
        case SWARMOS_IFC:
            out = swarmos::evaluate_ifc(input);
            break;
        case SWARMOS_CLAIMS:
            out = swarmos::evaluate_claims(input);
            break;
        case SWARMOS_MERGE:
            out = swarmos::evaluate_merge(input);
            break;
        case SWARMOS_CONFORMAL:
            out = swarmos::evaluate_conformal(input);
            break;
        case SWARMOS_SNAPSHOT:
        case SWARMOS_RESTORE:
            return storage(kernel, operation, input, out);
        case SWARMOS_EXEC:
            return swarmos::evaluate_exec(input, out);
        default:
            return SWARMOS_UNSUPPORTED;
    }
    return SWARMOS_OK;
}
} // namespace

extern "C" uint32_t swarmos_abi_version(void) {
    return SWARMOS_ABI_VERSION;
}

extern "C" swarmos_status swarmos_open(uint32_t abi_version, const uint8_t* workspace,
                                       size_t workspace_size, swarmos_kernel** out) {
    if (!out) return SWARMOS_INVALID;
    *out = nullptr;
    if (abi_version != SWARMOS_ABI_VERSION) return SWARMOS_ABI_MISMATCH;
    if (!workspace || !workspace_size) return SWARMOS_INVALID;
    if (workspace_size >= PATH_MAX) return SWARMOS_LIMIT;
    return boundary([&]() -> swarmos_status {
        auto kernel = std::make_unique<swarmos_kernel>(workspace_path(workspace, workspace_size));
        auto& active = registry();
        std::lock_guard guard(active.mutex);
        if (!active.paths.insert(kernel->workspace).second) return SWARMOS_DENIED;
        *out = kernel.release();
        return SWARMOS_OK;
    });
}

extern "C" swarmos_status swarmos_call(swarmos_kernel* kernel, uint32_t operation,
                                       const uint8_t* request, size_t request_size,
                                       swarmos_buffer* out) {
    if (!out) return SWARMOS_INVALID;
    *out = {};
    if (!kernel || !request || !request_size) return SWARMOS_INVALID;
    if (request_size > SWARMOS_MAX_REQUEST_BYTES) return SWARMOS_LIMIT;
    if (operation < SWARMOS_IFC || operation > SWARMOS_EXEC) return SWARMOS_UNSUPPORTED;
    return boundary([&]() -> swarmos_status {
        const std::string_view bytes(reinterpret_cast<const char*>(request), request_size);
        const auto input = swarmos::parse_wire_object(bytes);
        Json response;
        const auto status = dispatch(*kernel, operation, input, response);
        if (status != SWARMOS_OK) return status;
        const std::string encoded = response.dump();
        auto allocation = std::make_unique_for_overwrite<uint8_t[]>(encoded.size());
        std::memcpy(allocation.get(), encoded.data(), encoded.size());
        // Only this final, nonthrowing assignment publishes the owned result.
        *out = {allocation.release(), encoded.size()};
        return SWARMOS_OK;
    });
}

extern "C" void swarmos_buffer_free(swarmos_buffer* buffer) {
    if (buffer) {
        delete[] buffer->data;
        *buffer = {};
    }
}

extern "C" void swarmos_close(swarmos_kernel* kernel) {
    if (!kernel) return;
    std::unique_ptr<swarmos_kernel> owner(kernel);
    // The caller has joined outstanding calls. No request can reach the
    // workspace after releasing the registry entry.
    (void)boundary([&]() -> swarmos_status {
        auto& active = registry();
        std::lock_guard guard(active.mutex);
        active.paths.erase(owner->workspace);
        return SWARMOS_OK;
    });
}
