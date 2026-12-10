# zs-xtensa 夹具

| 夹具 | 来源 | 断言 |
| --- | --- | --- |
| `01-esp8266-alive.hex` | zhul `zl-cgen-xtensa::alive::alive_program()` 导出（手写机器码，**不经 MIR**），176 B，IRAM `0x4010_0000` 起 | UART0 反复打印 `ZL8266-ALIVE`（至少两行） |
| `05-esp32s3-echo.hex` | **MIR 下译产物**（zhul `examples/echo-s3`），起始 `0x4200_0000` | `S3-ECHO` 横幅 + RX→TX 回显（注入 `Hi` 得 `Hi`） |
| `04-esp32s3-blink.hex` | **MIR 下译产物**（zhul `examples/blink-s3`，`zl build --target espressif/xtensa-lx7`），起始 `0x4200_0000` | UART0 打 `S3-OK`；GPIO45 高→低→高（S3 bank1 寄存器） |
| `03-esp8266-gpio-input.hex` | zhul `zl-cgen-xtensa::alive::gpio_input_program()` 导出，88 B，常量池 4 字（入口 `0x4010_0010`） | 每轮读 `GPIO_IN(+0x18)` bit2：高打 `1`、低打 `0`（外部电路 → `GPIO_IN` → 串口） |
| `02-esp8266-gpio-readback.hex` | zhul `zl-cgen-xtensa::alive::gpio_readback_program()` 导出，100 B，常量池 16 B（入口 `0x4010_0010`） | GPIO2 置位→读 `GPIO_OUT`→清零→再读，差值必须 = `1<<2`；通过打 `1`、失败打 `?` |

## 再生成命令

`alive_program()` 是 zhul 仓库里的 Rust 函数（不是 ZL 产物）。导出方式：在 zhul 仓库里跑一个
临时测试，`println!("{}", zl_cgen_xtensa::alive::alive_program().unwrap().to_hex())`，
把输出存成本文件；SHA-256 见下。

## SHA-256

```text
c900e33b49eb2573fa44d8bb0436dba7d1a290e2072f07da87c8677386d871fd  01-esp8266-alive.hex
968b6b132bf32aa1cbb732f161038df0a1857aa3014f7aa600d22db7d0bca504  02-esp8266-gpio-readback.hex
abe5e063410e71e230b5e202c2dd702505be5193289939f353eb2977f568d9cc  03-esp8266-gpio-input.hex
d5bebb295b44fb759d11be49455352ee3a215844489d9f423a2051b6226c623b  04-esp32s3-blink.hex
336c6247f393d0a240fd1a6e3dd2e7726e651a7487dc80863dbbb05a0bedc8f6  05-esp32s3-echo.hex
```

## 两块 Xtensa 目标

* **LX106（ESP8266）**：手写自证程序（`01`–`03`），IRAM `0x4010_0000`，入口 `最低段+8` 或显式 `--entry`；
* **LX7（ESP32-S3）**：MIR 下译产物（`04`/`05`），起始 `0x4200_0000`（启动垫片），入口 = 镜像起点 `--entry 0x42000000`；
  数据 RAM（DRAM `0x3FC8_8000..` / IRAM `0x4037_8000..`）按字节存储建模（HEX 不带 data 段）；
  外设按 S3 事实：GPIO bank0/bank1（`0x6000_4000`）、IO_MUX（`0x6000_9000`，吸收写）、UART0（`0x6000_0000`，
  `STATUS+0x1C` 的 `TXFIFO_CNT` 恒 0 + `s8i` 字节写 FIFO）。

## 已知边界

* 只覆盖 alive / readback / input 三个自证程序用到的指令（`L32R/MOVI/S32I/L32I/ADDI/SUB/AND/CALL0/RET/J/BNEZ/BEQZ/NOP`）；
* 读回程序入口 = `0x4010_0010`（常量池 4 个字），HEX 没有入口字段 ⇒ 测试/CLI 显式给 `--entry`；
* 外设只有 UART0 FIFO、WDT（吸收写）、GPIO 输出位；**不建模中断/流水线/窗口 ABI**；
* 周期数是近似表：仿真约 **3.5 ms/行**，真板实测约 **14 ms/行**（不做流水线/ROM 停顿）。
