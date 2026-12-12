// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once

#include <cstdint>
#include <functional>
#include <span>
#include <stdexcept>
#include <string>
#include <string_view>
#include <type_traits>
#include <utility>
#include <vector>

namespace swarmos {

[[nodiscard]] bool valid_principal(std::string_view principal) noexcept;
[[nodiscard]] bool valid_domain(std::string_view domain) noexcept;

enum class Integrity : std::uint8_t { trusted, untrusted };
enum class Confidentiality : std::uint8_t { public_, internal, secret };

// Higher labels are more restrictive. Provenance forms a set ordered by
// inclusion. Joining different owners never selects an arbitrary winner.
// A wire label always has exactly one principal. A mixed label is internal
// to the kernel and must retain every principal across subsequent operations.
class Label final {
public:
    Label(std::string principal, Integrity integrity, Confidentiality confidentiality);
    [[nodiscard]] bool owned_by(std::string_view principal) const noexcept;
    [[nodiscard]] const std::vector<std::string>& principals() const noexcept { return principals_; }
    [[nodiscard]] Integrity integrity() const noexcept { return integrity_; }
    [[nodiscard]] Confidentiality confidentiality() const noexcept { return confidentiality_; }
    [[nodiscard]] Label join(const Label& other) const;
    [[nodiscard]] bool flows_to(const Label& other) const noexcept;
    [[nodiscard]] bool valid() const noexcept;
    bool operator==(const Label&) const = default;

private:
    std::vector<std::string> principals_;
    Integrity integrity_;
    Confidentiality confidentiality_;
    Label(std::vector<std::string> sorted, Integrity integrity, Confidentiality confidentiality);
    friend Label join_labels(std::span<const Label> inputs);
};

// A missing label is an input error. Do not infer a public label for it.
[[nodiscard]] Label join_labels(std::span<const Label> inputs);

// Only the host policy boundary may create root grants. A tool request
// supplies the requested subset, never the root. Copy grants by value when
// dispatching jobs. No call modifies the sender's existing authority.
class Capability final {
public:
    Capability(std::string holder, std::vector<std::string> allow);
    [[nodiscard]] Capability attenuate(std::string next_holder,
                                       std::vector<std::string> requested) const;
    [[nodiscard]] const std::string& holder() const noexcept { return holder_; }
    [[nodiscard]] const std::vector<std::string>& domains() const noexcept { return domains_; }
    [[nodiscard]] bool allows(std::string_view domain) const noexcept;
    [[nodiscard]] bool valid() const noexcept;
    bool operator==(const Capability&) const = default;

private:
    std::string holder_;
    std::vector<std::string> domains_;
};

// The host labels newly observed data at ingress. Every transformation
// keeps the existing label or raises it. Host callbacks supply owning
// values and declare every dependency, including branch conditions.
template<class T>
class Labeled final {
    static_assert(std::is_object_v<T> && !std::is_pointer_v<T>);
public:
    Labeled(T data, Label label) : data_(std::move(data)), label_(std::move(label)) {
        if (!label_.valid()) throw std::invalid_argument("Missing provenance");
    }

    [[nodiscard]] const T& value() const & noexcept { return data_; }
    [[nodiscard]] const Label& label() const & noexcept { return label_; }

    template<class Function>
    [[nodiscard]] auto map(Function&& transform) const {
        using Output = std::remove_cvref_t<std::invoke_result_t<Function, const T&>>;
        return Labeled<Output>(std::invoke(std::forward<Function>(transform), data_), label_);
    }

    template<class U, class Function>
    [[nodiscard]] auto combine(const Labeled<U>& other, Function&& transform) const {
        using Output = std::remove_cvref_t<std::invoke_result_t<Function, const T&, const U&>>;
        auto both = label_.join(other.label());
        return Labeled<Output>(std::invoke(std::forward<Function>(transform), data_, other.value()),
                               std::move(both));
    }

    [[nodiscard]] Labeled influenced_by(const Label& extra) const & {
        return Labeled(data_, label_.join(extra));
    }
    [[nodiscard]] Labeled influenced_by(const Label& extra) && {
        auto joined = label_.join(extra);
        return Labeled(std::move(data_), std::move(joined));
    }
    bool operator==(const Labeled&) const = default;

private:
    T data_;
    Label label_;
};

// Propagate implicit control dependencies through branches. Reuse an
// immutable outer scope for siblings so one branch cannot untaint another.
class FlowContext final {
public:
    explicit FlowContext(Label control);
    [[nodiscard]] const Label& control() const noexcept { return control_; }
    [[nodiscard]] FlowContext branch(const Labeled<bool>& predicate) const;
    [[nodiscard]] FlowContext observe(std::span<const Label> dependencies) const;

    template<class T>
    [[nodiscard]] auto emit(Labeled<T> value) const {
        return std::move(value).influenced_by(control_);
    }

    template<class T>
    [[nodiscard]] auto select(const Labeled<bool>& predicate,
                              const Labeled<T>& yes, const Labeled<T>& no) const {
        return branch(predicate).emit(predicate.value() ? yes : no);
    }

    // Result, error and metadata from a tool inherit the invocation context
    // and all argument labels. The caller sets the tool's minimum secrecy.
    // Tool text is untrusted even if every input was trusted.
    template<class T>
    [[nodiscard]] auto tool_output(T output, std::string principal,
                                   Confidentiality minimum, std::span<const Label> arguments) const {
        auto origin = Label(std::move(principal), Integrity::untrusted, minimum);
        return Labeled<T>(std::move(output), observe(arguments).control_.join(origin));
    }

private:
    Label control_;
};

// Publish a single owning record through SpscRing or MpscRing. Neither a
// change of recipient nor an empty requested grant changes data ownership.
template<class T>
class Transfer final {
public:
    Transfer(const Capability& sender, std::string recipient,
             std::vector<std::string> requested, Labeled<T> payload)
        : source_(sender.holder()), grant_(sender.attenuate(std::move(recipient),
                                                          std::move(requested))),
          payload_(std::move(payload)) {
        if (!payload_.label().valid()) throw std::invalid_argument("Missing transfer provenance");
    }
    [[nodiscard]] const std::string& source() const noexcept { return source_; }
    [[nodiscard]] const Capability& grant() const noexcept { return grant_; }
    [[nodiscard]] const Labeled<T>& payload() const noexcept { return payload_; }
    [[nodiscard]] Transfer forward(std::string recipient, std::vector<std::string> requested) const {
        return Transfer(grant_, std::move(recipient), std::move(requested), payload_);
    }
    bool operator==(const Transfer&) const = default;

private:
    std::string source_;
    Capability grant_;
    Labeled<T> payload_;
};

} // namespace swarmos
