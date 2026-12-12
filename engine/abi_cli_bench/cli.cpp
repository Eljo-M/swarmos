// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "merge_claim_dst/claim_dag.hpp"
#include "merge_claim_dst/mus_solver.hpp"
#include "storage/cow_fs.hpp"
#include "storage/wal.hpp"

#include <nlohmann/json.hpp>
#include <algorithm>
#include <array>
#include <charconv>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <limits>
#include <set>
#include <sstream>
#include <stdexcept>
#include <string>
#include <string_view>
#include <system_error>
#include <utility>

namespace {
using namespace swarmos;
namespace fs = std::filesystem;
using Json = nlohmann::json;
using View = std::string_view;
using Count = std::uint64_t;

constexpr View usage = R"(swarmos-kernel-cli
  wal FILE [--from N] [--limit N] [--payload]
      Validate the complete journal in read-only mode. Show committed frames
      starting at sequence N (one-based). No payload data is printed unless
      --payload is given. The payload_hex field can contain private data.
      A recoverable short tail is reported and never truncated.
  mus FILE|- [--work N]
      Read DIMACS CNF from FILE or standard input (-). Return a satisfying
      assignment or an inclusion-minimal core with one-based clause IDs.
      --work sets the cumulative solver work limit. Input limit is 32 MiB.
  diff WORKSPACE BEFORE AFTER [--store DIR] [--verify]
      Compare two SHA-256 roots from an existing private snapshot store.
      Use the default sibling store unless --store is provided. --verify
      also checks blob hashes. Paths and link targets include raw hex.
  --help
      Return this guide. Commands write JSON on stdout. Diagnostic JSON
      goes to stderr. Exit codes are 0 success, 2 usage or invalid input,
      3 I/O failure, 4 damaged data and 5 resource limit.
)";

class Arguments {
    int count_;
    char** items_;
    int next_ = 2;
    std::set<View> seen_;
public:
    Arguments(int argc, char** argv) : count_(argc), items_(argv) {}
    bool empty() const { return next_ == count_; }
    View take() {
        if (empty() || !items_[next_][0]) throw std::invalid_argument("Missing command argument");
        return items_[next_++];
    }
    View option() {
        const auto name = take();
        if (!seen_.insert(name).second) throw std::invalid_argument("Repeated command option");
        return name;
    }
};

template<class T>
T integer(View text) {
    T value{};
    const auto end = text.data() + text.size();
    const auto parsed = std::from_chars(text.data(), end, value);
    if (parsed.ec != std::errc{} || parsed.ptr != end) {
        throw std::invalid_argument("Expected an in-range decimal integer");
    }
    return value;
}

std::string hex(View data) {
    constexpr char digits[] = "0123456789abcdef";
    std::string result;
    result.reserve(data.size() * 2);
    for (const unsigned char byte : data) {
        result.push_back(digits[byte >> 4]);
        result.push_back(digits[byte & 15]);
    }
    return result;
}

void require_file(const fs::path& path) {
    if (!fs::is_regular_file(fs::symlink_status(path))) {
        throw std::system_error(std::make_error_code(std::errc::invalid_argument),
                                "Expected an existing regular file");
    }
}

int wal(Arguments& args) {
    const fs::path file(args.take());
    bool payload = false;
    Count first = 1;
    Count limit = std::numeric_limits<Count>::max();
    while (!args.empty()) {
        const auto field = args.option();
        if (field == "--payload") payload = true;
        else if (field == "--from") first = integer<Count>(args.take());
        else if (field == "--limit") limit = integer<Count>(args.take());
        else throw std::invalid_argument("Unknown wal option");
    }
    if (!first) throw std::invalid_argument("Sequence numbers start at one");
    require_file(file);
    Wal journal(file, Wal::Mode::inspect);
    const auto recovery = journal.recovery();
    // Constructor validation precedes output. Stream the second pass so the
    // memory bound is one encoded frame, independent of total journal size.
    Count offset = 0;
    Count emitted = 0;
    std::cout << "{\"frames\":[";
    if (limit && first <= recovery.records) {
        journal.visit([&](const WalRecord& record) {
            if (record.sequence >= first && emitted < limit) {
                Json frame{{"sequence", record.sequence}, {"offset", offset},
                           {"bytes", record.payload.size()}, {"crc32c", crc32c(record.payload)}};
                if (payload) frame["payload_hex"] = hex(record.payload);
                if (emitted++) std::cout << ',';
                std::cout << frame.dump();
            }
            offset += Wal::frame_overhead + record.payload.size();
        });
    }
    const Json summary{{"records", recovery.records}, {"shown", emitted},
                       {"valid_bytes", recovery.valid_bytes}, {"torn_bytes", recovery.torn_bytes},
                       {"state", recovery.torn_bytes ? "torn_tail" : "complete"}};
    std::cout << "],\"summary\":" << summary.dump() << "}\n";
    return 0;
}

