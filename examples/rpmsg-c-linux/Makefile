# Copyright 2026 Ethan Wu
# SPDX-License-Identifier: Apache-2.0

DIST ?= dist
.PHONY: all
all:
	@mkdir -p $(DIST)/app
	$(CC) $(CFLAGS) -O2 -std=c11 -Wall -Wextra -Werror -I../rpmsg-common main.c -o $(DIST)/app/rpmsg-counter-c
