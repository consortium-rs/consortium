#!/bin/bash
# Copyright 2026-2027 Ethan Wu
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.
#
# SPDX-License-Identifier: Apache-2.0

# Quick test suite runner

echo "=========================================="
echo "Testing Parser Output"
echo "=========================================="
echo ""

echo "1. Running custom validation checks..."
python scripts/pac/test_output.py 2>&1 | grep -E "^(Register|Chip|Signal|Total|✓ All)" | tail -5

echo ""
echo "2. Running chiptool validation..."
python scripts/pac/validate_with_chiptool.py 2>&1 | grep -E "^(Passed|Failed):" | head -2

echo ""
echo "3. File statistics..."
echo "   YAML files generated: $(find crates/consortium-data/database/peri -name '*.yaml' | wc -l)"
echo "   Chip JSON files:      $(find crates/consortium-data/database/chip -name '*.json' | wc -l)"
echo "   Signal JSON files:    $(find crates/consortium-data/database/signal -name '*.json' | wc -l)"
echo ""
echo "=========================================="
