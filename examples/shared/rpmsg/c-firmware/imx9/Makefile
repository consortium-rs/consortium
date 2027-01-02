# Copyright 2026-2027 Ethan Wu
# SPDX-License-Identifier: Apache-2.0

.DEFAULT_GOAL := all
CUBE ?= ../../../../../submodules/STM32CubeMP2
MCUX ?= ../../../../../submodules/mcux-devices-imx
ifeq ($(BOARD),imx93)
CORE := cm33
CPU := -mcpu=cortex-m33
DEVICE := $(MCUX)/i.MX93
CHIP := MIMX9352
FLAGS := -DIMX93 -DCPU_MIMX9352CVVXM_cm33
SECURE = $(BUILD)/secure.o
else ifeq ($(BOARD),imx95)
CORE := cm7
CPU := -mcpu=cortex-m7
DEVICE := $(MCUX)/i.MX95
CHIP := MIMX9596
FLAGS := -DIMX95 -DCPU_MIMX9596CVTXN_cm7
else
$(error Select BOARD=imx93 or BOARD=imx95)
endif

DIST ?= ../dist-$(BOARD)
BUILD := build/$(BOARD)
include ../openamp.mk
ELF := $(DIST)/firmware/$(CORE).elf
CC := arm-none-eabi-gcc
CFLAGS := $(CPU) -mthumb -mfloat-abi=soft -Os -std=gnu11 -ffunction-sections -fdata-sections \
          $(FLAGS) -I$(DEVICE)/$(CHIP) -I$(DEVICE)/periph $(AMP_INC) $(AMP_DEFS)

.PHONY: all
all: headers
	$(CC) -E -P -x c $(FLAGS) memory.ld.S -o $(BUILD)/memory.ld
ifeq ($(BOARD),imx93)
	$(CC) $(CFLAGS) -mcmse -Wall -Wextra -Werror -c secure.c -o $(SECURE)
endif
	$(CC) $(CFLAGS) -Wall -Wextra -Werror -c main.c -o $(BUILD)/main.o
	$(CC) $(CFLAGS) -nostartfiles $(SECURE) $(BUILD)/main.o $(AMP_SRC) \
	    -T$(BUILD)/memory.ld --specs=nano.specs --specs=nosys.specs \
	    -Wl,--gc-sections,-z,max-page-size=4096 -o $(ELF)
	arm-none-eabi-size $(ELF)

.PHONY: test
test: all
	uv run --script smoke.py $(BOARD) $(ELF)
