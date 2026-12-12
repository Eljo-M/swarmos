// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

package kernelbridge

import (
	"math"
	"sync"
	"testing"
)

func TestACIDecimalRankBoundary(t *testing.T) {
	c := make([]float64, 1999)
	for i := range c {
		c[i] = float64(i) / 2000
	}
	for _, start := range []uint64{0, 4} {
		s, err := OpenACI(c, .1, .02, start, start)
		if err != nil {
			t.Fatal(err)
		}
		defer s.Close()
		for i := start; i < 4; i++ {
			if d, err := s.Evaluate(1, true); err != nil || !d.Accepted {
				t.Fatal(d, err)
			}
		}
		d, err := s.Evaluate(c[1944], false)
		if err != nil || d.Rank != 1944 || !d.Accepted || d.Threshold == nil || *d.Threshold != c[1943] {
			t.Fatal(d, err)
		}
	}
}

func TestACIReadObserveAndResume(t *testing.T) {
	calibration := []float64{.75, .25, .5}
	s, err := OpenACI(calibration, .25, .5, 0, 0)
	if err != nil {
		t.Fatal(err)
	}
	defer s.Close()
	calibration[0] = 0
	d, err := s.Evaluate(.75, false)
	if err != nil || d.Accepted || d.Rank != 3 || d.Threshold == nil || *d.Threshold != .75 || d.Observations != 0 {
		t.Fatal(d, err)
	}
	*d.Threshold = 1
	d, err = s.Evaluate(.99, true)
	if err != nil || !d.Accepted || d.LevelBefore != .25 || d.LevelAfter != -.125 || d.Observations != 1 || d.Errors != 1 {
		t.Fatal(d, err)
	}
	resumed, err := OpenACI([]float64{.25, .5, .75}, .25, .5, d.Observations, d.Errors)
	if err != nil {
		t.Fatal(err)
	}
	defer resumed.Close()
	for _, stream := range []*ACI{s, resumed} {
		d, err = stream.Evaluate(1, true)
		if err != nil || d.Accepted || d.Threshold != nil || d.LevelBefore != -.125 || d.LevelAfter != 0 || d.Observations != 2 || d.Errors != 1 {
			t.Fatal(d, err)
		}
	}
	high, err := OpenACI([]float64{1}, .5, 1, 1, 0)
	if err != nil {
		t.Fatal(err)
	}
	defer high.Close()
	d, err = high.Evaluate(0, false)
	if err != nil || !d.Accepted || d.Threshold != nil || d.LevelBefore != 1 {
		t.Fatal(d, err)
	}
}

func TestACIInvalidAndConcurrentUpdates(t *testing.T) {
	for _, c := range [][]float64{nil, {math.NaN()}, {-.5}, {2}} {
		if _, err := OpenACI(c, .5, .25, 0, 0); err != ErrInvalid {
			t.Fatal(c, err)
		}
	}
	if _, err := OpenACI([]float64{0}, .5, .25, 0, 1); err != ErrInvalid {
		t.Fatal(err)
	}
	if _, err := OpenACI([]float64{0}, .5, .25, maxObservations+1, 0); err != ErrInvalid {
		t.Fatal(err)
	}
	s, err := OpenACI([]float64{.1, .2, .3}, .25, .125, 0, 0)
	if err != nil {
		t.Fatal(err)
	}
	defer s.Close()
	if _, err := s.Evaluate(math.NaN(), true); err != ErrInvalid {
		t.Fatal(err)
	}
	var wg sync.WaitGroup
	for range 64 {
		wg.Add(1)
		go func() {
			defer wg.Done()
			if _, err := s.Evaluate(.99, true); err != nil {
				t.Error(err)
			}
		}()
	}
	wg.Wait()
	if d, err := s.Evaluate(.99, false); err != nil || d.Observations != 64 || d.Errors != 16 {
		t.Fatal(d, err)
	}
	for range 16 {
		wg.Add(1)
		go func() {
			defer wg.Done()
			if _, err := s.Evaluate(.99, false); err != nil && err != ErrClosed {
				t.Error(err)
			}
		}()
	}
	s.Close()
	wg.Wait()
	if _, err := s.Evaluate(0, true); err != ErrClosed {
		t.Fatal(err)
	}
}
