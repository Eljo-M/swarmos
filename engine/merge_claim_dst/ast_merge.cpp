// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "merge_claim_dst/ast_merge.hpp"
#include "merge_claim_dst/ast_parser.hpp"

#include <nlohmann/json.hpp>
#include <algorithm>
#include <map>
#include <set>
#include <stdexcept>
#include <utility>

namespace swarmos {
namespace {
using Json = nlohmann::json;
using Text = std::string_view;
using Kind = AstKind;
using Key = std::pair<Kind, Text>;
constexpr std::size_t max_bytes = 16 * 1024 * 1024;
constexpr std::size_t max_tokens = 2 * 1024 * 1024;
constexpr std::size_t max_cells = 4 * 1024 * 1024;
constexpr std::size_t max_conflicts = 4096;

bool valid_id(Text id) {
    auto alnum = [](char c) {
        return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9');
    };
    if (id.empty() || id.size() > 128 || !alnum(id.front())) return false;
    return std::all_of(id.begin(), id.end(), [&](char c) {
        return alnum(c) || c == '_' || c == '.' || c == ':' || c == '-';
    });
}

struct Revision {
    Text id;
    Text bytes;
    AstTree tree;
};

// Views always reference nodes and source bytes of a live revision. No
// source byte is reconstructed from a token, including comments and CRLF.
struct Part {
    const Revision* rev;
    const AstNode* node;

    Text slice(std::size_t begin, std::size_t end) const {
        return rev->bytes.substr(begin, end - begin);
    }
    Text source() const { return slice(node->begin, node->end); }
    Text prefix() const { return slice(node->begin, node->body_begin); }
    Text suffix() const { return slice(node->body_end, node->end); }
    Text remainder() const {
        auto begin = node->children.empty() ? node->body_begin : node->children.back().end;
        return slice(begin, node->body_end);
    }
    Part child(std::size_t index) const { return {rev, &node->children.at(index)}; }
    Text id() const { return rev->id; }

    template<class Visitor> void visit_tokens(Visitor visit) const {
        const auto& stream = rev->tree.tokens;
        auto it = std::lower_bound(stream.begin(), stream.end(), node->begin,
                                   [](const AstToken& t, std::size_t pos) { return t.begin < pos; });
        for (; it != stream.end() && it->begin < node->end; ++it) {
            if (!it->trivia()) visit(it->kind, slice(it->begin, it->end));
        }
    }
};

using Parts = std::vector<Part>;
using Ids = std::set<Text>;

Ids authors(const Parts& edits) {
    Ids result;
    for (const auto& e : edits) result.insert(e.id());
    return result;
}
std::string symbol(const std::string& path, const AstNode& node) {
    const auto key = node.symbol.empty() ? "byte-" + std::to_string(node.begin) : node.symbol;
    if (path.empty() || path.size() + key.size() + 2 > 4096) return key;
    return path + "::" + key;
}

struct Alignment {
    // Parallel to the common base, never the preceding branch.
    std::vector<const AstNode*> matched;
    std::map<std::size_t, Parts> inserts;
    Part scope;
};

using Index = std::map<Key, std::vector<std::size_t>>;

Index index(const Part& p) {
    Index result;
    const auto& children = p.node->children;
    for (std::size_t i = 0; i < children.size(); ++i) {
        result[{children[i].kind, children[i].symbol}].push_back(i);
    }
    return result;
}

// Match each declaration by its local identity. Repeated names and
// anonymous statements require equal cardinality or an unambiguous
// subsequence of exact matches. Do not guess which occurrence was removed.
bool align(Part base, const Index& original, Alignment& plan) {
    auto& scope = plan.scope;
    const auto absent = base.node->children.size();
    std::vector<std::size_t> mapped(scope.node->children.size(), absent);
    for (const auto& [key, positions] : index(scope)) {
        const auto found = original.find(key);
        if (found == original.end()) continue;
        const auto& slots = found->second;
        if (slots.size() == positions.size()) {
            if (slots.size() > 1) {
                std::map<Text, std::size_t> known;
                for (auto slot : slots) known.emplace(base.child(slot).source(), slot);
                for (std::size_t j = 0; j < positions.size(); ++j) {
                    auto next = scope.child(positions[j]).source();
                    if (next != base.child(slots[j]).source() && known.contains(next)) return false;
                }
            }
            for (std::size_t j = 0; j < slots.size(); ++j) mapped[positions[j]] = slots[j];
            continue;
        }
        std::map<Text, std::size_t> by_source;
        for (auto slot : slots) {
            if (!by_source.emplace(base.child(slot).source(), slot).second) return false;
        }
        std::size_t common = 0;
        for (auto pos : positions) {
            auto match = by_source.find(scope.child(pos).source());
            if (match == by_source.end()) continue;
            mapped[pos] = match->second;
            ++common;
        }
        if (common != std::min(positions.size(), slots.size())) return false;
    }
    std::size_t cursor = 0;
    for (std::size_t i = 0; i < mapped.size(); ++i) {
        auto item = scope.child(i);
        if (mapped[i] == absent) {
            plan.inserts[cursor].push_back(item);
        } else {
            if (mapped[i] < cursor) return false;
            plan.matched[mapped[i]] = item.node;
            cursor = mapped[i] + 1;
        }
    }
    return true;
}

bool independent_declaration(Part item) {
    const auto& n = *item.node;
    if (n.symbol.empty()) return false;
    if (n.kind == Kind::function) {
        // Decorators and default argument initializers can execute at load.
        bool plain = true;
        item.visit_tokens([&](TokenKind, Text text) {
            if (text == "@") plain = false;
        });
        return plain && n.has_body() && item.prefix().find('=') == Text::npos;
    }
    if (n.kind != Kind::assignment && n.kind != Kind::declaration) return false;
    bool initializer = false;
    bool safe = true;
    item.visit_tokens([&](TokenKind kind, Text word) {
        if (!initializer) {
            if (word == "=" || word == ":=") initializer = true;
            else if (kind != TokenKind::identifier) safe = false;
        } else if (kind != TokenKind::number && kind != TokenKind::literal &&
                   word != ";" && word != "false" && word != "true" &&
                   word != "False" && word != "True" && word != "None" && word != "null") {
            safe = false;
        }
        if (word.find("${") != Text::npos) safe = false;
    });
    return safe && initializer;
}

class Merger {
    std::string out_;
    std::vector<MergeConflict> conflicts_;
    std::size_t cells_ = 0;
    std::size_t conflict_bytes_ = 0;
    // Preorder signatures let us catch accidental token fusion, changed
    // indentation scopes, or comment capture at a splice boundary.
    std::vector<std::pair<Key, std::size_t>> expected_;

