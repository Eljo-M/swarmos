// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "storage/cow_fs.hpp"

#include <chrono>
#include <filesystem>
#include <iostream>
#include <stdexcept>
#include <string>

// Only the trusted supervisor invokes this helper, while holding the seat lease.
// The snapshot store is never mounted in a guest.
int main(int argc, char** argv) try {
    namespace fs = std::filesystem;
    if (argc < 3 || argc > 5)
        throw std::invalid_argument("expected seat directory and operation");
    const auto dir = fs::canonical(argv[1]);
    const std::string operation = argv[2];
    if ((operation != "capture" || argc != 3) && (operation != "restore" || argc != 5) &&
        (operation != "verify" || argc != 4))
        throw std::invalid_argument("invalid volume operation");
    const auto start = std::chrono::steady_clock::now();
    swarmos::CowFs store(dir / "workspace", dir / "snapshots");
    auto current = store.snapshot();
    store.verify(current);
    if (operation == "verify") store.verify(argv[3]);
    if (operation == "restore") {
        if (current != argv[3]) throw std::runtime_error("workspace changed since review");
        store.verify(argv[4]);
        store.restore(argv[4]);
        current = store.snapshot();
        if (current != argv[4]) throw std::runtime_error("restored state differs from requested root");
        store.verify(current);
    }
    const auto duration = std::chrono::steady_clock::now() - start;
    std::cout << current << ' '
              << std::chrono::duration_cast<std::chrono::nanoseconds>(duration).count() << '\n';
} catch (const std::exception& error) {
    std::cerr << error.what() << '\n';
    return 1;
}
