# zs-avr 夹具（zhul 自研 AVR 后端产物）

这些 HEX 全部由 zhul 仓库的 `zl-cgen-avr` 后端产出（**不调 avr-gcc**），仅供 `zs-avr` 的
端到端测试使用。镜像来源、SHA-256 与再生成命令如下——产物变了就必须显式登记。

| 夹具 | zhul 源码 | 大小 | 断言 |
| --- | --- | --- | --- |
| `01-avr-blink.hex` | `periph led: Gpio.Output on chip.pb5` + `led.toggle()` + `loop {}` | 36 B | PB5（UNO 的 D13）置高 ⇒ `gpio:PB5=high` |
| `02-avr-uart.hex` | `periph console: Uart(baud = 115_200) on chip.pd1` + `console.write("AVR-OK\r\n")` + `loop {}` | 166 B | USART0 文本逐字节相等 ⇒ `uart_line:USART0:AVR-OK` |
| `09-avr-pwm-timer0.hex` | `Pwm(hz = 1_000) on chip.pd6` + `lamp.set(40u8)`（Timer0 8 位 Fast PWM；**不用 `every`**） | PD6 周期 ≈1024 µs、占空比 ≈40% 方波 |
| `08-avr-pwm-timer2.hex` | `Pwm(hz = 1_000) on chip.pb3` + `lamp.set(25u8)`（Timer2 8 位 Fast PWM） | PB3 周期 ≈1024 µs、占空比 ≈25% 方波 |
| `07-avr-adc.hex` | `AnalogIn on chip.pc0` + `read()` + 阈值 512 判 PB3 | ADC raw=768 ⇒ PB3 亮；raw=100 ⇒ 灭（单测两种） |
| `06-avr-pwm-uno.hex` | zhul `examples/pwm-uno`：Timer1 Fast PWM（WGM=14，TOP=ICR1=15999）+ `every 20ms` 呼吸 | 1 kHz 波形占空比 5%→10%→15%→20%（20/40/60/80 ms 窗口，±1%） |
| `05-avr-input-readback.hex` | `Gpio.Input on chip.pb5` + `Gpio.Output on chip.pb3`，`if btn.is_high() { led.high() }` | 输入读回闭环用：外部上拉 ⇒ 读到高 ⇒ 输出 PB3 变高 |
| `04-avr-gpio-low.hex` | `periph led: Gpio.Output on chip.pb5` + `led.high(); led.low(); loop {}` | 92 B | **电路联合仿真**用：先拉高再拉低（AVR 复位 PORTB=0，直接 low 不产生事件）⇒ 网表解出 0.352 V / 14.1 mA |
| `03-avr-blink-uno.hex` | zhul `examples/blink-uno`：`every 500ms { led.toggle() }` + `every 1s { console.write("UNO-ALIVE\r\n") }` | 450 B | Timer0 溢出中断（向量 17）+ 两个软件计数器：PB5 翻转 ≥2 次、串口 1 行 `UNO-ALIVE`（≈998 ms） |

## 再生成命令（在 zhul 仓库根）

```bash
# 板级/芯片包路径按目录深度调整；下面是 examples/blink-uno 用的同款依赖
zl build --target zhul/avr <夹具目录>/main.zl
cp target/zl-build/avr-debug-<app>-main/app.hex <本目录>/<名字>.hex
```

## SHA-256

```text
ff82bc627463e784f34687372879c57e5c204a684c3815fc8c6eb93a58a1f787  01-avr-blink.hex
f8271a803219153806a9094176ce087580207ddcf603cd726e00c29c90d6e5db  02-avr-uart.hex
25f1233ca3fa80cffa7a284e5dc0a4374aa6c013bbfc70f6c748b9f4dca14df1  03-avr-blink-uno.hex
72daf7518f4eccaa6ce00cbd4910ee5ee42b9c66d0172f5a36227fac7645ec8c  04-avr-gpio-low.hex
8b40746ee8425759332c4bcdf1121d421b84f81ba6d901ef478b93a7f8f88db6  05-avr-input-readback.hex
1922a730a7cb3d94d2a6a77680e3fe4131f3331bea21c1e94e6e18fb9470d0ea  06-avr-pwm-uno.hex
8aa5394e087d7f5d467d021d296974b5422b8ed874d79e8f8a30151e22b3e8b4  07-avr-adc.hex
7f0b83fdec685a6d9afa4e12809db2d28c44a03c732475d322c9251857ae9c4d  08-avr-pwm-timer2.hex
7b6ffa60bfae017fc609c3c5e3468025e8ca27d1980b1437b7c46da57ddc9872  09-avr-pwm-timer0.hex
```

## 已知边界

* 覆盖：GPIO（PB/C/D）+ USART0 收发 + 基本指令子集 + **Timer0 溢出中断 / `every`**；
* 完整示例 `examples/blink-uno`（500ms 翻转 + 每秒串口）已能整份跑通（PB5 两次翻转、
  `UNO-ALIVE` 出现在 ≈998 ms，与真板实测 0.9984 s 对齐）；
* 还没做：PWM/ADC、其它中断向量、与 `zs-net` 电气联合仿真、输入读回；
* 不建模逐周期时序（近似周期表）、不做电气求解。