    void conflict(const std::string& path, Text why, const Ids& writers) {
        if (writers.size() < 2) throw std::logic_error("Conflict requires multiple writers");
        MergeConflict c{path.empty() ? "module" : path, std::string(why), {}};
        conflict_bytes_ += c.symbol.size() + c.reason.size();
        for (const auto id : writers) {
            c.variants.emplace_back(id);
            conflict_bytes_ += id.size();
        }
        if (conflicts_.size() == max_conflicts || conflict_bytes_ > max_bytes / 2) {
            throw std::length_error("Conflict report exceeds budget");
        }
        conflicts_.push_back(std::move(c));
    }

    void write(Text part) {
        if (part.size() > max_bytes - out_.size()) throw std::length_error("Merged source too large");
        out_.append(part);
    }

    void record(const AstNode& node, std::size_t depth) {
        if (expected_.size() >= 256 * 1024) throw std::length_error("Merged tree too large");
        expected_.push_back({{node.kind, node.symbol}, depth});
    }
    void record_tree(const AstNode& node, std::size_t depth) {
        record(node, depth);
        for (const auto& child : node.children) record_tree(child, depth + 1);
    }
    void emit(Part part, std::size_t depth) {
        write(part.source());
        record_tree(*part.node, depth);
    }
    bool matches(const AstNode& node, std::size_t depth, std::size_t& position) const {
        if (position >= expected_.size()) return false;
        auto [identity, level] = expected_[position++];
        if (identity != Key{node.kind, node.symbol} || level != depth) return false;
        for (const auto& child : node.children) {
            if (!matches(child, depth + 1, position)) return false;
        }
        return true;
    }

    static bool same(const Parts& left, const Parts& right) {
        return std::equal(left.begin(), left.end(), right.begin(), right.end(),
                          [](Part a, Part b) { return a.source() == b.source(); });
    }

    // One branch may insert an ordered run without restriction. Distinct
    // concurrent runs must be independent. Preserve each writer's ordering
    // and use the branch ID only to break ties between whole runs.
    void insertions(const std::string& path, const std::vector<const Parts*>& groups,
                    std::size_t depth) {
        if (groups.empty()) return;
        std::vector<const Parts*> distinct;
        Ids writers;
        for (const auto items : groups) {
            writers.insert(items->front().id());
            if (std::none_of(distinct.begin(), distinct.end(),
                             [&](const Parts* x) { return same(*x, *items); })) {
                distinct.push_back(items);
            }
        }
        if (distinct.size() > 1) {
            std::set<Text> names;
            for (const auto items : distinct) {
                for (auto part : *items) {
                    if (!independent_declaration(part) || !names.insert(part.node->symbol).second) {
                        conflict(symbol(path, *part.node), "order-sensitive concurrent insertions", writers);
                        return;
                    }
                }
            }
            for (const auto items : distinct) {
                for (auto part : *items) {
                    bool dependency = false;
                    part.visit_tokens([&](TokenKind kind, Text token) {
                        if (kind == TokenKind::identifier && token != part.node->symbol &&
                            names.contains(token)) dependency = true;
                    });
                    if (dependency) {
                        conflict(symbol(path, *part.node), "dependent concurrent insertions", writers);
                        return;
                    }
                }
            }
        }
        for (const auto items : distinct) {
            for (const auto part : *items) emit(part, depth);
        }
    }

