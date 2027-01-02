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

rm -rf ./data

mkdir -p ./data

mkdir -p ./data/imx95_cm7
mkdir -p ./data/imx93_cm33
mkdir -p ./data/imx95_cm33
mkdir -p ./data/imx952_cm7
mkdir -p ./data/imx937_cm7

cp ./submodules/mcux-devices-imx/i.MX95/**/*cm7*.h ./data/imx95_cm7/
cp ./submodules/mcux-devices-imx/i.MX93/**/*cm33*.h ./data/imx93_cm33/
cp ./submodules/imx-sm/devices/MIMX95/*MIMX95*.h ./data/imx95_cm33/
cp ./submodules/mcux-devices-imx/i.MX95/periph/*.h ./data/imx95_cm7/
cp ./submodules/mcux-devices-imx/i.MX93/periph/*.h ./data/imx93_cm33/
# i.MX 952 is its own die (not an i.MX 95 variant); MIMX9529 is the full-featured
# segment, and every segment's CM7 header is identical to it.
cp ./submodules/mcux-devices-imx/i.MX952/MIMX9529/*cm7*.h ./data/imx952_cm7/
cp ./submodules/mcux-devices-imx/i.MX952/periph/*.h ./data/imx952_cm7/
# i.MX 937 is a third die. Its MIMX9371/9373/9375 CM7 headers are identical.
cp ./submodules/mcux-devices-imx/i.MX937/MIMX9375/*cm7*.h ./data/imx937_cm7/
cp ./submodules/mcux-devices-imx/i.MX937/periph/*.h ./data/imx937_cm7/
# i.MX 91 has no real-time core, so no chip dump or PAC. `gen_soc.py` reads the
# chip-wide peripheral list from its device header.
mkdir -p ./data/imx91
cp ./submodules/mcux-devices-imx/i.MX91/MIMX9131/MIMX9131_COMMON.h ./data/imx91/

mkdir -p ./data/stm32mp25_cm33
mkdir -p ./data/stm32mp25_cm0p
mkdir -p ./data/stm32mp23_cm33
mkdir -p ./data/stm32mp21_cm33

cp ./submodules/STM32CubeMP2/Drivers/CMSIS/Device/ST/STM32MP2xx/Include/stm32mp21*_cm33.h ./data/stm32mp21_cm33/
cp ./submodules/STM32CubeMP2/Drivers/CMSIS/Device/ST/STM32MP2xx/Include/stm32mp23*_cm33.h ./data/stm32mp23_cm33/
cp ./submodules/STM32CubeMP2/Drivers/CMSIS/Device/ST/STM32MP2xx/Include/stm32mp25*_cm33.h ./data/stm32mp25_cm33/
cp ./submodules/STM32CubeMP2/Drivers/CMSIS/Device/ST/STM32MP2xx/Include/stm32mp25*_cm0.h ./data/stm32mp25_cm0p/
cp ./submodules/STM32CubeMP2/Drivers/CMSIS/Device/ST/STM32MP2xx/Include/stm32mp2xx.h ./data/stm32mp25_cm33/
cp ./submodules/STM32CubeMP2/Drivers/CMSIS/Device/ST/STM32MP2xx/Include/stm32mp2xx.h ./data/stm32mp25_cm0p/
cp ./submodules/STM32CubeMP2/Drivers/CMSIS/Device/ST/STM32MP2xx/Include/stm32mp2xx.h ./data/stm32mp23_cm33/
cp ./submodules/STM32CubeMP2/Drivers/CMSIS/Device/ST/STM32MP2xx/Include/stm32mp2xx.h ./data/stm32mp21_cm33/
cp ./submodules/STM32CubeMP2/Drivers/CMSIS/Device/ST/STM32MP2xx/Include/system_stm32mp2xx.h ./data/stm32mp25_cm33/
cp ./submodules/STM32CubeMP2/Drivers/CMSIS/Device/ST/STM32MP2xx/Include/system_stm32mp2xx.h ./data/stm32mp25_cm0p/
cp ./submodules/STM32CubeMP2/Drivers/CMSIS/Device/ST/STM32MP2xx/Include/system_stm32mp2xx.h ./data/stm32mp23_cm33/
cp ./submodules/STM32CubeMP2/Drivers/CMSIS/Device/ST/STM32MP2xx/Include/system_stm32mp2xx.h ./data/stm32mp21_cm33/

# Pin-mux and DMA-request sources for the signal parsers
# (`parse_signals_stm32.py`, `parse_signals_nxp.py`), staged per die family.
OPD=./submodules/STM32_open_pin_data/mcu
CUBE_HAL=./submodules/STM32CubeMP2/Drivers/STM32MP2xx_HAL_Driver/Inc
MCUX=./submodules/mcux-devices-imx

for family in stm32mp21 stm32mp23 stm32mp25; do
    upper=$(echo "$family" | tr '[:lower:]' '[:upper:]')
    mkdir -p "./data/signal/$family"
    cp "$OPD"/"$upper"*.xml "./data/signal/$family/"
    cp "$OPD"/IP/GPIO-STM32MP2*_gpio_*_Modes.xml "./data/signal/$family/"
    cp "$CUBE_HAL/stm32mp2xx_hal_dma.h" "./data/signal/$family/"
done

mkdir -p ./data/signal/mimx91 ./data/signal/mimx93 ./data/signal/mimx937 \
    ./data/signal/mimx95 ./data/signal/mimx952
cp "$MCUX"/i.MX91/MIMX9131/drivers/fsl_iomuxc.h ./data/signal/mimx91/
cp "$MCUX"/i.MX91/periph/PERI_DMA.h "$MCUX"/i.MX91/periph/PERI_DMA4.h ./data/signal/mimx91/
cp "$MCUX"/i.MX93/MIMX9352/drivers/fsl_iomuxc.h ./data/signal/mimx93/
cp "$MCUX"/i.MX93/periph/PERI_DMA.h "$MCUX"/i.MX93/periph/PERI_DMA4.h ./data/signal/mimx93/
cp "$MCUX"/i.MX95/MIMX9596/drivers/fsl_iomuxc.h ./data/signal/mimx95/
cp "$MCUX"/i.MX95/MIMX9596/drivers/fsl_edma_soc.h ./data/signal/mimx95/
cp "$MCUX"/i.MX952/MIMX9529/drivers/fsl_iomuxc.h ./data/signal/mimx952/
cp "$MCUX"/i.MX952/MIMX9529/drivers/fsl_edma_soc.h ./data/signal/mimx952/
cp "$MCUX"/i.MX937/MIMX9375/drivers/fsl_iomuxc.h ./data/signal/mimx937/
cp "$MCUX"/i.MX937/MIMX9375/drivers/fsl_edma_soc.h ./data/signal/mimx937/
# Every variant's `CPU_<part>` macros, for the part numbers of each package.
for family in 91 93 937 95 952; do
    mkdir -p "./data/signal/mimx$family/devices"
    for device in "$MCUX/i.MX$family"/MIMX*/; do
        cp "$device/fsl_device_registers.h" \
            "./data/signal/mimx$family/devices/$(basename "$device").h"
    done
done

# Clock-gate sources for `annotate_chips.py`: MCUX's LPCG table on i.MX 93, and
# the System Manager's clock roots on i.MX 937/95/952. STM32MP2 reads each die's
# RCC from the CMSIS header staged above.
mkdir -p ./data/clock/mimx93 ./data/clock/mimx937 \
    ./data/clock/mimx95 ./data/clock/mimx952
cp "$MCUX"/i.MX93/MIMX9352/drivers/fsl_clock.h ./data/clock/mimx93/
cp ./submodules/imx-sm/devices/MIMX937/drivers/fsl_clock.h ./data/clock/mimx937/
cp ./submodules/imx-sm/devices/MIMX937/drivers/fsl_clock.c ./data/clock/mimx937/
cp ./submodules/imx-sm/devices/MIMX95/drivers/fsl_clock.h ./data/clock/mimx95/
cp ./submodules/imx-sm/devices/MIMX95/drivers/fsl_clock.c ./data/clock/mimx95/
cp ./submodules/imx-sm/devices/MIMX952/drivers/fsl_clock.h ./data/clock/mimx952/
cp ./submodules/imx-sm/devices/MIMX952/drivers/fsl_clock.c ./data/clock/mimx952/