struct Formula {
    std::size_t variables{};
    std::vector<MusSolver::Clause> clauses;
};

std::string read_formula(std::istream& stream) {
    constexpr std::size_t max_input = 32 * 1024 * 1024;
    std::array<char, 8192> buffer{};
    std::string data;
    while (stream) {
        stream.read(buffer.data(), buffer.size());
        const auto bytes = static_cast<std::size_t>(stream.gcount());
        if (bytes > max_input - data.size()) throw std::length_error("DIMACS file exceeds 32 MiB");
        data.append(buffer.data(), bytes);
    }
    if (stream.bad() || !stream.eof()) throw std::ios_base::failure("Reading DIMACS failed");
    if (data.find('\0') != data.npos) throw std::invalid_argument("NUL in DIMACS input");
    return data;
}

Formula dimacs(std::istream& stream) {
    std::istringstream lines(read_formula(stream));
    Formula result;
    MusSolver::Clause clause;
    bool header = false;
    std::size_t expected = 0;
    std::size_t literals = 0;
    std::size_t row = 0;
    std::string line;
    while (std::getline(lines, line)) {
        ++row;
        std::istringstream fields(line);
        std::string token;
        if (!(fields >> token) || token == "c") continue;
        try {
            if (!header) {
                std::string type, vars, count;
                if (token != "p" || !(fields >> type >> vars >> count) || type != "cnf" ||
                    (fields >> token)) throw std::invalid_argument("Expected p cnf VARIABLES CLAUSES");
                result.variables = integer<std::size_t>(vars);
                expected = integer<std::size_t>(count);
                if (expected > MusSolver::max_clauses ||
                    result.variables > MusSolver::max_variables) {
                    throw std::length_error("DIMACS dimensions exceed solver limits");
                }
                header = true;
                continue;
            }
            do {
                if (result.clauses.size() == expected) {
                    throw std::invalid_argument("Too many clauses");
                }
                const int literal = integer<int>(token);
                const int bound = static_cast<int>(result.variables);
                if (literal < -bound || literal > bound) {
                    throw std::invalid_argument("Literal exceeds declared dimension");
                }
                if (!literal) {
                    result.clauses.push_back(std::move(clause));
                    clause.clear();
                } else {
                    if (++literals > MusSolver::max_literals) {
                        throw std::length_error("DIMACS literal limit exceeded");
                    }
                    clause.push_back(literal);
                }
            } while (fields >> token);
        } catch (const std::invalid_argument& problem) {
            throw std::invalid_argument("DIMACS line " + std::to_string(row) + ": " + problem.what());
        }
    }
    if (!header || !clause.empty() || result.clauses.size() != expected) {
        throw std::invalid_argument("Missing header, unterminated clause or wrong clause count");
    }
    return result;
}

int mus(Arguments& args) {
    const auto source = args.take();
    MusLimits limits;
    while (!args.empty()) {
        if (args.option() != "--work") throw std::invalid_argument("Unknown mus option");
        limits.work = integer<Count>(args.take());
    }
    Formula formula;
    if (source == "-") {
        formula = dimacs(std::cin);
    } else {
        const fs::path path(source);
        require_file(path);
        std::ifstream stream(path, std::ios::binary);
        if (!stream) throw std::ios_base::failure("Cannot open DIMACS file");
        formula = dimacs(stream);
    }
    MusSolver solver(formula.clauses);
    const auto result = solver.solve(limits);
    const auto& stats = result.stats;
    Json report{
        {"declared_variables", formula.variables}, {"used_variables", solver.variables()},
        {"clauses", solver.clauses()},
        {"stats", {{"work", stats.work}, {"queries", stats.queries}, {"conflicts", stats.conflicts},
                   {"decisions", stats.decisions}, {"implications", stats.implications},
                   {"backtracks", stats.backtracks}}}
    };
    switch (result.status) {
    case MusStatus::satisfiable: {
        // Complete don't-care variables with false so every declared
        // variable appears exactly once in the signed DIMACS model.
        std::vector<int> model(formula.variables);
        for (std::size_t i = 0; i < model.size(); ++i) model[i] = -static_cast<int>(i + 1);
        for (const auto literal : result.model) {
            model.at(static_cast<std::size_t>(std::abs(literal)) - 1) = literal;
        }
        for (const auto& clause : formula.clauses) {
            if (!std::any_of(clause.begin(), clause.end(), [&](int literal) {
                return model.at(static_cast<std::size_t>(std::abs(literal)) - 1) == literal;
            })) throw std::runtime_error("Invalid solver assignment");
        }
        report["status"] = "sat";
        report["model"] = std::move(model);
        break;
    }
    case MusStatus::unsatisfiable:
        report["status"] = "unsat";
        report["core"] = Json::array();
        for (const auto index : result.core) {
            report["core"].push_back({{"clause", index + 1}, {"literals", formula.clauses.at(index)}});
        }
        break;
    case MusStatus::limit:
        report["status"] = "limit";
        std::cerr << report.dump() << '\n';
        return 5;
    }
    std::cout << report.dump() << '\n';
    return 0;
}

