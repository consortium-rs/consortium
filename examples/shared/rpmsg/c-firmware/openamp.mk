# Copyright 2026-2027 Ethan Wu
# SPDX-License-Identifier: Apache-2.0

# Both platforms use the generic, bare-metal OpenAMP and libmetal sources.
BUILD ?= build
AMP := $(CUBE)/Middlewares/Third_Party/OpenAMP
OA := $(AMP)/open-amp/lib
METAL := $(BUILD)/libmetal/lib
# Zero unused bytes after the service name in OpenAMP’s fixed-size NS frame.
AMP_DEFS := -ftrivial-auto-var-init=zero -DMETAL_INTERNAL -DMETAL_MAX_DEVICE_REGIONS=2 -DNO_ATOMIC_64_SUPPORT \
            -DVIRTIO_DEVICE_SUPPORT=1 -DVIRTIO_DRIVER_SUPPORT=0 -DVQ_RX_EMPTY_NOTIFY=0
# ECHO=1 builds the raw echo peer for R5 in place of the counter for R8.
ifeq ($(ECHO),1)
AMP_DEFS += -DRPMSG_ECHO
endif
AMP_INC := -I../../common -I$(CUBE)/Drivers/CMSIS/Core/Include \
           -I$(OA)/include -I$(BUILD)/headers/lib/include
AMP_SRC := $(addprefix $(OA)/,utils/utilities.c remoteproc/remoteproc_virtio.c rpmsg/rpmsg.c rpmsg/rpmsg_virtio.c virtio/virtio.c virtio/virtqueue.c) \
       $(addprefix $(METAL)/,device.c init.c io.c log.c shmem.c) \
       $(addprefix $(METAL)/system/generic/,condition.c device.c init.c io.c shmem.c time.c template/sys.c)

.PHONY: headers
headers:
	@mkdir -p $(BUILD) $(DIST)/firmware
	@# Cube's CMake toolchain generates files inside the libmetal source tree.
	@cp -R $(AMP)/libmetal $(BUILD)/
	cmake -S $(BUILD)/libmetal -B $(BUILD)/headers -DCMAKE_TOOLCHAIN_FILE=cmake/platforms/stm32mp-generic-gcc.cmake
