// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "sandbox/policy_vm.hpp"

#include <algorithm>
#include <set>
#include <stdexcept>
#include <string>
#include <utility>

namespace swarmos {
namespace {

using Op = PolicyOp;
using Field = PolicyField;
using Word = std::uint64_t;
using Instruction = PolicyInstruction;
constexpr auto limit = PolicyVm::max_instructions;

bool valid_kind(PolicyKind kind) noexcept {
    return kind == PolicyKind::tool || kind == PolicyKind::syscall;
}

struct Entry {
    std::uint32_t defined{};
    std::uint32_t depth{};
};

// Since every edge goes forward, a single pass sees every predecessor
// before its successor. At joins retain only registers assigned on all
// incoming edges, together with the longest path to the instruction.
std::uint32_t verify(std::span<const Instruction> program) {
    if (program.empty() || program.size() > limit)
        throw std::invalid_argument("Invalid policy length");
    std::vector<Entry> entries(program.size());
    entries[0].depth = 1;
    std::uint32_t longest = 0;
    for (std::size_t pc = 0; pc < program.size(); ++pc) {
        auto [defined, depth] = entries[pc];
        const Instruction& ins = program[pc];
        auto check = [pc](bool ok, const char* message) {
            if (!ok) {
                throw std::invalid_argument("Policy instruction " + std::to_string(pc)
                                            + ": " + message);
            }
        };
        auto successor = [&](std::size_t next) {
            check(next > pc && next < program.size(), "invalid forward edge");
            auto& to = entries[next];
            to.defined = to.depth ? to.defined & defined : defined;
            to.depth = std::max(to.depth, depth + 1);
        };
        check(depth != 0, "unreachable instruction");
        check(ins.dst < PolicyVm::registers && ins.src < PolicyVm::registers,
              "register out of bounds");
        const auto dst = std::uint32_t{1} << ins.dst;
        const auto src = std::uint32_t{1} << ins.src;
        const auto read = [defined, &check](std::uint32_t mask) {
            check((defined & mask) == mask, "read before assignment");
        };
        const auto unused = [&check](bool ok) { check(ok, "nonzero unused operand"); };
        switch (ins.op) {
        case Op::deny:
            unused(!ins.dst && !ins.src && !ins.target && !ins.immediate);
            longest = std::max(longest, depth);
            continue;
        case Op::permit_tool:
        case Op::permit_syscall:
            unused(!ins.dst && !ins.src);
            check(ins.immediate != 0, "permit without rights");
            longest = std::max(longest, depth);
            continue;
        case Op::load:
            check(ins.immediate <= static_cast<Word>(Field::expires_at), "invalid field");
            [[fallthrough]];
        case Op::constant:
            unused(!ins.src && !ins.target);
            defined |= dst;
            break;
        case Op::copy:
            unused(!ins.target && !ins.immediate);
            read(src);
            defined |= dst;
            break;
        case Op::bit_and:
        case Op::bit_or:
        case Op::bit_xor:
            unused(!ins.target && !ins.immediate);
            read(src | dst);
            break;
        case Op::and_mask:
            unused(!ins.src && !ins.target);
            read(dst);
            break;
        case Op::jump:
            unused(!ins.dst && !ins.src && !ins.immediate);
            successor(ins.target);
            continue;
        case Op::branch_register_above:
            unused(!ins.immediate);
            read(src | dst);
            successor(ins.target);
            break;
        case Op::branch_any:
        case Op::branch_all:
            check(ins.immediate != 0, "empty branch mask");
            [[fallthrough]];
        case Op::branch_equal:
        case Op::branch_not_equal:
        case Op::branch_above:
        case Op::branch_below:
            unused(!ins.src);
            read(dst);
            successor(ins.target);
            break;
        default:
            check(false, "invalid opcode");
        }
        successor(pc + 1);
    }
    return longest;
}

Word load_field(Field field, const PolicyRequest& request, const PolicyGrant& grant) noexcept {
    switch (field) {
    case Field::kind: return static_cast<Word>(request.kind);
    case Field::operation: return request.operation;
    case Field::subject: return request.subject;
    case Field::now: return request.now;
    case Field::cost: return request.cost;
    case Field::tool_rights: return grant.tools;
    case Field::syscall_rights: return grant.syscalls;
    case Field::expires_at: return grant.expires_at;
    case Field::arg0:
    case Field::arg1:
    case Field::arg2:
    case Field::arg3:
    case Field::arg4:
    case Field::arg5:
        return request.args[static_cast<unsigned>(field) - static_cast<unsigned>(Field::arg0)];
    }
    return 0;
}

// SPV1 | little-endian u32 count | fixed-width records. Each record is
// op:u8 dst:u8 src:u8 reserved:u8 target:u32 immediate:u64.
constexpr std::array<std::uint8_t, 4> signature{'S', 'P', 'V', '1'};

void append(std::vector<std::uint8_t>& out, Word value, unsigned width) {
    for (unsigned i = 0; i < width; ++i) {
        out.push_back(static_cast<std::uint8_t>(value));
        value >>= 8;
    }
}

Word read_word(const std::uint8_t* input, unsigned width) noexcept {
    Word result = 0;
    for (unsigned i = 0; i < width; ++i) result |= Word{input[i]} << (8 * i);
    return result;
}

} // namespace

PolicyGrant PolicyGrant::attenuate(PolicyGrant requested) const noexcept {
    if (!subject || !requested.subject) return {};
    return {requested.subject, tools & requested.tools, syscalls & requested.syscalls,
            std::min(expires_at, requested.expires_at)};
}

PolicyVm::PolicyVm() : PolicyVm(std::vector<Instruction>{{Op::deny}}) {}

PolicyVm::PolicyVm(std::vector<Instruction> code)
    : code_(std::move(code)), maximum_steps_(verify(code_)) {}

PolicyVm PolicyVm::compile(std::span<const PolicyRule> rules) {
    if (rules.size() > max_rules) throw std::invalid_argument("Too many policy rules");
    if (rules.empty()) return {};
    std::set<std::pair<PolicyKind, std::uint32_t>> keys;
    std::vector<Instruction> program;
    const auto deny = static_cast<std::uint32_t>(3 + rules.size() * 4);
    program.reserve(deny + 1);
    program.push_back({Op::load, 0, 0, 0, static_cast<Word>(Field::kind)});
    program.push_back({Op::load, 1, 0, 0, static_cast<Word>(Field::operation)});
    program.push_back({Op::load, 2, 0, 0, static_cast<Word>(Field::cost)});
    for (const auto& rule : rules) {
        if (!valid_kind(rule.kind) || !rule.rights)
            throw std::invalid_argument("Invalid policy rule");
        if (!keys.emplace(rule.kind, rule.operation).second)
            throw std::invalid_argument("Ambiguous operation policy");
        const auto next = static_cast<std::uint32_t>(program.size() + 4);
        const auto permit = rule.kind == PolicyKind::tool ? Op::permit_tool : Op::permit_syscall;
        program.push_back({Op::branch_not_equal, 0, 0, next, static_cast<Word>(rule.kind)});
        program.push_back({Op::branch_not_equal, 1, 0, next, rule.operation});
        program.push_back({Op::branch_above, 2, 0, deny, rule.maximum_cost});
        program.push_back({permit, 0, 0, rule.operation, rule.rights});
    }
    program.push_back({Op::deny});
    return PolicyVm(std::move(program));
}

PolicyVm PolicyVm::decode(std::span<const std::uint8_t> bytes) {
    if (bytes.size() < wire_header_size ||
        !std::equal(signature.begin(), signature.end(), bytes.begin()))
        throw std::invalid_argument("Invalid policy bytecode header");
    const auto count = read_word(bytes.data() + 4, 4);
    if (!count || count > max_instructions ||
        bytes.size() != wire_header_size + wire_instruction_size * count)
        throw std::invalid_argument("Invalid policy bytecode size");
    std::vector<Instruction> code;
    code.reserve(count);
    const auto* field = bytes.data() + wire_header_size;
    for (std::size_t i = 0; i < count; ++i, field += wire_instruction_size) {
        if (field[3]) throw std::invalid_argument("Reserved policy byte is nonzero");
        code.push_back({static_cast<Op>(field[0]), field[1], field[2],
                        static_cast<std::uint32_t>(read_word(field + 4, 4)),
                        read_word(field + 8, 8)});
    }
    return PolicyVm(std::move(code));
}

std::vector<std::uint8_t> PolicyVm::encode() const {
    if (code_.empty()) throw std::logic_error("Empty policy");
    std::vector<std::uint8_t> bytes;
    bytes.reserve(wire_header_size + wire_instruction_size * code_.size());
    for (auto c : signature) bytes.push_back(c);
    append(bytes, code_.size(), 4);
    for (const auto& ins : code_) {
        bytes.push_back(static_cast<std::uint8_t>(ins.op));
        bytes.push_back(ins.dst);
        bytes.push_back(ins.src);
        bytes.push_back(0);
        append(bytes, ins.target, 4);
        append(bytes, ins.immediate, 8);
    }
    return bytes;
}

PolicyDecision PolicyVm::evaluate(const PolicyRequest& request, const PolicyGrant& grant,
                                  std::uint32_t budget) const noexcept {
    using Reason = PolicyReason;
    if (!valid_kind(request.kind) || !request.subject) return {false, Reason::invalid_request};
    if (request.subject != grant.subject) return {false, Reason::subject_mismatch};
    if (request.now >= grant.expires_at) return {false, Reason::expired};
    const auto cap = std::min(budget, maximum_steps_);
    std::array<Word, registers> reg{};
    std::uint32_t pc = 0;
    std::uint32_t steps = 0;
    while (pc < code_.size() && steps < cap) {
        const auto& ins = code_[pc++];
        ++steps;
        auto& dst = reg[ins.dst];
        const auto imm = ins.immediate;
        switch (ins.op) {
        case Op::deny: return {false, Reason::denied, steps};
        case Op::permit_tool:
        case Op::permit_syscall: {
            // The final authority check never uses a writable register.
            const auto kind = ins.op == Op::permit_tool ? PolicyKind::tool : PolicyKind::syscall;
            if (request.kind != kind || request.operation != ins.target)
                return {false, Reason::operation_mismatch, steps};
            const auto rights = kind == PolicyKind::tool ? grant.tools : grant.syscalls;
            if ((rights & imm) != imm) return {false, Reason::missing_rights, steps};
            return {true, Reason::granted, steps};
        }
        case Op::load: dst = load_field(static_cast<Field>(imm), request, grant); break;
        case Op::constant: dst = imm; break;
        case Op::copy: dst = reg[ins.src]; break;
        case Op::bit_and: dst &= reg[ins.src]; break;
        case Op::bit_or: dst |= reg[ins.src]; break;
        case Op::bit_xor: dst ^= reg[ins.src]; break;
        case Op::and_mask: dst &= imm; break;
        case Op::branch_equal: if (dst == imm) pc = ins.target; break;
        case Op::branch_not_equal: if (dst != imm) pc = ins.target; break;
        case Op::branch_above: if (dst > imm) pc = ins.target; break;
        case Op::branch_below: if (dst < imm) pc = ins.target; break;
        case Op::branch_any: if (dst & imm) pc = ins.target; break;
        case Op::branch_all: if ((dst & imm) == imm) pc = ins.target; break;
        case Op::branch_register_above: if (dst > reg[ins.src]) pc = ins.target; break;
        case Op::jump: pc = ins.target; break;
        default: return {false, Reason::denied, steps};
        }
    }
    return {false, Reason::exhausted, steps};
}

} // namespace swarmos