    // A replacement is a removal and an insertion in the same base gap.
    // Two different replacements must never degenerate into a pair of
    // apparently independent new declarations.
    bool check_structure(const std::string& path, Part base, const std::vector<Alignment>& plans) {
        std::map<Text, std::pair<std::size_t, Text>> inserted;
        std::map<Text, Ids> removed;
        std::map<Text, Ids> referenced;
        std::map<std::size_t, std::pair<const Parts*, Text>> replacements;
        std::map<const Parts*, std::set<const Parts*>> compared;
        const Parts empty;
        for (const auto& plan : plans) {
            const auto id = plan.scope.id();
            const auto references = [&](Part p) {
                p.visit_tokens([&](TokenKind kind, Text text) {
                    if (kind == TokenKind::identifier) referenced[text].insert(id);
                });
            };
            for (const auto& [gap, run] : plan.inserts) {
                for (auto item : run) {
                    references(item);
                    const Text name = item.node->symbol;
                    if (name.empty() || item.node->kind == Kind::control) continue;
                    auto [it, fresh] = inserted.try_emplace(name, gap, id);
                    if (!fresh && it->second.first != gap && it->second.second != id) {
                        conflict(symbol(path, *item.node), "declaration inserted at different positions",
                                 {it->second.second, id});
                        return false;
                    }
                }
            }
            std::size_t gap = 0;
            for (std::size_t i = 0; i < plan.matched.size(); ++i) {
                const auto original = base.child(i);
                if (plan.matched[i]) {
                    const Part item{plan.scope.rev, plan.matched[i]};
                    if (item.source() != original.source()) references(item);
                    gap = i + 1;
                    continue;
                }
                const auto& name = original.node->symbol;
                if (!name.empty() && original.node->kind != Kind::control) removed[name].insert(id);
                auto run = plan.inserts.find(gap);
                const Parts* edits = run != plan.inserts.end() ? &run->second : &empty;
                auto [it, fresh] = replacements.try_emplace(i, edits, id);
                // A long deletion run can share one replacement. Compare
                // that run once, independent of the number of removed nodes.
                if (!fresh && compared[it->second.first].insert(edits).second &&
                    !same(*it->second.first, *edits)) {
                    conflict(symbol(path, *original.node), "competing replacement or rename",
                             {it->second.second, id});
                    return false;
                }
            }
        }
        for (const auto& [name, ids] : removed) {
            auto other = referenced.find(name);
            if (other == referenced.end()) continue;
            Ids writers = ids;
            writers.insert(other->second.begin(), other->second.end());
            if (writers.size() != ids.size()) {
                conflict(std::string(name), "removed symbol referenced by another edit", writers);
                return false;
            }
        }
        return true;
    }

