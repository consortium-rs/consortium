# Copyright 2026-2027 Ethan Wu
# SPDX-License-Identifier: Apache-2.0

DIST ?= dist
.PHONY: all
all:
	@mkdir -p $(DIST)/app
	$(CC) $(CFLAGS) -O2 -std=c11 -Wall -Wextra -Werror -I../common main.c -o $(DIST)/app/rpmsg-counter-c