View kind(SnapshotKind type) {
    switch (type) {
    case SnapshotKind::directory: return "directory";
    case SnapshotKind::file: return "file";
    case SnapshotKind::symlink: return "symlink";
    case SnapshotKind::hardlink: return "hardlink";
    }
    throw std::runtime_error("Invalid snapshot type");
}

Json metadata(const std::optional<SnapshotEntry>& entry) {
    if (!entry) return nullptr;
    Json value{
        {"kind", kind(entry->kind)}, {"bytes", entry->size}, {"mode", entry->mode},
        {"mtime_sec", entry->mtime_sec}, {"mtime_nsec", entry->mtime_nsec}
    };
    if (!entry->digest.empty()) value["sha256"] = entry->digest;
    if (!entry->link.empty()) {
        value["link"] = entry->link;
        value["link_hex"] = hex(entry->link);
    }
    return value;
}

int diff(Arguments& args) {
    const fs::path work(args.take());
    const auto before = args.take();
    const auto after = args.take();
    fs::path store;
    bool verify = false;
    while (!args.empty()) {
        const auto option = args.option();
        if (option == "--store") store = fs::path(args.take());
        else if (option == "--verify") verify = true;
        else throw std::invalid_argument("Unknown diff option");
    }
    // CowFs also serves writers and can initialize a store. Require an
    // existing directory before opening it for inspection. As with CowFs,
    // both parent directories must remain trusted and stable while in use.
    auto workspace = fs::canonical(work);
    if (fs::is_symlink(fs::symlink_status(work))) {
        throw std::invalid_argument("Workspace cannot be a symbolic link");
    }
    if (store.empty()) {
        store = workspace.parent_path() /
            (".swarmos-" + Evidence::digest(workspace.filename().native()));
    }
    if (!fs::is_directory(fs::symlink_status(store))) {
        throw std::system_error(std::make_error_code(std::errc::not_a_directory),
                                "Expected an existing private snapshot store");
    }
    const CowFs snapshots(workspace, store);
    if (verify) {
        snapshots.verify(before);
        if (after != before) snapshots.verify(after);
    }
    const auto changes = snapshots.diff(before, after);
    std::cout << "{\"changes\":[";
    std::size_t shown = 0;
    for (const auto& change : changes) {
        if (shown++) std::cout << ',';
        const Json row{{"path", change.path}, {"path_hex", hex(change.path)},
                       {"change", !change.before ? "added" : !change.after ? "removed" : "modified"},
                       {"before", metadata(change.before)}, {"after", metadata(change.after)}};
        // Linux paths can include arbitrary non-NUL bytes. The display name
        // may be lossy. The hex representation is always exact.
        std::cout << row.dump(-1, ' ', false, Json::error_handler_t::replace);
    }
    std::cout << "],\"count\":" << shown << ",\"verified\":" << (verify ? "true" : "false") << "}\n";
    return 0;
}

int diagnostic(int status, const char* detail) {
    const Json message{{"error", detail}, {"exit_code", status}};
    std::cerr << message.dump(-1, ' ', false, Json::error_handler_t::replace) << '\n';
    return status;
}
} // namespace

int main(int argc, char** argv) {
    try {
        std::cout.exceptions(std::ios::badbit | std::ios::failbit);
        if (argc < 2) throw std::invalid_argument("Expected a command. See --help");
        const View command(argv[1]);
        if (argc == 2 && (command == "--help" || command == "-h")) {
            std::cout << usage;
            return 0;
        }
        Arguments args(argc, argv);
        if (command == "wal") return wal(args);
        if (command == "mus") return mus(args);
        if (command == "diff") return diff(args);
        throw std::invalid_argument("Unrecognized command. See --help");
    } catch (const std::invalid_argument& error) {
        return diagnostic(2, error.what());
    } catch (const std::length_error& error) {
        return diagnostic(5, error.what());
    } catch (const std::bad_alloc&) {
        return diagnostic(5, "Insufficient memory for inspection");
    } catch (const std::system_error& error) {
        return diagnostic(3, error.what());
    } catch (const std::exception& error) {
        return diagnostic(4, error.what());
    }
}
