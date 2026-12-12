GO ?= go
CMAKE ?= cmake
CTEST ?= ctest
PYTHON ?= python3
NODE ?= node
JOBS ?= 4
override ENGINE_BUILD := engine/build

.PHONY: test test-mirror test-portable vet kernel test-kernel test-native verify test-sanitize test-python test-web check-native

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

check-native:
	@test "$$($(GO) env GOOS)" = linux || { echo "Native verification requires Linux" >&2; exit 1; }

kernel: check-native
	$(CMAKE) -S engine -B "$(ENGINE_BUILD)" -DCMAKE_BUILD_TYPE=Release -DSWARMOS_SANITIZE=OFF -DBUILD_TESTING=ON
	$(CMAKE) --build "$(ENGINE_BUILD)" --config Release --parallel $(JOBS)

test-kernel: kernel
	$(CTEST) --test-dir "$(ENGINE_BUILD)" -C Release --output-on-failure --no-tests=error

test-native: kernel
	$(GO) -C controlplane vet ./...
	$(GO) -C controlplane test -a -race -count=1 ./...

test-sanitize: check-native
	$(CMAKE) -S engine -B engine/build-sanitize -DCMAKE_BUILD_TYPE=Debug -DSWARMOS_SANITIZE=ON -DBUILD_TESTING=ON
	$(CMAKE) --build engine/build-sanitize --parallel $(JOBS)
	ASAN_OPTIONS=detect_leaks=1:halt_on_error=1 UBSAN_OPTIONS=halt_on_error=1:print_stacktrace=1 $(CTEST) --test-dir engine/build-sanitize --output-on-failure --no-tests=error

test-python:
	$(PYTHON) contracts/verify.py
	$(PYTHON) -m pytest -q eval/research_ablation eval/kernel_formal

test-web:
	$(NODE) -e "const scripts = [...require('fs').readFileSync('web/index.html','utf8').matchAll(/<script>([\s\S]*?)<\/script>/g)]; if(!scripts.length)process.exit(1); for(const [,s] of scripts)require('child_process').execFileSync(process.execPath,['--check'],{input:s})"

verify: vet test-mirror test-kernel test-sanitize test-native test-python test-web
