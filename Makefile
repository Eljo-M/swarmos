GO ?= go
CMAKE ?= cmake
CTEST ?= ctest
ENGINE_BUILD ?= engine/build

.PHONY: test test-mirror test-portable vet kernel test-kernel test-native verify

test: test-mirror

# The race detector needs a host C compiler even when the bridge is pure Go.
test-mirror test-native: export CGO_ENABLED = 1
test-mirror:
	$(GO) -C controlplane test -tags=nocgo -race ./...

test-portable: export CGO_ENABLED = 0
test-portable:
	$(GO) -C controlplane test -tags=nocgo ./...

vet:
	$(GO) -C controlplane vet -tags=nocgo ./...

kernel:
	$(CMAKE) -S engine -B "$(ENGINE_BUILD)" -DCMAKE_BUILD_TYPE=Release
	$(CMAKE) --build "$(ENGINE_BUILD)" --config Release --parallel

test-kernel: kernel
	$(CTEST) --test-dir "$(ENGINE_BUILD)" -C Release --output-on-failure --no-tests=error

test-native: kernel
	$(GO) -C controlplane test -race ./...

verify: vet test-mirror test-kernel test-native
