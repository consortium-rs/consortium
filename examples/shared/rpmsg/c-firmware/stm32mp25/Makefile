# Copyright 2026-2027 Ethan Wu
# SPDX-License-Identifier: Apache-2.0

# Run make in this directory. Reuse the CubeMP2 platform and resource table,
# with our own application and endpoint in place of the virtual UART demo.
DIST ?= ../dist
CUBE ?= ../../../../../submodules/STM32CubeMP2
DK := $(CUBE)/Projects/STM32MP257F-DK/Applications/OpenAMP/OpenAMP_TTY_echo/CM33/NonSecure
DEVICE := $(CUBE)/Drivers/CMSIS/Device/ST/STM32MP2xx
START := $(DEVICE)/Source/Templates
HAL := $(CUBE)/Drivers/STM32MP2xx_HAL_Driver
UTIL := $(CUBE)/Utilities
.DEFAULT_GOAL := all
include ../openamp.mk
LD := $(START)/gcc/linker/stm32mp2xx_DDR_m33_ns.ld
CPU := -mcpu=cortex-m33 -mthumb -mfpu=fpv5-sp-d16 -mfloat-abi=hard
DEFS := -DCORE_CM33 -DSTM32MP257Cxx -DSTM32MP25xxxx -DUSE_HAL_DRIVER \
        -DLINUX_RPROC_MASTER $(AMP_DEFS)
INC := $(AMP_INC) -I$(DK)/Core/Inc -I$(DK)/OPENAMP \
       -I$(DEVICE)/Include -I$(HAL)/Inc \
       -I$(CUBE)/Drivers/BSP/STM32MP257F-DK -I$(UTIL)/CoproSync \
       -I$(UTIL)/ResourcesManager -I$(AMP)/virtual_driver
SRC := main.c $(START)/gcc/startup_stm32mp257cxx_m33.s $(START)/system_stm32mp2xx_m33_ns.c \
       $(DK)/Core/Src/stm32mp2xx_it.c $(DK)/Core/Src/stm32mp2xx_hal_msp.c \
       $(wildcard $(DK)/OPENAMP/*.c) $(UTIL)/ResourcesManager/res_mgr.c $(UTIL)/CoproSync/copro_sync.c \
       $(HAL)/Src/stm32mp2xx_hal.c $(addprefix $(HAL)/Src/stm32mp2xx_hal_,cortex.c dma.c dma_ex.c exti.c gpio.c ipcc.c pwr.c pwr_ex.c rcc.c rcc_ex.c) \
       $(AMP_SRC)

.PHONY: all
all: headers
	@# Match the vector page, stack limit and resource table in the DK profile.
	sed -e 's/0x00000600/0x00001000/' -e 's/0x80100600/0x80101000/' \
	    -e '/0x80A00000/s/LENGTH = 4M/LENGTH = 1M/' \
	    -e 's/\.resource_table :/.resource_table __RSC_TABLE_region_start__ :/' $(LD) > build/counter.ld
	arm-none-eabi-gcc $(CPU) $(DEFS) $(INC) -Os -ffunction-sections -fdata-sections \
	    $(SRC) -Tbuild/counter.ld --specs=nano.specs --specs=nosys.specs -Wl,--gc-sections,-z,max-page-size=4096 \
	    -o $(DIST)/firmware/cm33.elf
	arm-none-eabi-objdump -h $(DIST)/firmware/cm33.elf | grep -E '[.]resource_table +[[:xdigit:]]+ +812f7000 '