    void merge(Part base, const Parts& versions, const std::string& path, std::size_t depth) {
        Parts changes;
        for (const auto& version : versions) {
            if (version.source() != base.source()) changes.push_back(version);
        }
        if (changes.empty()) return emit(base, depth);
        const auto first = changes.front();
        if (std::all_of(changes.begin(), changes.end(),
                        [&](Part p) { return p.source() == first.source(); })) {
            return emit(first, depth);
        }
        if (!base.node->has_body() ||
            std::any_of(changes.begin(), changes.end(), [](Part p) { return !p.node->has_body(); })) {
            conflict(path, "overlapping structural edits", authors(changes));
            return;
        }
        Text trailing = base.remainder();
        for (auto branch : changes) {
            if (branch.prefix() != base.prefix() || branch.suffix() != base.suffix()) {
                conflict(path, "scope header or boundary changed with concurrent body edits", authors(changes));
                return;
            }
            if (branch.remainder() != base.remainder()) {
                if (trailing != base.remainder() && trailing != branch.remainder()) {
                    conflict(path, "incompatible trailing trivia", authors(changes));
                    return;
                }
                trailing = branch.remainder();
            }
        }

        const auto count = base.node->children.size();
        if (count > (max_cells - cells_) / changes.size()) {
            throw std::length_error("Merge alignment exceeds budget");
        }
        cells_ += count * changes.size();
        const auto original = index(base);
        std::vector<Alignment> plans;
        for (const auto branch : changes) {
            plans.push_back({std::vector<const AstNode*>(count), {}, branch});
            if (!align(base, original, plans.back())) {
                conflict(path, "ambiguous repeated symbol or reordered statements", authors(changes));
                return;
            }
        }
        if (!check_structure(path, base, plans)) return;
        record(*base.node, depth);
        write(base.prefix());
        for (std::size_t i = 0; i <= count; ++i) {
            std::vector<const Parts*> groups;
            for (const auto& plan : plans) {
                auto it = plan.inserts.find(i);
                if (it != plan.inserts.end()) groups.push_back(&it->second);
            }
            insertions(path, groups, depth + 1);
            if (i == count) break;
            const auto before = base.child(i);
            Parts alternatives;
            Ids deleted;
            for (const auto& plan : plans) {
                if (!plan.matched[i]) {
                    deleted.insert(plan.scope.id());
                } else {
                    auto part = Part{plan.scope.rev, plan.matched[i]};
                    if (part.source() != before.source()) alternatives.push_back(part);
                }
            }
            if (!deleted.empty()) {
                if (!alternatives.empty()) {
                    for (auto edit : alternatives) deleted.insert(edit.id());
                    conflict(symbol(path, *before.node), "deletion overlaps modification", deleted);
                }
            } else if (alternatives.empty()) {
                emit(before, depth + 1);
            } else {
                merge(before, alternatives, symbol(path, *before.node), depth + 1);
            }
        }
        write(trailing);
        write(base.suffix());
    }

public:
    MergeResult run(Text language, const Revision& base, const std::vector<Revision>& revisions) {
        Parts branches;
        for (const auto& v : revisions) {
            if (v.bytes != base.bytes) branches.push_back({&v, &v.tree.root});
        }
        merge({&base, &base.tree.root}, branches, "", 0);
        if (conflicts_.empty() && branches.size() >= 2) {
            bool consistent = false;
            try {
                const auto stitched = parse_ast(language, out_);
                std::size_t position = 0;
                consistent = matches(stitched.root, 0, position) && position == expected_.size();
            } catch (const std::invalid_argument&) {
                // Valid inputs combined to form an invalid scope boundary.
            }
            if (!consistent) conflict("module", "splice changed structural boundaries", authors(branches));
        }
        if (!conflicts_.empty()) return {std::nullopt, std::move(conflicts_)};
        return {std::move(out_), {}};
    }
};

void fields(const Json& item, std::initializer_list<const char*> names) {
    if (!item.is_object() || item.size() != names.size()) throw std::invalid_argument("Invalid merge object");
    for (const auto name : names) {
        if (!item.contains(name)) throw std::invalid_argument("Missing merge field");
    }
}

const std::string& text(const Json& item) {
    if (!item.is_string()) throw std::invalid_argument("Expected merge string");
    return item.get_ref<const std::string&>();
}
} // namespace

MergeResult merge_ast(Text language, Text base, std::span<const MergeVariant> variants) {
    if (variants.size() < 2 || variants.size() > 64) throw std::invalid_argument("Invalid branch count");
    std::map<Text, Text> sorted;
    std::size_t total = base.size();
    if (total > max_bytes) throw std::length_error("Base exceeds byte budget");
    for (const auto& variant : variants) {
        if (!valid_id(variant.id) || !sorted.emplace(variant.id, variant.source).second) {
            throw std::invalid_argument("Invalid or duplicate branch ID");
        }
        if (variant.source.size() > max_bytes - total) throw std::length_error("Merge exceeds byte budget");
        total += variant.source.size();
    }
    const Revision original{"", base, parse_ast(language, base)};
    std::size_t tokens = original.tree.tokens.size();
    std::vector<Revision> revisions;
    revisions.reserve(variants.size());
    for (const auto& [id, source] : sorted) {
        if (source == base) continue;
        auto tree = parse_ast(language, source);
        tokens += tree.tokens.size();
        if (tokens > max_tokens) throw std::length_error("Merge token budget exhausted");
        revisions.push_back({id, source, std::move(tree)});
    }
    return Merger{}.run(language, original, revisions);
}

Json evaluate_merge(const Json& request) {
    fields(request, {"language", "base", "variants"});
    const auto& items = request.at("variants");
    if (!items.is_array() || items.size() < 2 || items.size() > 64) {
        throw std::invalid_argument("Expected 2 to 64 variants");
    }
    std::vector<MergeVariant> variants;
    variants.reserve(items.size());
    for (const auto& item : items) {
        fields(item, {"id", "source"});
        variants.push_back({text(item.at("id")), text(item.at("source"))});
    }
    auto result = merge_ast(text(request.at("language")), text(request.at("base")), variants);
    Json conflicts = Json::array();
    for (auto& c : result.conflicts) {
        conflicts.push_back({{"symbol", c.symbol}, {"reason", c.reason}, {"variants", c.variants}});
    }
    return Json{{"merged", result.merged ? Json(std::move(*result.merged)) : Json(nullptr)},
                {"conflicts", std::move(conflicts)}};
}

} // namespace swarmos
