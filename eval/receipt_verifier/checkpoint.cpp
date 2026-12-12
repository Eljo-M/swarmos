// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "storage/cow_fs.hpp"

#include <filesystem>
#include <fstream>
#include <iostream>
#include <stdexcept>
#include <string>

namespace fs = std::filesystem;

static void write_note(const fs::path& path, const char* contents) {
    std::ofstream out;
    out.exceptions(std::ios::badbit | std::ios::failbit);
    out.open(path, std::ios::binary | std::ios::trunc);
    out << contents;
    out.close();
}

// The caller owns the empty temporary directory and removes it after the run.
int main(int argc, char** argv) try {
    if (argc != 2) throw std::invalid_argument("expected a new temporary directory");
    const auto base = fs::canonical(argv[1]);
    const auto workspace = base / "workspace";
    if (!fs::is_empty(base) || !fs::create_directory(workspace))
        throw std::invalid_argument("nonempty directory");
    const auto note = workspace / "review.txt";
    write_note(note, "Awaiting review\n");
    swarmos::CowFs fsys(workspace, base / "store");
    const auto initial = fsys.snapshot();
    fsys.verify(initial);
    write_note(note, "Revision under review\n");
    const auto changed = fsys.snapshot();
    fsys.verify(changed);
    const auto delta = fsys.diff(initial, changed);
    if (delta.size() != 1 || delta[0].path != "review.txt" || initial == changed)
        throw std::runtime_error("unexpected workspace delta");
    fsys.restore(initial);
    const auto restored = fsys.snapshot();
    fsys.verify(restored);
    if (restored != initial || !fsys.diff(initial, restored).empty())
        throw std::runtime_error("restore did not recover the original snapshot");
    std::cout << initial << '\n' << changed << '\n' << restored << '\n';
} catch (const std::exception& error) {
    std::cerr << error.what() << '\n';
    return 1;
}
