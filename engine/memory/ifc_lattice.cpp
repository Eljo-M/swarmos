// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "memory/ifc_lattice.hpp"

#include <algorithm>
#include <iterator>
#include <set>

namespace swarmos {
namespace {
constexpr bool digit(char c) noexcept { return c >= '0' && c <= '9'; }
constexpr bool lower(char c) noexcept { return c >= 'a' && c <= 'z'; }
constexpr bool alnum(char c) noexcept {
    return lower(c) || digit(c) || (c >= 'A' && c <= 'Z');
}

void require_label(const Label& label) {
    if (!label.valid()) throw std::invalid_argument("Invalid IFC label");
}

void normalize(std::vector<std::string>& domains) {
    if (domains.size() > 256 || !std::all_of(domains.begin(), domains.end(), valid_domain)) {
        throw std::invalid_argument("Invalid capability domains");
    }
    std::sort(domains.begin(), domains.end());
    if (std::adjacent_find(domains.begin(), domains.end()) != domains.end()) {
        throw std::invalid_argument("Duplicate capability domain");
    }
}
} // namespace

bool valid_principal(std::string_view principal) noexcept {
    if (principal.empty() || principal.size() > 128 || !alnum(principal.front())) return false;
    for (char c : principal) {
        if (!alnum(c) && c != '_' && c != '.' && c != '-' && c != ':') return false;
    }
    return true;
}

bool valid_domain(std::string_view domain) noexcept {
    if (domain.empty() || domain.size() > 253) return false;
    unsigned length = 0;
    bool hyphen = false;
    for (char c : domain) {
        if (c == '.') {
            if (!length || hyphen) return false;
            length = 0;
            continue;
        }
        hyphen = c == '-';
        if (hyphen ? !length : (!lower(c) && !digit(c))) return false;
        if (++length > 63) return false;
    }
    return length != 0 && !hyphen;
}

Label::Label(std::string principal, Integrity integrity, Confidentiality confidentiality)
    : integrity_(integrity), confidentiality_(confidentiality) {
    if (!valid_principal(principal)) throw std::invalid_argument("Invalid IFC principal");
    principals_.push_back(std::move(principal));
    require_label(*this);
}

Label::Label(std::vector<std::string> sorted, Integrity integrity, Confidentiality confidentiality)
    : principals_(std::move(sorted)), integrity_(integrity), confidentiality_(confidentiality) {
    require_label(*this);
}

bool Label::valid() const noexcept {
    // Construction admits only sorted unique valid principal names. A move
    // can leave the source without provenance. Such a value grants nothing.
    return !principals_.empty() && !principals_.front().empty() &&
           integrity_ <= Integrity::untrusted && confidentiality_ <= Confidentiality::secret;
}

bool Label::owned_by(std::string_view principal) const noexcept {
    return valid() && principals_.size() == 1 && principals_.front() == principal;
}

bool Label::flows_to(const Label& other) const noexcept {
    return valid() && other.valid() && integrity_ <= other.integrity_ &&
           confidentiality_ <= other.confidentiality_ &&
           std::includes(other.principals_.begin(), other.principals_.end(),
                         principals_.begin(), principals_.end());
}

Label Label::join(const Label& other) const {
    require_label(*this);
    require_label(other);
    if (flows_to(other)) return other;
    if (other.flows_to(*this)) return *this;
    std::vector<std::string> owners;
    std::set_union(principals_.begin(), principals_.end(),
                   other.principals_.begin(), other.principals_.end(),
                   std::back_inserter(owners));
    return Label(std::move(owners), std::max(integrity_, other.integrity_),
                 std::max(confidentiality_, other.confidentiality_));
}

Label join_labels(std::span<const Label> inputs) {
    if (inputs.empty()) throw std::invalid_argument("Cannot infer absent labels");
    if (inputs.size() == 1) {
        require_label(inputs.front());
        return inputs.front();
    }
    // Avoid copying a growing owner list once per input. Keep one copy per
    // distinct owner even when the same data appears in many arguments.
    std::set<std::string> owners;
    auto integrity = Integrity::trusted;
    auto secrecy = Confidentiality::public_;
    for (const auto& input : inputs) {
        require_label(input);
        owners.insert(input.principals_.begin(), input.principals_.end());
        integrity = std::max(integrity, input.integrity_);
        secrecy = std::max(secrecy, input.confidentiality_);
    }
    return Label(std::vector<std::string>(owners.begin(), owners.end()), integrity, secrecy);
}

Capability::Capability(std::string holder, std::vector<std::string> allow)
    : holder_(std::move(holder)), domains_(std::move(allow)) {
    if (!valid()) throw std::invalid_argument("Invalid capability holder");
    normalize(domains_);
}

bool Capability::valid() const noexcept { return valid_principal(holder_); }

bool Capability::allows(std::string_view domain) const noexcept {
    return valid() && valid_domain(domain) &&
           std::binary_search(domains_.begin(), domains_.end(), domain);
}

Capability Capability::attenuate(std::string next_holder, std::vector<std::string> requested) const {
    if (!valid()) throw std::invalid_argument("Invalid delegator");
    Capability result(std::move(next_holder), std::move(requested));
    std::vector<std::string> intersection;
    intersection.reserve(std::min(domains_.size(), result.domains_.size()));
    std::set_intersection(domains_.begin(), domains_.end(),
                          result.domains_.begin(), result.domains_.end(),
                          std::back_inserter(intersection));
    result.domains_ = std::move(intersection);
    return result;
}

FlowContext::FlowContext(Label control) : control_(std::move(control)) {
    require_label(control_);
}

FlowContext FlowContext::branch(const Labeled<bool>& predicate) const {
    return FlowContext(control_.join(predicate.label()));
}

FlowContext FlowContext::observe(std::span<const Label> dependencies) const {
    require_label(control_);
    if (dependencies.empty()) return *this;
    return FlowContext(control_.join(join_labels(dependencies)));
}

} // namespace swarmos
