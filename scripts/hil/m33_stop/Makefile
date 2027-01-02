# Copyright 2026-2027 Ethan Wu
# SPDX-License-Identifier: Apache-2.0

# `firmware` needs arm-none-eabi-gcc, `measure` an AArch64 Linux compiler.
OUT ?= build
CC_M33 ?= arm-none-eabi-gcc
CC_LINUX ?= aarch64-linux-gnu-gcc
WARN := -Wall -Wextra -Werror

.PHONY: firmware measure
firmware:
	mkdir -p $(OUT)
	$(CC_M33) -mcpu=cortex-m33 -mthumb -mfloat-abi=soft -Os -std=gnu11 -ffreestanding $(WARN) \
	    -nostdlib -Wl,-z,max-page-size=4096 -T firmware.ld firmware.c -o $(OUT)/m33-stop.elf
measure:
	mkdir -p $(OUT)
	$(CC_LINUX) -O2 -std=gnu11 -static $(WARN) measure.c -o $(OUT)/measure -lpthread
